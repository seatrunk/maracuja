// T3 Code (t3.codes) MCP integration: project connection, per-bot permissions,
// human-approved or direct thread dispatch, status inspection, and stop/message actions.
use super::*;
use crate::board::{bump, history, load, now, post, save};
use rusqlite::{OptionalExtension, params};

const DENIED: Error = Error(403, "Acesso ao T3 Code indisponível.");

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS t3_connections(
            pid INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            credential BLOB NOT NULL,
            updated INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS t3_grants(
            pid INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            handle TEXT NOT NULL REFERENCES bots(handle),
            direct INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(pid, handle));
        CREATE TABLE IF NOT EXISTS t3_runs(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pid INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
            actor TEXT NOT NULL,
            project_ref TEXT NOT NULL DEFAULT '',
            provider TEXT NOT NULL DEFAULT '',
            prompt TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            thread_id TEXT,
            summary TEXT,
            rid TEXT NOT NULL,
            created INTEGER NOT NULL,
            updated INTEGER NOT NULL,
            UNIQUE(pid, actor, rid));
        CREATE INDEX IF NOT EXISTS t3_runs_pid ON t3_runs(pid, id);
        CREATE TRIGGER IF NOT EXISTS revoke_t3 AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL BEGIN
            DELETE FROM t3_grants WHERE handle=NEW.handle;
            UPDATE t3_runs SET status='cancelled' WHERE actor='@'||NEW.handle AND status='pending';
        END;
        UPDATE t3_runs SET status='unknown' WHERE status='sending';",
    )
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}

pub fn summary(db: &Connection, u: &auth::User) -> Result<Value> {
    let conn = db
        .query_row(
            "SELECT name,url,updated FROM t3_connections WHERE pid=?",
            [u.pid],
            |r| {
                let raw: String = r.get(1)?;
                let host = reqwest::Url::parse(&raw)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_default();
                Ok(json!({
                    "name": r.get::<_, String>(0)?,
                    "host": host,
                    "updated": r.get::<_, i64>(2)?
                }))
            },
        )
        .optional()?;
    let runs = db
        .prepare_cached(
            "SELECT id,task_id,actor,project_ref,provider,prompt,status,thread_id,summary,created,updated
             FROM t3_runs WHERE pid=? ORDER BY id DESC LIMIT 30",
        )?
        .query_map([u.pid], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "taskId": r.get::<_, Option<String>>(1)?,
                "actor": r.get::<_, String>(2)?,
                "project": r.get::<_, String>(3)?,
                "provider": r.get::<_, String>(4)?,
                "prompt": r.get::<_, String>(5)?,
                "status": r.get::<_, String>(6)?,
                "threadId": r.get::<_, Option<String>>(7)?,
                "summary": r.get::<_, Option<String>>(8)?,
                "created": r.get::<_, i64>(9)?,
                "updated": r.get::<_, i64>(10)?
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let grants = if u.admin {
        db.prepare_cached("SELECT handle,direct FROM t3_grants WHERE pid=? ORDER BY handle")?
            .query_map([u.pid], |r| {
                Ok(json!({"handle": r.get::<_, String>(0)?, "direct": r.get::<_, bool>(1)?}))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        vec![]
    };
    Ok(json!({
        "connected": conn.is_some(),
        "connection": conn,
        "grants": grants,
        "runs": runs
    }))
}

pub fn bot_granted(db: &Connection, pid: i64, handle: &str) -> rusqlite::Result<Option<bool>> {
    db.query_row(
        "SELECT g.direct FROM t3_grants g
         JOIN t3_connections c ON c.pid=g.pid
         JOIN bots b ON b.handle=g.handle
         WHERE g.pid=? AND g.handle=? AND b.pid=? AND b.token IS NOT NULL AND b.phase='active'",
        params![pid, handle, pid],
        |r| r.get::<_, bool>(0),
    )
    .optional()
}

pub fn tools(db: &Connection, pid: i64, handle: &str) -> rusqlite::Result<Vec<Value>> {
    let Some(direct) = bot_granted(db, pid, handle)? else {
        return Ok(vec![]);
    };
    let dispatch_desc = if direct {
        "Inicie uma tarefa/thread no T3 Code conectado ao projeto."
    } else {
        "Proponha iniciar uma tarefa/thread no T3 Code conectado ao projeto (aguarda aprovação humana)."
    };
    Ok(vec![
        json!({
            "name": "maracuja_t3_dispatch",
            "description": dispatch_desc,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": {"type": "string", "minLength": 1, "maxLength": 2000, "description": "Instrução clara para o agente de código no T3 Code."},
                    "taskId": {"type": "string", "pattern": "^MAR-[0-9]+$", "description": "ID da tarefa do quadro ligada a esta execução (opcional)."},
                    "project": {"type": "string", "maxLength": 120, "description": "Nome ou ID do projeto no T3 Code (opcional)."},
                    "provider": {"type": "string", "maxLength": 64, "description": "Agente/modelo no T3 Code, ex.: claude, codex, opencode (opcional)."},
                    "requestId": {"type": "string", "minLength": 1, "maxLength": 96, "description": "Identificador único da ação."}
                },
                "required": ["prompt", "requestId"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": false, "idempotentHint": true, "destructiveHint": false, "openWorldHint": true}
        }),
        json!({
            "name": "maracuja_t3_status",
            "description": "Consulte as execuções recentes do T3 Code neste projeto.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "runId": {"type": "integer", "minimum": 1}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "idempotentHint": true, "destructiveHint": false, "openWorldHint": false}
        }),
    ])
}

struct Session {
    base: reqwest::RequestBuilder,
    next: u8,
}

impl Session {
    async fn send(&mut self, body: Value) -> agents::Reply<reqwest::Response> {
        let req = self
            .base
            .try_clone()
            .ok_or("Falha ao preparar chamada ao T3 Code.")?;
        agents::request(req.json(&body)).await
    }

    async fn call(&mut self, method: &str, params: Value) -> agents::Reply<Value> {
        self.next = self.next.saturating_add(1);
        let id = self.next;
        let resp = self
            .send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        let msg = agents::read(resp, Some(id)).await?;
        if msg["id"] != id || msg["jsonrpc"] != "2.0" {
            return Err(agents::FORMAT);
        }
        if !msg["error"].is_null() {
            return Err("O T3 Code recusou a solicitação. Confira permissões e parâmetros.");
        }
        Ok(msg["result"].clone())
    }
}

async fn connect_mcp(client: &reqwest::Client, url: &str, token: &str) -> agents::Reply<Session> {
    let mut base = client
        .post(url)
        .header("Accept", "application/json, text/event-stream");
    if !token.is_empty() {
        base = base.bearer_auth(token);
    }
    let mut session = Session { base, next: 1 };
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "maracuja", "version": env!("CARGO_PKG_VERSION")}
        }
    });
    let resp = session.send(init).await?;
    if let Some(id) = resp.headers().get("mcp-session-id") {
        session.base = session.base.header("Mcp-Session-Id", id.clone());
    }
    let hello = agents::read(resp, Some(1)).await?;
    if hello["id"] != 1 || hello["jsonrpc"] != "2.0" || !hello["error"].is_null() {
        return Err(agents::FORMAT);
    }
    let version = hello["result"]["protocolVersion"]
        .as_str()
        .filter(|v| matches!(*v, "2025-11-25" | "2025-06-18" | "2025-03-26"))
        .unwrap_or("2025-11-25");
    session.base = session.base.header("MCP-Protocol-Version", version);
    let _ = session
        .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    Ok(session)
}

fn unwrap_mcp_result(result: &Value) -> agents::Reply<Value> {
    if result["isError"] == true {
        return Err("O T3 Code retornou erro ao executar a ação.");
    }
    if let Some(structured) = result.get("structuredContent")
        && !structured.is_null()
    {
        return Ok(structured.clone());
    }
    if let Some(text) = result["content"]
        .as_array()
        .and_then(|arr| arr.iter().find_map(|c| c["text"].as_str()))
    {
        if let Ok(parsed) = serde_json::from_str::<Value>(text) {
            return Ok(parsed);
        }
        return Ok(json!({"text": text.chars().take(1200).collect::<String>()}));
    }
    Ok(result.clone())
}

fn pick_tool<'a>(names: &'a [String], candidates: &[&str]) -> Option<&'a str> {
    for want in candidates {
        if let Some(found) = names.iter().find(|n| n.as_str() == *want) {
            return Some(found.as_str());
        }
    }
    for want in candidates {
        if let Some(found) = names.iter().find(|n| n.contains(want)) {
            return Some(found.as_str());
        }
    }
    None
}

async fn probe_t3(client: &reqwest::Client, url: &str, token: &str) -> agents::Reply<Value> {
    let mut session = connect_mcp(client, url, token).await?;
    let listed = session.call("tools/list", json!({})).await?;
    let names: Vec<String> = listed["tools"]
        .as_array()
        .ok_or(agents::FORMAT)?
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    let mut projects = Value::Array(vec![]);
    if let Some(list_proj) = pick_tool(&names, &["list_projects", "projects_list", "get_projects"])
        && let Ok(res) = session
            .call("tools/call", json!({"name": list_proj, "arguments": {}}))
            .await
        && let Ok(v) = unwrap_mcp_result(&res)
    {
        projects = v.get("projects").cloned().unwrap_or(v);
    }
    Ok(json!({
        "tools": names,
        "projects": projects
    }))
}

async fn exec_t3_start(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    project: &str,
    provider: &str,
    prompt: &str,
) -> agents::Reply<(Option<String>, String)> {
    let mut session = connect_mcp(client, url, token).await?;
    let listed = session.call("tools/list", json!({})).await?;
    let names: Vec<String> = listed["tools"]
        .as_array()
        .ok_or(agents::FORMAT)?
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    let tool = pick_tool(
        &names,
        &[
            "start_thread",
            "create_thread",
            "launch_thread",
            "start_task",
            "run_task",
            "send_message",
        ],
    )
    .ok_or("O servidor T3 Code não expôs ferramenta para iniciar threads. Confira as permissões no T3 Code.")?;

    let mut args = json!({"prompt": prompt, "text": prompt});
    if !project.is_empty() {
        args["project"] = json!(project);
    }
    if !provider.is_empty() {
        args["provider"] = json!(provider);
    }
    let raw = session
        .call("tools/call", json!({"name": tool, "arguments": args}))
        .await?;
    let v = unwrap_mcp_result(&raw)?;
    let thread_id = v["threadId"]
        .as_str()
        .or_else(|| v["thread_id"].as_str())
        .or_else(|| v["id"].as_str())
        .or_else(|| v["receipt"].as_str())
        .map(|s| s.chars().take(128).collect::<String>());
    let summary = v["summary"]
        .as_str()
        .or_else(|| v["status"].as_str())
        .or_else(|| v["text"].as_str())
        .unwrap_or("Thread iniciada no T3 Code.")
        .chars()
        .take(500)
        .collect::<String>();
    Ok((thread_id, summary))
}

async fn exec_t3_control(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    action: &str,
    thread_id: &str,
    message: &str,
) -> agents::Reply<String> {
    let mut session = connect_mcp(client, url, token).await?;
    let listed = session.call("tools/list", json!({})).await?;
    let names: Vec<String> = listed["tools"]
        .as_array()
        .ok_or(agents::FORMAT)?
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_owned))
        .collect();
    let (candidates, args) = if action == "stop" {
        (
            ["stop_thread", "cancel_thread", "abort_thread", "stop_task"].as_slice(),
            json!({"threadId": thread_id, "id": thread_id}),
        )
    } else {
        (
            [
                "message_thread",
                "send_thread_message",
                "send_message",
                "reply_thread",
            ]
            .as_slice(),
            json!({"threadId": thread_id, "id": thread_id, "text": message, "prompt": message}),
        )
    };
    let tool = pick_tool(&names, candidates)
        .ok_or("Ferramenta de controle indisponível neste ambiente T3 Code.")?;
    let raw = session
        .call("tools/call", json!({"name": tool, "arguments": args}))
        .await?;
    let v = unwrap_mcp_result(&raw)?;
    Ok(v["summary"]
        .as_str()
        .or_else(|| v["status"].as_str())
        .or_else(|| v["text"].as_str())
        .unwrap_or(if action == "stop" {
            "Thread interrompida."
        } else {
            "Mensagem enviada à thread."
        })
        .chars()
        .take(500)
        .collect())
}

fn load_conn(db: &Connection, vault: &github::Vault, pid: i64) -> Result<(String, String)> {
    let (url, secret): (String, Vec<u8>) = db
        .query_row(
            "SELECT url,credential FROM t3_connections WHERE pid=?",
            [pid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(Error(404, "T3 Code não conectado neste projeto."))?;
    let token = vault.open(&format!("t3/{pid}"), secret)?;
    Ok((url, token))
}

async fn run_dispatch(app: &App, pid: i64, run_id: i64) -> Result<Value> {
    let vault = app.vault.clone();
    let (url, token, project, provider, prompt, task_id, actor) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let (url, token) = load_conn(&tx, &vault, pid)?;
            let row: (String, String, String, Option<String>, String) = tx
                .query_row(
                    "SELECT project_ref,provider,prompt,task_id,actor FROM t3_runs
                     WHERE id=? AND pid=? AND status='pending'",
                    params![run_id, pid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?
                .ok_or(Error(409, "Execução já processada ou indisponível."))?;
            tx.execute(
                "UPDATE t3_runs SET status='sending',updated=? WHERE id=?",
                params![now(), run_id],
            )?;
            bump(&tx, pid)?;
            tx.commit()?;
            Ok((url, token, row.0, row.1, row.2, row.3, row.4))
        })
        .await?;
    app.notify(pid);

    net::validate_url(&url, app.site.public.is_some()).await?;
    let _slot = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Aguarde as execuções atuais."))?;

    let outcome = tokio::time::timeout(
        Duration::from_secs(45),
        exec_t3_start(
            &app.agents.client,
            &url,
            &token,
            &project,
            &provider,
            &prompt,
        ),
    )
    .await
    .map_err(|_| "Tempo esgotado ao acionar o T3 Code. Verifique lá antes de repetir.")
    .and_then(|r| r);

    let result = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let at = now();
            match outcome {
                Ok((thread_id, summary)) => {
                    tx.execute(
                        "UPDATE t3_runs SET status='running',thread_id=?,summary=?,updated=? WHERE id=?",
                        params![thread_id, summary, at, run_id],
                    )?;
                    let note = format!(
                        "T3 Code iniciou a execução #{run_id}{}: {summary}",
                        thread_id
                            .as_deref()
                            .map(|t| format!(" ({t})"))
                            .unwrap_or_default()
                    );
                    if let Some(tid) = task_id.as_deref()
                        && let Ok(mut task) = load(&tx, pid, tid)
                    {
                        if task["status"] == "queued" {
                            task["status"] = json!("working");
                        }
                        history(&mut task)?.push(json!({
                            "actor": actor,
                            "action": "t3",
                            "note": note,
                            "created": at
                        }));
                        save(&tx, &task)?;
                    }
                    post(
                        &tx,
                        pid,
                        &actor,
                        &note,
                        actor.starts_with('@'),
                        task_id.as_deref(),
                    )?;
                    projects::log(&tx, pid, &actor, "Enviou para o T3 Code", &format!("#{run_id}"))?;
                    bump(&tx, pid)?;
                    tx.commit()?;
                    Ok(json!({"id": run_id, "status": "running", "threadId": thread_id, "summary": summary}))
                }
                Err(msg) => {
                    tx.execute(
                        "UPDATE t3_runs SET status='failed',summary=?,updated=? WHERE id=?",
                        params![msg, at, run_id],
                    )?;
                    bump(&tx, pid)?;
                    tx.commit()?;
                    Err(Error(502, msg))
                }
            }
        })
        .await;
    app.notify(pid);
    result
}

pub(crate) struct DispatchReq {
    pub pid: i64,
    pub actor: String,
    pub direct: bool,
    pub task_id: Option<String>,
    pub project: String,
    pub provider: String,
    pub prompt: String,
    pub rid: String,
}

/// Inserts a T3 Code run request from either a human or a bot.
pub(crate) async fn enqueue_and_maybe_run(app: &App, req: DispatchReq) -> Result<Value> {
    let pid = req.pid;
    let actor = req.actor;
    let direct = req.direct;
    let task_id = req.task_id;
    let prompt = req.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > 2000 {
        return Err(Error(
            400,
            "Descreva a tarefa para o T3 Code (até 2000 caracteres).",
        ));
    }
    let project = req.project.trim().chars().take(120).collect::<String>();
    let provider = req.provider.trim().chars().take(64).collect::<String>();
    let rid = if req.rid.trim().is_empty() {
        format!("t3-{}", auth::random())
    } else {
        req.rid.trim().chars().take(96).collect()
    };

    let (run_id, existing_status) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let connected: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM t3_connections WHERE pid=?)",
                [pid],
                |r| r.get(0),
            )?;
            if !connected {
                return Err(Error(404, "Conecte o T3 Code em Integrações primeiro."));
            }
            if let Some(tid) = task_id.as_deref() {
                let _ = load(&tx, pid, tid)?;
            }
            if let Some((id, status)) = tx
                .query_row(
                    "SELECT id,status FROM t3_runs WHERE pid=? AND actor=? AND rid=?",
                    params![pid, actor, rid],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                return Ok((id, Some(status)));
            }
            let at = now();
            tx.execute(
                "INSERT INTO t3_runs(pid,task_id,actor,project_ref,provider,prompt,status,rid,created,updated)
                 VALUES(?,?,?,?,?,?,'pending',?,?,?)",
                params![pid, task_id, actor, project, provider, prompt, rid, at, at],
            )?;
            let id = tx.last_insert_rowid();
            if !direct {
                projects::log(
                    &tx,
                    pid,
                    &actor,
                    "Propôs execução no T3 Code",
                    &format!("#{id}"),
                )?;
            }
            bump(&tx, pid)?;
            tx.commit()?;
            Ok((id, None))
        })
        .await?;
    app.notify(pid);

    if let Some(status) = existing_status {
        return Ok(json!({"id": run_id, "status": status}));
    }
    if direct {
        run_dispatch(app, pid, run_id).await
    } else {
        Ok(json!({
            "id": run_id,
            "status": "pending",
            "message": "Proposta registrada. Aguardando aprovação humana em Integrações."
        }))
    }
}

/// Called from `/mcp` when an external bot invokes `maracuja_t3_dispatch` or `maracuja_t3_status`.
pub async fn bot(app: &App, key: Vec<u8>, body: Value) -> Result<Response> {
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let name = body["params"]["name"].as_str().unwrap_or("");
    let args = body["params"]
        .get("arguments")
        .cloned()
        .unwrap_or(json!({}));

    let ctx = app
        .sql(move |db| {
            let row: (String, i64) = db
                .query_row(
                    "SELECT b.handle,b.pid FROM bots b JOIN users u ON b.owner=u.id
                     WHERE b.token=? AND b.phase='active'
                     AND (u.admin=1 OR EXISTS(SELECT 1 FROM access a WHERE a.uid=u.id AND a.pid=b.pid AND a.role='member' AND a.proposals=1))",
                    [key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or(Error(401, "Chave inválida ou revogada."))?;
            let direct = bot_granted(db, row.1, &row.0)?.ok_or(DENIED)?;
            Ok((row.0, row.1, direct))
        })
        .await;

    let (handle, pid, direct) = match ctx {
        Ok(v) => v,
        Err(Error(401, s)) => return Err(Error(401, s)),
        Err(Error(_, s)) => {
            return Ok(Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {"isError": true, "content": [{"type": "text", "text": s}]}
            }))
            .into_response());
        }
    };

    let outcome = match name {
        "maracuja_t3_status" => {
            let run_id = args["runId"].as_i64();
            app.sql(move |db| {
                let mut q = db.prepare_cached(
                    "SELECT id,task_id,actor,project_ref,provider,status,thread_id,summary,created,updated
                     FROM t3_runs WHERE pid=?1 AND (?2 IS NULL OR id=?2) ORDER BY id DESC LIMIT 15",
                )?;
                let runs = q
                    .query_map(params![pid, run_id], |r| {
                        Ok(json!({
                            "id": r.get::<_, i64>(0)?,
                            "taskId": r.get::<_, Option<String>>(1)?,
                            "actor": r.get::<_, String>(2)?,
                            "project": r.get::<_, String>(3)?,
                            "provider": r.get::<_, String>(4)?,
                            "status": r.get::<_, String>(5)?,
                            "threadId": r.get::<_, Option<String>>(6)?,
                            "summary": r.get::<_, Option<String>>(7)?,
                            "created": r.get::<_, i64>(8)?,
                            "updated": r.get::<_, i64>(9)?
                        }))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(json!({"runs": runs}))
            })
            .await
        }
        "maracuja_t3_dispatch" => {
            let prompt = text(&args, "prompt").to_string();
            let rid = text(&args, "requestId").to_string();
            if rid.is_empty() {
                Err(Error(400, "Falta requestId."))
            } else {
                let task_id = args["taskId"].as_str().map(str::to_owned);
                let project = text(&args, "project").to_string();
                let provider = text(&args, "provider").to_string();
                enqueue_and_maybe_run(
                    app,
                    DispatchReq {
                        pid,
                        actor: format!("@{handle}"),
                        direct,
                        task_id,
                        project,
                        provider,
                        prompt,
                        rid,
                    },
                )
                .await
            }
        }
        _ => Err(Error(403, "Ferramenta indisponível.")),
    };

    Ok(match outcome {
        Ok(v) => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"content": [{"type": "text", "text": v.to_string()}], "structuredContent": v}
        }))
        .into_response(),
        Err(Error(_, s)) => Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"isError": true, "content": [{"type": "text", "text": s}]}
        }))
        .into_response(),
    })
}

pub async fn api(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let headers = h.clone();
    let u = app.sql(move |db| auth::user(db, &headers)).await?;
    let pid = u.pid;
    let action = text(&v, "action");
    let public = app.site.public.is_some();

    if matches!(
        action,
        "connect" | "disconnect" | "grant" | "approve" | "reject" | "check"
    ) && !u.admin
    {
        return Err(DENIED);
    }
    if matches!(action, "dispatch" | "stop" | "message")
        && !(u.admin || (u.role == "member" && u.proposals))
    {
        return Err(DENIED);
    }

    let out = match action {
        "connect" => {
            let url = net::validate_url(text(&v, "url"), public)
                .await?
                .to_string();
            let token = text(&v, "token")
                .trim_start_matches("Bearer ")
                .trim()
                .to_string();
            let label = {
                let raw = text(&v, "name");
                if raw.is_empty() {
                    "T3 Code".to_string()
                } else {
                    raw.chars().take(64).collect()
                }
            };
            let _slot = app
                .slots
                .try_acquire()
                .map_err(|_| Error(429, "Aguarde as execuções atuais."))?;
            let info = tokio::time::timeout(
                Duration::from_secs(20),
                probe_t3(&app.agents.client, &url, &token),
            )
            .await
            .map_err(|_| Error(504, "Tempo esgotado ao conectar no T3 Code."))?
            .map_err(|s| Error(502, s))?;

            let vault = app.vault.clone();
            let actor = u.name.clone();
            let name_copy = label.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                let secret = vault.seal(&format!("t3/{pid}"), &token)?;
                tx.execute(
                    "INSERT OR REPLACE INTO t3_connections(pid,name,url,credential,updated) VALUES(?,?,?,?,?)",
                    params![pid, name_copy, url, secret, now()],
                )?;
                projects::log(&tx, pid, &actor, "Conectou", &name_copy)?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(pid);
            json!({"connected": true, "name": label, "tools": info["tools"], "projects": info["projects"]})
        }
        "check" => {
            let vault = app.vault.clone();
            let (url, token) = app.sql(move |db| load_conn(db, &vault, pid)).await?;
            net::validate_url(&url, public).await?;
            let _slot = app
                .slots
                .try_acquire()
                .map_err(|_| Error(429, "Aguarde as execuções atuais."))?;
            tokio::time::timeout(
                Duration::from_secs(20),
                probe_t3(&app.agents.client, &url, &token),
            )
            .await
            .map_err(|_| Error(504, "Tempo esgotado ao verificar o T3 Code."))?
            .map_err(|s| Error(502, s))?
        }
        "disconnect" => {
            let actor = u.name.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                tx.execute("DELETE FROM t3_connections WHERE pid=?", [pid])?;
                tx.execute("DELETE FROM t3_grants WHERE pid=?", [pid])?;
                tx.execute(
                    "UPDATE t3_runs SET status='cancelled',updated=? WHERE pid=? AND status='pending'",
                    params![now(), pid],
                )?;
                projects::log(&tx, pid, &actor, "Desconectou", "T3 Code")?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(pid);
            json!({"disconnected": true})
        }
        "grant" => {
            let handle = text(&v, "handle")
                .trim_start_matches('@')
                .to_ascii_lowercase();
            let enabled = v["enabled"].as_bool().unwrap_or(false);
            let direct = v["direct"].as_bool().unwrap_or(false);
            let actor = u.name.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM bots WHERE pid=? AND handle=? AND token IS NOT NULL AND phase='active')",
                    params![pid, handle],
                    |r| r.get(0),
                )?;
                if !exists {
                    return Err(Error(404, "Bot indisponível."));
                }
                if enabled {
                    tx.execute(
                        "INSERT OR REPLACE INTO t3_grants(pid,handle,direct) VALUES(?,?,?)",
                        params![pid, handle, direct],
                    )?;
                } else {
                    tx.execute(
                        "DELETE FROM t3_grants WHERE pid=? AND handle=?",
                        params![pid, handle],
                    )?;
                    tx.execute(
                        "UPDATE t3_runs SET status='cancelled',updated=? WHERE pid=? AND actor=? AND status='pending'",
                        params![now(), pid, format!("@{handle}")],
                    )?;
                }
                projects::log(
                    &tx,
                    pid,
                    &actor,
                    "Ajustou T3 Code de",
                    &format!(
                        "@{handle} · {}",
                        if !enabled {
                            "sem acesso"
                        } else if direct {
                            "execução direta"
                        } else {
                            "com aprovação"
                        }
                    ),
                )?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(pid);
            json!({"ok": true})
        }
        "dispatch" => {
            let prompt = text(&v, "prompt").to_string();
            let task_id = v["taskId"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let project = text(&v, "project").to_string();
            let provider = text(&v, "provider").to_string();
            let rid = text(&v, "requestId").to_string();
            enqueue_and_maybe_run(
                &app,
                DispatchReq {
                    pid,
                    actor: u.name.clone(),
                    direct: true,
                    task_id,
                    project,
                    provider,
                    prompt,
                    rid,
                },
            )
            .await?
        }
        "approve" => {
            let run_id = v["id"].as_i64().ok_or(Error(400, "Escolha o pedido."))?;
            run_dispatch(&app, pid, run_id).await?
        }
        "reject" => {
            let run_id = v["id"].as_i64().ok_or(Error(400, "Escolha o pedido."))?;
            let actor = u.name.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                let n = tx.execute(
                    "UPDATE t3_runs SET status='rejected',updated=? WHERE id=? AND pid=? AND status IN ('pending','unknown')",
                    params![now(), run_id, pid],
                )?;
                if n == 0 {
                    return Err(Error(409, "Pedido já encerrado."));
                }
                projects::log(&tx, pid, &actor, "Recusou T3 Code", &format!("#{run_id}"))?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(pid);
            json!({"id": run_id, "status": "rejected"})
        }
        "stop" | "message" => {
            let run_id = v["id"].as_i64().ok_or(Error(400, "Escolha a execução."))?;
            let msg = text(&v, "text").to_string();
            if action == "message" && msg.is_empty() {
                return Err(Error(400, "Escreva a instrução para a thread."));
            }
            let vault = app.vault.clone();
            let (url, token, thread_id) = app
                .sql(move |db| {
                    let (url, token) = load_conn(db, &vault, pid)?;
                    let tid: Option<String> = db
                        .query_row(
                            "SELECT thread_id FROM t3_runs WHERE id=? AND pid=?",
                            params![run_id, pid],
                            |r| r.get(0),
                        )
                        .optional()?
                        .flatten();
                    let tid = tid.ok_or(Error(409, "Execução sem thread ativa no T3 Code."))?;
                    Ok((url, token, tid))
                })
                .await?;
            net::validate_url(&url, public).await?;
            let summary = tokio::time::timeout(
                Duration::from_secs(30),
                exec_t3_control(&app.agents.client, &url, &token, action, &thread_id, &msg),
            )
            .await
            .map_err(|_| Error(504, "Tempo esgotado ao falar com o T3 Code."))?
            .map_err(|s| Error(502, s))?;
            let is_stop = action == "stop";
            let summary_copy = summary.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                tx.execute(
                    "UPDATE t3_runs SET status=CASE WHEN ? THEN 'stopped' ELSE status END,summary=?,updated=? WHERE id=?",
                    params![is_stop, summary_copy, now(), run_id],
                )?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(pid);
            json!({"id": run_id, "summary": summary, "status": if is_stop { "stopped" } else { "running" }})
        }
        _ => return Err(Error(400, "Ação inválida.")),
    };
    Ok(Json(out))
}
