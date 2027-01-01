use super::*;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use rand::{RngCore, rngs::OsRng};
use ring::hmac;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

const B32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn b32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buf >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

fn b32_decode(raw: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for ch in raw.chars() {
        if matches!(ch, ' ' | '-' | '=') {
            continue;
        }
        let val = B32
            .iter()
            .position(|&c| c == ch.to_ascii_uppercase() as u8)? as u32;
        buf = (buf << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn totp_at(secret: &[u8], step: u64) -> u32 {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &step.to_be_bytes());
    let bytes = tag.as_ref();
    let off = (bytes[19] & 0x0f) as usize;
    let bin = (((bytes[off] & 0x7f) as u32) << 24)
        | ((bytes[off + 1] as u32) << 16)
        | ((bytes[off + 2] as u32) << 8)
        | (bytes[off + 3] as u32);
    bin % 1_000_000
}

fn verify_totp_secret(b32: &str, code: &str) -> bool {
    let clean: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() != 6 {
        return false;
    }
    let Ok(wanted) = clean.parse::<u32>() else {
        return false;
    };
    let Some(secret) = b32_decode(b32) else {
        return false;
    };
    let step = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 30;
    [step.saturating_sub(1), step, step + 1]
        .into_iter()
        .any(|s| totp_at(&secret, s) == wanted)
}

fn valid_username(name: &str) -> bool {
    (2..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        && !["atlas", "openbot", "grokbot", "llm", "github"]
            .contains(&name.to_ascii_lowercase().as_str())
}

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
    pub avatar: Option<String>,
    pub totp: bool,
}
pub fn account(db: &Connection, h: &HeaderMap) -> Result<User> {
    db.query_row(
        "SELECT name,admin,users.id,email,avatar,totp_secret IS NOT NULL
         FROM sessions JOIN users ON users.id=sessions.uid
         WHERE token=? AND expires>unixepoch()",
        [cookie(h)],
        |r| {
            Ok(User {
                name: r.get(0)?,
                admin: r.get(1)?,
                id: r.get(2)?,
                email: r.get(3)?,
                avatar: r.get(4)?,
                totp: r.get(5)?,
                pid: 1,
                role: "admin".into(),
                proposals: true,
            })
        },
    )
    .optional()?
    .ok_or(Error(401, "Entre novamente."))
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
        Ok(Json(json!({"projects":projects,"version":env!("CARGO_PKG_VERSION"),"first":first,"setup":first && protected,"shortcuts":me.as_ref().map(|_|board::SHORTCUTS),"name":me.as_ref().map(|u|&u.name),"email":me.as_ref().and_then(|u|u.email.as_deref()),"avatar":me.as_ref().and_then(|u|u.avatar.as_deref()),"totp":me.as_ref().is_some_and(|u|u.totp),"emailInvites":mail && me.as_ref().is_some_and(|u|u.admin),"passwordReset":mail,"admin":me.is_some_and(|u|u.admin)})))
    }).await
}

#[derive(serde::Deserialize)]
pub struct Login {
    name: String,
    password: String,
    invite: Option<String>,
    email: Option<String>,
    totp: Option<String>,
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
    if !valid_username(&name) || !(12..=256).contains(&data.password.len()) {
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
    let (first, stored_row) = app
        .sql(move |db| {
            Ok((
                empty(db)?,
                db.query_row(
                    "SELECT id,hash,totp_secret FROM users WHERE name=?",
                    [lookup],
                    |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<Vec<u8>>>(2)?,
                        ))
                    },
                )
                .optional()?,
            ))
        })
        .await?;
    let stored = stored_row.as_ref().map(|r| r.1.clone());
    let existing_totp = stored_row
        .as_ref()
        .and_then(|r| r.2.clone().map(|s| (r.0, s)));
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

    // Enforce TOTP 2FA if active on this account
    if let Some((uid, sealed)) = existing_totp {
        let code = data.totp.as_deref().unwrap_or("").trim();
        if code.is_empty() {
            return Ok(Json(json!({"needTotp": true})).into_response());
        }
        let b32 = app.vault.open(&format!("totp/{uid}"), sealed)?;
        if !verify_totp_secret(&b32, code) {
            let normalized = code.to_ascii_uppercase().replace([' ', '-'], "");
            let rec_digest = digest(&normalized);
            let consumed: bool = app
                .sql(move |db| {
                    Ok(db.execute(
                        "DELETE FROM user_recovery_codes WHERE uid=? AND code=?",
                        params![uid, rec_digest],
                    )? > 0)
                })
                .await?;
            if !consumed {
                return Err(Error(401, "Código 2FA inválido."));
            }
        }
    }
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
        Json(json!({"project":project, "created":new})),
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
            "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=lower(?) AND phase NOT IN ('revoked','denied'))",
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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileUpdate {
    name: String,
}

pub async fn update_profile(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<ProfileUpdate>,
) -> Result<Json<Value>> {
    let next = input.name.trim().to_owned();
    if !valid_username(&next) {
        return Err(Error(
            400,
            "Use 2 a 32 letras sem acento, números, ponto, hífen ou _.",
        ));
    }
    let out = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let u = account(&tx, &h)?;
            if u.name == next {
                return Ok(next);
            }
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=lower(?) AND phase NOT IN ('revoked','denied'))",
                [&next],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error(409, "Nome reservado por um bot."));
            }
            if tx.execute(
                "UPDATE OR IGNORE users SET name=? WHERE id=?",
                params![next, u.id],
            )? == 0
            {
                return Err(Error(409, "Este nome já está em uso por outra conta."));
            }
            tx.execute(
                "UPDATE messages SET author=? WHERE bot=0 AND author=?",
                params![next, u.name],
            )?;
            tx.execute("UPDATE projects SET revision=revision+1", [])?;
            tx.commit()?;
            Ok(next)
        })
        .await?;
    app.notify(0);
    Ok(Json(json!({"name": out})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvatarInput {
    avatar: Option<String>,
}

pub async fn set_avatar(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<AvatarInput>,
) -> Result<Json<Value>> {
    let cleaned = input
        .avatar
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(ref data_url) = cleaned {
        if data_url.len() > 48_000 {
            return Err(Error(400, "Imagem muito grande. Escolha uma imagem menor."));
        }
        let rest = data_url
            .strip_prefix("data:image/png;base64,")
            .or_else(|| data_url.strip_prefix("data:image/jpeg;base64,"))
            .or_else(|| data_url.strip_prefix("data:image/webp;base64,"))
            .ok_or(Error(400, "Use uma imagem PNG, JPEG ou WebP."))?;
        if rest.is_empty()
            || !rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return Err(Error(400, "Imagem inválida."));
        }
    }
    let val = cleaned.clone();
    app.sql(move |db| {
        let tx = db.transaction()?;
        let u = account(&tx, &h)?;
        tx.execute("UPDATE users SET avatar=? WHERE id=?", params![val, u.id])?;
        tx.execute("UPDATE projects SET revision=revision+1", [])?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    app.notify(0);
    Ok(Json(json!({"avatar": cleaned})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangePassword {
    #[serde(rename = "currentPassword")]
    current_password: String,
    #[serde(rename = "newPassword")]
    new_password: String,
}

pub async fn change_password(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<ChangePassword>,
) -> Result<Json<Value>> {
    if !(12..=256).contains(&input.new_password.len()) {
        return Err(Error(400, "A nova senha precisa ter de 12 a 256 bytes."));
    }
    let cur_cookie = cookie(&h);
    let headers = h.clone();
    let (uid, stored_hash) = app
        .sql(move |db| {
            let u = account(db, &headers)?;
            let hash: String =
                db.query_row("SELECT hash FROM users WHERE id=?", [u.id], |r| r.get(0))?;
            Ok((u.id, hash))
        })
        .await?;
    let permit = app
        .hashes
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(429, "Outra autenticação em andamento. Aguarde."))?;
    let new_hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let argon = Argon2::default();
        let parsed =
            PasswordHash::new(&stored_hash).map_err(|_| Error(401, "Senha atual incorreta."))?;
        argon
            .verify_password(input.current_password.as_bytes(), &parsed)
            .map_err(|_| Error(401, "Senha atual incorreta."))?;
        argon
            .hash_password(
                input.new_password.as_bytes(),
                &SaltString::generate(&mut OsRng),
            )
            .map(|h| h.to_string())
            .map_err(|_| Error(500, "Não foi possível atualizar a senha."))
    })
    .await
    .map_err(|_| Error(500, "Erro ao atualizar a senha."))??;
    app.sql(move |db| {
        let tx = db.transaction()?;
        tx.execute("UPDATE users SET hash=? WHERE id=?", params![new_hash, uid])?;
        tx.execute(
            "DELETE FROM sessions WHERE uid=? AND token!=?",
            params![uid, cur_cookie],
        )?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    Ok(Json(json!({"ok": true})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoFaInput {
    action: String,
    code: Option<String>,
    password: Option<String>,
}

pub async fn manage_2fa(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<TwoFaInput>,
) -> Result<Json<Value>> {
    let headers = h.clone();
    let u = app.sql(move |db| account(db, &headers)).await?;
    let uid = u.id;
    let vault = app.vault.clone();

    match input.action.as_str() {
        "begin" => {
            let mut raw = [0u8; 20];
            OsRng.fill_bytes(&mut raw);
            let b32 = b32_encode(&raw);
            let sealed = vault.seal(&format!("totp-pending/{uid}"), &b32)?;
            app.sql(move |db| {
                db.execute(
                    "UPDATE users SET totp_pending=? WHERE id=?",
                    params![sealed, uid],
                )?;
                Ok(())
            })
            .await?;
            let uri = format!(
                "otpauth://totp/Maracuja:{}?secret={b32}&issuer=Maracuja",
                u.name
            );
            Ok(Json(json!({"secret": b32, "uri": uri})))
        }
        "confirm" => {
            let code = input.code.as_deref().unwrap_or("").trim().to_owned();
            let pending: Vec<u8> = app
                .sql(move |db| {
                    db.query_row("SELECT totp_pending FROM users WHERE id=?", [uid], |r| {
                        r.get::<_, Option<Vec<u8>>>(0)
                    })?
                    .ok_or(Error(400, "Inicie a ativação do 2FA primeiro."))
                })
                .await?;
            let b32 = vault.open(&format!("totp-pending/{uid}"), pending)?;
            if !verify_totp_secret(&b32, &code) {
                return Err(Error(
                    400,
                    "Código de 6 dígitos inválido. Confira o relógio do aparelho.",
                ));
            }
            let sealed = vault.seal(&format!("totp/{uid}"), &b32)?;
            let mut recovery = Vec::with_capacity(8);
            let mut hashes = Vec::with_capacity(8);
            for _ in 0..8 {
                let mut bytes = [0u8; 5];
                OsRng.fill_bytes(&mut bytes);
                let token = b32_encode(&bytes);
                let pretty = format!("{}-{}", &token[..4], &token[4..8]);
                hashes.push(digest(&token));
                recovery.push(pretty);
            }
            app.sql(move |db| {
                let tx = db.transaction()?;
                tx.execute(
                    "UPDATE users SET totp_secret=?,totp_pending=NULL WHERE id=?",
                    params![sealed, uid],
                )?;
                tx.execute("DELETE FROM user_recovery_codes WHERE uid=?", [uid])?;
                for h in hashes {
                    tx.execute(
                        "INSERT INTO user_recovery_codes(uid,code) VALUES(?,?)",
                        params![uid, h],
                    )?;
                }
                tx.commit()?;
                Ok(())
            })
            .await?;
            Ok(Json(json!({"enabled": true, "recoveryCodes": recovery})))
        }
        "disable" => {
            let pass = input.password.unwrap_or_default();
            let code = input.code.as_deref().unwrap_or("").trim().to_owned();
            let (stored_hash, sealed) = app
                .sql(move |db| {
                    let row: (String, Option<Vec<u8>>) = db.query_row(
                        "SELECT hash,totp_secret FROM users WHERE id=?",
                        [uid],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    Ok((
                        row.0,
                        row.1.ok_or(Error(400, "2FA não está ativo nesta conta."))?,
                    ))
                })
                .await?;
            let permit = app
                .hashes
                .clone()
                .try_acquire_owned()
                .map_err(|_| Error(429, "Outra autenticação em andamento. Aguarde."))?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                let parsed =
                    PasswordHash::new(&stored_hash).map_err(|_| Error(401, "Senha incorreta."))?;
                Argon2::default()
                    .verify_password(pass.as_bytes(), &parsed)
                    .map_err(|_| Error(401, "Senha incorreta."))
            })
            .await
            .map_err(|_| Error(500, "Erro ao verificar senha."))??;
            let b32 = vault.open(&format!("totp/{uid}"), sealed)?;
            if !verify_totp_secret(&b32, &code) {
                let normalized = code.to_ascii_uppercase().replace([' ', '-'], "");
                let rec_digest = digest(&normalized);
                let ok: bool = app
                    .sql(move |db| {
                        Ok(db.query_row(
                            "SELECT EXISTS(SELECT 1 FROM user_recovery_codes WHERE uid=? AND code=?)",
                            params![uid, rec_digest],
                            |r| r.get(0),
                        )?)
                    })
                    .await?;
                if !ok {
                    return Err(Error(401, "Código 2FA inválido."));
                }
            }
            app.sql(move |db| {
                let tx = db.transaction()?;
                tx.execute(
                    "UPDATE users SET totp_secret=NULL,totp_pending=NULL WHERE id=?",
                    [uid],
                )?;
                tx.execute("DELETE FROM user_recovery_codes WHERE uid=?", [uid])?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            Ok(Json(json!({"enabled": false})))
        }
        _ => Err(Error(400, "Ação inválida.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_matches_rfc6238_vector() {
        // RFC 6238 Appendix B: SHA-1 secret "12345678901234567890", T=59s (step 1) -> 287082
        let secret = b"12345678901234567890";
        assert_eq!(totp_at(secret, 1), 287082);
        let enc = b32_encode(secret);
        assert_eq!(b32_decode(&enc).unwrap(), secret);
    }
}
