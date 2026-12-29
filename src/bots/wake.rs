// Optional platform notifications. The durable inbox is authoritative, not the webhook response.
use super::*;
use std::collections::HashMap;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Route {
    url: String,
    key: String,
    agent: Option<String>,
}

static ROUTES: std::sync::LazyLock<HashMap<String, Route>> = std::sync::LazyLock::new(|| {
    let mut valid_routes = HashMap::new();
    let Ok(raw) = env::var("MARACUJA_WAKES") else {
        return valid_routes;
    };
    let Ok(routes) = serde_json::from_str::<HashMap<String, Route>>(&raw) else {
        eprintln!("Avisos desativados. Confira MARACUJA_WAKES.");
        return valid_routes;
    };
    for (handle, route) in routes {
        let Ok(url) = reqwest::Url::parse(&route.url) else {
            continue;
        };
        let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if !valid(&handle)
            || route.key.is_empty()
            || !url.username().is_empty()
            || url.password().is_some()
            || !(url.scheme() == "https" || local && url.scheme() == "http")
        {
            continue;
        }
        valid_routes.insert(handle, route);
    }
    valid_routes
});

pub(super) fn configured(handle: &str, platform: &str) -> bool {
    ROUTES.get(handle).is_some_and(|route| {
        platform
            == if route.agent.is_some() {
                "OpenBot"
            } else {
                "Grok Bot"
            }
    })
}

pub fn start(app: &App) {
    automatic::start(app);
    models::start_runners(app);
    for (handle, route) in ROUTES.iter() {
        let app = app.clone();
        let mut changes = app.changes.subscribe();
        tokio::spawn(async move {
            loop {
                if let Err(e) = dispatch_one(&app, handle, route).await {
                    eprintln!("{}", e.1)
                }
                tokio::select! {
                    _=tokio::time::sleep(Duration::from_secs(30))=>(),
                    _=changes.recv()=>(),
                }
            }
        });
    }
}

// Reserve exactly the messages in the outgoing notice before doing any I/O.
// A restart or timeout must never automatically duplicate a paid execution.
pub(super) struct Batch {
    pub ids: Vec<i64>,
    at: u64,
}

pub(super) fn claim(
    db: &mut Connection,
    pid: i64,
    handle: &str,
    platform: &str,
    generation: Option<&str>,
) -> Result<Option<Batch>> {
    let tx = db.transaction()?;
    let at = now();
    let web = generation.is_some();
    let grok = platform == "Grok Bot";
    let changed=tx.execute(
        "UPDATE bots SET wake_status='sending',last_wake=?1
         WHERE handle=?2 AND pid=?3 AND platform=?4 AND token IS NOT NULL AND phase='active'
         AND coalesce(last_wake,0)<?1-CASE WHEN ?5 LIKE 'hook-%' THEN 5000 ELSE 60000 END
         AND NOT EXISTS(SELECT 1 FROM bot_limits WHERE handle=?2 AND send=0)
         AND ((?5 IS NOT NULL AND EXISTS(SELECT 1 FROM openbot_routes WHERE handle=?2 AND generation=?5))
          OR (?5 IS NULL AND pid=1 AND (SELECT admin FROM users WHERE id=bots.owner)=1))",
        params![at,handle,pid,platform,generation])?;
    if changed == 0 {
        return Ok(None);
    }
    let ids = tx
        .prepare_cached(
            "SELECT i.message FROM bot_inbox i JOIN messages m ON m.id=i.message
         JOIN channels c ON c.id=m.channel_id AND c.pid=m.pid AND c.archived=0
         WHERE i.handle=? AND i.pending=1 AND i.wake=1 AND m.bot=0 AND m.pid=?
         AND m.created>? ORDER BY CASE WHEN ? THEN -i.message ELSE i.message END LIMIT ?",
        )?
        .query_map(
            params![
                handle,
                pid,
                if web { 0 } else { at - 600000 },
                grok,
                if grok { 1 } else { 30 }
            ],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    if ids.is_empty() {
        return Ok(None);
    }
    if grok {
        // The existing Grok webhook is a single inbox notification.
        tx.execute(
            "UPDATE bot_inbox SET wake=0 WHERE handle=? AND wake=1",
            [handle],
        )?;
    } else {
        let mut clear =
            tx.prepare_cached("UPDATE bot_inbox SET wake=0 WHERE handle=? AND message=?")?;
        let mut record=tx.prepare_cached("INSERT OR REPLACE INTO bot_notices(handle,message,attempt,status) VALUES(?,?,?,'sending')")?;
        for mid in &ids {
            clear.execute(params![handle, mid])?;
            record.execute(params![handle, mid, at])?;
        }
    }
    bump(&tx, pid)?;
    tx.commit()?;
    Ok(Some(Batch { ids, at }))
}

pub(super) async fn finish(
    app: &App,
    pid: i64,
    handle: String,
    batch: Batch,
    generation: Option<String>,
    sent: agents::Reply<()>,
) -> Result<()> {
    app.sql(move|db|{
        let tx=db.transaction()?;
        let status=if sent.is_ok() {"accepted"} else {"unknown"};
        tx.execute("UPDATE bots SET wake_status=?1 WHERE handle=?2 AND token IS NOT NULL AND last_wake=?3
            AND (?4 IS NULL OR EXISTS(SELECT 1 FROM openbot_routes WHERE handle=?2 AND generation=?4))",
            params![status,handle,batch.at,generation])?;
        // Only static local diagnostics, never a remote body, URL, key or chat text.
        for mid in batch.ids {
            tx.execute("UPDATE bot_notices SET status=?,reason=? WHERE handle=? AND message=? AND attempt=?",
                params![status,sent.err(),handle,mid,batch.at])?;
        }
        bump(&tx,pid)?;
        tx.commit()?;
        Ok(())
    }).await?;
    app.notify(pid);
    Ok(())
}

async fn dispatch_one(app: &App, handle: &str, route: &Route) -> Result<()> {
    let key = handle.to_owned();
    let platform = if route.agent.is_some() {
        "OpenBot"
    } else {
        "Grok Bot"
    };
    let claimed = app
        .sql(move |db| claim(db, 1, &key, platform, None))
        .await?;
    let Some(batch) = claimed else { return Ok(()) };
    app.notify(1);
    let sent = app
        .agents
        .signal(
            &route.url,
            &route.key,
            route.agent.as_deref(),
            handle,
            &batch.ids,
        )
        .await;
    finish(app, 1, handle.to_owned(), batch, None, sent).await
}
