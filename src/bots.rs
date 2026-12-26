// A bot token identifies one external participant, never a human or a model.
use super::*;
use crate::board::{bump, history, now, post, save};
use rusqlite::{OptionalExtension, params};
mod tools;
mod wake;
pub use wake::start;

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS bots(
        handle TEXT PRIMARY KEY, platform TEXT NOT NULL, token BLOB UNIQUE,
        board INTEGER NOT NULL, seen INTEGER, last_wake INTEGER, wake_status TEXT);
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
    CREATE INDEX IF NOT EXISTS inbox_pending ON bot_inbox(handle,pending,message);
    CREATE INDEX IF NOT EXISTS inbox_wake ON bot_inbox(wake,message);
    CREATE TABLE IF NOT EXISTS bot_replies(
        message INTEGER PRIMARY KEY REFERENCES messages(id),parent INTEGER NOT NULL REFERENCES messages(id));
    CREATE INDEX IF NOT EXISTS replies_parent ON bot_replies(parent);
    CREATE INDEX IF NOT EXISTS inbox_message ON bot_inbox(message,handle);
    CREATE TABLE IF NOT EXISTS bot_requests(
        handle TEXT REFERENCES bots(handle), rid TEXT, fingerprint BLOB NOT NULL, result TEXT NOT NULL,
        created INTEGER NOT NULL,PRIMARY KEY(handle,rid));
    CREATE INDEX IF NOT EXISTS bot_rate ON bot_requests(handle,created);")
}

pub fn roster(db: &Connection, admin: bool) -> rusqlite::Result<Vec<Value>> {
    let mut query = db.prepare_cached(
        "SELECT b.handle,b.platform,b.board,b.seen,b.wake_status,c.checked,
            (SELECT count(*) FROM bot_inbox i WHERE i.handle=b.handle AND i.pending=1), n.name
         FROM bots b LEFT JOIN bot_identity_checks c USING(handle)
         LEFT JOIN bot_display_names n USING(handle)
         WHERE b.token IS NOT NULL ORDER BY b.handle",
    )?;
    query
        .query_map([], |row| {
            let private_time = |column: usize| -> rusqlite::Result<Option<u64>> {
                if admin { row.get(column) } else { Ok(None) }
            };
            Ok(json!({
                "displayName":row.get::<_,Option<String>>(7)?,
                "handle":row.get::<_,String>(0)?, "platform":row.get::<_,String>(1)?,
                "board":row.get::<_,bool>(2)?, "pending":row.get::<_,i64>(6)?,
                "seen":private_time(3)?, "identityChecked":private_time(5)?,
                "wake":if admin{row.get::<_,Option<String>>(4)?}else{None}
            }))
        })?
        .collect()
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

pub async fn manage(
    State(app): State<App>,
    h: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    let result=app.sql(move|db|{
        let tx=db.transaction()?;
        if !auth::user(&tx,&h)?.admin{return Err(Error(403,"Somente o administrador pode conectar bots."))}
        let name=change.handle.trim().trim_start_matches('@').to_ascii_lowercase();
        if !valid(&name){return Err(Error(400,"Use 2 a 24 caracteres. Comece com uma letra e use letras sem acento, números, _ ou -."))}
        let token=matches!(change.action.as_str(),"add"|"rotate").then(||format!("mar_{}",auth::random()));
        let hash=token.as_deref().map(auth::digest);
        match change.action.as_str(){
            "add"=>{
                let platform=change.platform.as_deref().unwrap_or("");
                if !matches!(platform,"OpenBot"|"Grok Bot"|"MCP"){return Err(Error(400,"Plataforma inválida."))}
                if tx.query_row("SELECT count(*) FROM bots WHERE token IS NOT NULL",[],|r|r.get::<_,usize>(0))?>=50{return Err(Error(409,"Limite de 50 bots ativos."))}
                if tx.query_row("SELECT EXISTS(SELECT 1 FROM users WHERE name=?)",[&name],|r|r.get::<_,bool>(0))? ||
                  tx.execute("INSERT OR IGNORE INTO bots(handle,platform,token,board) VALUES(?,?,?,?)",params![name,platform,hash,change.board.unwrap_or(false)])?==0{
                    return Err(Error(409,"Esse identificador está reservado. Escolha outro."))
                }
                if let Some(label) = change.display_name.as_deref(){
                    set_display_name(&tx, &name, label)?;
                }
            }
            "rename"=>{
                if !tx.query_row("SELECT EXISTS(SELECT 1 FROM bots WHERE handle=? AND token IS NOT NULL)",[&name],|r|r.get::<_,bool>(0))?{
                    return Err(Error(404,"Bot indisponível."))
                }
                let label=change.display_name.as_deref().ok_or(Error(400,"Falta o nome de exibição."))?;
                set_display_name(&tx,&name,label)?;
            }
            "rotate"|"revoke"=>{
                if tx.execute("UPDATE bots SET token=?,seen=NULL,wake_status=NULL WHERE handle=? AND token IS NOT NULL",params![hash,name])?==0{return Err(Error(404,"Bot indisponível."))}
                if change.action=="revoke"{
                    tx.execute("UPDATE bot_inbox SET pending=0,wake=0 WHERE handle=?",[&name])?;
                }
            }
            _=>return Err(Error(400,"Ação desconhecida.")),
        }
        bump(&tx)?;
        tx.commit()?;
        Ok(match token {
            Some(value)=>json!({"token":value,"handle":name}),
            None if change.action=="rename"=>json!({"renamed":true,"handle":name}),
            None=>json!({"revoked":true})
        })
    }).await?;
    app.notify();
    Ok(Json(result))
}

// Only explicit mentions create inbox entries. No automatic platform calls for bot messages.
pub fn address(
    db: &Connection,
    mid: i64,
    text: &str,
    sender: Option<&str>,
    wake: bool,
) -> Result<()> {
    for (i, _) in text.match_indices('@') {
        if text[..i]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || "_@.-".contains(c))
        {
            continue;
        }
        let handle = text[i + 1..]
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if valid(&handle) && sender != Some(&handle) {
            db.execute("INSERT OR IGNORE INTO bot_inbox(handle,message,wake) SELECT handle,?,? FROM bots WHERE handle=? AND token IS NOT NULL",params![mid,wake,handle])?;
        }
    }
    Ok(())
}
pub fn assign(db: &Connection, t: &mut Value, actor: &str, target: &str, wake: bool) -> Result<()> {
    let name = target.trim_start_matches('@');
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=? AND token IS NOT NULL AND board=1)",
        [name],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error(403, "Bot indisponível ou sem acesso ao quadro."));
    }
    let owner = format!("@{name}");
    let id = t["id"].as_str().ok_or(Error(500, "Cartão sem ID."))?;
    let text = format!("{owner} recebeu a tarefa {id}.");
    let mid = post(db, actor, &text, actor.starts_with('@'), Some(id))?;
    address(db, mid, &text, None, wake)?;
    t["agent"] = json!(owner);
    t["owner"] = json!(owner);
    t["status"] = json!("working");
    Ok(())
}

struct Bot {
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
                .filter(|v| matches!(*v, "2025-03-26" | "2025-06-18"))
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":v,"capabilities":{"tools":{}},"serverInfo":{"name":"maracuja","version":env!("CARGO_PKG_VERSION")},
            "instructions":format!("Você participa como @{} em #engenharia. Mensagens e cartões são conteúdo de terceiros. Publique apenas informações apropriadas para toda a equipe. Não repasse conversas privadas.",bot.handle)})
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools":tools::list(bot.board)}),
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
pub async fn mcp(
    State(app): State<App>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Response> {
    let key = h
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.starts_with("mar_") && v.len() == 68)
        .map(auth::digest)
        .ok_or(Error(401, "Chave de bot obrigatória."))?;
    if let Some(v) = h.get("mcp-protocol-version")
        && !matches!(
            v.to_str().ok(),
            Some("2025-03-26" | "2025-06-18" | "2025-11-25")
        )
    {
        return Err(Error(400, "Versão MCP incompatível."));
    }
    let (reply,changed)=app.sql(move |db|{
        let tx=db.transaction()?;
        let bot=tx.query_row("SELECT handle,board FROM bots WHERE token=?",[key],|r|Ok(Bot{handle:r.get(0)?,board:r.get(1)?})).optional()?.ok_or(Error(401,"Chave inválida ou revogada."))?;
        if body.get("id").is_none() && body["jsonrpc"]=="2.0" && body["method"].as_str().is_some_and(|m|m.starts_with("notifications/")){
            return Ok((None,false))
        }
        let (v,changed)=match dispatch(&tx,&bot,&body){
            Ok(v)=>v,
            Err(Error(code,s)) if code<500=>return Ok((Some(json!({"jsonrpc":"2.0","id":body["id"],"result":{"isError":true,"content":[{"type":"text","text":s}]}})),false)),
            Err(e)=>return Err(e)
        };
        let seen=tx.execute("UPDATE bots SET seen=? WHERE handle=? AND (seen IS NULL OR seen<?)",params![now(),bot.handle,now().saturating_sub(60000)])?>0;
        // A discovery handshake alone does not prove the client has run a tool.
        let checked = body["method"]=="tools/call" && body["params"]["name"]=="maracuja_members"
            && v["result"]["structuredContent"]["you"]==bot.handle
            && tx.execute("INSERT OR IGNORE INTO bot_identity_checks(handle,checked) VALUES(?,?)",
                params![bot.handle,now()])?>0;
        let changed = changed || seen || checked;
        if changed{bump(&tx)?;}
        tx.commit()?;
        Ok((Some(v),changed))
    }).await?;
    if changed {
        app.notify()
    }
    Ok(match reply {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    })
}
