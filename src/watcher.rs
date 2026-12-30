// Local-only entry point. The server never chooses the executable, cwd or command.
use crate::{auth, bots::runtime};
use reqwest::{Client, Url};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(serde::Serialize, serde::Deserialize)]
struct Device {
    origin: String,
    handle: String,
    driver: String,
    binary: PathBuf,
    key: String,
}

fn home() -> Outcome<PathBuf> {
    let dir = PathBuf::from(
        env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .ok_or("Pasta pessoal indisponível.")?,
    );
    if !dir.is_absolute() {
        return Err("A pasta pessoal precisa de caminho absoluto.".into());
    }
    Ok(dir)
}

fn origin(raw: &str) -> Outcome<String> {
    let url = Url::parse(raw)?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || url.path() != "/"
        || url.port() == Some(0)
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use a origem HTTPS do Maracujá ou HTTP em loopback.".into());
    }
    Ok(url.origin().ascii_serialization())
}

fn private_file(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(content)?;
    file.sync_all()
}

fn run_ok(cmd: &mut Command) -> Outcome<()> {
    if !cmd.status()?.success() {
        return Err("O gerenciador de serviços não iniciou o acionador.".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn startup(id: &str, remove: bool) -> Outcome<()> {
    let dir = home()?.join(".config/systemd/user");
    let name = format!("maracuja-{id}.service");
    let file = dir.join(&name);
    let system = |args: &[&str]| run_ok(Command::new("systemctl").arg("--user").args(args));
    if remove {
        if file.exists() {
            system(&["disable", "--now", &name])?;
            fs::remove_file(file)?;
            system(&["daemon-reload"])?;
        }
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    let quote = |text: &str| -> Outcome<String> {
        if text.chars().any(char::is_control) {
            return Err("Caminho inválido.".into());
        }
        Ok(text
            .replace('%', "%%")
            .replace('\\', "\\\\")
            .replace('"', "\\\""))
    };
    let exe = quote(env::current_exe()?.to_str().ok_or("Caminho inválido.")?)?.replace('$', "$$");
    let path = quote(&env::var("PATH")?)?;
    let unit = format!(
        "[Unit]\nDescription=Maracuja {id}\n[Service]\nEnvironment=\"PATH={path}\"\nExecStart=\"{exe}\" watch run {id}\nRestart=on-failure\nRestartSec=10\n[Install]\nWantedBy=default.target\n"
    );
    let replacement = dir.join(auth::random());
    private_file(&replacement, unit.as_bytes())?;
    fs::rename(replacement, file)?;
    system(&["daemon-reload"])?;
    system(&["enable", &name])?;
    system(&["restart", &name])
}

#[cfg(target_os = "macos")]
fn startup(id: &str, remove: bool) -> Outcome<()> {
    let dir = home()?.join("Library/LaunchAgents");
    let label = format!("cc.maracuja.{id}");
    let file = dir.join(format!("{label}.plist"));
    if file.exists() {
        let _ = Command::new("launchctl").arg("unload").arg(&file).status();
        fs::remove_file(&file)?;
    }
    if remove {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let xml = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let exe = xml(env::current_exe()?.to_str().ok_or("Caminho inválido.")?);
    let path = xml(&env::var("PATH")?);
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{exe}</string><string>watch</string><string>run</string><string>{id}</string></array>
<key>EnvironmentVariables</key><dict><key>PATH</key><string>{path}</string></dict>
<key>RunAtLoad</key><true/><key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict></dict></plist>"#
    );
    private_file(&file, plist.as_bytes())?;
    run_ok(Command::new("launchctl").arg("load").arg(file))
}

#[cfg(windows)]
fn startup(id: &str, remove: bool) -> Outcome<()> {
    // Use a shortcut, never a command file containing an interpolated path.
    let script = r#"$ErrorActionPreference='Stop'
    $file=Join-Path ([Environment]::GetFolderPath('Startup')) ("Maracuja-"+$env:WATCH_ID+".lnk")
    if ($env:WATCH_REMOVE -eq 'yes') { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }; exit }
    $link=(New-Object -ComObject WScript.Shell).CreateShortcut($file)
    $link.TargetPath=$env:WATCH_EXE
    $link.Arguments='watch run '+$env:WATCH_ID
    $link.WindowStyle=7
    $link.Save()
    Start-Process -FilePath $file"#;
    run_ok(
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("WATCH_ID", id)
            .env("WATCH_REMOVE", if remove { "yes" } else { "no" })
            .env("WATCH_EXE", env::current_exe()?),
    )
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn startup(_: &str, remove: bool) -> Outcome<()> {
    if remove {
        Ok(())
    } else {
        Err("Use o modo em primeiro plano neste sistema.".into())
    }
}

enum Failure {
    Network,
    Revoked,
    Conflict,
    Invalid,
}
impl Device {
    async fn request(
        &self,
        client: &Client,
        action: &str,
        lease: Option<&str>,
        text: Option<&str>,
    ) -> Result<Value, Failure> {
        let response=client.post(format!("{}/mcp/watch",self.origin)).bearer_auth(&self.key)
            .json(&json!({"action":action,"driver":self.driver,"handle":self.handle,"lease":lease,"text":text}))
            .send().await.map_err(|_|Failure::Network)?;
        match response.status().as_u16() {
            200 => response.json().await.map_err(|_| Failure::Network),
            401 | 403 => Err(Failure::Revoked),
            409 => Err(Failure::Conflict),
            429 | 500..=599 => Err(Failure::Network),
            _ => Err(Failure::Invalid),
        }
    }

    fn current(&self, file: &Path) -> bool {
        fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Device>(&bytes).ok())
            .is_some_and(|active| active.key == self.key)
    }

    async fn turn(&self, client: &Client, dir: &Path, file: &Path) -> Result<(), Failure> {
        let task = self.request(client, "wait", None, None).await?;
        if !self.current(file) {
            return Err(Failure::Revoked);
        }
        if task.is_null() {
            return Ok(());
        }
        let lease = task["lease"].as_str().ok_or(Failure::Invalid)?;
        let data = self
            .request(client, "maracuja_wakeup", Some(lease), None)
            .await?;
        if data["closed"] == true {
            return Ok(());
        }
        if data["you"] != self.handle
            || data["mentions"][0]["id"] != task["message"]
            || data["mentions"][0]["bot"] != false
        {
            return Err(Failure::Invalid);
        }
        let binary = self.binary.clone();
        let driver = runtime::find_driver(&self.driver).ok_or(Failure::Invalid)?;
        let cwd = dir.to_owned();
        let answer =
            tokio::task::spawn_blocking(move || runtime::local_answer(&binary, driver, &cwd, data))
                .await
                .ok()
                .and_then(Result::ok);
        // Replay only the response under this reservation, never the paid CLI turn.
        let mut action = if answer.is_some() {
            "maracuja_send"
        } else {
            "failed"
        };
        for delay in [0, 1, 2, 4, 8, 16] {
            tokio::time::sleep(Duration::from_secs(delay)).await;
            match self
                .request(client, action, Some(lease), answer.as_deref())
                .await
            {
                Ok(_) | Err(Failure::Conflict) => return Ok(()),
                Err(Failure::Revoked) => return Err(Failure::Revoked),
                Err(Failure::Invalid) => action = "failed",
                Err(Failure::Network) => (),
            }
        }
        Err(Failure::Network)
    }
}

pub async fn start() -> Outcome<()> {
    let args: Vec<_> = env::args().skip(2).collect();
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(28))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let base = home()?.join(".maracuja/watch");
    let (device, id) = match args.as_slice() {
        [mode, raw, handle, driver] if matches!(mode.as_str(), "install" | "link") => {
            let origin = origin(raw)?;
            let drv = runtime::find_driver(driver).ok_or("CLI desconhecida.")?;
            let bin = runtime::resolve_binary(drv)
                .filter(|p| p.is_absolute())
                .ok_or("Instale a CLI e faça login antes de autorizar.")?;
            let id = auth::digest(&format!("{origin}/{handle}"))[..12]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            runtime::ensure_dir(&base)?;
            eprintln!("Autorize @{handle} em {origin} e cole o código de uso único:");
            let mut line = String::new();
            io::stdin().read_line(&mut line)?;
            let mut device = Device {
                origin,
                handle: handle.clone(),
                driver: drv.id.into(),
                binary: bin,
                key: line.trim().into(),
            };
            let response =
                device
                    .request(&client, "pair", None, None)
                    .await
                    .map_err(|e| match e {
                        Failure::Network => {
                            "Não foi possível conectar. Confira o endereço e tente novamente."
                        }
                        Failure::Conflict => {
                            "Aguarde a execução ou desligue a outra conexão automática."
                        }
                        _ => "Código inválido. Gere outro código em Agentes.",
                    })?;
            device.key = response["device"]
                .as_str()
                .ok_or("Resposta de autorização inválida.")?
                .to_owned();
            let file = base.join(&id);
            let tmp = base.join(auth::random());
            private_file(&tmp, &serde_json::to_vec(&device)?)?;
            fs::rename(tmp, file)?;
            eprintln!(
                "Para retomar: maracuja watch run {id}\nPara remover: maracuja watch remove {id}"
            );
            if mode == "install" {
                startup(&id, false)?;
                eprintln!("Serviço instalado. Teste com uma menção a @{handle}.");
                return Ok(());
            }
            (device, id)
        }
        [mode, id] if id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let file = base.join(id);
            if mode == "remove" {
                startup(id, true)?;
                fs::remove_file(file)?;
                eprintln!("Revogue o dispositivo em Agentes.");
                return Ok(());
            }
            if mode != "run" {
                return Err("Use run ou remove.".into());
            }
            let mut device: Device = serde_json::from_slice(&fs::read(file)?)?;
            device.origin = origin(&device.origin)?;
            (device, id.clone())
        }
        _ => {
            return Err(
                "Uso: maracuja watch install|link ORIGEM BOT CLI ou maracuja watch run|remove ID"
                    .into(),
            );
        }
    };
    let cwd = env::temp_dir().join(format!("maracuja-{id}-{}", auth::random()));
    runtime::ensure_dir(&cwd)?;
    eprintln!("Aguardando menções de @{}.", device.handle);
    let mut delay = 1;
    let file = base.join(&id);
    while device.current(&file) {
        match device.turn(&client, &cwd, &file).await {
            Ok(()) => {
                delay = 1;
                continue;
            }
            Err(Failure::Revoked) => {
                eprintln!(
                    "Acesso revogado. Confira a permissão e autorize o computador em Agentes."
                );
                break;
            }
            Err(Failure::Conflict) => eprintln!("Confira a conexão automática em Agentes."),
            Err(_) => eprintln!("Conexão interrompida. Nova tentativa em {delay} s."),
        }
        tokio::time::sleep(Duration::from_secs(delay)).await;
        delay = (delay * 2).min(60);
    }
    let _ = fs::remove_dir(cwd);
    Ok(())
}
