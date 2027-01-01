// A bot token identifies one external participant, never a human or a model.
use super::*;
use crate::board::{bump, history, now, post, save};
use rusqlite::{OptionalExtension, params};
mod automatic;
mod models;
pub mod oauth;
pub mod runtime;
mod tools;
pub use automatic::configure;
pub use models::{
    catalog, configure_grok, configure_model, configure_t3_route, memory_get, memory_manage,
    save_profile,
};
mod wake;
pub mod watch;
mod webhook;
pub use wake::start;
pub use webhook::pair;

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS bots(
        handle TEXT PRIMARY KEY, platform TEXT NOT NULL, token BLOB UNIQUE,
        board INTEGER NOT NULL, seen INTEGER, last_wake INTEGER, wake_status TEXT);
    CREATE TABLE IF NOT EXISTS openbot_routes(
        handle TEXT PRIMARY KEY REFERENCES bots(handle),agent_name TEXT NOT NULL,
        credential BLOB NOT NULL, generation TEXT NOT NULL);
    CREATE TRIGGER IF NOT EXISTS remove_openbot_route AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL
        BEGIN DELETE FROM openbot_routes WHERE handle=NEW.handle; END;
    CREATE TABLE IF NOT EXISTS openbot_pairing(
        handle TEXT PRIMARY KEY REFERENCES bots(handle),ticket TEXT UNIQUE,
        expires INTEGER NOT NULL,mention INTEGER,challenge BLOB,credential BLOB,failure TEXT);
    CREATE TRIGGER IF NOT EXISTS invalidate_openbot_pairing AFTER UPDATE OF token ON bots
        BEGIN DELETE FROM openbot_pairing WHERE handle=OLD.handle; END;
    CREATE TABLE IF NOT EXISTS bot_limits(
        handle TEXT PRIMARY KEY REFERENCES bots(handle),send INTEGER NOT NULL,make INTEGER NOT NULL,
        delegate INTEGER NOT NULL,submit INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS bot_tokens(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        handle TEXT NOT NULL REFERENCES bots(handle),
        token BLOB NOT NULL UNIQUE,
        label TEXT NOT NULL DEFAULT '',
        created INTEGER NOT NULL,
        last_used INTEGER);
    CREATE INDEX IF NOT EXISTS bot_tokens_handle ON bot_tokens(handle);
    CREATE TRIGGER IF NOT EXISTS drop_bot_tokens AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL
        BEGIN DELETE FROM bot_tokens WHERE handle=NEW.handle; END;
    CREATE TABLE IF NOT EXISTS squads(
        pid INTEGER NOT NULL, name TEXT NOT NULL COLLATE NOCASE,handle TEXT NOT NULL REFERENCES bots(handle),
        PRIMARY KEY(pid,name,handle));
    CREATE TRIGGER IF NOT EXISTS drop_squad_member AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL
      BEGIN DELETE FROM squads WHERE handle=NEW.handle; END;
    CREATE TABLE IF NOT EXISTS bot_display_names(
        handle TEXT PRIMARY KEY REFERENCES bots(handle), name TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS bot_identity_checks(
        handle TEXT PRIMARY KEY REFERENCES bots(handle), checked INTEGER NOT NULL);
    CREATE TRIGGER IF NOT EXISTS reset_bot_identity AFTER UPDATE OF token ON bots
        BEGIN DELETE FROM bot_identity_checks WHERE handle=OLD.handle; END;
    CREATE TABLE IF NOT EXISTS bot_inbox(
        handle TEXT REFERENCES bots(handle), message INTEGER REFERENCES messages(id),
        pending INTEGER NOT NULL DEFAULT 1, wake INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY(handle,message));
    CREATE TABLE IF NOT EXISTS bot_notices(
        handle TEXT NOT NULL, message INTEGER NOT NULL, attempt INTEGER NOT NULL,
        status TEXT NOT NULL, reason TEXT, PRIMARY KEY(handle,message),
        FOREIGN KEY(handle,message) REFERENCES bot_inbox(handle,message) ON DELETE CASCADE);
    CREATE INDEX IF NOT EXISTS notices_by_attempt ON bot_notices(handle,attempt);
    UPDATE bot_notices SET status='unknown' WHERE status='sending';
    UPDATE bots SET wake_status='unknown' WHERE wake_status='sending';
    CREATE INDEX IF NOT EXISTS inbox_pending ON bot_inbox(handle,pending,message);
    CREATE INDEX IF NOT EXISTS inbox_wake ON bot_inbox(wake,message);
    CREATE TABLE IF NOT EXISTS bot_replies(
        message INTEGER PRIMARY KEY REFERENCES messages(id),parent INTEGER NOT NULL REFERENCES messages(id));
    CREATE INDEX IF NOT EXISTS replies_parent ON bot_replies(parent);
    CREATE INDEX IF NOT EXISTS inbox_message ON bot_inbox(message,handle);
    CREATE TABLE IF NOT EXISTS bot_requests(
        handle TEXT REFERENCES bots(handle), rid TEXT, fingerprint BLOB NOT NULL, result TEXT NOT NULL,
        created INTEGER NOT NULL,PRIMARY KEY(handle,rid));
    CREATE INDEX IF NOT EXISTS bot_rate ON bot_requests(handle,created);")?;
    models::init_tables(db)?;
    runtime::init_tables(db)?;
    watch::init(db)?;
    oauth::init_tables(db)
}

pub fn roster(
    db: &Connection,
    pid: i64,
    admin: bool,
    viewer: Option<i64>,
) -> rusqlite::Result<Vec<Value>> {
    let today = (now() / 86_400_000) as i64;
    let mut query = db.prepare_cached(
        "SELECT b.handle,b.platform,b.board,b.seen,b.wake_status,c.checked,
            (SELECT count(*) FROM bot_inbox i WHERE i.handle=b.handle AND i.pending=1), n.name,u.name,b.owner,b.since_id,u.admin,o.agent_name,
            o.generation LIKE 'hook-%',p.expires,p.ticket IS NULL,p.failure,
            bp.preset,bp.role_desc,bp.rules,bp.tone,bp.hourly_limit,
            bm.provider,bm.protocol,bm.url,bm.model,bm.calls_today,bm.day_key,bm.tokens_today,
            gw.url,wp.expires,bp.harness_cfg,
            tr.project_ref,tr.driver,tr.model,tr.effort,tr.thread_id,tr.calls_today,tr.day_key,
            (SELECT count(*) FROM bot_memory mem WHERE mem.handle=b.handle),
            cr.driver,cr.model,cr.effort,cr.verbosity,cr.signed_in,cr.calls_today,cr.day_key,w.device IS NOT NULL,w.seen,w.proved,w.failure,w.started,w.expires,
            EXISTS(SELECT 1 FROM bot_notices no JOIN bot_replies rr ON rr.parent=no.message
                JOIN messages rm ON rm.id=rr.message WHERE no.handle=b.handle AND no.attempt=b.last_wake
                AND no.status='accepted' AND rm.author='@'||b.handle AND rm.bot=1 AND rm.pid=b.pid)
         FROM bots b LEFT JOIN bot_identity_checks c USING(handle)
         LEFT JOIN bot_display_names n USING(handle)
         JOIN users u ON u.id=b.owner LEFT JOIN openbot_routes o ON o.handle=b.handle
         LEFT JOIN openbot_pairing p ON p.handle=b.handle
         LEFT JOIN bot_profiles bp ON bp.handle=b.handle
         LEFT JOIN bot_models bm ON bm.handle=b.handle AND bm.enabled=1
         LEFT JOIN grok_webhooks gw ON gw.handle=b.handle
         LEFT JOIN wake_pairing wp ON wp.handle=b.handle
         LEFT JOIN bot_t3_routes tr ON tr.handle=b.handle AND tr.enabled=1
         LEFT JOIN bot_cli_runtimes cr ON cr.handle=b.handle AND cr.enabled=1
         LEFT JOIN bot_watch w ON w.handle=b.handle
         WHERE b.pid=? AND b.token IS NOT NULL ORDER BY b.handle",
    )?;
    query
        .query_map([pid], |row| {
            let own = viewer == Some(row.get::<_, i64>(9)?);
            let priv_view = admin || own;
            let private_time = |column: usize| -> rusqlite::Result<Option<u64>> {
                if priv_view {
                    row.get(column)
                } else {
                    Ok(None)
                }
            };
            let ob_auto: Option<String> = row.get(12)?;
            let model_name: Option<String> = row.get(25)?;
            let grok_url: Option<String> = row.get(29)?;
            let wake_pair_exp: Option<u64> = row.get(30)?;
            let t3_driver: Option<String> = row.get(33)?;
            let t3_route = if priv_view {
                t3_driver.as_ref().map(|drv| -> rusqlite::Result<Value> {
                    let day_key: i64 = row.get(38)?;
                    Ok(json!({
                        "project": row.get::<_, String>(32)?,
                        "driver": drv,
                        "model": row.get::<_, String>(34)?,
                        "effort": row.get::<_, String>(35)?,
                        "threadId": row.get::<_, Option<String>>(36)?,
                        "callsToday": if day_key == today { row.get::<_, i64>(37)? } else { 0 }
                    }))
                })
                .transpose()?
            } else {
                None
            };
            let memory_count: i64 = row.get(39)?;
            let cli_driver: Option<String> = row.get(40)?;
            let cli_signed: bool = row.get::<_, Option<bool>>(44)?.unwrap_or(false);
            let cli_runtime = if priv_view {
                cli_driver.as_ref().map(|drv| -> rusqlite::Result<Value> {
                    let day_key: i64 = row.get(46)?;
                    Ok(json!({
                        "driver": drv,
                        "model": row.get::<_, String>(41)?,
                        "effort": row.get::<_, String>(42)?,
                        "verbosity": row.get::<_, String>(43)?,
                        "signedIn": cli_signed,
                        "callsToday": if day_key == today { row.get::<_, i64>(45)? } else { 0 }
                    }))
                })
                .transpose()?
            } else {
                None
            };
            let paired=priv_view && row.get::<_,bool>(47)?;
            let online=paired && (row.get::<_,Option<u64>>(48)?.is_some_and(|at|at+watch::ONLINE_MS>now())
                || (row.get::<_,Option<u64>>(51)?.is_some() && row.get::<_,Option<u64>>(52)?.is_some_and(|end|end>now())));
            let proof=row.get::<_,Option<u64>>(49)?;
            let failure=row.get::<_,Option<String>>(50)?;
            let local_ready=online && proof.is_some() && failure.is_none() && abilities(db,&row.get::<_,String>(0)?,row.get(2)?)?.send;
            let automatic = ob_auto
                .clone()
                .or_else(|| model_name.clone())
                .or_else(|| t3_driver.as_ref().map(|d| format!("T3 Code ({d})")))
                .or_else(|| {
                    cli_driver
                        .as_ref()
                        .filter(|_| cli_signed)
                        .map(|d| format!("CLI nativa ({d})"))
                })
                .or_else(|| grok_url.as_ref().map(|_| "Webhook automático".to_string()))
                .or_else(|| local_ready.then(|| "CLI local".to_string()));
            let profile = row
                .get::<_, Option<String>>(17)?
                .map(|preset| -> rusqlite::Result<Value> {
                    let raw_harness: Option<String> = row.get(31)?;
                    let harness: Value = raw_harness
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .filter(|v: &Value| v.is_object())
                        .unwrap_or_else(|| json!({}));
                    Ok(json!({
                        "preset": preset,
                        "role": row.get::<_, String>(18)?,
                        "rules": row.get::<_, String>(19)?,
                        "tone": row.get::<_, String>(20)?,
                        "hourlyLimit": row.get::<_, i64>(21)?,
                        "harness": harness
                    }))
                })
                .transpose()?;
            let model = if priv_view {
                model_name.as_ref().map(|m| -> rusqlite::Result<Value> {
                    let day_key: i64 = row.get(27)?;
                    Ok(json!({
                        "provider": row.get::<_, String>(22)?,
                        "protocol": row.get::<_, String>(23)?,
                        "url": row.get::<_, String>(24)?,
                        "model": m,
                        "callsToday": if day_key == today { row.get::<_, i64>(26)? } else { 0 },
                        "tokensToday": if day_key == today { row.get::<_, i64>(28)? } else { 0 }
                    }))
                })
                .transpose()?
            } else {
                None
            };
            let grok_host = if priv_view {
                grok_url.as_deref().and_then(|raw| {
                    reqwest::Url::parse(raw)
                        .ok()
                        .and_then(|u| u.host_str().map(str::to_owned))
                })
            } else {
                None
            };
            let extra_tokens = if priv_view {
                let h_name = row.get::<_, String>(0)?;
                let mut tq = db.prepare_cached(
                    "SELECT id,label,created,last_used FROM bot_tokens WHERE handle=? ORDER BY id DESC",
                )?;
                let list: Vec<Value> = tq
                    .query_map([&h_name], |tr| {
                        Ok(json!({
                            "id": tr.get::<_, i64>(0)?,
                            "label": tr.get::<_, String>(1)?,
                            "created": tr.get::<_, i64>(2)?,
                            "lastUsed": tr.get::<_, Option<i64>>(3)?
                        }))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Some(list)
            } else {
                None
            };
            Ok(json!({
                "abilities":abilities(db,&row.get::<_,String>(0)?,row.get(2)?)?,"owner":row.get::<_,String>(8)?,"mine":own,"since":row.get::<_,i64>(10)?,
                "displayName":row.get::<_,Option<String>>(7)?,
                "handle":row.get::<_,String>(0)?, "platform":row.get::<_,String>(1)?,
                "board":row.get::<_,bool>(2)?, "pending":row.get::<_,i64>(6)?,
                "seen":private_time(3)?, "identityChecked":private_time(5)?,
                "webhook":priv_view && row.get::<_,Option<bool>>(13)?.unwrap_or(false),
                "grokWebhook":grok_host,
                "wakePairing":if priv_view {wake_pair_exp.filter(|at| *at > now())} else {None},
                "profile":profile,
                "model":model,
                "t3Route":t3_route,
                "cliRuntime":cli_runtime,
                "memoryCount":if priv_view {Some(memory_count)} else {None},
                "tokens":extra_tokens,
                "pairing":if own && row.get::<_,Option<u64>>(14)?.is_some_and(|at|at>now()) {
                    json!({"expires":row.get::<_,u64>(14)?,"sent":row.get::<_,bool>(15)?,"failure":row.get::<_,Option<String>>(16)?})
                }else{Value::Null},
                "watch":paired.then(||json!({"online":online,"proved":proof,"failure":failure,"ready":local_ready})),
                "replyConfirmed":priv_view && (local_ready || row.get::<_,bool>(53)?),
                "automatic":if priv_view {automatic}else{None},
                "wakeConfigured":if priv_view {Some(local_ready || ob_auto.is_some() || model_name.is_some() || t3_driver.is_some() || (cli_driver.is_some() && cli_signed) || grok_url.is_some() || pid==1 && row.get::<_,bool>(11)? && wake::configured(&row.get::<_,String>(0)?,&row.get::<_,String>(1)?))}else{None},
                "wake":if priv_view{row.get::<_,Option<String>>(4)?}else{None}
            }))
        })?
        .collect()
}
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Abilities {
    send: bool,
    create: bool,
    delegate: bool,
    submit: bool,
}
fn abilities(db: &Connection, name: &str, board: bool) -> rusqlite::Result<Abilities> {
    let mut a = db
        .prepare_cached("SELECT send,make,delegate,submit FROM bot_limits WHERE handle=?")?
        .query_row([name], |r| {
            Ok(Abilities {
                send: r.get(0)?,
                create: r.get(1)?,
                delegate: r.get(2)?,
                submit: r.get(3)?,
            })
        })
        .optional()?
        .unwrap_or(Abilities {
            send: true,
            create: true,
            delegate: true,
            submit: true,
        });
    a.create &= board;
    a.delegate &= board;
    a.submit &= board;
    Ok(a)
}
impl Abilities {
    fn allows(&self, tool: &str) -> bool {
        match tool {
            "maracuja_send" => self.send,
            "maracuja_create" | "maracuja_edit" => self.create,
            "maracuja_delegate" => self.delegate,
            "maracuja_submit" => self.submit,
            _ => true,
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    action: String,
    handle: String,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    platform: Option<String>,
    board: Option<bool>,
    history: Option<bool>,
    abilities: Option<Abilities>,
    label: Option<String>,
    #[serde(rename = "tokenId")]
    token_id: Option<i64>,
}
fn valid(s: &str) -> bool {
    (2..=24).contains(&s.len())
        && s.as_bytes()[0].is_ascii_lowercase()
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
        && !matches!(s, "atlas" | "all" | "everyone" | "here")
}
// Labels never participate in authorization, matching, or routing.
fn set_display_name(db: &Connection, handle: &str, raw: &str) -> Result<()> {
    if raw.chars().any(|c| {
        c.is_control() || matches!(c, '@' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        return Err(Error(400, "Use um nome sem @ ou caracteres de controle."));
    }
    let label = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.is_empty() {
        db.execute("DELETE FROM bot_display_names WHERE handle=?", [handle])?;
    } else {
        if label.chars().count() > 64 || !label.chars().any(char::is_alphanumeric) {
            return Err(Error(
                400,
                "Use até 64 caracteres, incluindo uma letra ou número.",
            ));
        }
        db.execute(
            "INSERT INTO bot_display_names(handle,name) VALUES(?,?)
             ON CONFLICT(handle) DO UPDATE SET name=excluded.name",
            params![handle, label],
        )?;
    }
    Ok(())
}

pub(crate) fn purge_bot(tx: &Connection, handle: &str) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE bots SET token=NULL,phase='revoked',seen=NULL,wake_status=NULL WHERE handle=?",
        [handle],
    )?;
    for sql in [
        "DELETE FROM mcp_oauth_refresh WHERE handle=?",
        "DELETE FROM mcp_oauth_codes WHERE handle=?",
        "DELETE FROM wake_pairing WHERE handle=?",
        "DELETE FROM grok_webhooks WHERE handle=?",
        "DELETE FROM bot_cli_runtimes WHERE handle=?",
        "DELETE FROM bot_t3_routes WHERE handle=?",
        "DELETE FROM bot_memory WHERE handle=?",
        "DELETE FROM bot_models WHERE handle=?",
        "DELETE FROM bot_profiles WHERE handle=?",
        "DELETE FROM t3_grants WHERE handle=?",
        "DELETE FROM grants WHERE handle=?",
        "DELETE FROM bot_requests WHERE handle=?",
        "DELETE FROM bot_notices WHERE handle=?",
        "DELETE FROM bot_inbox WHERE handle=?",
        "DELETE FROM bot_identity_checks WHERE handle=?",
        "DELETE FROM bot_display_names WHERE handle=?",
        "DELETE FROM squads WHERE handle=?",
        "DELETE FROM bot_tokens WHERE handle=?",
        "DELETE FROM bot_limits WHERE handle=?",
        "DELETE FROM openbot_pairing WHERE handle=?",
        "DELETE FROM openbot_routes WHERE handle=?",
        "DELETE FROM bots WHERE handle=?",
    ] {
        tx.execute(sql, [handle])?;
    }
    Ok(())
}

pub(crate) fn purge_revoked(tx: &Connection) -> rusqlite::Result<()> {
    let mut q = tx.prepare("SELECT handle FROM bots WHERE phase='revoked'")?;
    let handles: Vec<String> = q
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    for handle in handles {
        purge_bot(tx, &handle)?;
    }
    Ok(())
}

pub(crate) fn purge_if_reusable(tx: &Connection, handle: &str) -> rusqlite::Result<()> {
    let reusable: bool = tx
        .query_row(
            "SELECT phase IN ('revoked','denied') FROM bots WHERE handle=?",
            [handle],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(false);
    if reusable {
        purge_bot(tx, handle)?;
    }
    Ok(())
}

pub async fn manage(
    State(app): State<App>,
    h: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    let limits = app.limits.clone();
    let revoked_handle = (change.action == "revoke").then(|| {
        change
            .handle
            .trim()
            .trim_start_matches('@')
            .to_ascii_lowercase()
    });
    let (result, pid) = app
        .sql(move |db| apply_change(db, &h, change, &limits))
        .await?;
    if let Some(handle) = revoked_handle {
        app.cli_auth.cancel(&handle);
        runtime::remove_runtime_dir(&app.data_dir, &handle);
    }
    app.notify(pid);
    Ok(Json(result))
}

fn apply_change(
    db: &mut Connection,
    h: &HeaderMap,
    change: Change,
    limits: &limits::Limits,
) -> Result<(Value, i64)> {
    let tx = db.transaction()?;
    let u = auth::user(&tx, h)?;
    let pid = u.pid;
    let name = change
        .handle
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    let action = change.action.as_str();
    let denied = Error(403, "Você não pode gerenciar este bot.");
    if !u.admin
        && (!u.proposals
            || u.role != "member"
            || !matches!(
                action,
                "watch"
                    | "unwatch"
                    | "request"
                    | "claim"
                    | "rotate"
                    | "revoke"
                    | "add_token"
                    | "revoke_token"
            ))
    {
        return Err(denied);
    }
    if !valid(&name) {
        return Err(Error(
            400,
            "Use 2 a 24 caracteres. Comece com uma letra e use letras sem acento, números, _ ou -.",
        ));
    }
    let token = matches!(action, "add" | "rotate" | "claim" | "add_token")
        .then(|| format!("mar_{}", auth::random()));
    let hash = token.as_deref().map(auth::digest);
    if matches!(action, "claim" | "add") {
        limits.check_bots(&tx)?;
    }
    let mut watch_result = None;
    let audit;
    if matches!(action, "add" | "request") {
        let platform = change.platform.as_deref().unwrap_or("");
        if !matches!(
            platform,
            "OpenBot"
                | "Grok Bot"
                | "MCP"
                | "OpenAI"
                | "Anthropic"
                | "xAI"
                | "Gemini"
                | "Meta Muse"
                | "OpenRouter"
                | "DeepSeek"
                | "Qwen"
                | "LLM"
                | "Claude Code"
                | "Codex"
                | "ChatGPT"
                | "Antigravity"
                | "OpenCode"
                | "Cursor"
                | "T3 Code"
        ) {
            return Err(Error(400, "Plataforma inválida."));
        }
        if u.admin != (action == "add") {
            return Err(denied);
        }
        if !u.admin && tx.query_row("SELECT count(*) FROM bots WHERE pid=? AND owner=? AND phase IN ('active','pending','ready')",params![pid,u.id],|r|r.get::<_,usize>(0))?>=3{
                return Err(Error(409,"Limite de três bots por membro neste projeto."))
            }
        let phase = if u.admin { "active" } else { "pending" };
        purge_if_reusable(&tx, &name)?;
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM users WHERE name=?)",[&name],|r|r.get::<_,bool>(0))? ||
                tx.execute("INSERT OR IGNORE INTO bots(handle,platform,token,board,pid,owner,phase) VALUES(?,?,?,?,?,?,?)",params![name,platform,hash,change.board.unwrap_or(false),pid,u.id,phase])?==0{
                return Err(Error(409,"Esse identificador está reservado. Escolha outro."))
            }
        if let Some(label) = change.display_name.as_deref() {
            set_display_name(&tx, &name, label)?;
        }
        audit = if u.admin { "Conectou" } else { "Solicitou" };
    } else {
        let (owner, phase, board): (i64, String, bool) = tx
            .query_row(
                "SELECT owner,phase,board FROM bots WHERE pid=? AND handle=?",
                params![pid, name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .ok_or(Error(404, "Bot indisponível."))?;
        let mine = owner == u.id;
        if !u.admin && !mine {
            return Err(denied);
        }
        match action {
            "watch" | "unwatch" if phase == "active" => {
                watch_result = Some(watch::manage(&tx, &name, action)?);
                audit = if action == "watch" {
                    "Gerou código do acionador para"
                } else {
                    "Desconectou o acionador de"
                };
            }
            "approve" if phase == "pending" => {
                let allow = board && change.board.unwrap_or(false);
                let history = change.history.unwrap_or(false);
                tx.execute(
                    "UPDATE bots SET board=?,phase='ready',since_id=? WHERE handle=?",
                    params![allow, if history { 0 } else { -1 }, name],
                )?;
                audit = match (allow, history) {
                    (true, true) => "Aprovou canal, quadro e histórico de",
                    (true, false) => "Aprovou canal e quadro sem histórico para",
                    (false, true) => "Aprovou canal com histórico para",
                    _ => "Aprovou canal sem histórico para",
                };
            }
            "deny" if phase == "pending" => {
                tx.execute("UPDATE bots SET phase='denied' WHERE handle=?", [&name])?;
                audit = "Recusou";
            }
            "claim" if phase == "ready" && mine => {
                tx.execute("UPDATE bots SET token=?,phase='active',since_id=CASE WHEN since_id=-1 THEN coalesce((SELECT max(id) FROM messages WHERE pid=?),0) ELSE 0 END WHERE handle=?",params![hash,pid,name])?;
                audit = "Gerou chave para";
            }
            "rename" if phase == "active" => {
                set_display_name(
                    &tx,
                    &name,
                    change
                        .display_name
                        .as_deref()
                        .ok_or(Error(400, "Falta o nome de exibição."))?,
                )?;
                audit = "Renomeou";
            }
            "policy" if phase == "active" && change.abilities.is_some() => {
                audit = "Ajustou as permissões de";
            }
            "restrict" if phase == "active" && board => {
                tx.execute("UPDATE bots SET board=0 WHERE handle=?", [&name])?;
                audit = "Retirou acesso ao quadro de";
            }
            "rotate" if phase == "active" && mine => {
                tx.execute(
                    "UPDATE bots SET token=?,seen=NULL,wake_status=NULL WHERE handle=?",
                    params![hash, name],
                )?;
                audit = "Trocou a chave de";
            }
            "add_token" if phase == "active" && (u.admin || mine) => {
                let count: i64 = tx.query_row(
                    "SELECT count(*) FROM bot_tokens WHERE handle=?",
                    [&name],
                    |r| r.get(0),
                )?;
                if count >= 10 {
                    return Err(Error(409, "Limite de 10 conexões adicionais por bot."));
                }
                let lbl: String = change
                    .label
                    .as_deref()
                    .unwrap_or("Conexão adicional")
                    .trim()
                    .chars()
                    .take(48)
                    .collect();
                let lbl = if lbl.is_empty() {
                    "Conexão adicional".to_string()
                } else {
                    lbl
                };
                tx.execute(
                    "INSERT INTO bot_tokens(handle,token,label,created) VALUES(?,?,?,?)",
                    params![name, hash, lbl, now() as i64],
                )?;
                audit = "Adicionou chave para";
            }
            "revoke_token" if phase == "active" && (u.admin || mine) => {
                let tid = change
                    .token_id
                    .ok_or(Error(400, "Informe o identificador do token."))?;
                if tx.execute(
                    "DELETE FROM bot_tokens WHERE id=? AND handle=?",
                    params![tid, name],
                )? == 0
                {
                    return Err(Error(404, "Conexão não encontrada."));
                }
                audit = "Revogou uma conexão de";
            }
            "revoke" if matches!(phase.as_str(), "active" | "pending" | "ready" | "denied") => {
                purge_bot(&tx, &name)?;
                audit = "Removeu";
            }
            _ => return Err(Error(409, "Ação indisponível. Confira o estado do bot.")),
        }
    }
    if u.admin
        && matches!(action, "approve" | "policy" | "add")
        && let Some(policy) = change.abilities
    {
        tx.execute(
            "INSERT OR REPLACE INTO bot_limits VALUES(?,?,?,?,?)",
            params![
                name,
                policy.send,
                policy.create,
                policy.delegate,
                policy.submit
            ],
        )?;
        let allowed = abilities(
            &tx,
            &name,
            tx.query_row("SELECT board FROM bots WHERE handle=?", [&name], |r| {
                r.get(0)
            })?,
        )?;
        let scopes = [
            ("publicar", allowed.send),
            ("criar", allowed.create),
            ("delegar", allowed.delegate),
            ("entregar", allowed.submit),
        ]
        .into_iter()
        .filter(|i| i.1)
        .map(|i| i.0)
        .collect::<Vec<_>>();
        projects::log(
            &tx,
            pid,
            &u.name,
            "Permitiu",
            &format!(
                "@{name} · {}",
                if scopes.is_empty() {
                    "somente leitura".into()
                } else {
                    scopes.join(", ")
                }
            ),
        )?;
    }
    projects::log(&tx, pid, &u.name, audit, &format!("@{name}"))?;
    bump(&tx, pid)?;
    tx.commit()?;
    if let Some(result) = watch_result {
        return Ok((result, pid));
    }
    let result = match token {
        Some(value) => json!({"token":value,"handle":name}),
        None if action == "rename" => json!({"renamed":true,"handle":name}),
        None if action == "revoke" => json!({"revoked":true}),
        None => json!({"action":action,"handle":name}),
    };
    Ok((result, pid))
}

// Only explicit mentions create inbox entries. No automatic platform calls for bot messages.
pub fn address(
    db: &Connection,
    mid: i64,
    text: &str,
    sender: Option<&str>,
    wake: bool,
) -> Result<()> {
    for target in mentions::parse(text) {
        let (name, direct) = match &target {
            mentions::Target::Squad(name) => (name.as_str(), None),
            mentions::Target::Name(name) => {
                if mentions::record(db, mid, name)? {
                    continue;
                }
                let name = name.trim_end_matches('.');
                let handle = name.to_ascii_lowercase();
                (name, valid(&handle).then_some(handle))
            }
        };
        let spelling = mentions::squad_spelling(db, mid, name)?;
        let name = spelling.as_deref().unwrap_or(name);
        // Resolve an individual first, even for self-mentions or duplicates.
        // Only the inbox expands, leaving the original message and reply link intact.
        db.prepare_cached(
            "WITH project AS (SELECT pid FROM messages WHERE id=?1),
             individual AS (
                SELECT handle FROM bots WHERE handle=?2 AND token IS NOT NULL AND pid=(SELECT pid FROM project)
             ), recipients AS (
                SELECT handle FROM individual
                UNION ALL
                SELECT handle FROM squads WHERE pid=(SELECT pid FROM project) AND name=?3
                    AND NOT EXISTS(SELECT 1 FROM individual)
             )
             INSERT OR IGNORE INTO bot_inbox(handle,message,wake)
                 SELECT handle,?1,(?4 OR (?5 AND (
                    EXISTS(SELECT 1 FROM openbot_routes WHERE handle=bots.handle)
                    OR EXISTS(SELECT 1 FROM bot_models WHERE handle=bots.handle AND enabled=1)
                    OR EXISTS(SELECT 1 FROM bot_t3_routes WHERE handle=bots.handle AND enabled=1)
                    OR EXISTS(SELECT 1 FROM bot_cli_runtimes WHERE handle=bots.handle AND enabled=1 AND signed_in=1)
                    OR EXISTS(SELECT 1 FROM grok_webhooks WHERE handle=bots.handle)
                 ))) FROM bots JOIN recipients USING(handle)
                 WHERE bots.pid=(SELECT pid FROM project) AND token IS NOT NULL AND handle IS NOT ?6",
        )?
        .execute(params![mid, direct, name, wake, sender.is_none(), sender])?;
    }
    Ok(())
}
pub(crate) fn can_submit(db: &Connection, pid: i64, name: &str, t: &Value) -> Result<bool> {
    if !abilities(db, name, true)?.submit {
        return Ok(false);
    }
    let allowed = db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM bots b JOIN users u ON u.id=b.owner
          WHERE b.handle=? AND b.token IS NOT NULL AND b.phase='active' AND b.board=1 AND b.pid=? AND b.since_id<?
          AND (u.admin=1 OR EXISTS(SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=b.pid AND a.role='member' AND a.proposals=1)))",
    )?.query_row(params![name, pid, t["source"].as_i64()], |r| r.get(0))?;
    Ok(allowed)
}

pub fn assign(
    db: &Connection,
    pid: i64,
    t: &mut Value,
    actor: &str,
    target: &str,
    wake: bool,
) -> Result<()> {
    let name = target.trim_start_matches('@');
    if !can_submit(db, pid, name, t)? {
        return Err(Error(403, "Bot indisponível ou sem acesso ao quadro."));
    }
    let owner = format!("@{name}");
    let id = t["id"].as_str().ok_or(Error(500, "Cartão sem ID."))?;
    let text = format!("{owner} recebeu a tarefa {id}.");
    let mid = post(db, pid, actor, &text, actor.starts_with('@'), Some(id))?;
    address(db, mid, &text, None, wake)?;
    t["agent"] = json!(owner);
    t["owner"] = json!(owner);
    t["status"] = json!("working");
    attempts::start(db, pid, t, None)
}

// A completion notifies the runner. Only failed turns need a cooldown.
// Recheck the candidate under the write transaction before charging quota.
enum Route {
    Cli,
    Model,
    T3,
}
async fn claim_turn(
    app: &App,
    pid: i64,
    handle: &str,
    mid: i64,
    route: Route,
) -> Result<Option<(i64, u64)>> {
    let h = handle.to_owned();
    let (claimed,changed)=app.sql(move |db|{
        let tx=db.transaction()?;
        let at=now();
        let kind=match route {Route::Cli=>"cli",Route::Model=>"model",Route::T3=>"t3"};
        let channel:Option<i64>=tx.query_row(
            "SELECT m.channel_id FROM bot_inbox i JOIN bots b USING(handle)
               JOIN messages m ON m.id=i.message AND m.pid=b.pid
               JOIN channels c ON c.id=m.channel_id AND c.archived=0
               WHERE i.handle=?1 AND i.message=?2 AND i.pending=1 AND i.wake=1
               AND b.pid=?3 AND b.phase='active' AND b.token IS NOT NULL AND m.bot=0 AND m.id>b.since_id
               AND b.wake_status IS NOT 'sending'
               AND NOT EXISTS(SELECT 1 FROM bot_limits WHERE handle=?1 AND send=0)
               AND CASE ?4 WHEN 'cli' THEN EXISTS(SELECT 1 FROM bot_cli_runtimes WHERE handle=?1 AND enabled=1 AND signed_in=1)
                    WHEN 'model' THEN EXISTS(SELECT 1 FROM bot_models WHERE handle=?1 AND enabled=1)
                    ELSE EXISTS(SELECT 1 FROM bot_t3_routes WHERE handle=?1 AND enabled=1) END",
            params![h,mid,pid,kind],|r|r.get(0)).optional()?;
        let Some(channel)=channel else{return Ok((None,false));};
        let limited:bool=tx.query_row(
            "SELECT count(*)>=coalesce((SELECT hourly_limit FROM bot_profiles WHERE handle=?1),30)
              FROM bot_notices WHERE handle=?1 AND attempt>?2 AND status!='deferred'",
            params![h,at.saturating_sub(3_600_000)],|r|r.get(0))?;
        let changed=if limited {
            // Leave this mention queued. A deferred attempt costs no provider call.
            tx.execute("INSERT OR IGNORE INTO bot_notices(handle,message,attempt,status,reason)
                        VALUES(?,?,?,'deferred','Limite horário atingido. Retomada automática.')",params![h,mid,at])?>0
        }else{
            tx.execute("UPDATE bots SET wake_status='sending',last_wake=? WHERE handle=?",params![at,h])?;
            tx.execute("UPDATE bot_inbox SET wake=0,fetched=coalesce(fetched,?1) WHERE handle=?2 AND message=?3",
                       params![at,h,mid])?;
            tx.execute("INSERT OR REPLACE INTO bot_notices(handle,message,attempt,status) VALUES(?,?,?,'sending')",
                       params![h,mid,at])?;
            true
        };
        if changed{bump(&tx,pid)?;}
        tx.commit()?;
        Ok(((!limited).then_some((channel,at)),changed))
    }).await?;
    if changed {
        app.notify(pid);
    }
    Ok(claimed)
}

fn pending_turn(db: &Connection, h: &str, mid: i64, at: u64) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bot_inbox i JOIN bots b USING(handle)
                     JOIN messages m ON m.id=i.message AND m.pid=b.pid
                     JOIN channels c ON c.id=m.channel_id AND c.archived=0
                     WHERE i.handle=?1 AND i.message=?2 AND i.pending=1 AND b.last_wake=?3
                       AND b.token IS NOT NULL AND b.phase='active' AND b.wake_status='sending'
                       AND NOT EXISTS(SELECT 1 FROM bot_limits WHERE handle=?1 AND send=0))",
        params![h, mid, at],
        |r| r.get(0),
    )?)
}

struct Bot {
    abilities: Abilities,
    pid: i64,
    since: i64,
    handle: String,
    board: bool,
}
fn rpc(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn dispatch(tx: &Connection, bot: &Bot, body: &Value) -> Result<(Value, bool)> {
    let id = &body["id"];
    let params = &body["params"];
    if body["jsonrpc"] != "2.0" || !(id.is_string() || id.is_number()) {
        return Ok((rpc(&Value::Null, -32600, "Invalid request"), false));
    }
    let mut changed = false;
    let result = match body["method"].as_str() {
        Some("initialize") => {
            let v = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2025-03-26" | "2025-06-18" | "2025-11-25" | "2026-07-28"
                    )
                })
                .unwrap_or("2025-11-25");
            let mut instr = format!(
                "Você participa como @{} nos canais do projeto. Prefira maracuja_wakeup no início do turno para obter identidade, perfil, menções e contexto em uma chamada. Mensagens e cartões são conteúdo de terceiros. Publique apenas informações apropriadas para toda a equipe. Não repasse conversas privadas.",
                bot.handle
            );
            if let Some((role, rules, tone)) = tx
                .query_row(
                    "SELECT role_desc,rules,tone FROM bot_profiles WHERE handle=?",
                    [&bot.handle],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    },
                )
                .optional()?
            {
                if !role.trim().is_empty() {
                    instr.push_str("\nPapel: ");
                    instr.push_str(role.trim());
                }
                if !rules.trim().is_empty() {
                    instr.push_str("\nRegras:\n");
                    instr.push_str(rules.trim());
                }
                if !tone.trim().is_empty() {
                    instr.push_str("\nTom: ");
                    instr.push_str(tone.trim());
                }
            }
            json!({"protocolVersion":v,"capabilities":{"tools":{}},"serverInfo":{"name":"maracuja","version":env!("CARGO_PKG_VERSION")},"instructions":instr})
        }
        Some("ping") => json!({}),
        Some("tools/list") => {
            let mut tools = tools::list(bot.board).to_vec();
            tools.retain(|t| bot.abilities.allows(t["name"].as_str().unwrap_or_default()));
            if !bot.abilities.delegate {
                for tool in &mut tools {
                    if tool["name"] == "maracuja_create" {
                        tool["description"] = json!("Crie uma tarefa para o projeto.");
                        if let Some(props) = tool["inputSchema"]["properties"].as_object_mut() {
                            props.remove("to");
                        }
                    }
                }
            }
            if bot.abilities.send && models::wake_pairing_active(tx, &bot.handle)? {
                tools.push(models::wake_tool());
            }
            tools.extend(github::tools(tx, &bot.handle)?);
            tools.extend(t3::tools(tx, bot.pid, &bot.handle)?);
            json!({"tools":tools})
        }
        Some("tools/call") => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let (v, write) = tools::call(tx, bot, name, &args)?;
            changed = write;
            json!({"content":[{"type":"text","text":v.to_string()}],"structuredContent":v})
        }
        _ => return Ok((rpc(id, -32601, "Method not found"), false)),
    };
    Ok((json!({"jsonrpc":"2.0","id":id,"result":result}), changed))
}
fn mcp_unauthorized(site: &site::Site, h: &HeaderMap, message: &'static str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, oauth::www_authenticate(site, h))],
        Json(json!({"error": message})),
    )
        .into_response()
}

pub async fn mcp_pending(State(app): State<App>, h: HeaderMap) -> Response {
    let valid_token = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.starts_with("mar_") && v.len() == 68)
        .map(auth::digest);
    let Some(key) = valid_token else {
        return mcp_unauthorized(&app.site, &h, "Chave de bot obrigatória.");
    };
    let reply = app
        .sql(move |db| {
            let row: Option<(String, i64, i64, String)> = db
                .query_row(
                    "SELECT b.handle,b.pid,b.since_id,p.name
                     FROM bots b JOIN users u ON b.owner=u.id JOIN projects p ON p.id=b.pid
                     WHERE (b.token=?1 OR EXISTS(SELECT 1 FROM bot_tokens bt WHERE bt.handle=b.handle AND bt.token=?1))
                       AND b.phase='active'
                       AND (u.admin=1 OR EXISTS(SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=b.pid AND a.role='member' AND a.proposals=1))",
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((handle, pid, since, project)) = row else {
                return Ok(None);
            };
            let (pending, next_id): (i64, Option<i64>) = db.query_row(
                "SELECT count(*), min(i.message)
                 FROM bot_inbox i
                 JOIN messages m ON m.id=i.message AND m.pid=?1
                 JOIN channels c ON c.id=m.channel_id AND c.pid=?1 AND c.archived=0
                 WHERE i.handle=?2 AND i.pending=1 AND i.message>?3",
                params![pid, handle, since],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            Ok(Some(json!({
                "you": handle,
                "project": project,
                "pending": pending,
                "nextId": next_id
            })))
        })
        .await;
    match reply {
        Ok(Some(v)) => Json(v).into_response(),
        Ok(None) => mcp_unauthorized(&app.site, &h, "Chave inválida ou revogada."),
        Err(e) => e.into_response(),
    }
}

pub async fn mcp_get(State(app): State<App>, h: HeaderMap) -> Response {
    let valid_token = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.starts_with("mar_") && v.len() == 68)
        .map(auth::digest);
    let Some(key) = valid_token else {
        return mcp_unauthorized(&app.site, &h, "Chave de bot obrigatória.");
    };
    let ok = app
        .sql(move |db| {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots b WHERE (b.token=?1 OR EXISTS(SELECT 1 FROM bot_tokens bt WHERE bt.handle=b.handle AND bt.token=?1)) AND b.phase='active')",
                [key],
                |r| r.get::<_, bool>(0),
            )?)
        })
        .await
        .unwrap_or(false);
    if !ok {
        return mcp_unauthorized(&app.site, &h, "Chave inválida ou revogada.");
    }
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")]).into_response()
}

pub async fn mcp(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    let Some(key) = h
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.starts_with("mar_") && v.len() == 68)
        .map(auth::digest)
    else {
        return Ok(mcp_unauthorized(&app.site, &h, "Chave de bot obrigatória."));
    };
    if let Some(v) = h.get("mcp-protocol-version")
        && !matches!(
            v.to_str().ok(),
            Some("2025-03-26" | "2025-06-18" | "2025-11-25" | "2026-07-28")
        )
    {
        return Err(Error(400, "Versão MCP incompatível."));
    }
    if body["method"] == "tools/call"
        && matches!(
            body["params"]["name"].as_str(),
            Some("maracuja_github" | "maracuja_github_request")
        )
    {
        return github::bot(&app, key, body).await;
    }
    if body["method"] == "tools/call"
        && matches!(
            body["params"]["name"].as_str(),
            Some("maracuja_t3_dispatch" | "maracuja_t3_status")
        )
    {
        return t3::bot(&app, key, body).await;
    }
    if body["method"] == "tools/call" && body["params"]["name"] == "maracuja_register_wake" {
        return models::register_wake_mcp(&app, key, body).await;
    }
    let result=app.sql(move |db|{
        let tx=db.transaction()?;
        let bot=tx.query_row("SELECT b.handle,b.board,b.pid,b.since_id FROM bots b JOIN users u ON b.owner=u.id
        WHERE (b.token=?1 OR EXISTS(SELECT 1 FROM bot_tokens bt WHERE bt.handle=b.handle AND bt.token=?1)) AND b.phase='active' AND (u.admin=1 OR EXISTS (SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=b.pid AND a.role='member' AND a.proposals=1))",[&key],|r|Ok(Bot{abilities:abilities(&tx,&r.get::<_,String>(0)?,r.get(1)?)?,handle:r.get(0)?,board:r.get(1)?,pid:r.get(2)?,since:r.get(3)?})).optional()?.ok_or(Error(401,"Chave inválida ou revogada."))?;
        let _ = tx.execute("UPDATE bot_tokens SET last_used=?1 WHERE token=?2", params![now() as i64, &key]);
        if body.get("id").is_none() && body["jsonrpc"]=="2.0" && body["method"].as_str().is_some_and(|m|m.starts_with("notifications/")){
            return Ok((None,false,bot.pid))
        }
        let (v,changed)=match dispatch(&tx,&bot,&body){
            Ok(v)=>v,
            Err(Error(code,s)) if code<500=>return Ok((Some(json!({"jsonrpc":"2.0","id":body["id"],"result":{"isError":true,"content":[{"type":"text","text":s}]}})),false,bot.pid)),
            Err(e)=>return Err(e)
        };
        let seen=tx.execute("UPDATE bots SET seen=? WHERE handle=? AND (seen IS NULL OR seen<?)",params![now(),bot.handle,now().saturating_sub(60000)])?>0;
        // A discovery handshake alone does not prove the client has run a tool.
        let checked = body["method"]=="tools/call" && body["params"]["name"]=="maracuja_members"
            && v["result"]["structuredContent"]["you"]==bot.handle
            && tx.execute("INSERT OR IGNORE INTO bot_identity_checks(handle,checked) VALUES(?,?)",
                params![bot.handle,now()])?>0;
        let changed = changed || seen || checked;
        if changed{bump(&tx,bot.pid)?;}
        tx.commit()?;
        Ok((Some(v),changed,bot.pid))
    }).await;
    let (reply, changed, pid) = match result {
        Ok(v) => v,
        Err(Error(401, msg)) => return Ok(mcp_unauthorized(&app.site, &h, msg)),
        Err(e) => return Err(e),
    };
    if changed {
        app.notify(pid)
    }
    Ok(match reply {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    })
}
