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
}
fn account(db: &Connection, h: &HeaderMap) -> Result<User> {
    db.query_row("SELECT name,admin,users.id FROM sessions JOIN users ON users.id=sessions.uid WHERE token=? AND expires>unixepoch()",
        [cookie(h)],|r|Ok(User{name:r.get(0)?,admin:r.get(1)?,id:r.get(2)?,pid:1,role:"admin".into(),proposals:true})).optional()?.ok_or(Error(401,"Entre novamente."))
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
        Ok(Json(json!({"projects":projects,"version":env!("CARGO_PKG_VERSION"),"first":first,"setup":first && protected,"shortcuts":me.as_ref().map(|_|board::SHORTCUTS),"name":me.as_ref().map(|u|&u.name),"emailInvites":mail && me.as_ref().is_some_and(|u|u.admin),"admin":me.is_some_and(|u|u.admin)})))
    }).await
}

#[derive(serde::Deserialize)]
pub struct Login {
    name: String,
    password: String,
    invite: Option<String>,
}
pub async fn enter(State(app): State<App>, Json(data): Json<Login>) -> Result<Response> {
    app.site.check_login_rate()?;
    let name = data.name.trim().to_owned();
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
    let project = app
        .sql(move |db| {
            start_session(
                db,
                &name,
                new.then_some(hash),
                first,
                data.invite.as_deref(),
                token,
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

fn start_session(
    db: &mut Connection,
    name: &str,
    new_hash: Option<String>,
    first: bool,
    invite: Option<&str>,
    token: Vec<u8>,
) -> Result<Option<i64>> {
    let tx = db.transaction()?;
    let mut project = None;
    tx.execute("DELETE FROM sessions WHERE expires<=unixepoch()", [])?;
    if let Some(hash) = new_hash {
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=lower(?))",
            [&name],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error(409, "Nome reservado por um bot."));
        }
        let admin = first && empty(&tx)?;
        tx.execute(
            "INSERT INTO users(name,hash,admin) VALUES(?,?,?)",
            params![name, hash, admin],
        )?;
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
