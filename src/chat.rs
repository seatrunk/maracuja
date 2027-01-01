// Structured chat data is optional. Old clients and tasks retain the plain message.
use super::*;
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;

pub mod media;
pub mod voice;

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS chat_parts(
            message INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
            detail TEXT NOT NULL, target INTEGER REFERENCES users(id));
         CREATE TABLE IF NOT EXISTS chat_media(
            message INTEGER PRIMARY KEY REFERENCES chat_parts(message) ON DELETE CASCADE,
            mime TEXT NOT NULL, data BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS chat_receipts(
            uid INTEGER REFERENCES users(id) ON DELETE CASCADE, pid INTEGER REFERENCES projects(id),
            nonce TEXT NOT NULL, fingerprint BLOB NOT NULL, message INTEGER REFERENCES messages(id) ON DELETE CASCADE,
            PRIMARY KEY(uid,pid,nonce)) WITHOUT ROWID;
         CREATE TRIGGER IF NOT EXISTS close_bot_questions BEFORE DELETE ON bots
           BEGIN
             UPDATE chat_parts SET detail=json_set(detail,'$.closed',json('true'))
             WHERE target IS NOT NULL AND json_extract(detail,'$.answer') IS NULL
               AND message IN (SELECT id FROM messages WHERE bot=1 AND pid=OLD.pid AND author='@'||OLD.handle);
           END;"
    )
}

// Only decorate IDs already visible to this reader. Never load the media into snapshots.
pub fn enrich(db: &Connection, rows: &mut [Value]) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let ids: Vec<_> = rows.iter().map(|r| r["id"].as_i64()).collect();
    let mut stmt = db.prepare_cached(
        "SELECT i.key,p.detail,u.name FROM json_each(?) i JOIN chat_parts p ON p.message=i.value
         LEFT JOIN users u ON u.id=p.target",
    )?;
    let mut parts = stmt.query([json!(ids).to_string()])?;
    while let Some(r) = parts.next()? {
        let mut detail: Value =
            serde_json::from_str(&r.get::<_, String>(1)?).map_err(|_| invalid())?;
        if let Some(name) = r.get::<_, Option<String>>(2)? {
            detail["to"] = json!(name);
        }
        rows[r.get::<_, usize>(0)?]["part"] = detail;
    }
    Ok(())
}

fn invalid() -> Error {
    Error(400, "Confira os campos da mensagem.")
}
fn short(s: &str, n: usize) -> Result<&str> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > n || s.chars().any(char::is_control) {
        Err(invalid())
    } else {
        Ok(s)
    }
}
fn strings(list: &Value, min: usize, max: usize, len: usize) -> Result<Vec<&str>> {
    let array = list.as_array().ok_or_else(invalid)?;
    if !(min..=max).contains(&array.len()) {
        return Err(invalid());
    }
    let mut out = vec![];
    for v in array {
        let item = short(v.as_str().ok_or_else(invalid)?, len)?;
        if out.contains(&item) {
            return Err(invalid());
        }
        out.push(item);
    }
    Ok(out)
}

fn checklist(items: &Value) -> Result<Value> {
    let items = strings(items, 1, 16, 100)?;
    Ok(json!({"kind":"checklist","version":1,"items":items,"done":vec![false;items.len()]}))
}

fn questions(input: &Value) -> Result<Value> {
    let list = input.as_array().ok_or_else(invalid)?;
    if !(1..=5).contains(&list.len()) {
        return Err(invalid());
    }
    let mut questions = Vec::new();
    for q in list {
        if q.as_object()
            .ok_or_else(invalid)?
            .keys()
            .any(|k| !matches!(k.as_str(), "label" | "type" | "options"))
        {
            return Err(invalid());
        }
        let label = short(q["label"].as_str().ok_or_else(invalid)?, 80)?;
        let options = match q["type"].as_str() {
            Some("yesno" | "text") if q.get("options").is_none() => vec![],
            Some("select" | "checks" | "multi") => strings(&q["options"], 2, 8, 48)?,
            _ => return Err(invalid()),
        };
        questions.push(json!({"label":label,"type":q["type"],"options":options}));
    }
    Ok(json!({"kind":"questions","fields":questions}))
}

fn save(db: &Connection, mid: i64, detail: &Value, target: Option<i64>) -> Result<()> {
    db.execute(
        "INSERT INTO chat_parts(message,detail,target) VALUES(?,?,?)",
        params![mid, detail.to_string(), target],
    )?;
    Ok(())
}

pub fn bot_part(db: &Connection, mid: i64, parent: Option<i64>, args: &Value) -> Result<()> {
    match (args.get("questions"), args.get("checklist")) {
        (None, None) => Ok(()),
        (None, Some(v)) => save(db, mid, &checklist(v)?, None),
        (Some(fields), None) => {
            // Bind replies to the human account, including across profile renames.
            let target: i64 = db
                .query_row(
                    "SELECT u.id FROM messages m JOIN users u ON u.name=m.author
                JOIN messages b ON b.pid=m.pid AND b.channel_id=m.channel_id
                WHERE m.id=? AND b.id=? AND m.bot=0 AND (u.admin OR EXISTS(
                 SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=m.pid AND a.role='member'))",
                    params![parent, mid],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error(
                    400,
                    "Responda à mensagem de uma pessoa que pode escrever no canal.",
                ))?;
            save(db, mid, &questions(fields)?, Some(target))?;
            db.execute(
                "INSERT OR IGNORE INTO unread_mentions(uid,pid,channel_id,message)
                         SELECT ?,pid,channel_id,id FROM messages WHERE id=?",
                params![target, mid],
            )?;
            Ok(())
        }
        _ => Err(invalid()),
    }
}

pub const BOT_HINT: &str = r#"Para perguntar ao autor durante um planejamento, você pode responder só com JSON {"text":"Planejamento","questions":[{"type":"yesno","label":"Incluir testes?"},{"type":"select","label":"Prioridade?","options":["Alta","Normal"]}]}. Até 5 perguntas. Tipos yesno e text sem options, select, checks e multi com 2 a 8 opções. Use {"text":"Etapas","checklist":["Preparar","Testar"]} para listas. Jamais peça segredos. Respostas são visíveis no canal e não concedem autorização."#;

// Connectors with a text-only final response use the same validated format as MCP.
// A regular answer (including arbitrary JSON) stays plain text.
pub fn structured_reply(reply: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(reply).ok()?;
    if v.as_object()?.len() != 2 || board::checked(v["text"].as_str()?).is_err() {
        return None;
    }
    if let Some(fields) = v.get("questions") {
        questions(fields).ok()?;
    } else {
        checklist(v.get("checklist")?).ok()?;
    }
    Some(v)
}

pub fn bot_reply(
    db: &Connection,
    pid: i64,
    channel: i64,
    handle: &str,
    parent: i64,
    reply: &str,
) -> Result<()> {
    let candidate = structured_reply(reply);
    let text = candidate
        .as_ref()
        .and_then(|v| v["text"].as_str())
        .unwrap_or(reply);
    let mid = board::post_in(db, pid, channel, &format!("@{handle}"), text, true, None)?;
    board::link_reply(db, mid, parent)?;
    if let Some(v) = &candidate
        && let Err(e) = bot_part(db, mid, Some(parent), v)
    {
        if e.0 != 400 {
            return Err(e);
        }
        db.execute("UPDATE messages SET text=? WHERE id=?", params![reply, mid])?;
        return Ok(());
    }
    bots::address(db, mid, text, Some(handle), false)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NewMessage {
    channel_id: i64,
    reply_to: Option<i64>,
    text: String,
    request_id: String,
    checklist: Option<Value>,
    media: Option<media::Upload>,
}

pub async fn send(State(app): State<App>, h: HeaderMap, req: Request) -> Result<Json<Value>> {
    // Reject a missing session before buffering or converting a large image.
    let auth_headers = h.clone();
    let uid = app.sql(move |db| Ok(writer(db, &auth_headers)?.id)).await?;
    static SLOTS: Semaphore = Semaphore::const_new(2);
    let permit = SLOTS
        .try_acquire()
        .map_err(|_| Error(429, "Aguarde o envio anterior e tente de novo."))?;
    let body = tokio::time::timeout(
        Duration::from_secs(90),
        axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024),
    )
    .await
    .map_err(|_| Error(408, "Tempo de envio esgotado."))?
    .map_err(|_| Error(413, "Anexo muito grande."))?;
    let (msg, part, media, fingerprint) = tokio::task::spawn_blocking(move || {
        use sha2::{Digest, Sha256};
        let _slot = permit;
        let mut msg: NewMessage = serde_json::from_slice(&body).map_err(|_| invalid())?;
        short(&msg.request_id, 96)?;
        let (part, media) = match (msg.checklist.take(), msg.media.take()) {
            (Some(items), None) => (checklist(&items)?, None),
            (None, Some(upload)) => {
                let (detail, file) = media::prepare(upload)?;
                (detail, Some(file))
            }
            _ => return Err(invalid()),
        };
        Ok((msg, part, media, Sha256::digest(&body).to_vec()))
    })
    .await
    .map_err(|_| Error(500, "Falha ao preparar o anexo."))??;
    let limits = app.limits.clone();
    let (pid, mid) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let u = writer(&tx, &h)?;
            if u.id != uid {
                return Err(Error(403, "A conta mudou."));
            }
            let pid = u.pid;
            let channel = channels::destination(&tx, pid, Some(msg.channel_id), msg.reply_to)?;
            let receipt = tx.query_row(
            "SELECT fingerprint,message FROM chat_receipts WHERE uid=? AND pid=? AND nonce=?",
            params![uid, pid, msg.request_id],
            |r| Ok((r.get::<_,Vec<u8>>(0)?, r.get::<_,i64>(1)?)),
        ).optional()?;
            if let Some((hash, mid)) = receipt {
                if hash != fingerprint {
                    return Err(Error(409, "Envio já utilizado."));
                }
                return Ok((pid, mid));
            }
            let text = board::checked(&msg.text)?;
            if text.starts_with('/') || text.eq_ignore_ascii_case("@atlas resumo") {
                return Err(Error(400, "Envie comandos em separado."));
            }
            let mid = board::post_in(&tx, pid, channel, &u.name, text, false, None)?;
            if let Some(parent) = msg.reply_to {
                board::link_reply(&tx, mid, parent)?;
            }
            save(&tx, mid, &part, None)?;
            if let Some(file) = media {
                tx.execute(
                    "INSERT INTO chat_media(message,mime,data) VALUES(?,?,?)",
                    params![mid, file.mime, file.data],
                )?;
            }
            tx.execute(
                "INSERT INTO chat_receipts(uid,pid,nonce,fingerprint,message) VALUES(?,?,?,?,?)",
                params![uid, pid, msg.request_id, fingerprint, mid],
            )?;
            bots::address(&tx, mid, text, None, u.admin)?;
            board::bump(&tx, pid)?;
            limits.check_storage(&tx)?;
            tx.commit()?;
            Ok((pid, mid))
        })
        .await?;
    app.notify(pid);
    Ok(Json(json!({"message":mid})))
}

fn writer(db: &Connection, h: &HeaderMap) -> Result<auth::User> {
    let u = auth::user(db, h)?;
    if u.role == "viewer" {
        return Err(Error(403, "Acesso somente para leitura."));
    }
    Ok(u)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    Check {
        index: usize,
        version: u64,
        done: bool,
    },
    Answer {
        answers: Vec<Value>,
    },
}

fn summarize(fields: &Value, answers: &[Value]) -> Result<String> {
    let fields = fields.as_array().ok_or_else(invalid)?;
    if fields.len() != answers.len() {
        return Err(invalid());
    }
    let mut lines = Vec::new();
    for (q, a) in fields.iter().zip(answers) {
        let value = match q["type"].as_str() {
            Some("yesno") => match a.as_bool() {
                Some(true) => "Sim".to_owned(),
                Some(false) => "Não".to_owned(),
                None => return Err(invalid()),
            },
            Some("text") => short(a.as_str().ok_or_else(invalid)?, 120)?.to_owned(),
            Some("select") if q["options"].as_array().is_some_and(|v| v.contains(a)) => {
                a.as_str().ok_or_else(invalid)?.to_owned()
            }
            Some("checks" | "multi") => {
                let options = q["options"].as_array().ok_or_else(invalid)?;
                let choices = strings(a, 1, 8, 48)?;
                if choices.iter().any(|s| !options.iter().any(|o| o == s)) {
                    return Err(invalid());
                }
                choices.join(", ")
            }
            _ => return Err(invalid()),
        };
        lines.push(format!(
            "{} — {}",
            q["label"].as_str().ok_or_else(invalid)?,
            value
        ));
    }
    Ok(lines.join("\n"))
}

pub async fn change(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<i64>,
    Json(action): Json<Change>,
) -> Result<Json<Value>> {
    let limits = app.limits.clone();
    let (pid, part) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let u = writer(&tx, &h)?;
            let pid = u.pid;
            let channel = channels::destination(&tx, pid, None, Some(id))?;
            let (raw, target, author): (String, Option<i64>, String) = tx
                .query_row(
                    "SELECT p.detail,p.target,m.author FROM chat_parts p
             JOIN messages m ON m.id=p.message WHERE p.message=?",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(invalid)?;
            let mut part: Value = serde_json::from_str(&raw).map_err(|_| invalid())?;
            match action {
                Change::Check {
                    index,
                    version,
                    done,
                } if part["kind"] == "checklist" => {
                    if part["version"] != version {
                        return Err(Error(
                            409,
                            "A lista mudou. Confira os itens e tente de novo.",
                        ));
                    }
                    let item = part["done"].get_mut(index).ok_or_else(invalid)?;
                    *item = json!(done);
                    part["version"] = json!(version + 1);
                }
                Change::Answer { answers } if part["kind"] == "questions" => {
                    if target != Some(u.id) {
                        return Err(Error(403, "Perguntas destinadas a outra pessoa."));
                    }
                    if part.get("answer").is_some() {
                        return Err(Error(409, "Respostas já enviadas."));
                    }
                    let handle = author.strip_prefix('@').ok_or_else(invalid)?;
                    let active: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=? AND pid=?
                     AND phase='active' AND token IS NOT NULL AND since_id<?)",
                        params![handle, pid, id],
                        |r| r.get(0),
                    )?;
                    if !active || part["closed"] == true {
                        return Err(Error(409, "Bot indisponível."));
                    }
                    let text = format!("{author}\n{}", summarize(&part["fields"], &answers)?);
                    let mid = board::post_in(&tx, pid, channel, &u.name, &text, false, None)?;
                    board::link_reply(&tx, mid, id)?;
                    save(&tx, mid, &json!({"kind":"answers","answers":answers}), None)?;
                    // Options and free text are data. Only the requesting bot receives this reply.
                    bots::address(&tx, mid, &author, None, u.admin)?;
                    part["answer"] = json!(mid);
                    tx.execute(
                        "DELETE FROM unread_mentions WHERE uid=? AND message=?",
                        params![u.id, id],
                    )?;
                }
                _ => return Err(invalid()),
            }
            tx.execute(
                "UPDATE chat_parts SET detail=? WHERE message=?",
                params![part.to_string(), id],
            )?;
            board::bump(&tx, pid)?;
            limits.check_storage(&tx)?;
            tx.commit()?;
            Ok((pid, part))
        })
        .await?;
    app.notify(pid);
    Ok(Json(part))
}
