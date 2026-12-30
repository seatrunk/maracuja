use super::*;
use rusqlite::{OptionalExtension, params};

// Runs inside the startup transaction, after projects::init.
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    if db.table_exists(None, "channels")? {
        return Ok(());
    }
    db.execute_batch(
        "
        CREATE TABLE channels(
            id INTEGER PRIMARY KEY, pid INTEGER NOT NULL REFERENCES projects(id),
            name TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0);
        CREATE UNIQUE INDEX channel_names ON channels(pid,name) WHERE archived=0;
        CREATE INDEX active_channels ON channels(pid,id) WHERE archived=0;
        INSERT INTO channels(id,pid,name) SELECT id,id,'engenharia' FROM projects;
        CREATE TRIGGER project_channel AFTER INSERT ON projects BEGIN
            INSERT INTO channels(pid,name) VALUES(NEW.id,'engenharia');
        END;
        ALTER TABLE messages ADD COLUMN channel_id INTEGER REFERENCES channels(id);
        UPDATE messages SET channel_id=pid;
        CREATE INDEX channel_messages ON messages(channel_id,id);
        -- A rollback to the single-channel binary can still insert messages.
        CREATE TRIGGER legacy_message_channel AFTER INSERT ON messages WHEN NEW.channel_id IS NULL BEGIN
            UPDATE messages SET channel_id=(SELECT id FROM channels WHERE pid=NEW.pid
                AND archived=0 ORDER BY id LIMIT 1) WHERE id=NEW.id;
        END;
        ALTER TABLE bot_inbox ADD COLUMN fetched INTEGER;
    ",
    )
}

pub fn list(db: &Connection, pid: i64) -> rusqlite::Result<Vec<Value>> {
    db.prepare_cached("SELECT id,name FROM channels WHERE pid=? AND archived=0 ORDER BY id")?
        .query_map([pid], |r| {
            Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?}))
        })?
        .collect()
}

// Old clients and automated board posts use the oldest remaining channel.
pub fn default_id(db: &Connection, pid: i64) -> rusqlite::Result<i64> {
    db.query_row(
        "SELECT id FROM channels WHERE pid=? AND archived=0 ORDER BY id LIMIT 1",
        [pid],
        |r| r.get(0),
    )
}

pub fn name(db: &Connection, pid: i64, id: i64) -> Result<String> {
    db.query_row(
        "SELECT name FROM channels WHERE pid=? AND id=? AND archived=0",
        [pid, id],
        |r| r.get(0),
    )
    .optional()?
    .ok_or(Error(404, "Canal indisponível."))
}

pub fn destination(
    db: &Connection,
    pid: i64,
    requested: Option<i64>,
    parent: Option<i64>,
) -> Result<i64> {
    if let Some(mid) = parent {
        let channel: i64 = db
            .query_row(
                "SELECT m.channel_id FROM messages m JOIN channels c ON c.id=m.channel_id
             WHERE m.id=? AND m.pid=? AND c.pid=m.pid AND c.archived=0",
                [mid, pid],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error(404, "Mensagem indisponível."))?;
        if requested.is_some_and(|id| id != channel) {
            return Err(Error(409, "A mensagem pertence a outro canal."));
        }
        return Ok(channel);
    }
    if let Some(id) = requested {
        name(db, pid, id)?;
        return Ok(id);
    }
    Ok(default_id(db, pid)?)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    action: String,
    id: Option<i64>,
    name: Option<String>,
}

pub async fn manage(
    State(app): State<App>,
    h: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    let (pid, id) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let u = auth::user(&tx, &h)?;
            if !u.admin {
                return Err(Error(403, "Apenas o administrador gerencia canais."));
            }
            let pid = u.pid;
            let target = || change.id.ok_or(Error(400, "Escolha um canal."));
            let (id, action, subject) = match change.action.as_str() {
                "create" | "rename" => {
                    let label = change
                        .name
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .trim_start_matches('#')
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join("-")
                        .to_lowercase();
                    if !(1..=40).contains(&label.chars().count())
                        || !label.chars().any(char::is_alphanumeric)
                        || !label
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                    {
                        return Err(Error(
                            400,
                            "Use até 40 letras, números, hifens ou sublinhados.",
                        ));
                    }
                    let duplicate = Error(409, "Já existe um canal com esse nome.");
                    if change.action == "create" {
                        if tx.execute(
                            "INSERT OR IGNORE INTO channels(pid,name) VALUES(?,?)",
                            params![pid, label],
                        )? == 0
                        {
                            return Err(duplicate);
                        }
                        (tx.last_insert_rowid(), "Criou o canal", format!("#{label}"))
                    } else {
                        let id = target()?;
                        let old = name(&tx, pid, id)?;
                        if tx.execute(
                            "UPDATE OR IGNORE channels SET name=? WHERE id=? AND pid=?",
                            params![label, id, pid],
                        )? == 0
                        {
                            return Err(duplicate);
                        }
                        (id, "Renomeou o canal", format!("#{old} → #{label}"))
                    }
                }
                "remove" => {
                    let id = target()?;
                    let old = name(&tx, pid, id)?;
                    tx.execute(
                        "UPDATE channels SET archived=1 WHERE id=? AND pid=?",
                        [id, pid],
                    )?;
                    let next = match default_id(&tx, pid) {
                        Err(rusqlite::Error::QueryReturnedNoRows) => {
                            return Err(Error(409, "O projeto precisa de pelo menos um canal."));
                        }
                        result => result?,
                    };
                    tx.execute(
                        "UPDATE bot_inbox SET pending=0,wake=0 WHERE message IN
                    (SELECT id FROM messages WHERE channel_id=? AND pid=?)",
                        [id, pid],
                    )?;
                    tx.execute(
                        "DELETE FROM unread_mentions WHERE channel_id=? AND pid=?",
                        [id, pid],
                    )?;
                    (next, "Removeu o canal", format!("#{old}"))
                }
                _ => return Err(Error(400, "Ação de canal inválida.")),
            };
            projects::log(&tx, pid, &u.name, action, &subject)?;
            board::bump(&tx, pid)?;
            tx.commit()?;
            Ok((pid, id))
        })
        .await?;
    app.notify(pid);
    Ok(Json(json!({"id":id})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typing {
    #[serde(rename = "channelId")]
    channel_id: i64,
}

pub async fn typing(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Typing>,
) -> Result<StatusCode> {
    let at = board::now();
    let channel = input.channel_id;
    let u = app
        .sql(move |db| {
            let u = auth::user(db, &h)?;
            if u.role == "viewer" {
                return Err(Error(403, "Acesso somente para leitura."));
            }
            name(db, u.pid, channel)?;
            Ok(u)
        })
        .await?;
    let data = json!({"channelId":channel,"name":u.name,"at":at}).to_string();
    let _ = app.typing.send((u.pid, data));
    Ok(StatusCode::NO_CONTENT)
}
