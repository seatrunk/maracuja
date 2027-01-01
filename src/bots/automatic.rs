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
    message: Option<i64>,
}

pub(super) fn access(
    db: &Connection,
    h: &HeaderMap,
    handle: &str,
    disable: bool,
) -> Result<auth::User> {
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

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Credentials {
    Chat([String; 3]),
    Webhook(webhook::Hook),
}

fn credentials(app: &App, pid: i64, handle: &str, secret: Vec<u8>) -> agents::Reply<Credentials> {
    app.vault
        .open(&format!("openbot/{pid}/{handle}"), secret)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .ok_or("Não foi possível abrir a conexão salva. Reconecte o OpenBot.")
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
    if matches!(p.action.as_str(), "prepare" | "pair" | "cancel" | "webhook") {
        let ticket = webhook::begin(&app, h, u, handle, &p.action, p.pending).await?;
        if p.action == "webhook" {
            return webhook::manual(
                &app,
                ticket.ok_or(Error(400, "Pareamento cancelado."))?,
                p.url.unwrap_or_default(),
                p.key.unwrap_or_default(),
            )
            .await;
        }
        return Ok(Json(json!({"pending":p.action!="cancel"})));
    }
    if p.action == "check" {
        let id = handle.clone();
        let secret = app
            .sql(move |db| {
                let current = access(db, &h, &id, false)?;
                if current.id != u.id || current.pid != pid {
                    return Err(Error(403, "Sessão alterada."));
                }
                db.query_row(
                    "SELECT credential FROM openbot_routes WHERE handle=?",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or(Error(404, "Ative as respostas automáticas primeiro."))
            })
            .await?;
        let Credentials::Chat([url, key, agent]) =
            credentials(&app, pid, &handle, secret).map_err(|msg| Error(400, msg))?
        else {
            return Err(Error(
                400,
                "O webhook já foi confirmado pelo agente. Envie uma menção para testar.",
            ));
        };
        let _slot = app
            .slots
            .try_acquire()
            .map_err(|_| Error(429, "Tente novamente em instantes."))?;
        let agents =
            agents::discover_chats(&app.agents.client, &url, &key, app.site.public.is_some())
                .await
                .map_err(|msg| Error(400, msg))?;
        let selected = agents.iter().find(|a| a["id"] == agent).ok_or(Error(
            400,
            "O agente salvo não está autorizado. Confira a seleção no OpenBot.",
        ))?;
        return Ok(Json(
            json!({"name":selected["name"],"busy":selected["busy"]}),
        ));
    }
    if p.action == "retry" {
        let mid = p.message.ok_or(Error(400, "Escolha a menção."))?;
        app.sql(move|db|{
            let tx=db.transaction()?;
            let current=access(&tx,&h,&handle,false)?;
            if current.id!=u.id || current.pid!=pid {return Err(Error(403,"Sessão alterada."))}
            let changed=tx.execute(
                "UPDATE bot_inbox SET wake=1 WHERE handle=?1 AND message=?2 AND pending=1 AND wake=0
                 AND EXISTS(SELECT 1 FROM openbot_routes WHERE handle=?1)
                 AND EXISTS(SELECT 1 FROM messages m JOIN channels c ON c.id=m.channel_id
                     WHERE m.id=?2 AND m.pid=?3 AND m.bot=0 AND c.pid=m.pid AND c.archived=0)
                 AND NOT EXISTS(SELECT 1 FROM bot_notices WHERE handle=?1 AND message=?2
                     AND (status='sending' OR attempt>=?4))",
                params![handle,mid,pid,now()-60000])?;
            if changed==0 {return Err(Error(409,"Confira se a menção continua pendente e aguarde um minuto após o último aviso."))}
            projects::log(&tx,pid,&u.name,"Solicitou novo aviso para",&format!("@{handle} · #{mid}"))?;
            bump(&tx,pid)?;
            tx.commit()?;
            Ok(())
        }).await?;
        app.notify(pid);
        return Ok(Json(json!({"queued":true})));
    }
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
        tx.execute("DELETE FROM openbot_pairing WHERE handle=?", [&handle])?;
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
                _=tokio::time::sleep(Duration::from_secs(5))=>(),
            }
        }
    });
}

async fn dispatch(app: &App) -> Result<()> {
    let routes = app
        .sql(|db| {
            db.execute("DELETE FROM openbot_pairing WHERE expires<=?",[now()])?;
            let mut q = db.prepare_cached(
                "SELECT b.pid,b.handle,o.credential,o.generation
            FROM openbot_routes o JOIN bots b USING(handle) JOIN bot_inbox i USING(handle)
            JOIN messages m ON m.id=i.message JOIN channels c ON c.id=m.channel_id
            LEFT JOIN bot_limits l ON l.handle=b.handle
            WHERE b.token IS NOT NULL AND b.phase='active' AND b.platform='OpenBot'
            AND i.pending=1 AND i.wake=1 AND m.bot=0 AND c.archived=0 AND b.pid=m.pid
            AND coalesce(l.send,1)=1 AND coalesce(b.wake_status,'')!='sending'
            AND coalesce(b.last_wake,0)<?-CASE WHEN o.generation LIKE 'hook-%' THEN 5000 ELSE 60000 END GROUP BY b.handle",
            )?;
            Ok(q.query_map([now()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for (pid, handle, secret, generation) in routes {
        if pid == 1 && wake::configured(&handle, "OpenBot") {
            continue;
        }
        let id = handle.clone();
        let version = generation.clone();
        let claimed = app
            .sql(move |db| wake::claim(db, pid, &id, "OpenBot", Some(&version)))
            .await?;
        let Some(batch) = claimed else { continue };
        app.notify(pid);
        let app = app.clone();
        tokio::spawn(async move {
            let sent = match credentials(&app, pid, &handle, secret) {
                Ok(Credentials::Webhook(hook)) => {
                    hook.deliver(&app, &handle, &batch.ids, None).await
                }
                Ok(Credentials::Chat([url, key, agent])) => {
                    app.agents
                        .signal(&url, &key, Some(&agent), &handle, &batch.ids)
                        .await
                }
                Err(reason) => Err(reason),
            };
            if let Err(e) = wake::finish(&app, pid, handle, batch, Some(generation), sent).await {
                eprintln!("{}", e.1)
            }
        });
    }
    Ok(())
}
