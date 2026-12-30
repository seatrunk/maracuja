use super::*;
use rusqlite::{OptionalExtension, params};

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    // Keep only outstanding mentions. Old messages must not notify newly added users.
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS unread_mentions(
           uid INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
           pid INTEGER NOT NULL REFERENCES projects(id),
           channel_id INTEGER NOT NULL REFERENCES channels(id),
           message INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
           PRIMARY KEY(uid,pid,channel_id,message)
         ) WITHOUT ROWID;",
    )
}

pub enum Target<'a> {
    Name(&'a str),
    Squad(String),
}

pub fn parse(text: &str) -> impl Iterator<Item = Target<'_>> {
    let mut end = 0;
    text.match_indices('@').filter_map(move |(i, _)| {
        if i < end
            || text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || "_@.-".contains(c))
        {
            return None;
        }
        let rest = &text[i + 1..];
        if rest.starts_with('"') {
            // The picker quotes ambiguous names with JSON.stringify. Consume
            // the entire string so an @ inside a squad name cannot notify anyone.
            let mut quoted = serde_json::Deserializer::from_str(rest).into_iter::<String>();
            let name = quoted.next()?.ok()?;
            end = i + 1 + quoted.byte_offset();
            return Some(Target::Squad(name));
        }
        let name = rest
            .split(|c: char| !c.is_alphanumeric() && !"_-.".contains(c))
            .next()?;
        (!name.is_empty()).then_some(Target::Name(name))
    })
}

// SQLite NOCASE handles ASCII. For accented names, also accept a unique
// Unicode case match. If two existing squads fold alike, keep the exact lookup.
pub fn squad_spelling(db: &Connection, mid: i64, name: &str) -> rusqlite::Result<Option<String>> {
    if name.is_ascii() {
        return Ok(None);
    }
    let key = name.to_lowercase();
    let mut names = db.prepare_cached(
        "SELECT DISTINCT name FROM squads WHERE pid=(SELECT pid FROM messages WHERE id=?)",
    )?;
    let mut found = None;
    for row in names.query_map([mid], |row| row.get::<_, String>(0))? {
        let candidate = row?;
        if candidate.to_lowercase() == key {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(candidate);
        }
    }
    Ok(found)
}

// Resolve the full username before treating a final period as punctuation.
// A user can have dots in their name, even when the prefix is a bot handle.
pub fn record(db: &Connection, mid: i64, name: &str) -> rusqlite::Result<bool> {
    if name.len() < 2 || !name.is_ascii() {
        return Ok(false);
    }
    let mut lookup = db.prepare_cached(
        "SELECT u.id,m.pid,m.channel_id,u.name=m.author FROM users u JOIN messages m ON m.id=?1
         WHERE u.name=?2 AND (u.admin OR EXISTS(
           SELECT 1 FROM access WHERE pid=m.pid AND uid=u.id))",
    )?;
    let mut candidate = name;
    loop {
        if let Some((uid, pid, channel, own)) = lookup
            .query_row(params![mid, candidate], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })
            .optional()?
        {
            if !own {
                db.prepare_cached(
                    "INSERT OR IGNORE INTO unread_mentions(uid,pid,channel_id,message)
                     VALUES (?,?,?,?)",
                )?
                .execute(params![uid, pid, channel, mid])?;
            }
            return Ok(true);
        }
        let trimmed = candidate.trim_end_matches('.');
        if trimmed == candidate || trimmed.is_empty() {
            return Ok(false);
        }
        candidate = trimmed;
    }
}

pub fn unread(db: &Connection, u: &auth::User, channel: i64) -> rusqlite::Result<Value> {
    let counts = db
        .prepare_cached(
            "SELECT channel_id,count(*) FROM unread_mentions
             WHERE uid=? AND pid=? GROUP BY channel_id",
        )?
        .query_map([u.id, u.pid], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<std::collections::BTreeMap<_, _>>>()?;
    // Bound the response to the size of the chat window. Older mentions remain
    // reachable through message context as newer ones are read.
    let messages = db
        .prepare_cached(
            "SELECT message FROM unread_mentions WHERE uid=? AND pid=? AND channel_id=?
             ORDER BY message DESC LIMIT 100",
        )?
        .query_map([u.id, u.pid, channel], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"counts":counts,"messages":messages}))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Read {
    channel_id: i64,
    messages: Vec<i64>,
}

pub async fn read(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Read>,
) -> Result<StatusCode> {
    let (uid, pid, changed) = app
        .sql(move |db| {
            let u = auth::user(db, &h)?;
            channels::name(db, u.pid, input.channel_id)?;
            if !(1..=100).contains(&input.messages.len()) {
                return Err(Error(400, "Selecione de 1 a 100 mensagens."));
            }
            let changed = db
                .prepare_cached(
                    "DELETE FROM unread_mentions WHERE uid=? AND pid=? AND channel_id=?
                     AND message IN (SELECT value FROM json_each(?))",
                )?
                .execute(params![
                    u.id,
                    u.pid,
                    input.channel_id,
                    json!(input.messages).to_string()
                ])?;
            Ok((u.id, u.pid, changed))
        })
        .await?;
    if changed > 0 {
        let _ = app.reads.send((uid, pid));
    }
    Ok(StatusCode::NO_CONTENT)
}
