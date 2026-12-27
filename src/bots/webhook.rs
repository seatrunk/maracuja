// OpenBot Signal. The owner opens a pairing window, the existing MCP identity
// supplies a single-use ticket, then the webhook must reach that same identity.
use super::*;
use ring::hmac;

const EXPIRED: Error = Error(
    409,
    "Pareamento inválido ou expirado. Inicie novamente no Maracujá.",
);
const WINDOW: u64 = 15 * 60 * 1000;
const RELAY: &str = "https://hooks.openbot.run/v1/webhooks/";

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    url: String,
    key: String,
}

impl Hook {
    fn validate(&self, app: &App) -> Result<()> {
        let remote = self.url.strip_prefix(RELAY).is_some_and(|id| {
            (1..=128).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        });
        let local = app.site.public.is_none()
            && self.url.starts_with("http://127.0.0.1:")
            && env::var("OPENBOT_TEST_WEBHOOK").as_deref() == Ok(self.url.as_str());
        if !(remote || local) {
            return Err(Error(
                400,
                "Use o endereço https://hooks.openbot.run/v1/webhooks/… sem segredo, parâmetros ou fragmentos.",
            ));
        }
        if !(32..=128).contains(&self.key.len())
            || !self
                .key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_+/=-".contains(&b))
        {
            return Err(Error(400, "Confira o segredo de assinatura do webhook."));
        }
        Ok(())
    }

    pub(super) async fn deliver(
        &self,
        app: &App,
        handle: &str,
        ids: &[i64],
        challenge: Option<&str>,
    ) -> agents::Reply<()> {
        self.validate(app).map_err(|e| e.1)?;
        let event = format!("maracuja-{}", auth::random());
        let mut data = json!({"handle":handle,"ids":ids});
        if let Some(proof) = challenge {
            data["challenge"] = json!(proof);
        }
        let body = json!({"type":"mention.created","data":data}).to_string();
        let timestamp = (now() / 1000).to_string();
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.key.as_bytes());
        let bytes = format!("{timestamp}.{event}.{body}");
        let tag = hmac::sign(&key, bytes.as_bytes());
        let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        let response = app
            .agents
            .client
            .post(&self.url)
            .timeout(Duration::from_secs(25))
            .header("Content-Type", "application/json")
            .header("X-OpenBot-Timestamp", timestamp)
            .header("X-OpenBot-Delivery-Id", event)
            .header("X-OpenBot-Signature", format!("sha256={hex}"))
            .body(body)
            .send()
            .await
            .map_err(
                |_| "Webhook sem confirmação. Confira o histórico do OpenBot antes de repetir.",
            )?;
        match response.status().as_u16() {
            202 => Ok(()), // May have been filtered. Only the authenticated MCP callback activates the route.
            200 => Err("O OpenBot registrou um evento repetido. Confira o histórico do webhook."),
            401 | 403 => Err("Assinatura recusada. Confira o segredo e o relógio dos servidores."),
            404 => Err("Webhook não encontrado. Confira a URL e a conta do OpenBot."),
            429 | 503 => {
                Err("OpenBot indisponível ou ocupado. Confira se o servidor está conectado.")
            }
            _ => Err("Webhook sem confirmação. Confira o histórico do OpenBot antes de repetir."),
        }
    }
}

pub(super) async fn begin(
    app: &App,
    h: HeaderMap,
    u: auth::User,
    handle: String,
    action: &str,
    pending: bool,
) -> Result<Option<String>> {
    let cancel = action == "cancel";
    let manual = action == "webhook";
    let pid = u.pid;
    let ticket=app.sql(move|db|{
        let tx=db.transaction()?;
        let current=automatic::access(&tx,&h,&handle,false)?;
        if current.id!=u.id || current.pid!=pid{return Err(Error(403,"Sessão alterada."))}
        tx.execute("DELETE FROM openbot_pairing WHERE handle=? OR expires<=?",params![handle,now()])?;
        let ticket=if cancel {None} else {
            let ticket=if manual {format!("manual-{}",auth::random())}else{auth::random()};
            tx.execute("INSERT INTO openbot_pairing(handle,ticket,expires,mention) VALUES(?1,?2,?3,
                (SELECT max(i.message) FROM bot_inbox i JOIN messages m ON m.id=i.message
                JOIN channels c ON c.id=m.channel_id WHERE ?4 AND i.handle=?1 AND i.pending=1 AND m.bot=0 AND c.archived=0 AND m.pid=?5))",
                params![handle,ticket,now()+WINDOW,pending,pid])?;
            Some(ticket)
        };
        bump(&tx,pid)?;
        tx.commit()?;
        Ok(ticket)
    }).await?;
    app.notify(pid);
    Ok(ticket)
}

pub async fn pair(
    State(app): State<App>,
    headers: HeaderMap,
    Json(hook): Json<Hook>,
) -> Result<Json<Value>> {
    let ticket = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64)
        .ok_or(Error(401, "Pareamento não autorizado."))?;
    probe(&app, ticket.to_string(), hook).await
}

pub(super) async fn manual(
    app: &App,
    ticket: String,
    url: String,
    key: String,
) -> Result<Json<Value>> {
    probe(
        app,
        ticket,
        Hook {
            url: url.trim().to_string(),
            key: key.trim().to_string(),
        },
    )
    .await
}

async fn probe(app: &App, ticket: String, hook: Hook) -> Result<Json<Value>> {
    hook.validate(app)?;
    let _slot = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Tente novamente em instantes."))?;
    let proof = auth::random();
    let digest = auth::digest(&proof);
    let vault = app.vault.clone();
    let raw = serde_json::to_string(&hook).map_err(|_| Error(500, "Webhook inválido."))?;
    let (handle,pid)=app.sql(move|db|{
        let tx=db.transaction()?;
        let (handle,pid):(String,i64)=tx.query_row(
            "SELECT b.handle,b.pid FROM openbot_pairing p JOIN bots b USING(handle)
             WHERE p.ticket=? AND p.expires>? AND b.platform='OpenBot' AND b.phase='active' AND b.token IS NOT NULL",
             params![ticket,now()],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(EXPIRED)?;
        if !abilities(&tx,&handle,false)?.send || wake::configured(&handle,"OpenBot"){return Err(EXPIRED)}
        let secret=vault.seal(&format!("openbot/{pid}/{handle}"),&raw)?;
        tx.execute("UPDATE openbot_pairing SET ticket=NULL,challenge=?,credential=? WHERE handle=?",params![digest,secret,handle])?;
        bump(&tx,pid)?;
        tx.commit()?;
        Ok((handle,pid))
    }).await?;
    app.notify(pid);
    if let Err(msg) = hook.deliver(app, &handle, &[], Some(&proof)).await {
        app.sql(move |db| {
            db.execute(
                "UPDATE openbot_pairing SET failure=? WHERE handle=? AND challenge=?",
                params![msg, handle, auth::digest(&proof)],
            )?;
            bump(db, pid)?;
            Ok(())
        })
        .await?;
        app.notify(pid);
        return Err(Error(502, msg));
    }
    Ok(Json(json!({"waitingForMcp":true})))
}

// Runs inside the existing authenticated MCP transaction. The token, owner,
// project access and agent permissions are checked again at confirmation.
pub(super) fn members(db: &Connection, bot: &Bot, args: &Value) -> Result<(Value, bool)> {
    let handle = &bot.handle;
    let mut reply = json!({"you":handle,"channels":channels::list(db,bot.pid)?,"bots":roster(db,bot.pid,false,None)?});
    if let Some(proof) = args["confirmWebhook"].as_str() {
        if !bot.abilities.send || wake::configured(handle, "OpenBot") {
            return Err(EXPIRED);
        }
        let (secret,mid):(Vec<u8>,Option<i64>)=db.query_row(
            "SELECT credential,mention FROM openbot_pairing WHERE handle=? AND challenge=? AND expires>?",
            params![handle,auth::digest(proof),now()],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(EXPIRED)?;
        db.execute(
            "INSERT OR REPLACE INTO openbot_routes VALUES(?,'Webhook',?,?)",
            params![handle, secret, format!("hook-{}", auth::random())],
        )?;
        db.execute("DELETE FROM openbot_pairing WHERE handle=?", [handle])?;
        // Do not replay old mentions unless the owner selected the most recent one.
        db.execute(
            "UPDATE bot_inbox SET wake=coalesce(message=?1,0) WHERE handle=?2 AND pending=1",
            params![mid, handle],
        )?;
        db.execute(
            "UPDATE bots SET last_wake=NULL,wake_status=NULL WHERE handle=?",
            [handle],
        )?;
        projects::log(
            db,
            bot.pid,
            &format!("@{handle}"),
            "Confirmou webhook do OpenBot",
            &format!("@{handle}"),
        )?;
        reply["webhookConfirmed"] = json!(true);
        return Ok((reply, true));
    }
    if bot.abilities.send && let Some(ticket)=db.query_row(
        "SELECT ticket FROM openbot_pairing WHERE handle=? AND expires>? AND length(ticket)=64",
        params![handle,now()],|r|r.get::<_,String>(0)).optional()?{
        reply["webhookTicket"]=json!(ticket);
    }
    Ok((reply, false))
}
