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
fn cookie(h: &HeaderMap) -> Vec<u8> {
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
    pub name: String,
    pub admin: bool,
}
pub fn user(db: &Connection, h: &HeaderMap) -> Result<User> {
    db.query_row("SELECT name,admin FROM sessions JOIN users ON users.id=sessions.uid WHERE token=? AND expires>unixepoch()",
        [cookie(h)],|r|Ok(User{name:r.get(0)?,admin:r.get(1)?})).optional()?.ok_or(Error(401,"Entre novamente."))
}
fn empty(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row("SELECT NOT EXISTS(SELECT 1 FROM users)", [], |r| r.get(0))
}
pub async fn session(State(app): State<App>, h: HeaderMap) -> Result<Json<Value>> {
    let protected = app.site.public.is_some();
    app.sql(move|db|{
        let first=empty(db)?;
        let me=user(db,&h).ok();
        Ok(Json(json!({"version":env!("CARGO_PKG_VERSION"),"first":first,"setup":first && protected,"shortcuts":me.as_ref().map(|_|board::SHORTCUTS),"name":me.as_ref().map(|u|&u.name),"admin":me.is_some_and(|u|u.admin)})))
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
    app.sql(move|db|{
        let tx=db.transaction()?;
        tx.execute("DELETE FROM sessions WHERE expires<=unixepoch()",[])?;
        if new {
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE handle=lower(?))",[&name],|r|r.get::<_,bool>(0))?{return Err(Error(409,"Nome reservado por um bot."))}
            let admin=first && empty(&tx)?;
            if !admin && tx.execute("DELETE FROM invites WHERE token=? AND expires>unixepoch()",
                [digest(data.invite.as_deref().unwrap_or(""))])?!=1 {return Err(Error(401,"Login, senha ou convite inválido."))}
            tx.execute("INSERT INTO users(name,hash,admin) VALUES(?,?,?)",params![name,hash,admin])?;
            board::bump(&tx)?;
        }
        tx.execute("INSERT INTO sessions(token,uid,expires) SELECT ?,id,unixepoch()+604800 FROM users WHERE name=?",params![token,name])?;
        tx.commit()?;
        Ok(())
    }).await?;
    if new {
        app.notify();
    }
    Ok(([(header::SET_COOKIE, app.site.cookie(&key, 604800))], "").into_response())
}
pub async fn logout(State(app): State<App>, h: HeaderMap) -> Result<Response> {
    app.sql(move |db| {
        db.execute("DELETE FROM sessions WHERE token=?", [cookie(&h)])?;
        Ok(())
    })
    .await?;
    app.notify();
    Ok(([(header::SET_COOKIE, app.site.cookie("", 0))], "").into_response())
}
pub async fn invite(
    State(app): State<App>,
    h: HeaderMap,
    Json(_): Json<Value>,
) -> Result<Json<Value>> {
    app.sql(move |db| {
        if !user(db, &h)?.admin {
            return Err(Error(403, "Apenas o administrador pode convidar."));
        }
        let code = random();
        db.execute("DELETE FROM invites WHERE expires<=unixepoch()", [])?;
        db.execute(
            "INSERT INTO invites VALUES(?,unixepoch()+1800)",
            [digest(&code)],
        )?;
        Ok(Json(json!({"code":code})))
    })
    .await
}
