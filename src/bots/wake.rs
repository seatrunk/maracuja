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

async fn dispatch_one(app: &App, handle: &str, route: &Route) -> Result<()> {
    let key = handle.to_owned();
    let platform = if route.agent.is_some() {
        "OpenBot"
    } else {
        "Grok Bot"
    };
    let claimed=app.sql(move|db|{
        let tx=db.transaction()?;
        let Some((id,))=tx.query_row(
            "SELECT i.message FROM bot_inbox i JOIN bots b USING(handle) JOIN messages m ON m.id=i.message
            WHERE b.pid=1 AND m.pid=b.pid AND (SELECT admin FROM users WHERE id=b.owner)=1 AND i.handle=? AND b.platform=? AND b.token IS NOT NULL AND i.pending=1 AND i.wake=1
            AND m.created>? AND coalesce(b.last_wake,0)<? ORDER BY i.message DESC LIMIT 1",
            params![key,platform,now()-600000,now()-60000],|r|Ok((r.get::<_,i64>(0)?,))).optional()? else{return Ok(None)};
        // Claim before the network request. A timeout or restart must not duplicate a paid run.
        tx.execute("UPDATE bot_inbox SET wake=0 WHERE handle=? AND wake=1",[&key])?;
        tx.execute("UPDATE bots SET last_wake=?,wake_status='sending' WHERE handle=?",params![now(),key])?;
        tx.commit()?;
        Ok(Some(id))
    }).await?;
    let Some(mid) = claimed else { return Ok(()) };
    let sent = app
        .agents
        .signal(
            &route.url,
            &route.key,
            route.agent.as_deref(),
            handle,
            &[mid],
        )
        .await;
    let key = handle.to_owned();
    app.sql(move |db| {
        db.execute(
            "UPDATE bots SET wake_status=? WHERE handle=? AND token IS NOT NULL",
            params![if sent { "accepted" } else { "unknown" }, key],
        )?;
        bump(db, 1)?;
        Ok(())
    })
    .await?;
    app.notify(1);
    Ok(())
}
