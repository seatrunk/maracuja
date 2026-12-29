use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

const TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const REAUTH: Error = Error(409, "Autorize o acesso novamente pelo GitHub.");
pub(super) static ROTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn owner(repo: &str) -> String {
    repo.split('/').next().unwrap_or("").to_ascii_lowercase()
}
fn client(db: &Connection, vault: &Vault, name: &str) -> Result<(String, String)> {
    if oauth_ready() {
        return Ok((
            env::var("GITHUB_CLIENT_ID").unwrap_or_default(),
            env::var("GITHUB_CLIENT_SECRET").unwrap_or_default(),
        ));
    }
    let account = owner(name);
    let (id, secret): (String, Vec<u8>) = db
        .query_row(
            "SELECT client,secret FROM github_apps WHERE account=?",
            [&account],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(Error(
            409,
            "Configure o GitHub MCP para esta conta primeiro.",
        ))?;
    let secret = vault.open(&format!("app:{account}:{id}"), secret)?;
    Ok((id, secret))
}
fn callback_url(app: &App) -> String {
    format!(
        "{}/",
        app.site
            .public
            .clone()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", app.site.port))
    )
}
fn registration(repo: &str, org: bool, write: bool, url: &str, state: &str, shared: bool) -> Value {
    let account = owner(repo);
    let target = if org {
        format!("organizations/{account}/settings/apps/new")
    } else {
        "settings/apps/new".into()
    };
    // GitHub requires a URL even for an inactive app webhook. The numeric
    // repository webhooks are configured separately after authorization.
    let hook_url = format!("{url}hooks/github/app");
    let mode = if write { "write" } else { "read" };
    let name = if shared {
        "Maracuja".to_owned()
    } else {
        format!("Maracuja-{}", &auth::random()[..10])
    };
    let description = if shared {
        "Conecte os repositórios selecionados aos seus projetos no Maracujá."
    } else {
        "Conexão privada do Maracujá ao GitHub MCP."
    };
    json!({"url":format!("https://github.com/{target}?state={state}"),
        "manifest":{"name":name,"url":url,"redirect_url":url,
        "callback_urls":[url],"public":shared,"request_oauth_on_install":shared,"hook_attributes":{"url":hook_url,"active":false},
        "default_permissions":{"contents":mode,"issues":mode,"pull_requests":mode,"actions":"read"},
        "description":description}})
}
async fn begin(app: &App, pid: i64, session: Vec<u8>, repo: String, v: &Value) -> Result<Value> {
    let install = v["action"] == "install_shared";
    let shared = install || matches!(text(v, "action"), "setup_shared" | "authorize_shared");
    let setup = matches!(text(v, "action"), "setup" | "setup_shared");
    if shared && setup && v["confirmPublic"] != true {
        return Err(Error(
            400,
            "Confirme que outras contas poderão instalar o aplicativo.",
        ));
    }
    let state = auth::random();
    let verifier = auth::random();
    let challenge = URL_SAFE_NO_PAD.encode(auth::digest(&verifier));
    let url = callback_url(app);
    let key = auth::digest(&state);
    let request = if setup {
        Some(registration(
            &repo,
            v["org"] == true,
            v["write"] == true,
            &url,
            &state,
            shared,
        ))
    } else {
        None
    };
    let vault = app.vault.clone();
    let client_id = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let (id, binding) = if setup && shared {
                if shared::summary(&tx)?.is_some() {
                    return Err(Error(
                        409,
                        "Já existe um aplicativo compartilhado nesta instalação.",
                    ));
                }
                (String::new(), "public-manifest".to_owned())
            } else if install {
                let registered = shared::summary(&tx)?.ok_or(BAD)?;
                let (id, _) = shared::client(&tx, &vault)?;
                (
                    text(&registered, "slug").to_owned(),
                    format!("{id}:installation"),
                )
            } else if setup {
                if oauth_ready()
                    || tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM github_apps WHERE account=?)",
                        [owner(&repo)],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    return Err(Error(409, "Aplicativo já registrado. Atualize a página."));
                }
                (String::new(), "manifest".to_owned())
            } else {
                let (id, _) = if shared {
                    shared::client(&tx, &vault)?
                } else {
                    client(&tx, &vault, &repo)?
                };
                (id.clone(), format!("{id}:{verifier}"))
            };
            tx.execute(
                "DELETE FROM github_choices WHERE expires<=unixepoch() OR session=?",
                [&session],
            )?;
            tx.execute(
                "DELETE FROM oauth WHERE expires<=unixepoch() OR session=?",
                [&session],
            )?;
            tx.execute(
                "INSERT INTO oauth VALUES(?,?,?,?,?,unixepoch()+600)",
                params![key, session, pid, repo, binding],
            )?;
            tx.commit()?;
            Ok(id)
        })
        .await?;
    if let Some(request) = request {
        return Ok(request);
    }
    if install {
        return Ok(
            json!({"url":format!("https://github.com/apps/{client_id}/installations/new?state={state}")}),
        );
    }
    let mut auth_url = reqwest::Url::parse("https://github.com/login/oauth/authorize").unwrap();
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &url)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if !shared && oauth_ready() {
        auth_url.query_pairs_mut().append_pair("scope", "repo");
    }
    Ok(json!({"url":auth_url.as_str()}))
}
fn save_app(
    db: &mut Connection,
    vault: &Vault,
    u: &auth::User,
    repo: &str,
    response: &Value,
    shared: bool,
) -> Result<Value> {
    let account = owner(repo);
    if !text(&response["owner"], "login").eq_ignore_ascii_case(&account) {
        return Err(Error(
            409,
            "O proprietário do aplicativo é diferente da conta informada. Confira se escolheu conta pessoal ou organização.",
        ));
    }
    let slug = text(response, "slug");
    let id = text(response, "client_id");
    let secret = text(response, "client_secret");
    if !agents::valid_id(slug)
        || !agents::valid_id(id)
        || secret.is_empty()
        || response["public"]
            .as_bool()
            .is_some_and(|public| public != shared)
    {
        return Err(BAD);
    }
    // Only the OAuth secret is needed. Never persist the private key or webhook secret.
    if shared {
        return shared::save(db, vault, u, &account, slug, id, secret);
    }
    let encrypted = vault.seal(&format!("app:{account}:{id}"), secret)?;
    let tx = db.transaction()?;
    if tx.execute(
        "INSERT OR IGNORE INTO github_apps VALUES(?,?,?,?)",
        params![account, slug, id, encrypted],
    )? != 1
    {
        return Err(Error(409, "Aplicativo já registrado."));
    }
    log(&tx, u.pid, &u.name, "Registrou GitHub MCP para", &account)?;
    tx.commit()?;
    Ok(json!({"registered":true,"repo":repo}))
}
async fn exchange(req: reqwest::RequestBuilder) -> Result<Value> {
    let resp = agents::request(
        req.header("Accept", "application/json")
            .header("User-Agent", "Maracuja"),
    )
    .await
    .map_err(|e| Error(502, e))?;
    agents::read(resp, None).await.map_err(|e| Error(502, e))
}
fn credential(body: &Value, client: &str) -> Result<(String, String)> {
    let token = text(body, "access_token");
    if token.len() < 8 || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(REAUTH);
    }
    let stored = if let Some(ttl) = body["expires_in"].as_u64() {
        let refresh = text(body, "refresh_token");
        if refresh.is_empty() {
            return Err(REAUTH);
        }
        json!({"access":token,"refresh":refresh,"client":client,"expires":board::now()/1000+ttl.min(86400)}).to_string()
    } else {
        token.to_owned()
    };
    Ok((token.to_owned(), stored))
}
pub(super) async fn renew(
    app: &App,
    client: &str,
    secret: &str,
    data: &Value,
) -> Result<(String, String)> {
    if data["client"] != client {
        return Err(REAUTH);
    }
    let reply = exchange(app.agents.client.post(TOKEN_URL).form(&[
        ("client_id", client),
        ("client_secret", secret),
        ("grant_type", "refresh_token"),
        ("refresh_token", text(data, "refresh")),
    ]))
    .await?;
    credential(&reply, client)
}
impl Repo {
    fn decrypt(&self, app: &App) -> Result<String> {
        app.vault
            .open(&format!("{}:{}", self.pid, self.name), self.key.clone())
    }
    pub(super) async fn token(&self, app: &App) -> Result<String> {
        if let Some(account) = self.account {
            return shared::token(app, account).await;
        }
        let raw = self.decrypt(app)?;
        if !raw.starts_with('{') {
            return Ok(raw);
        }
        let current: Value = serde_json::from_str(&raw).map_err(|_| REAUTH)?;
        if current["expires"].as_u64().unwrap_or(0) > board::now() / 1000 + 120 {
            return Ok(text(&current, "access").to_owned());
        }
        // GitHub rotates refresh tokens. Serialize only renewals and re-read after waiting.
        let _rotation = ROTATION.lock().await;
        let (pid, id) = (self.pid, self.id);
        let vault = app.vault.clone();
        let (latest, (client, secret)) = app
            .sql(move |db| {
                let r = Repo::get(db, pid, id)?;
                let auth = if shared::is_client(db, text(&current, "client"))? {
                    shared::client(db, &vault)?
                } else {
                    client(db, &vault, &r.name)?
                };
                Ok((r, auth))
            })
            .await?;
        let data: Value = serde_json::from_str(&latest.decrypt(app)?).map_err(|_| REAUTH)?;
        if data["client"] != client {
            return Err(REAUTH);
        }
        if data["expires"].as_u64().unwrap_or(0) > board::now() / 1000 + 120 {
            return Ok(text(&data, "access").to_owned());
        }
        let (token, stored) = renew(app, &client, &secret, &data).await?;
        let sealed = app.vault.seal(&format!("{pid}:{}", self.name), &stored)?;
        app.sql(move |db| {
            if db.execute(
                "UPDATE repos SET credential=? WHERE id=? AND pid=? AND credential=?",
                params![sealed, id, pid, latest.key],
            )? != 1
            {
                return Err(DENIED);
            }
            Ok(())
        })
        .await?;
        Ok(token)
    }
}
pub(super) async fn start(app: &App, u: auth::User, h: &HeaderMap, v: Value) -> Result<Value> {
    let pid = u.pid;
    let mut name = text(&v, "repo").to_owned();
    let action = text(&v, "action");
    if action == "setup_shared" {
        name = text(&v, "owner").to_owned();
        if !protocol::repo_name(&format!("{name}/app")) {
            return Err(Error(
                400,
                "Informe o usuário ou organização que será dono do aplicativo.",
            ));
        }
    } else if matches!(action, "authorize_shared" | "install_shared") {
        // Empty repository is reserved for the shared-app picker in the OAuth binding.
        name.clear();
    } else if !matches!(action, "callback" | "browse" | "pick" | "select")
        && !protocol::repo_name(&name)
    {
        return Err(Error(
            400,
            "Confira o nome. Use proprietário/repositório, por exemplo seatrunk/maracuja.",
        ));
    }
    let _slot = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Aguarde as consultas em andamento."))?;
    let session = auth::cookie(h);
    if matches!(
        action,
        "setup" | "oauth" | "setup_shared" | "authorize_shared" | "install_shared"
    ) {
        return begin(app, pid, session, name, &v).await;
    }
    if action == "pick" {
        return shared::issue(app, &u, session).await;
    }
    if matches!(action, "browse" | "select") {
        return shared::picker(app, u, session, &v).await;
    }
    let (token, stored) = if action == "callback" {
        let state = auth::digest(text(&v, "state"));
        let (target,binding)=app.sql(move|db|{
            db.query_row("DELETE FROM oauth WHERE state=? AND session=? AND pid=? AND expires>unixepoch() RETURNING repo,verifier",params![state,session,pid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?.ok_or(DENIED)
        }).await?;
        name = target;
        let code = text(&v, "code");
        if code.is_empty()
            || code.len() > 256
            || !code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return Err(BAD);
        }
        let vault = app.vault.clone();
        if binding == "manifest" || binding == "public-manifest" {
            let url = format!("https://api.github.com/app-manifests/{code}/conversions");
            let data = exchange(app.agents.client.post(url).header("Content-Length", "0")).await?;
            return app
                .sql(move |db| save_app(db, &vault, &u, &name, &data, binding == "public-manifest"))
                .await;
        }
        let (expected, verifier) = binding.split_once(':').ok_or(REAUTH)?;
        let repo = name.clone();
        let (client, secret) = app
            .sql(move |db| {
                if repo.is_empty() {
                    shared::client(db, &vault)
                } else {
                    client(db, &vault, &repo)
                }
            })
            .await?;
        if expected != client {
            return Err(REAUTH);
        }
        let callback = callback_url(app);
        let mut fields = vec![
            ("client_id", client.as_str()),
            ("client_secret", secret.as_str()),
            ("code", code),
            ("redirect_uri", callback.as_str()),
        ];
        // GitHub starts the OAuth leg after install. Only an authorization
        // started by us has a PKCE challenge. Both paths require bound state.
        if verifier != "installation" {
            fields.push(("code_verifier", verifier));
        }
        let body = exchange(app.agents.client.post(TOKEN_URL).form(&fields)).await?;
        let credentials = credential(&body, &client)?;
        if name.is_empty() {
            return shared::remember(app, &u, auth::cookie(h), credentials).await;
        }
        credentials
    } else {
        let token = text(&v, "token");
        if token.len() < 8 || token.starts_with('{') || !token.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(Error(400, "Confira a credencial do GitHub."));
        }
        (token.to_owned(), token.to_owned())
    };
    query(&app.agents, &token, &name, "pulls", &json!({}))
        .await
        .map_err(|s| Error(502, s))?;
    let encrypted = app.vault.seal(&format!("{pid}:{name}"), &stored)?;
    app.sql(move |db| {
        let tx = db.transaction()?;
        if tx.execute(
            "INSERT OR IGNORE INTO repos(pid,name,credential) VALUES(?,?,?)",
            params![pid, name, encrypted],
        )? == 0
        {
            return Err(Error(409, "Este repositório já está conectado."));
        }
        let id = tx.last_insert_rowid();
        log(&tx, pid, &u.name, "Conectou GitHub", &name)?;
        tx.commit()?;
        Ok(json!({"id":id}))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_stores_only_encrypted_client_secret() {
        let dir = env::temp_dir().join(auth::random());
        std::fs::create_dir(&dir).unwrap();
        let vault = Vault::load(&dir).unwrap();
        let mut db = Connection::open_in_memory().unwrap();
        board::init(&mut db).unwrap();
        let user = auth::User {
            id: 1,
            pid: 1,
            admin: true,
            role: "admin".into(),
            name: "Ricardo".into(),
            proposals: true,
            email: None,
            avatar: None,
            totp: false,
        };
        // GitHub need not include the public flag in the conversion response.
        let reply = json!({"owner":{"login":"Seatrunk"},"slug":"maracuja-test","client_id":"Iv1.client","client_secret":"fake-test-secret","pem":"ignore","webhook_secret":"ignore"});
        assert!(save_app(&mut db, &vault, &user, "outro/repo", &reply, false).is_err());
        let output = save_app(&mut db, &vault, &user, "seatrunk/piloto", &reply, false).unwrap();
        assert_eq!(output, json!({"registered":true,"repo":"seatrunk/piloto"}));
        let saved: Vec<u8> = db
            .query_row("SELECT secret FROM github_apps", [], |r| r.get(0))
            .unwrap();
        assert!(!String::from_utf8_lossy(&saved).contains("fake-test-secret"));
        assert_eq!(
            vault.open("app:seatrunk:Iv1.client", saved).unwrap(),
            "fake-test-secret"
        );
        assert_eq!(
            summary(&db, &user).unwrap()["apps"],
            json!([{"account":"seatrunk","slug":"maracuja-test"}])
        );
        assert!(save_app(&mut db, &vault, &user, "seatrunk/outro", &reply, false).is_err());
        // Same account may retain its private app while operating a shared one.
        let mut public = reply.clone();
        public["public"] = json!(true);
        public["client_id"] = json!("Iv1.shared");
        public["slug"] = json!("maracuja");
        assert!(save_app(&mut db, &vault, &user, "seatrunk", &public, false).is_err());
        let res = save_app(&mut db, &vault, &user, "seatrunk", &public, true).unwrap();
        assert_eq!(res, json!({"registered":true,"shared":true}));
        assert_eq!(
            summary(&db, &user).unwrap()["shared"],
            json!({"account":"seatrunk","slug":"maracuja"})
        );
        assert_eq!(
            shared::client(&db, &vault).unwrap(),
            ("Iv1.shared".into(), "fake-test-secret".into())
        );
        assert!(shared::is_client(&db, "Iv1.shared").unwrap());
        assert!(!shared::is_client(&db, "Iv1.client").unwrap());
        assert!(save_app(&mut db, &vault, &user, "seatrunk", &public, true).is_err());
        let sealed: Vec<u8> = db
            .query_row("SELECT secret FROM github_shared", [], |r| r.get(0))
            .unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains("fake-test-secret"));
        std::fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn renewable_credentials_retain_expiry_and_client() {
        let mut body = json!({"access_token":"ghu_example","expires_in":28800});
        assert!(credential(&body, "client").is_err());
        body["refresh_token"] = json!("ghr_example");
        let (access, stored) = credential(&body, "client").unwrap();
        let record: Value = serde_json::from_str(&stored).unwrap();
        assert_eq!(access, "ghu_example");
        assert_eq!(record["client"], "client");
        assert_eq!(record["refresh"], "ghr_example");
        assert!(record["expires"].as_u64().unwrap() > board::now() / 1000);
    }
}
