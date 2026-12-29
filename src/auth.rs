use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use rand::{RngCore, rngs::OsRng};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};

pub(crate) fn random() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
pub(crate) fn digest(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}
pub(crate) fn cookie(h: &HeaderMap) -> Vec<u8> {
    digest(
        h.get(header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .find_map(|v| v.trim().strip_prefix("maracuja="))
            .unwrap_or(""),
    )
}
pub struct User {
    pub id: i64,
    pub pid: i64,
    pub role: String,
    pub proposals: bool,
    pub name: String,
    pub admin: bool,
    pub email: Option<String>,
}
fn account(db: &Connection, h: &HeaderMap) -> Result<User> {
    db.query_row("SELECT name,admin,users.id,email FROM sessions JOIN users ON users.id=sessions.uid WHERE token=? AND expires>unixepoch()",
        [cookie(h)],|r|Ok(User{name:r.get(0)?,admin:r.get(1)?,id:r.get(2)?,email:r.get(3)?,pid:1,role:"admin".into(),proposals:true})).optional()?.ok_or(Error(401,"Entre novamente."))
}
pub fn user(db: &Connection, h: &HeaderMap) -> Result<User> {
    let pid = match h.get("x-maracuja-project") {
        Some(value) => value
            .to_str()
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or(Error(400, "Projeto inválido."))?,
        None => 1,
    };
    scoped(db, h, pid)
}
pub fn scoped(db: &Connection, h: &HeaderMap, pid: i64) -> Result<User> {
    let mut u = account(db, h)?;
    u.pid = pid;
    let denied = Error(403, "Projeto indisponível.");
    if u.admin {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?)",
            [pid],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(denied);
        }
    } else {
        (u.role, u.proposals) = db
            .query_row(
                "SELECT role,proposals FROM access WHERE pid=? AND uid=?",
                params![pid, u.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(denied)?;
    }
    Ok(u)
}
fn empty(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row("SELECT NOT EXISTS(SELECT 1 FROM users)", [], |r| r.get(0))
}
pub async fn session(State(app): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let protected = app.site.public.is_some();
    let mail = app.mail.is_some();
    app.sql(move|db|{
        let first=empty(db)?;
        let me=account(db,&h).ok();
        let projects=me.as_ref().map(|u|projects::list(db,u)).transpose()?;
        Ok(Json(json!({"projects":projects,"version":env!("CARGO_PKG_VERSION"),"first":first,"setup":first && protected,"shortcuts":me.as_ref().map(|_|board::SHORTCUTS),"name":me.as_ref().map(|u|&u.name),"email":me.as_ref().and_then(|u|u.email.as_deref()),"emailInvites":mail && me.as_ref().is_some_and(|u|u.admin),"passwordReset":mail,"admin":me.is_some_and(|u|u.admin)})))
    }).await
}

#[derive(serde::Deserialize)]
pub struct Login {
    name: String,
    password: String,
    invite: Option<String>,
    email: Option<String>,
}
pub async fn enter(State(app): State<App>, Json(data): Json<Login>) -> Result<Response> {
    app.site.check_login_rate()?;
    let name = data.name.trim().to_owned();
    let email = data
        .email
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(addr) = &email
        && !mail::valid_address(addr)
    {
        return Err(Error(400, "Informe um endereço de e-mail válido."));
    }
    if !(2..=32).contains(&name.len())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        || ["atlas", "openbot", "grokbot", "llm", "github"]
            .contains(&name.to_ascii_lowercase().as_str())
        || !(12..=256).contains(&data.password.len())
    {
        return Err(Error(
            400,
            "Use um login de 2–32 letras sem acento, números, ponto, hífen ou _ e senha de 12–256 bytes.",
        ));
    }
    let permit = app
        .hashes
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(429, "Outra autenticação em andamento. Aguarde."))?;
    let lookup = name.clone();
    let (first, stored) = app
        .sql(move |db| {
            Ok((
                empty(db)?,
                db.query_row("SELECT hash FROM users WHERE name=?", [lookup], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?,
            ))
        })
        .await?;
    if first
        && let Some(code) = &app.site.setup
        && data.invite.as_deref() != Some(code.as_str())
    {
        return Err(Error(
            401,
            "O código de ativação da VPS é obrigatório ou inválido.",
        ));
    }
    let new = stored.is_none();
    let hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let argon = Argon2::default();
        let denied = || Error(401, "Login, senha ou convite inválido.");
        if let Some(hash) = stored {
            let parsed = PasswordHash::new(&hash).map_err(|_| denied())?;
            argon
                .verify_password(data.password.as_bytes(), &parsed)
                .map_err(|_| denied())?;
            Ok(hash)
        } else {
            argon
                .hash_password(data.password.as_bytes(), &SaltString::generate(&mut OsRng))
                .map(|h| h.to_string())
                .map_err(|_| Error(500, "Não foi possível criar o acesso."))
        }
    })
    .await
    .map_err(|_| Error(500, "Erro ao autenticar."))??;
    let key = random();
    let token = digest(&key);
    let limits = app.limits.clone();
    let project = app
        .sql(move |db| {
            start_session(
                db,
                &name,
                new.then_some(hash),
                first,
                data.invite.as_deref(),
                email.as_deref(),
                token,
                &limits,
            )
        })
        .await?;

    if let Some(pid) = project {
        app.notify(pid);
    }
    Ok((
        [(header::SET_COOKIE, app.site.cookie(&key, 604800))],
        Json(json!({"project":project})),
    )
        .into_response())
}
pub async fn logout(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    app.sql(move |db| {
        db.execute("DELETE FROM sessions WHERE token=?", [cookie(&h)])?;
        Ok(())
    })
    .await?;
    app.notify(0);
    Ok(([(header::SET_COOKIE, app.site.cookie("", 0))], "").into_response())
}
#[derive(serde::Deserialize)]
pub struct Code {
    code: String,
}

pub async fn preview(State(app): State<App>, Json(input): Json<Code>) -> Result<Json<Value>> {
    app.sql(move|db|{
        db.query_row("SELECT p.name,i.role FROM invites i JOIN projects p ON p.id=i.pid WHERE i.token=? AND i.expires>unixepoch()",
            [digest(&input.code)],|r|Ok(Json(json!({"name":r.get::<_,String>(0)?,"role":r.get::<_,String>(1)?}))))
            .optional()?.ok_or(Error(404,"Este convite expirou, foi cancelado ou já foi usado."))
    }).await
}

pub async fn accept(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Code>,
) -> Result<Json<Value>> {
    let pid = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let u = account(&tx, &h)?;
            let pid = redeem(&tx, &u.name, &input.code)?;
            board::bump(&tx, pid)?;
            tx.commit()?;
            Ok(pid)
        })
        .await?;
    app.notify(pid);
    Ok(Json(json!({"project":pid})))
}

fn redeem(tx: &Connection, name: &str, code: &str) -> Result<i64> {
    let (pid,role,proposals):(i64,String,bool)=tx.query_row(
        "DELETE FROM invites WHERE token=? AND expires>unixepoch() RETURNING pid,role,proposals",
        [digest(code)],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?
        .ok_or(Error(401,"Login, senha ou convite inválido."))?;
    if tx.execute(
        "INSERT OR IGNORE INTO access(pid,uid,role,proposals)
        SELECT ?,id,?,? FROM users WHERE name=? AND admin=0",
        params![pid, role, proposals, name],
    )? == 0
    {
        return Err(Error(409, "Esta conta já tem acesso ao projeto."));
    }
    projects::log(
        tx,
        pid,
        name,
        "Aceitou o convite",
        if role == "viewer" {
            "Observador"
        } else if proposals {
            "Membro com bots"
        } else {
            "Membro"
        },
    )?;
    Ok(pid)
}

#[allow(clippy::too_many_arguments)]
fn start_session(
    db: &mut Connection,
    name: &str,
    new_hash: Option<String>,
    first: bool,
    invite: Option<&str>,
    email: Option<&str>,
    token: Vec<u8>,
    limits: &limits::Limits,
) -> Result<Option<i64>> {
    let tx = db.transaction()?;
    let mut project = None;
    tx.execute("DELETE FROM sessions WHERE expires<=unixepoch()", [])?;
    if let Some(hash) = new_hash {
        limits.check_users(&tx)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=lower(?))",
            [&name],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error(409, "Nome reservado por um bot."));
        }
        let admin = first && empty(&tx)?;
        let invited_email = if !admin {
            invite
                .filter(|v| !v.is_empty())
                .map(|code| {
                    tx.query_row(
                        "SELECT recipient FROM email_invites WHERE token=?",
                        [digest(code)],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()
                })
                .transpose()?
                .flatten()
        } else {
            None
        };
        let env_admin_email = if admin {
            env::var("MARACUJA_ADMIN_EMAIL")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| mail::valid_address(v))
        } else {
            None
        };
        let resolved_email = email
            .map(str::to_owned)
            .or(invited_email)
            .or(env_admin_email);
        tx.execute(
            "INSERT INTO users(name,hash,admin) VALUES(?,?,?)",
            params![name, hash, admin],
        )?;
        if let Some(addr) = resolved_email {
            tx.execute(
                "UPDATE OR IGNORE users SET email=? WHERE name=?",
                params![addr, name],
            )?;
        }
        let pid = if admin {
            1
        } else {
            redeem(&tx, name, invite.unwrap_or(""))?
        };
        board::bump(&tx, pid)?;
        project = Some(pid);
    } else if let Some(code) = invite.filter(|v| !v.is_empty()) {
        let pid = redeem(&tx, name, code)?;
        board::bump(&tx, pid)?;
        project = Some(pid);
    }
    tx.execute("INSERT INTO sessions(token,uid,expires) SELECT ?,id,unixepoch()+604800 FROM users WHERE name=?",params![token,name])?;
    tx.commit()?;
    Ok(project)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmailInput {
    email: String,
    name: Option<String>,
}

pub async fn set_email(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<EmailInput>,
) -> Result<Json<Value>> {
    let addr = input.email.trim().to_owned();
    if !mail::valid_address(&addr) {
        return Err(Error(400, "Informe um endereço de e-mail válido."));
    }
    let target = input
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    app.sql(move |db| {
        let u = account(db, &h)?;
        let uid = if let Some(name) = target {
            if !u.admin && !name.eq_ignore_ascii_case(&u.name) {
                return Err(Error(
                    403,
                    "Apenas o administrador altera o e-mail de outra conta.",
                ));
            }
            db.query_row("SELECT id FROM users WHERE name=?", [&name], |r| r.get(0))
                .optional()?
                .ok_or(Error(404, "Conta indisponível."))?
        } else {
            u.id
        };
        if db.execute(
            "UPDATE OR IGNORE users SET email=? WHERE id=?",
            params![addr, uid],
        )? == 0
        {
            return Err(Error(409, "Este e-mail já está em uso por outra conta."));
        }
        Ok(Json(json!({"email":addr})))
    })
    .await
}

pub async fn request_reset(
    State(app): State<App>,
    Json(input): Json<EmailInput>,
) -> Result<Json<Value>> {
    if input.name.is_some() {
        return Err(Error(400, "Campo inválido."));
    }
    app.site.check_login_rate()?;
    let addr = input.email.trim().to_owned();
    if !mail::valid_address(&addr) {
        return Err(Error(400, "Informe um endereço de e-mail válido."));
    }
    let mail = app.mail.as_ref().ok_or(Error(
        503,
        "Redefinição por e-mail indisponível nesta instalação.",
    ))?;
    let lookup = addr.clone();
    let target: Option<(i64, String)> = app
        .sql(move |db| {
            Ok(db
                .query_row(
                    "SELECT id,name FROM users WHERE email=? COLLATE NOCASE",
                    [lookup],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?)
        })
        .await?;
    let Some((uid, name)) = target else {
        return Ok(Json(json!({"sent":true})));
    };
    let _permit = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Tente novamente em instantes."))?;
    let code = random();
    let token = digest(&code);
    let limits = app.limits.clone();
    app.sql(move |db| {
        let tx = db.transaction()?;
        limits.reserve_mail(&tx)?;
        tx.execute(
            "DELETE FROM password_resets WHERE expires<=unixepoch() OR uid=?",
            [uid],
        )?;
        tx.execute(
            "INSERT INTO password_resets(token,uid,expires) VALUES(?,?,unixepoch()+1800)",
            params![token, uid],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    mail.send_reset(&app.agents.client, &addr, &name, &code)
        .await?;
    Ok(Json(json!({"sent":true})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResetInput {
    token: String,
    password: String,
}

pub async fn confirm_reset(
    State(app): State<App>,
    Json(input): Json<ResetInput>,
) -> Result<Response> {
    app.site.check_login_rate()?;
    if !(12..=256).contains(&input.password.len()) {
        return Err(Error(400, "Use uma senha de 12–256 bytes."));
    }
    let expired = || Error(401, "Este link de redefinição expirou ou já foi usado.");
    let reset_digest = digest(input.token.trim());
    let check_digest = reset_digest.clone();
    let exists: bool = app
        .sql(move |db| {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM password_resets WHERE token=? AND expires>unixepoch())",
                [check_digest],
                |r| r.get(0),
            )?)
        })
        .await?;
    if !exists {
        return Err(expired());
    }
    let permit = app
        .hashes
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(429, "Outra autenticação em andamento. Aguarde."))?;
    let hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        Argon2::default()
            .hash_password(input.password.as_bytes(), &SaltString::generate(&mut OsRng))
            .map(|h| h.to_string())
            .map_err(|_| Error(500, "Não foi possível atualizar a senha."))
    })
    .await
    .map_err(|_| Error(500, "Erro ao atualizar a senha."))??;
    let key = random();
    let session_token = digest(&key);
    app.sql(move |db| {
        let tx = db.transaction()?;
        let uid: i64 = tx
            .query_row(
                "DELETE FROM password_resets WHERE token=? AND expires>unixepoch() RETURNING uid",
                [reset_digest],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(expired)?;
        tx.execute("UPDATE users SET hash=? WHERE id=?", params![hash, uid])?;
        tx.execute("DELETE FROM sessions WHERE uid=?", [uid])?;
        tx.execute(
            "INSERT INTO sessions(token,uid,expires) VALUES(?,?,unixepoch()+604800)",
            params![session_token, uid],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    app.notify(0);
    Ok((
        [(header::SET_COOKIE, app.site.cookie(&key, 604800))],
        Json(json!({"ok":true})),
    )
        .into_response())
}
