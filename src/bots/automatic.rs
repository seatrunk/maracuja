use super::*;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    action: String,
    handle: String,
    url: Option<String>,
    key: Option<String>,
    agent: Option<String>,
    #[serde(default)]
    pending: bool,
}

fn access(db: &Connection, h: &HeaderMap, handle: &str, disable: bool) -> Result<auth::User> {
    let u = auth::user(db, h)?;
    let owner = db
        .query_row(
            "SELECT owner FROM bots WHERE pid=? AND handle=? AND platform='OpenBot'
        AND phase='active' AND token IS NOT NULL",
            params![u.pid, handle],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .ok_or(Error(404, "Bot indisponível."))?;
    if !(disable && u.admin || owner == u.id && (u.admin || u.role == "member" && u.proposals)) {
        return Err(Error(
            403,
            "Somente o responsável por este bot pode conectar o OpenBot.",
        ));
    }
    if !disable && !abilities(db, handle, false)?.send {
        return Err(Error(
            403,
            "O bot precisa de permissão para publicar mensagens.",
        ));
    }
    if wake::configured(handle, "OpenBot") {
        return Err(Error(
            409,
            "Este bot já recebe avisos configurados pelo servidor.",
        ));
    }
    Ok(u)
}

pub async fn configure(
    State(app): State<App>,
    h: HeaderMap,
    Json(p): Json<Setup>,
) -> Result<Json<Value>> {
    let disable = p.action == "disable";
    let handle = p.handle.clone();
    let headers = h.clone();
    let u = app
        .sql(move |db| access(db, &headers, &handle, disable))
        .await?;
    let pid = u.pid;
    let handle = p.handle;
    let route = if disable {
        None
    } else {
        if !matches!(p.action.as_str(), "discover" | "enable") {
            return Err(Error(400, "Ação inválida."));
        }
        let url = p.url.as_deref().unwrap_or_default().trim();
        let key = p.key.as_deref().unwrap_or_default().trim();
        let _slot = app
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error(429, "Tente novamente em instantes."))?;
        let agents =
            agents::discover_chats(&app.agents.client, url, key, app.site.public.is_some())
                .await
                .map_err(|msg| Error(400, msg))?;
        if p.action == "discover" {
            return Ok(Json(json!({"agents":agents})));
        }
        let agent = p.agent.ok_or(Error(400, "Escolha um agente."))?;
        let name = agents
            .iter()
            .find(|a| a["id"] == agent)
            .and_then(|a| a["name"].as_str())
            .ok_or(Error(400, "Agente indisponível nesta conexão."))?;
        let secret = app.vault.seal(
            &format!("openbot/{pid}/{handle}"),
            &json!([url, key, agent]).to_string(),
        )?;
        Some((name.to_string(), secret))
    };
    app.sql(move |db| {
        let tx = db.transaction()?;
        let current = access(&tx, &h, &handle, disable)?;
        if current.id != u.id || current.pid != pid {
            return Err(Error(403, "Sessão alterada."));
        }
        if let Some((name, secret)) = route {
            tx.execute(
                "INSERT OR REPLACE INTO openbot_routes VALUES(?,?,?,?)",
                params![handle, name, secret, auth::random()],
            )?;
        } else {
            tx.execute("DELETE FROM openbot_routes WHERE handle=?", [&handle])?;
        }
        // Existing mentions are delivered only by explicit choice. Never wake on bot posts.
        tx.execute(
            "UPDATE bot_inbox SET wake=(? AND message IN
            (SELECT id FROM messages WHERE pid=? AND bot=0)) WHERE handle=? AND pending=1",
            params![!disable && p.pending, pid, handle],
        )?;
        tx.execute(
            "UPDATE bots SET wake_status=NULL,last_wake=NULL WHERE handle=?",
            [&handle],
        )?;
        projects::log(
            &tx,
            pid,
            &u.name,
            if disable {
                "Desativou respostas de"
            } else {
                "Ativou respostas de"
            },
            &format!("@{handle}"),
        )?;
        bump(&tx, pid)?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    app.notify(pid);
    Ok(Json(json!({"enabled":!disable})))
}

// One event loop for all web-configured agents. Never hold the DB lock over HTTP.
pub(super) fn start(app: &App) {
    let app = app.clone();
    let mut changes = app.changes.subscribe();
    tokio::spawn(async move {
        loop {
            if let Err(e) = dispatch(&app).await {
                eprintln!("{}", e.1)
            }
            tokio::select! {
                _=changes.recv()=>(),
                _=tokio::time::sleep(Duration::from_secs(15))=>(),
            }
        }
    });
}

async fn dispatch(app: &App) -> Result<()> {
    let routes = app
        .sql(|db| {
            let mut q = db.prepare_cached(
                "SELECT b.pid,b.handle,o.credential,o.generation,max(i.message)
            FROM openbot_routes o JOIN bots b USING(handle) JOIN bot_inbox i USING(handle)
            JOIN messages m ON m.id=i.message JOIN channels c ON c.id=m.channel_id
            LEFT JOIN bot_limits l ON l.handle=b.handle
            WHERE b.token IS NOT NULL AND b.phase='active' AND b.platform='OpenBot'
            AND i.pending=1 AND i.wake=1 AND m.bot=0 AND c.archived=0 AND b.pid=m.pid
            AND coalesce(l.send,1)=1 AND coalesce(b.last_wake,0)<? GROUP BY b.handle",
            )?;
            Ok(q.query_map([now() - 60000], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for (pid, handle, secret, generation, mid) in routes {
        let id = handle.clone();
        let version = generation.clone();
        let claimed=app.sql(move|db|{
            let tx=db.transaction()?;
            if tx.execute("UPDATE bots SET wake_status='sending',last_wake=? WHERE handle=?
                AND token IS NOT NULL AND EXISTS(SELECT 1 FROM openbot_routes WHERE handle=? AND generation=?)
                AND EXISTS(SELECT 1 FROM bot_inbox WHERE handle=? AND message=? AND pending=1 AND wake=1)
                AND NOT EXISTS(SELECT 1 FROM bot_limits WHERE handle=? AND send=0)",
                params![now(),id,id,version,id,mid,id])?==0{return Ok(Vec::new())}
            let ids=tx.prepare_cached("SELECT i.message FROM bot_inbox i JOIN messages m ON i.message=m.id
                WHERE i.handle=? AND i.message<=? AND i.wake=1 AND i.pending=1 AND m.bot=0
                ORDER BY i.message LIMIT 30")?.query_map(params![id,mid],|r|r.get::<_,i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            tx.execute("UPDATE bot_inbox SET wake=0 WHERE handle=? AND message<=? AND wake=1",params![id,ids.last()])?;
            bump(&tx,pid)?;
            tx.commit()?;
            Ok(ids)
        }).await?;
        if claimed.is_empty() {
            continue;
        }
        app.notify(pid);
        let app = app.clone();
        tokio::spawn(async move {
            let credentials = app
                .vault
                .open(&format!("openbot/{pid}/{handle}"), secret)
                .ok()
                .and_then(|s| serde_json::from_str::<[String; 3]>(&s).ok());
            let sent = if let Some([url, key, agent]) = credentials {
                app.agents
                    .signal(&url, &key, Some(&agent), &handle, &claimed)
                    .await
            } else {
                false
            };
            let result = app
                .sql(move |db| {
                    db.execute(
                        "UPDATE bots SET wake_status=? WHERE handle=? AND EXISTS
                    (SELECT 1 FROM openbot_routes WHERE handle=? AND generation=?)",
                        params![
                            if sent { "accepted" } else { "unknown" },
                            handle,
                            handle,
                            generation
                        ],
                    )?;
                    bump(db, pid)?;
                    Ok(())
                })
                .await;
            if let Err(e) = result {
                eprintln!("{}", e.1)
            }
            app.notify(pid);
        });
    }
    Ok(())
}
