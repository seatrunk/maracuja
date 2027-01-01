use super::*;
use rusqlite::{OptionalExtension, Transaction, params};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn init(db: &mut Connection) -> rusqlite::Result<()> {
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA busy_timeout=3000;")?;
    let tx = db.transaction()?;
    tx.execute_batch("
        CREATE TABLE IF NOT EXISTS users(id INTEGER PRIMARY KEY,name TEXT UNIQUE NOT NULL COLLATE NOCASE,hash TEXT NOT NULL,admin INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS sessions(token BLOB PRIMARY KEY,uid INTEGER REFERENCES users(id),expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS invites(token BLOB PRIMARY KEY,expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY,text TEXT NOT NULL,bot INTEGER NOT NULL,created INTEGER NOT NULL,related TEXT);
        CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY,source INTEGER UNIQUE NOT NULL REFERENCES messages(id),payload TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS meta(id INTEGER PRIMARY KEY CHECK(id=1), revision INTEGER NOT NULL);
        INSERT OR IGNORE INTO meta VALUES(1,0);
    ")?;
    bots::init(&tx)?;
    projects::init(&tx)?;
    decisions::init(&tx)?;
    attempts::init(&tx)?;
    // Both /pendencias and bot wakeup read open tasks in reverse insertion order.
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS project_open_tasks ON tasks(pid)
          WHERE json_extract(payload,'$.status')!='done';",
    )?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS email_invites(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        token BLOB NOT NULL UNIQUE REFERENCES invites(token) ON DELETE CASCADE,
        pid INTEGER NOT NULL REFERENCES projects(id),
        recipient TEXT NOT NULL COLLATE NOCASE,
        UNIQUE(pid,recipient));
        CREATE TABLE IF NOT EXISTS password_resets(
        token BLOB PRIMARY KEY,
        uid INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        expires INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS mail_log(sent INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS mail_log_sent ON mail_log(sent);",
    )?;
    let has_email: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('users') WHERE name='email')",
        [],
        |r| r.get(0),
    )?;
    if !has_email {
        tx.execute("ALTER TABLE users ADD COLUMN email TEXT", [])?;
    }
    for (col, ty) in [
        ("avatar", "TEXT"),
        ("totp_secret", "BLOB"),
        ("totp_pending", "BLOB"),
    ] {
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('users') WHERE name=?)",
            [col],
            |r| r.get(0),
        )?;
        if !exists {
            tx.execute(&format!("ALTER TABLE users ADD COLUMN {col} {ty}"), [])?;
        }
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS user_recovery_codes(
            uid INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            code BLOB NOT NULL,
            PRIMARY KEY(uid, code));",
    )?;
    tx.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS user_email ON users(email COLLATE NOCASE) WHERE email IS NOT NULL",
        [],
    )?;
    tx.execute("DELETE FROM invites WHERE expires<=unixepoch()", [])?;
    tx.execute("DELETE FROM password_resets WHERE expires<=unixepoch()", [])?;
    channels::init(&tx)?;
    mentions::init(&tx)?;
    github::init(&tx)?;
    t3::init(&tx)?;
    let has_author: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('messages') WHERE name='author')",
        [],
        |r| r.get(0),
    )?;
    if !has_author {
        tx.execute_batch("ALTER TABLE messages ADD COLUMN author TEXT NOT NULL DEFAULT 'Local'; UPDATE messages SET author='Atlas' WHERE bot=1;")?;
    }
    chat::init(&tx)?;
    bots::purge_revoked(&tx)?;
    if revision(&tx, 1)? == 0 && env::var("MARACUJA_EMPTY").as_deref() != Ok("1") {
        for (title, status, tag) in [
            ("Definir a linguagem visual do workspace", "done", "Design"),
            ("Revisar os convites da equipe", "review", "Produto"),
            ("Documentar a API de tarefas", "queued", "Engenharia"),
            ("Desenhar o painel de atividade", "queued", "Design"),
            ("Preparar o roteiro da primeira demo", "queued", "Produto"),
            ("Testar o fluxo de aprovação", "done", "Engenharia"),
            ("Mapear gargalos de desempenho", "working", "Pesquisa"),
            ("Prototipar o chat da equipe", "working", "Design"),
        ] {
            let source = post(&tx, 1, "Exemplo", title, false, None)?;
            let mut t = create(&tx, 1, source, tag, "Exemplo")?;
            t["status"] = json!(status);
            if status == "review" {
                t["attempt"] = json!(1);
                let request = requests::with_rules(&t, &[]);
                t["history"] = json!([{"action":"start","actor":"Exemplo","attempt":1},{"action":"submit","request":request,"kind":"plan","actor":"Exemplo","attempt":1,"note":"1. Gerar um convite temporário.\n2. Confirmar que o convite funciona uma única vez.\n3. Conferir as permissões da nova conta."}]);
            }
            save(&tx, &t)?;
        }
        bump(&tx, 1)?;
    }
    tx.commit()
}
fn revision(db: &Connection, pid: i64) -> rusqlite::Result<i64> {
    db.query_row("SELECT revision FROM projects WHERE id=?", [pid], |r| {
        r.get(0)
    })
}
pub(crate) fn bump(db: &Connection, pid: i64) -> rusqlite::Result<usize> {
    db.execute("UPDATE projects SET revision=revision+1 WHERE id=?", [pid])
}
pub(crate) fn post(
    db: &Connection,
    pid: i64,
    who: &str,
    text: &str,
    bot: bool,
    id: Option<&str>,
) -> rusqlite::Result<i64> {
    post_in(db, pid, channels::default_id(db, pid)?, who, text, bot, id)
}

pub(crate) fn post_in(
    db: &Connection,
    pid: i64,
    channel: i64,
    who: &str,
    text: &str,
    bot: bool,
    id: Option<&str>,
) -> rusqlite::Result<i64> {
    db.execute(
        "INSERT INTO messages(text,bot,created,related,author,pid,channel_id) VALUES(?,?,?,?,?,?,?)",
        params![text, bot, now(), id, who, pid,channel],
    )?;
    Ok(db.last_insert_rowid())
}
fn create(
    db: &Connection,
    pid: i64,
    source: i64,
    tag: &str,
    user: &str,
) -> rusqlite::Result<Value> {
    create_for(db, pid, source, tag, user, false)
}
pub(crate) fn create_for(
    db: &Connection,
    pid: i64,
    source: i64,
    tag: &str,
    user: &str,
    bot: bool,
) -> rusqlite::Result<Value> {
    let title: String = db.query_row(
        "SELECT text FROM messages WHERE id=? AND bot=? AND pid=? AND channel_id IN (SELECT id FROM channels WHERE archived=0)",
        params![source, bot, pid],
        |r| r.get(0),
    )?;
    let id: i64 = db.query_row("SELECT coalesce(max(rowid),0)+1 FROM tasks", [], |r| {
        r.get(0)
    })?;
    let task = json!({"id":format!("MAR-{id}"),"title":title,"tag":tag,"source":source,"status":"queued","attempt":0,"history":[],"owner":user});
    db.execute(
        "INSERT INTO tasks VALUES(?,?,?,?)",
        params![task["id"].as_str(), source, task.to_string(), pid],
    )?;
    Ok(task)
}
pub(crate) fn save(db: &Connection, t: &Value) -> rusqlite::Result<usize> {
    db.execute(
        "UPDATE tasks SET payload=? WHERE id=?",
        params![t.to_string(), t["id"].as_str()],
    )
}
pub(crate) fn load(db: &Connection, pid: i64, id: &str) -> Result<Value> {
    let raw: String = db
        .query_row(
            "SELECT payload FROM tasks WHERE id=? AND pid=?",
            params![id, pid],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Error(404, "Tarefa inexistente."))?;
    serde_json::from_str(&raw).map_err(|_| Error(500, "Cartão inconsistente."))
}
pub(crate) fn history(t: &mut Value) -> Result<&mut Vec<Value>> {
    t["history"]
        .as_array_mut()
        .ok_or(Error(500, "Histórico indisponível."))
}
// Only shared data lives in this cache. Session and provider permissions are
// resolved for every request, even if several browsers read the same revision.
pub type Cache = Arc<Mutex<Option<((i64, i64, i64), Arc<str>)>>>;
const MAX_CACHE: usize = 1024 * 1024;

fn snapshot(db: &Connection, cache: &Cache, pid: i64, channel: i64) -> Result<Arc<str>> {
    let rev = revision(db, pid)?;
    let mut slot = cache
        .lock()
        .map_err(|_| Error(500, "Cache indisponível."))?;
    if let Some((version, shared)) = slot.as_ref()
        && *version == (pid, channel, rev)
    {
        return Ok(shared.clone());
    }
    let mut query = db.prepare_cached(
        "SELECT m.id,m.text,m.bot,m.created,coalesce(m.related,t.id),m.author,(SELECT parent FROM bot_replies WHERE message=m.id)
         FROM messages m LEFT JOIN tasks t ON t.source=m.id
         WHERE m.pid=? AND m.channel_id=? ORDER BY m.id DESC LIMIT 100",
    )?;
    let mut messages = query
        .query_map([pid, channel], |r| {
            Ok(json!({
                "id":r.get::<_,i64>(0)?,
                "text":r.get::<_,String>(1)?,
                "bot":r.get::<_,bool>(2)?,
                "created":r.get::<_,i64>(3)?,
                "related":r.get::<_,Option<String>>(4)?,
                "author":r.get::<_,String>(5)?,"replyTo":r.get::<_,Option<i64>>(6)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    messages.reverse();
    chat::enrich(db, &mut messages)?;
    // One indexed range scan for all visible receipts, including replies outside the window.
    if let Some(first) = messages.first().and_then(|m| m["id"].as_i64()) {
        let mut receipts = db.prepare_cached(
            "SELECT i.message,i.handle,CASE WHEN i.pending THEN 'pending'
                WHEN EXISTS(SELECT 1 FROM bot_replies r JOIN messages m ON m.id=r.message
                    WHERE r.parent=i.message AND m.bot=1 AND m.author='@'||i.handle) THEN 'replied'
                ELSE 'ack' END,i.fetched,n.status,n.attempt,n.reason,
                i.wake AND (EXISTS(SELECT 1 FROM openbot_routes WHERE handle=i.handle)
                    OR EXISTS(SELECT 1 FROM bot_models WHERE handle=i.handle AND enabled=1)
                    OR EXISTS(SELECT 1 FROM bot_t3_routes WHERE handle=i.handle AND enabled=1)
                    OR EXISTS(SELECT 1 FROM bot_cli_runtimes WHERE handle=i.handle AND enabled=1 AND signed_in=1)
                    OR EXISTS(SELECT 1 FROM grok_webhooks WHERE handle=i.handle))
             FROM bot_inbox i JOIN bots b USING(handle) JOIN messages src ON src.id=i.message
             LEFT JOIN bot_notices n ON n.handle=i.handle AND n.message=i.message
             WHERE i.message>=? AND b.pid=? AND src.channel_id=? AND b.token IS NOT NULL
             ORDER BY i.message,i.handle",
        )?;
        let mut rows = receipts.query([first, pid, channel])?;
        let mut pos = 0;
        while let Some(row) = rows.next()? {
            let mid = row.get::<_, i64>(0)?;
            while pos < messages.len() && messages[pos]["id"] != mid {
                pos += 1;
            }
            if let Some(m) = messages.get_mut(pos) {
                let handle = row.get::<_, String>(1)?;
                if let Some(at) = row.get::<_, Option<i64>>(3)? {
                    m["fetched"][&handle] = json!(at);
                }
                if row.get::<_, bool>(7)?
                    && row.get::<_, Option<String>>(4)?.as_deref() != Some("deferred")
                {
                    m["notices"][&handle] = json!({"status":"queued"});
                } else if let Some(status) = row.get::<_, Option<String>>(4)? {
                    m["notices"][&handle] = json!({"status":status,"at":row.get::<_,i64>(5)?,
                        "reason":row.get::<_,Option<String>>(6)?});
                }
                m["receipts"][handle] = json!(row.get::<_, String>(2)?);
            }
        }
    }
    // SQLite verifies and combines the JSON stored by the transaction.
    let tasks: String = db.query_row(
        "SELECT json_group_array(json(payload)) FROM (
            SELECT json_set(
                CASE WHEN r.parent IS NULL THEN t.payload ELSE json_set(t.payload,'$.replyTo',r.parent) END,
                '$.created',m.created,'$.channel',m.channel_id,'$.by',m.author
            ) AS payload
            FROM tasks t LEFT JOIN messages m ON m.id=t.source
            LEFT JOIN bot_replies r ON r.message=t.source
            WHERE t.pid=? ORDER BY t.rowid DESC)",
        [pid],
        |row| row.get(0),
    )?;
    let messages =
        serde_json::to_string(&messages).map_err(|_| Error(500, "Mensagem inválida."))?;
    let rules = json!(decisions::history(db, pid)?);
    let evidence = github::evidence::for_project(db, pid)?;
    let stale = requests::stale(db, pid)?;
    let shared: Arc<str> =
        format!(r#""revision":{rev},"messages":{messages},"tasks":{tasks},"decisions":{rules},"evidence":{evidence},"stale":{stale}"#)
            .into();
    *slot = (shared.len() <= MAX_CACHE).then(|| ((pid, channel, rev), shared.clone()));
    Ok(shared)
}

// The same bounded history is available to authenticated teammates and bots.
// Only links to older messages can be written, so the chain is acyclic.
pub(crate) fn conversation(db: &Connection, pid: i64, since: i64, id: i64) -> Result<Value> {
    if id <= since {
        return Err(Error(404, "Mensagem indisponível."));
    }
    let channel = channels::destination(db, pid, None, Some(id))?;
    let mut stmt = db.prepare_cached(
        "WITH RECURSIVE thread(id,depth) AS (
            SELECT id,0 FROM messages WHERE id=?1 AND pid=?2 AND channel_id=?4
            UNION ALL SELECT r.parent,depth+1 FROM bot_replies r JOIN thread ON thread.id=r.message
            WHERE depth<11 AND r.parent<r.message
        )
        SELECT m.id,m.author,m.bot,m.text,m.created,r.parent
        FROM thread JOIN messages m USING(id) LEFT JOIN bot_replies r ON r.message=m.id
        WHERE m.pid=?2 AND m.id>?3 AND m.channel_id=?4 ORDER BY depth DESC",
    )?;
    let mut messages = stmt.query_map([id,pid,since,channel], |r| Ok(json!({
        "id":r.get::<_,i64>(0)?, "author":r.get::<_,String>(1)?, "bot":r.get::<_,bool>(2)?,
        "text":r.get::<_,String>(3)?, "created":r.get::<_,i64>(4)?, "replyTo":r.get::<_,Option<i64>>(5)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    chat::enrich(db, &mut messages)?;
    if messages.is_empty() {
        return Err(Error(404, "Mensagem indisponível."));
    }
    Ok(json!({"channel":channels::name(db,pid,channel)?,"channelId":channel,"messages":messages}))
}

pub async fn context(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<Json<Value>> {
    app.sql(move |db| {
        let u = auth::user(db, &h)?;
        conversation(db, u.pid, 0, id).map(Json)
    })
    .await
}

pub(crate) fn link_reply(db: &Connection, mid: i64, parent: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO bot_replies(message,parent) VALUES(?,?)",
        params![mid, parent],
    )?;
    Ok(())
}

#[derive(serde::Deserialize)]
pub struct Selection {
    channel: Option<i64>,
}

pub async fn state(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Selection>,
) -> Result<Response> {
    let providers = app.agents.clone();
    let cache = app.snapshot.clone();
    app.sql(move |db| {
        let u = auth::user(db, &h)?;
        let people = db.prepare_cached("SELECT name FROM users WHERE admin=1 OR id IN (SELECT uid FROM access WHERE pid=?) ORDER BY name")?
            .query_map([u.pid],|row|row.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let avatars: serde_json::Map<String, Value> = db
            .prepare_cached("SELECT name,avatar FROM users WHERE avatar IS NOT NULL AND (admin=1 OR id IN (SELECT uid FROM access WHERE pid=?))")?
            .query_map([u.pid], |r| Ok((r.get::<_, String>(0)?, Value::String(r.get::<_, String>(1)?))))?
            .collect::<rusqlite::Result<_>>()?;
        let channels=channels::list(db,u.pid)?;
        let channel=q.channel.filter(|id|channels.iter().any(|c| c["id"]==*id))
            .or_else(||channels.first()?.get("id")?.as_i64()).ok_or(Error(500,"Projeto sem canal."))?;
        let shared = snapshot(db, &cache,u.pid,channel)?;
        let private = json!({
            "unread":mentions::unread(db,&u,channel)?,
            "channels":channels,"channelId":channel,"integrations":github::summary(db,&u)?,"t3":t3::summary(db,&u)?,"project":projects::details(db,&u)?,"projects":projects::list(db,&u)?,
            "bots":bots::roster(db,u.pid,u.admin,Some(u.id))?,"members":people.len(),"people":people,"avatars":avatars,"agents":providers.available(u.admin && u.pid==1),
            "transports":(u.admin && u.pid==1).then(||json!({"OpenBot":providers.transport("OpenBot"),"GrokBot":providers.transport("GrokBot")})),
            "github":u.admin && u.pid==1 && providers.github_ready(),"name":u.name,"email":u.email,"avatar":u.avatar,"totp":u.totp,"admin":u.admin
        })
        .to_string();
        let body = format!("{{{shared},{}", &private[1..]);
        Ok(([(header::CONTENT_TYPE, "application/json")], body).into_response())
    })
    .await
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    action: String,
    id: Option<String>,
    source: Option<i64>,
    #[serde(rename = "channelId")]
    channel_id: Option<i64>,
    #[serde(rename = "replyTo")]
    reply_to: Option<i64>,
    version: Option<usize>,
    text: Option<String>,
    agent: Option<String>,
    tag: Option<String>,
    area: Option<String>,
    decision: Option<decisions::Input>,
    context: Option<Vec<i64>>,
    #[serde(rename = "decisionRefs")]
    decision_refs: Option<Value>,
}
pub(crate) fn checked(text: &str) -> Result<&str> {
    let s = text.trim();
    if s.is_empty() || s.chars().count() > 800 {
        Err(Error(400, "Escreva entre 1 e 800 caracteres."))
    } else {
        Ok(s)
    }
}
fn run(
    tx: &Transaction,
    c: Command,
    u: auth::User,
    p: &agents::Providers,
) -> Result<(Option<String>, bool)> {
    let pid = u.pid;
    if u.role == "viewer" {
        return Err(Error(403, "Acesso somente para leitura."));
    }
    let text = c.text.as_deref().unwrap_or("");
    if c.decision.is_some()
        && !matches!(
            c.action.as_str(),
            "revise" | "replaceDecision" | "revokeDecision"
        )
    {
        return Err(Error(400, "Confirme uma decisão ao pedir ajuste."));
    }
    let area = c.area.as_deref().map(decisions::area).transpose()?;
    match c.action.as_str() {
        "message" => {
            let content = checked(text)?;
            let channel = channels::destination(tx, pid, c.channel_id, c.reply_to)?;
            let mid = post_in(tx, pid, channel, &u.name, content, false, None)?;
            if let Some(parent) = c.reply_to {
                link_reply(tx, mid, parent)?;
            }
            bots::address(tx, mid, content, None, u.admin)?;
            Ok((None, false))
        }
        "create" => {
            let source = match c.source {
                Some(n) => n,
                None => post(tx, pid, &u.name, checked(text)?, false, None)?,
            };
            let old = tx
                .query_row(
                    "SELECT id FROM tasks WHERE source=? AND pid=?",
                    [source, pid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            if old.is_some() {
                return Ok((old, false));
            }
            let tag = c.tag.as_deref().unwrap_or("Produto");
            if !["Engenharia", "Produto", "Design", "Pesquisa"].contains(&tag) {
                return Err(Error(400, "Categoria inválida."));
            }
            let mut task = create(tx, pid, source, tag, &u.name).map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Error(404, "Mensagem inválida."),
                _ => e.into(),
            })?;
            if let Some(area) = area.filter(|label| !label.is_empty()) {
                task["area"] = json!(area);
                save(tx, &task)?;
            }
            Ok((task["id"].as_str().map(String::from), false))
        }
        _ => {
            let id = c.id.ok_or(Error(400, "Falta a tarefa."))?;
            let mut t = load(tx, pid, &id)?;
            if Some(history(&mut t)?.len()) != c.version {
                return Err(Error(
                    409,
                    "A tarefa mudou. Confira o histórico antes de continuar.",
                ));
            }
            if matches!(c.action.as_str(), "replaceDecision" | "revokeDecision") {
                let d = c
                    .decision
                    .as_ref()
                    .ok_or(Error(400, "Informe a decisão."))?;
                decisions::record(tx, &u, &id, 0, &c.action, d)?;
                return Ok((Some(id), false));
            }
            let mut note = "";
            let mut attempt = t["attempt"].as_u64().unwrap_or(0);
            if c.action == "edit" {
                let current_status = t["status"].as_str().unwrap_or("");
                if current_status == "running" {
                    return Err(Error(409, "Aguarde a execução em andamento terminar."));
                }
                let next_title = match c.text.as_deref() {
                    Some(raw) => Some(checked(raw)?.to_owned()),
                    None => None,
                };
                let next_tag = match c.tag.as_deref() {
                    Some(tag) => {
                        if !["Engenharia", "Produto", "Design", "Pesquisa"].contains(&tag) {
                            return Err(Error(400, "Categoria inválida."));
                        }
                        Some(tag.to_owned())
                    }
                    None => None,
                };
                if next_title.is_none() && next_tag.is_none() && area.is_none() {
                    return Err(Error(400, "Informe o novo texto ou categoria."));
                }
                if requests::edit(&mut t, &u.name, next_title, next_tag, area)? {
                    save(tx, &t)?;
                }
                return Ok((Some(id), false));
            }
            let status = match (t["status"].as_str(), c.action.as_str()) {
                (Some("queued"), "delegate") if u.admin => {
                    let target = c.agent.as_deref().ok_or(Error(400, "Escolha um bot."))?;
                    bots::assign(tx, pid, &mut t, &u.name, target, true)?;
                    note = target;
                    "working"
                }
                (Some("queued"), "start") => {
                    let agent = c
                        .agent
                        .as_deref()
                        .ok_or(Error(400, "Escolha um planejador."))?;
                    if !p.available(u.admin && pid == 1).contains(&agent) {
                        return Err(Error(403, "Agente indisponível para esta conta."));
                    }
                    requests::context(tx, pid, &t, c.context.as_deref())?;
                    if let Some(refs) = &c.decision_refs
                        && *refs != requests::capture(tx, pid, &t)?["rules"]
                    {
                        return Err(Error(
                            409,
                            "As decisões mudaram. Confira o pedido novamente.",
                        ));
                    }
                    t["agent"] = json!(agent);
                    attempt += 1;
                    "running"
                }
                (Some("queued"), "take") => {
                    t["owner"] = json!(u.name);
                    t["agent"] = Value::Null;
                    "working"
                }
                (Some("working"), "return") => {
                    t["agent"] = Value::Null;
                    t["owner"] = json!(u.name);
                    "queued"
                }
                (Some("working"), "complete")
                | (Some("queued"), "complete")
                | (Some("review"), "approve") => "done",
                (Some("review"), "revise") => {
                    note = checked(text)?;
                    requests::advance(&mut t);
                    if let Some(d) = &c.decision {
                        let origin = history(&mut t)?.len() + 1;
                        let area = decisions::record(tx, &u, &id, origin, "revise", d)?;
                        t["area"] = json!(area);
                    }
                    "queued"
                }
                _ => return Err(Error(409, "Ação indisponível nesta etapa.")),
            };
            if c.action == "approve"
                && let Some(reason) = requests::review_issue(tx, pid, &t)?
            {
                return Err(Error(409, reason));
            }
            match c.action.as_str() {
                "complete" => attempts::complete(tx, pid, &id, &u.name)?,
                "start" => attempts::start(
                    tx,
                    pid,
                    &t,
                    p.plan_model(t["agent"].as_str().unwrap_or_default()),
                )?,
                "return" => attempts::finish(tx, pid, &id, "returned", None, None)?,
                "approve" | "revise" => attempts::review(tx, pid, &id, c.action == "approve")?,
                _ => {}
            }
            let mut entry = json!({"actor":u.name,"action":c.action,"note":note,"attempt":attempt,"created":now()});
            match c.action.as_str() {
                "start" => entry["context"] = json!(c.context.unwrap_or_default()),
                "complete" => entry["request"] = requests::capture(tx, pid, &t)?,
                "approve" => {
                    let (index, submit) = history(&mut t)?
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, e)| e["action"] == "submit")
                        .ok_or(Error(409, "Proposta indisponível."))?;
                    entry["proposal"] = json!(index + 1);
                    entry["kind"] = json!(submit["kind"].as_str().unwrap_or("delivery"));
                    if let Some(sha) = submit["sha"].as_str() {
                        let proof = github::evidence::for_project(tx, pid)?;
                        if let Some(current) = proof.get(&id) {
                            if current["head"] != sha {
                                return Err(Error(
                                    409,
                                    "O PR mudou. Peça a prova da versão atual.",
                                ));
                            }
                            entry["evidence"] = current.clone();
                        }
                    }
                }
                _ => {}
            }
            t["attempt"] = json!(attempt);
            t["status"] = json!(status);
            history(&mut t)?.push(entry);
            save(tx, &t)?;
            Ok((Some(id), status == "running"))
        }
    }
}
pub(crate) const SHORTCUTS: [(&str, &str); 4] = [
    ("/ajuda", "Comandos disponíveis"),
    ("/resumo", "Visão geral do quadro"),
    ("/pendencias", "Tarefas em aberto"),
    ("/agentes", "Bots com contato MCP"),
];

// Private lookups do not post messages, create inbox entries or bump the revision.
fn shortcut(db: &Connection, pid: i64, text: &str) -> Result<Value> {
    let cmd = text.trim().to_lowercase();
    let name = match cmd.as_str() {
        "/pendências" => "/pendencias",
        "@atlas resumo" => "/resumo",
        "/" => "/ajuda",
        other => other,
    };
    let data = match name {
        "/ajuda" => json!(SHORTCUTS),
        "/resumo" => {
            let mut counts = json!({"queued":0,"working":0,"review":0,"done":0});
            let mut stmt=db.prepare_cached(
                "SELECT CASE json_extract(payload,'$.status') WHEN 'running' THEN 'working'
                 ELSE json_extract(payload,'$.status') END AS stage,count(*) FROM tasks WHERE pid=? GROUP BY stage"
            )?;
            let mut rows = stmt.query([pid])?;
            while let Some(row) = rows.next()? {
                let status: String = row.get(0)?;
                counts[status] = json!(row.get::<_, i64>(1)?);
            }
            counts
        }
        "/pendencias" => {
            let mut stmt=db.prepare_cached(
                "SELECT id FROM tasks WHERE pid=? AND json_extract(payload,'$.status')!='done' ORDER BY rowid DESC"
            )?;
            json!(
                stmt.query_map([pid], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            )
        }
        "/agentes" => {
            let mut stmt=db.prepare_cached("SELECT handle FROM bots WHERE pid=? AND token IS NOT NULL AND seen IS NOT NULL ORDER BY handle")?;
            json!(
                stmt.query_map([pid], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            )
        }
        _ => {
            return Err(Error(
                400,
                "Comando desconhecido. Use /ajuda ou comece com // para publicar o texto.",
            ));
        }
    };
    Ok(json!({"command":name,"data":data,"revision":revision(db,pid)?}))
}

pub async fn command(
    State(app): State<App>,
    h: HeaderMap,
    Json(mut c): Json<Command>,
) -> Result<Json<Value>> {
    if c.action == "message" {
        let content = checked(c.text.as_deref().unwrap_or(""))?;
        if content.starts_with("//") {
            c.text = Some(content[1..].to_owned());
        } else if content.starts_with('/') || content.eq_ignore_ascii_case("@atlas resumo") {
            let text = content.to_owned();
            return app
                .sql(move |db| {
                    let u = auth::user(db, &h)?;
                    shortcut(db, u.pid, &text).map(Json)
                })
                .await;
        }
    }
    let providers = app.agents.clone();
    let permit = if c.action == "start" {
        Some(app.slots.clone().try_acquire_owned().map_err(|_| {
            Error(
                429,
                "Três execuções em andamento. Tente novamente em instantes.",
            )
        })?)
    } else {
        None
    };
    let limits = app.limits.clone();
    let ((id, start), pid) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let user = auth::user(&tx, &h)?;
            limits.check_storage(&tx)?;
            let pid = user.pid;
            let result = run(&tx, c, user, &providers)?;
            bump(&tx, pid)?;
            tx.commit()?;
            Ok((result, pid))
        })
        .await?;
    app.notify(pid);
    if let (true, Some(task), Some(slot)) = (start, id.clone(), permit) {
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(e) = execute(&app, pid, task, false).await {
                eprintln!("{}", e.1)
            }
        });
    }
    Ok(Json(json!({"id":id})))
}

async fn execute(app: &App, pid: i64, id: String, recovering: bool) -> Result<()> {
    let key = id.clone();
    let (t, request, ready) = app
        .sql(move |db| {
            let mut t = load(db, pid, &key)?;
            let request = attempts::assigned(db, pid, &key)?;
            let ids: Vec<i64> = t["history"]
                .as_array()
                .and_then(|h| h.last())
                .and_then(|e| e["context"].as_array())
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect();
            let context = requests::context(db, pid, &t, Some(&ids));
            let ready = context.is_ok() && request == requests::capture(db, pid, &t)?;
            if ready {
                t["context"] = json!(context?);
                let rules = decisions::active(db, pid, 0, &t)?;
                if !recovering && let Some(agent) = t["agent"].as_str() {
                    attempts::prepared(db, pid, &t, agent, &rules)?;
                }
                t["decisions"] = json!(rules);
            }
            Ok((t, request, ready))
        })
        .await?;
    let attempt = t["attempt"].clone();
    let legacy = recovering && matches!(t["agent"].as_str(), None | Some("Atlas"));
    let agent = if legacy {
        "Sistema"
    } else {
        t["agent"].as_str().ok_or(Error(500, "Plano sem agente."))?
    }
    .to_owned();
    let mut cost_usd = None;
    let outcome = if legacy {
        Err("O planejador local foi removido. Assuma a tarefa ou escolha outro agente.")
    } else if recovering {
        Err("Envio externo interrompido. Confira o provedor antes de tentar de novo.")
    } else if !ready {
        Err("O contexto do pedido mudou. Confira antes de pedir outro plano.")
    } else {
        app.agents.execute(&agent, &t, &mut cost_usd).await
    };
    app.sql(move |db| {
        let tx = db.transaction()?;
        let mut task = load(&tx, pid, &id)?;
        if task["status"] != "running" || task["attempt"] != attempt {
            return Ok(());
        }
        let (status, action, note) = match outcome {
            Ok(note) => ("review", "submit", note),
            Err(reason) => ("queued", "failed", reason.to_owned()),
        };
        attempts::finish(
            &tx,
            pid,
            &id,
            if action == "submit" {
                "submitted"
            } else {
                "failed"
            },
            None,
            cost_usd,
        )?;
        task["status"] = json!(status);
        if legacy {
            task["agent"] = Value::Null;
        }
        history(&mut task)?.push(
            json!({"actor":agent,"action":action,"kind":"plan","request":request,"attempt":attempt,"note":note,"created":now()}),
        );
        save(&tx, &task)?;
        let msg = if action == "submit" {
            "Entrega disponível para revisão."
        } else {
            "Não consegui concluir. Confira os detalhes no cartão."
        };
        if !legacy {
            post(&tx, pid, &agent, msg, true, Some(&id))?;
        }
        bump(&tx, pid)?;
        tx.commit()?;
        Ok(())
    })
    .await?;
    app.notify(pid);
    Ok(())
}
pub async fn recover(app: &App) -> Result<()> {
    let ids = app
        .sql(|db| {
            let mut stmt = db.prepare(
                "SELECT id,pid FROM tasks WHERE json_extract(payload,'$.status')='running'",
            )?;
            Ok(stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for (id, pid) in ids {
        execute(app, pid, id, true).await?
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_task_per_human_message() {
        let mut conn = Connection::open_in_memory().unwrap();
        init(&mut conn).unwrap();
        let origin = post(&conn, 1, "Ana", "Tarefa", false, None).unwrap();
        create(&conn, 1, origin, "Produto", "Ana").unwrap();
        assert!(create(&conn, 1, origin, "Produto", "Ana").is_err());
        let bot = post(&conn, 1, "Atlas", "Entrega", true, None).unwrap();
        assert!(create(&conn, 1, bot, "Produto", "Ana").is_err());
    }

    #[test]
    fn reject_blank_or_oversized_input() {
        assert!(checked(" \n").is_err());
        assert!(checked(&"ç".repeat(801)).is_err());
        assert_eq!(checked("  maracujá ").unwrap(), "maracujá");
    }
}
