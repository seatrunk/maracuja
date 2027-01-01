// A paired device can only collect one human mention and answer in that thread.
// The device key is deliberately not an MCP bearer for the rest of the board.
use super::*;

pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "
    CREATE TABLE IF NOT EXISTS bot_watch(
      handle TEXT PRIMARY KEY REFERENCES bots(handle) ON DELETE CASCADE,
      ticket BLOB UNIQUE, until INTEGER, device BLOB UNIQUE, seen INTEGER,
      proved INTEGER, lease TEXT, message INTEGER, expires INTEGER, started INTEGER,
      failure TEXT);
    CREATE TRIGGER IF NOT EXISTS reset_watch AFTER UPDATE OF token ON bots
      BEGIN DELETE FROM bot_watch WHERE handle=OLD.handle; END;",
    )
}

pub(super) const ONLINE_MS: u64 = 55_000;

// A disconnected client cannot publish its own offline event. Reuse the runner
// heartbeat and only invalidate affected projects once, without refreshing idle tabs.
pub(super) async fn expire_idle(app: &App) -> Result<()> {
    let projects = app
        .sql(|db| {
            let tx = db.transaction()?;
            let at = now();
            let stale = tx
                .prepare_cached(
                    "SELECT b.pid,w.handle,w.message,w.started IS NOT NULL
            FROM bot_watch w JOIN bots b USING(handle)
            WHERE w.seen<=? AND (w.started IS NULL OR w.expires<=?)",
                )?
                .query_map(params![at.saturating_sub(ONLINE_MS), at], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, bool>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut pids = std::collections::BTreeSet::new();
            for (pid, h, mid, started) in stale {
                if let (Some(mid), true) = (mid, started) {
                    finish(&tx, &h, mid, Some(INTERRUPTED))?;
                }
                tx.execute("UPDATE bot_watch SET seen=NULL WHERE handle=?", [h])?;
                if pids.insert(pid) {
                    bump(&tx, pid)?;
                }
            }
            tx.commit()?;
            Ok(pids)
        })
        .await?;
    for pid in projects {
        app.notify(pid);
    }
    Ok(())
}

const INTERRUPTED: &str = "Execução interrompida. Confira a menção antes de tentar novamente.";

pub(super) fn has_automatic_route(db: &Connection, handle: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_models WHERE handle=?1 AND enabled=1)
            OR EXISTS(SELECT 1 FROM bot_cli_runtimes WHERE handle=?1 AND enabled=1 AND signed_in=1)
            OR EXISTS(SELECT 1 FROM bot_t3_routes WHERE handle=?1 AND enabled=1)
            OR EXISTS(SELECT 1 FROM openbot_routes WHERE handle=?1)
            OR EXISTS(SELECT 1 FROM grok_webhooks WHERE handle=?1)",
        [handle],
        |r| r.get::<_, bool>(0),
    )
}

fn available(db: &Connection, handle: &str) -> Result<()> {
    if has_automatic_route(db, handle)? {
        return Err(Error(
            409,
            "Desative a outra conexão automática antes de usar o acionador.",
        ));
    }
    Ok(())
}

pub(super) fn require_unpaired(db: &Connection, h: &str) -> Result<()> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_watch WHERE handle=? AND device IS NOT NULL)",
        [h],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error(
            409,
            "Desconecte o acionador local em Agentes antes de trocar a conexão.",
        ));
    }
    Ok(())
}

pub(super) fn manage(tx: &Connection, name: &str, action: &str) -> Result<Value> {
    if action == "unwatch" {
        tx.execute("UPDATE bot_notices SET status='unknown',reason='Acionador desconectado.'
                  WHERE handle=?1 AND message=(SELECT message FROM bot_watch WHERE handle=?1) AND status='sending'",[name])?;
        tx.execute("DELETE FROM bot_watch WHERE handle=?", [name])?;
        return Ok(json!({"disabled":true}));
    }
    available(tx, name)?;
    let platform: String =
        tx.query_row("SELECT platform FROM bots WHERE handle=?", [name], |r| {
            r.get(0)
        })?;
    let driver =
        runtime::find_driver(&platform).ok_or(Error(400, "Este cliente não oferece CLI."))?;
    if !abilities(tx, name, false)?.send {
        return Err(Error(403, "Ative a permissão de enviar mensagens."));
    }
    let code = auth::random();
    let until = now() + 300_000;
    tx.execute(
        "INSERT INTO bot_watch(handle,ticket,until) VALUES(?,?,?)
                ON CONFLICT(handle) DO UPDATE SET ticket=excluded.ticket,until=excluded.until",
        params![name, auth::digest(&code), until],
    )?;
    Ok(json!({"code":code,"expires":until,"driver":driver.id}))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    action: String,
    handle: String,
    driver: String,
    lease: Option<String>,
    text: Option<String>,
    wait: Option<bool>,
}

pub async fn endpoint(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Request>,
) -> Result<Json<Value>> {
    let key = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64)
        .map(auth::digest)
        .ok_or(Error(401, "Autorize este computador."))?;
    let mut changes = app.changes.subscribe();
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    let input = Arc::new(input);
    loop {
        let req = input.clone();
        let k = key.clone();
        let (pid, changed, out) = app
            .sql(move |db| {
                let tx = db.transaction()?;
                let (pid, changed, out) = step(&tx, &req, &k)?;
                if changed {
                    bump(&tx, pid)?;
                }
                tx.commit()?;
                Ok((pid, changed, out))
            })
            .await?;
        if changed {
            app.notify(pid);
        }
        if input.action != "wait" || input.wait == Some(false) || !out.is_null() {
            return Ok(Json(out));
        }
        loop {
            match tokio::time::timeout_at(end, changes.recv()).await {
                Err(_) => return Ok(Json(Value::Null)),
                Ok(Ok(project)) if project != pid => continue,
                _ => break,
            }
        }
    }
}

fn step(db: &Connection, r: &Request, key: &[u8]) -> Result<(i64, bool, Value)> {
    let h = &r.handle;
    let at = now();
    let pairing = r.action == "pair";
    let denied = Error(
        401,
        "Acionador revogado ou código vencido. Autorize novamente.",
    );
    let (bot,platform,seen,lease,mid,expires,started)=db.query_row(
        "SELECT b.pid,b.board,b.since_id,b.platform,w.seen,w.lease,w.message,w.expires,w.started
         FROM bot_watch w JOIN bots b USING(handle) JOIN users u ON u.id=b.owner
         WHERE b.handle=?1 AND b.token IS NOT NULL AND b.phase='active'
         AND (u.admin=1 OR EXISTS(SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=b.pid AND a.role='member' AND a.proposals=1))
         AND CASE WHEN ?2 THEN w.ticket=?3 AND w.until>?4 ELSE w.device=?3 END",
         params![h,pairing,key,at], |row| {
             let board=row.get(1)?;
             Ok((Bot{handle:h.clone(),pid:row.get(0)?,board,since:row.get(2)?,abilities:abilities(db,h,board)?},
                 row.get::<_,String>(3)?, row.get::<_,Option<u64>>(4)?.unwrap_or(0),
                 row.get::<_,Option<String>>(5)?,row.get::<_,Option<i64>>(6)?,
                 row.get::<_,Option<u64>>(7)?.unwrap_or(0),row.get::<_,Option<u64>>(8)?))
         }).optional()?.ok_or(denied)?;
    let pid = bot.pid;
    if !bot.abilities.send || runtime::find_driver(&platform).is_none_or(|d| d.id != r.driver) {
        return Err(Error(
            403,
            "Confira a CLI e a permissão de enviar mensagens.",
        ));
    }
    available(db, h)?;
    if pairing {
        if expires > at {
            return Err(Error(409, "Aguarde a execução atual."));
        }
        let device = auth::random();
        db.execute(
            "UPDATE bot_watch SET ticket=NULL,until=NULL,device=?,seen=NULL,proved=NULL,
                    message=NULL,lease=NULL,expires=NULL,started=NULL,failure=NULL WHERE handle=?",
            params![auth::digest(&device), h],
        )?;
        return Ok((pid, true, json!({"device":device})));
    }
    let stale = seen + ONLINE_MS <= at;
    if stale || at > seen + 10_000 {
        db.execute("UPDATE bot_watch SET seen=? WHERE handle=?", params![at, h])?;
    }
    if r.action == "wait" {
        if expires > at {
            return Ok((pid, stale, Value::Null));
        }
        let mut changed = stale;
        if let (Some(mid), Some(_)) = (mid, started) {
            finish(db, h, mid, Some(INTERRUPTED))?;
            changed = true;
        }
        let next:Option<i64>=db.query_row(
            "SELECT i.message FROM bot_inbox i JOIN messages m ON m.id=i.message
              JOIN channels c ON c.id=m.channel_id AND c.pid=m.pid AND c.archived=0
              WHERE i.handle=? AND i.pending=1 AND i.message>? AND m.pid=? AND m.bot=0
              AND NOT EXISTS(SELECT 1 FROM bot_notices n WHERE n.handle=i.handle AND n.message=i.message AND n.status!='deferred')
              ORDER BY i.message LIMIT 1", params![h,bot.since,pid],|row|row.get(0)).optional()?;
        let Some(next) = next else {
            return Ok((pid, changed, Value::Null));
        };
        let limited: bool = db.query_row(
            "SELECT count(*)>=coalesce((SELECT hourly_limit FROM bot_profiles WHERE handle=?1),30)
              FROM bot_notices WHERE handle=?1 AND attempt>?2 AND status!='deferred'",
            params![h, at - 3_600_000],
            |row| row.get(0),
        )?;
        if limited {
            let n=db.execute("UPDATE bot_watch SET failure='Limite horário atingido. Retomada automática.' WHERE handle=? AND coalesce(failure,'')!='Limite horário atingido. Retomada automática.'",[h])?;
            return Ok((pid, changed || n > 0, Value::Null));
        }
        let id = auth::random();
        db.execute(
            "UPDATE bot_watch SET lease=?,message=?,expires=?,started=NULL WHERE handle=?",
            params![id, next, at + 30_000, h],
        )?;
        return Ok((pid, changed, json!({"lease":id,"message":next})));
    }
    let expired = || Error(409, "Reserva encerrada.");
    let mid = mid
        .filter(|_| lease.is_some() && lease == r.lease && expires > at)
        .ok_or_else(expired)?;
    let pending: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_inbox i JOIN messages m ON m.id=i.message
            JOIN channels c ON c.id=m.channel_id AND c.pid=m.pid AND c.archived=0
            WHERE i.handle=? AND i.message=? AND i.pending=1 AND m.pid=? AND m.bot=0 AND m.id>?)",
        params![h, mid, pid, bot.since],
        |row| row.get(0),
    )?;
    if !pending {
        finish(db, h, mid, Some("Menção encerrada durante a execução."))?;
        return Ok((pid, true, json!({"closed":true})));
    }
    match r.action.as_str() {
        "maracuja_wakeup" if started.is_none() => {
            let (mut data, _) = tools::call(
                db,
                &bot,
                "maracuja_wakeup",
                &json!({"message":mid,"limit":1}),
            )?;
            if data["mentions"][0]["id"] != mid {
                return Err(expired());
            }
            let raw: Option<String> = db
                .query_row(
                    "SELECT harness_cfg FROM bot_profiles WHERE handle=?",
                    [h],
                    |r| r.get(0),
                )
                .optional()?;
            for field in ["channels", "bots"] {
                data.as_object_mut().unwrap().remove(field);
            }
            data["harness"] = raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            db.execute(
                "UPDATE bot_watch SET started=?,expires=?,failure=NULL WHERE handle=?",
                params![at, at + 180_000, h],
            )?;
            db.execute(
                "INSERT OR REPLACE INTO bot_notices(handle,message,attempt,status) VALUES(?,?,?,'sending')",
                params![h, mid, at],
            )?;
            db.execute(
                "UPDATE bot_inbox SET wake=0 WHERE handle=? AND message=?",
                params![h, mid],
            )?;
            Ok((pid, true, data))
        }
        "maracuja_send" if started.is_some() => {
            // A device can suggest questions but cannot set the recipient or thread.
            let mut args = r
                .text
                .as_deref()
                .and_then(chat::structured_reply)
                .unwrap_or_else(|| json!({"text":r.text}));
            args["replyTo"] = json!(mid);
            args["requestId"] = json!(format!("watch-{mid}"));
            let (reply, _) = tools::call(db, &bot, "maracuja_send", &args)?;
            finish(db, h, mid, None)?;
            Ok((pid, true, reply))
        }
        "failed" if started.is_some() => {
            finish(
                db,
                h,
                mid,
                Some("A CLI local não respondeu. Confira a instalação, o modelo e o login."),
            )?;
            Ok((pid, true, json!({"failed":true})))
        }
        _ => Err(expired()),
    }
}

fn finish(db: &Connection, handle: &str, mid: i64, reason: Option<&str>) -> Result<()> {
    db.execute(
        "UPDATE bot_watch SET lease=NULL,message=NULL,expires=NULL,started=NULL,
                proved=CASE WHEN ?1 IS NULL THEN ?2 END,failure=?1 WHERE handle=?3",
        params![reason, now(), handle],
    )?;
    db.execute(
        "UPDATE bot_notices SET status=CASE WHEN ?1 IS NULL THEN 'accepted' ELSE 'unknown' END,
                reason=?1 WHERE handle=?2 AND message=?3 AND status IN ('sending','unknown')",
        params![reason, handle, mid],
    )?;
    Ok(())
}
