// Only an explicit human review can create project memory. A task's area is
// independent of its general category and no transcript is copied into a rule.
use super::*;
use rusqlite::{OptionalExtension, params};

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS project_decisions(
      pid INTEGER NOT NULL REFERENCES projects(id), task TEXT NOT NULL REFERENCES tasks(id),
      origin INTEGER NOT NULL, version INTEGER NOT NULL, author TEXT NOT NULL, created INTEGER NOT NULL,
      area TEXT NOT NULL, area_key TEXT NOT NULL, rule TEXT NOT NULL, reason TEXT NOT NULL,
      revoked INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(pid,task,origin,version));
      CREATE INDEX IF NOT EXISTS decisions_area ON project_decisions(pid,area_key);
      CREATE TABLE IF NOT EXISTS decision_pauses(pid INTEGER PRIMARY KEY REFERENCES projects(id));")
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    origin: Option<i64>,
    version: Option<i64>,
    area: Option<String>,
    rule: Option<String>,
    reason: Option<String>,
}

pub fn area(raw: &str) -> Result<String> {
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 48 || s.chars().any(char::is_control) {
        return Err(Error(400, "Use até 48 caracteres para a área."));
    }
    Ok(s)
}

pub fn record(
    db: &Connection,
    user: &auth::User,
    task: &str,
    origin: usize,
    action: &str,
    d: &Input,
) -> Result<String> {
    if !user.admin {
        return Err(Error(
            403,
            "Apenas administradores podem confirmar decisões.",
        ));
    }
    let invalid = || Error(400, "Confirme a área, a regra e o motivo da decisão.");
    let stale = || Error(409, "A decisão mudou. Confira a versão atual.");
    let pid = user.pid;
    let revoke = action == "revokeDecision";
    let (origin, version, previous) = match action {
        "revise" if d.version.is_none() && d.origin.is_none() => (origin as i64, 1, None),
        "replaceDecision" | "revokeDecision" => {
            let origin = d.origin.ok_or_else(invalid)?;
            let (version,revoked,old)=db.query_row(
                "SELECT version,revoked,area FROM project_decisions WHERE pid=? AND task=? AND origin=? ORDER BY version DESC LIMIT 1",
                params![pid,task,origin],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,bool>(1)?,r.get::<_,String>(2)?))
            ).optional()?.ok_or_else(stale)?;
            if revoked || d.version != Some(version) {
                return Err(stale());
            }
            (origin, version + 1, Some(old))
        }
        _ => return Err(invalid()),
    };
    let (label, rule, reason) = if revoke {
        (previous.unwrap_or_default(), "", "")
    } else {
        let label = area(d.area.as_deref().ok_or_else(invalid)?)?;
        let rule = board::checked(d.rule.as_deref().unwrap_or("")).map_err(|_| invalid())?;
        let reason = board::checked(d.reason.as_deref().unwrap_or("")).map_err(|_| invalid())?;
        if label.is_empty() {
            return Err(invalid());
        }
        (label, rule, reason)
    };
    db.execute("INSERT INTO project_decisions(pid,task,origin,version,author,created,area,area_key,rule,reason,revoked)
              VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![pid,task,origin,version,user.name,board::now(),label,label.to_lowercase(),rule,reason,revoke])?;
    projects::log(
        db,
        pid,
        &user.name,
        if revoke {
            "Revogou decisão"
        } else {
            "Confirmou decisão"
        },
        &format!("{task} · {origin} v{version}"),
    )?;
    Ok(label)
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(
        json!({"task":r.get::<_,String>(0)?,"origin":r.get::<_,i64>(1)?,"version":r.get::<_,i64>(2)?,
        "area":r.get::<_,String>(3)?,"rule":r.get::<_,String>(4)?,"reason":r.get::<_,String>(5)?,
        "author":r.get::<_,String>(6)?,"created":r.get::<_,i64>(7)?,"revoked":r.get::<_,bool>(8)?}),
    )
}

pub fn history(db: &Connection, pid: i64) -> Result<Vec<Value>> {
    let mut q = db.prepare_cached(
        "SELECT task,origin,version,area,rule,reason,author,created,revoked
        FROM project_decisions WHERE pid=? ORDER BY rowid DESC",
    )?;
    Ok(q.query_map([pid], row)?.collect::<rusqlite::Result<_>>()?)
}

pub fn active(db: &Connection, pid: i64, since: i64, t: &Value) -> Result<Vec<Value>> {
    let Some(area) = t["area"].as_str().filter(|s| !s.is_empty()) else {
        return Ok(vec![]);
    };
    if t["source"].as_i64().unwrap_or_default() <= since {
        return Ok(vec![]);
    }
    let mut q = db.prepare_cached(
        "SELECT d.task,d.origin,d.version,d.area,d.rule,d.reason,d.author,d.created,d.revoked
         FROM project_decisions d JOIN tasks t ON t.id=d.task AND t.pid=d.pid
         WHERE d.pid=? AND d.area_key=? AND t.source>? AND d.revoked=0
           AND NOT EXISTS(SELECT 1 FROM decision_pauses WHERE pid=d.pid)
           AND NOT EXISTS(SELECT 1 FROM project_decisions n WHERE n.pid=d.pid
              AND n.task=d.task AND n.origin=d.origin AND n.version>d.version)
         ORDER BY d.rowid DESC",
    )?;
    Ok(q.query_map(params![pid, area.to_lowercase(), since], row)?
        .collect::<rusqlite::Result<_>>()?)
}

// Resolve at delivery time so revocations and restricted history take effect.
pub fn assignment(
    db: &Connection,
    pid: i64,
    since: i64,
    board: bool,
    mid: i64,
    handle: &str,
) -> Result<Value> {
    if !board {
        return Ok(Value::Null);
    }
    let raw: Option<String> = db
        .query_row(
            "SELECT t.payload FROM messages m JOIN tasks t ON t.pid=m.pid AND t.id=m.related
          WHERE m.pid=? AND m.id=? AND t.source>?",
            params![pid, mid, since],
            |r| r.get(0),
        )
        .optional()?;
    let Some(raw) = raw else {
        return Ok(Value::Null);
    };
    let t: Value = serde_json::from_str(&raw).map_err(|_| Error(500, "Tarefa inválida."))?;
    let rules = for_bot(db, pid, since, handle, &t)?;
    Ok(json!({"id":t["id"],"title":t["title"],"area":t["area"],"decisions":rules}))
}

pub fn for_bot(
    db: &Connection,
    pid: i64,
    since: i64,
    handle: &str,
    t: &Value,
) -> Result<Vec<Value>> {
    let rules = active(db, pid, since, t)?;
    attempts::prepared(db, pid, t, &format!("@{handle}"), &rules)?;
    Ok(rules)
}
