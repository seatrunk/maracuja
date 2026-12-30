// T3 Code (t3.codes) MCP integration: project connection (with automatic OAuth
// approval/pairing code exchange), per-bot permissions, human-approved or direct
// thread dispatch, status inspection, and stop/message actions.
use super::*;
use crate::board::{bump, history, load, now, post, save};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore as _;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest as _, Sha256};

const DENIED: Error = Error(403, "Acesso ao T3 Code indisponível.");
const T3_PROTOCOL_VERSION: &str = "2025-06-18";
const T3_REDIRECT_URI: &str = "http://127.0.0.1/maracuja-t3-callback";

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS t3_connections(
            pid INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            credential BLOB NOT NULL,
            updated INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS t3_shared(
            id INTEGER PRIMARY KEY CHECK(id=1),
            name TEXT NOT NULL,
            url TEXT NOT NULL,
            credential BLOB NOT NULL,
            aad TEXT NOT NULL,
            updated INTEGER NOT NULL);
        INSERT OR IGNORE INTO t3_shared(id,name,url,credential,aad,updated)
            SELECT 1,name,url,credential,'t3/'||pid,updated FROM t3_connections ORDER BY updated DESC LIMIT 1;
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

fn has_connection(db: &Connection, pid: i64) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM t3_connections WHERE pid=?) OR EXISTS(SELECT 1 FROM t3_shared WHERE id=1)",
        [pid],
        |r| r.get(0),
    )
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}

pub fn summary(db: &Connection, u: &auth::User) -> Result<Value> {
    let parse_row = |name: String, raw: String, updated: i64, shared: bool| {
        let host = reqwest::Url::parse(&raw)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        json!({
            "name": name,
            "host": host,
            "updated": updated,
            "shared": shared
        })
    };
    let dedicated = db
        .query_row(
            "SELECT name,url,updated FROM t3_connections WHERE pid=?",
            [u.pid],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?;
    let shared_row = if dedicated.is_none() {
        db.query_row(
            "SELECT name,url,updated FROM t3_shared WHERE id=1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()?
    } else {
        None
    };
    let conn = if let Some((name, raw, updated)) = dedicated {
        Some(parse_row(name, raw, updated, false))
    } else {
        shared_row.map(|(name, raw, updated)| parse_row(name, raw, updated, true))
    };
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
    if !has_connection(db, pid)? {
        return Ok(None);
    }
    db.query_row(
        "SELECT g.direct FROM t3_grants g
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

async fn t3_send(req: reqwest::RequestBuilder) -> agents::Reply<reqwest::Response> {
    let resp = req
        .send()
        .await
        .map_err(|_| "Não foi possível alcançar o T3 Code. Confira a URL HTTPS e se o T3 Connect está ativo.")?;
    match resp.status().as_u16() {
        200..=299 => Ok(resp),
        401 => Err(
            "O T3 Code recusou a credencial (401). Gere um código em T3 Code -> Use in another app (MCP) ou 't3 auth pairing create' (tokens de 't3 auth session issue' não funcionam no /mcp).",
        ),
        403 => Err(
            "Acesso negado pelo T3 Code (403). Confira as permissões de acesso remoto no T3 Code.",
        ),
        404 => Err("Endpoint MCP não encontrado (404). Confira se a URL termina em /mcp."),
        429 => Err("O T3 Code limitou as chamadas. Aguarde um instante e tente novamente."),
        500..=599 => Err(
            "O túnel ou servidor do T3 Code não respondeu (HTTP 5xx). Verifique se o T3 Code está aberto e o T3 Connect ativo.",
        ),
        _ => Err("O T3 Code retornou um erro inesperado. Confira a URL e tente novamente."),
    }
}

impl Session {
    async fn tool_names(&mut self) -> agents::Reply<Vec<String>> {
        let mut names = Vec::new();
        let mut params = json!({});
        for _ in 0..16 {
            let page = self.call("tools/list", params).await?;
            let tools = page["tools"].as_array().ok_or(agents::FORMAT)?;
            names.extend(
                tools
                    .iter()
                    .filter_map(|t| t["name"].as_str().map(str::to_owned)),
            );
            let Some(cursor) = page["nextCursor"].as_str().filter(|s| !s.is_empty()) else {
                return Ok(names);
            };
            params = json!({"cursor": cursor});
        }
        Err(agents::FORMAT)
    }

    async fn tool(&mut self, name: &str, arguments: Value) -> agents::Reply<Value> {
        let result = self
            .call("tools/call", json!({"name": name, "arguments": arguments}))
            .await?;
        unwrap_mcp_result(&result)
    }

    async fn send(&mut self, body: Value) -> agents::Reply<reqwest::Response> {
        let req = self
            .base
            .try_clone()
            .ok_or("Falha ao preparar chamada ao T3 Code.")?;
        t3_send(req.json(&body)).await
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

fn origin_of(url: &reqwest::Url) -> Result<String> {
    let host = url
        .host_str()
        .ok_or(Error(400, "URL do T3 Code sem servidor."))?;
    let host_part = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    Ok(match url.port() {
        Some(port) => format!("{}://{host_part}:{port}", url.scheme()),
        None => format!("{}://{host_part}", url.scheme()),
    })
}

fn normalize_t3_url_parsed(mut url: reqwest::Url) -> Result<(String, String)> {
    let path = url.path().trim_end_matches('/');
    if path.is_empty() {
        url.set_path("/mcp");
    } else if path != url.path() {
        let trimmed = path.to_string();
        url.set_path(&trimmed);
    }
    let issuer = origin_of(&url)?;
    Ok((issuer, url.to_string()))
}

async fn validate_t3_url(raw: &str, public: bool) -> Result<(String, String)> {
    let validated = net::validate_url(raw, public).await.map_err(|e| {
        if public {
            let lower = raw.trim().to_ascii_lowercase();
            if lower.starts_with("http://")
                || lower.contains("localhost")
                || lower.contains("127.0.0.1")
                || lower.contains("[::1]")
            {
                return Error(
                    400,
                    "Em ambiente hospedado, use o endereço HTTPS público do T3 Code (ative o T3 Connect em Settings -> Access).",
                );
            }
        }
        e
    })?;
    normalize_t3_url_parsed(validated)
}

/// Parses T3 Code's one-time MCP approval codes (`AUTO-...`, `FULL-...`, `SUPERVISED-...`, `EDITS-...`, `READ-...`).
fn parse_t3_approval_code(raw: &str) -> Option<(&'static str, String)> {
    let trimmed = raw.trim();
    let (prefix, rest) = trimmed.split_once('-')?;
    if rest.len() < 8 || !rest.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let (access, canonical_prefix) = match prefix.to_ascii_uppercase().as_str() {
        "READ" => ("read-only", "READ"),
        "SUPERVISED" => ("approval-required", "SUPERVISED"),
        "EDITS" => ("auto-accept-edits", "EDITS"),
        "AUTO" => ("auto", "AUTO"),
        "FULL" => ("full-access", "FULL"),
        _ => return None,
    };
    Some((
        access,
        format!("{canonical_prefix}-{}", rest.to_ascii_uppercase()),
    ))
}

fn form_urlencoded(pairs: &[(&str, &str)]) -> String {
    let mut url = reqwest::Url::parse("http://localhost/").expect("static url");
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in pairs {
            q.append_pair(k, v);
        }
    }
    url.query().unwrap_or("").to_string()
}

fn random_b64url(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

enum ExchangeErr {
    NotOAuthServer,
    Failed(&'static str),
}

/// Exchanges a one-time T3 Code approval/pairing code for a long-lived `mcp-client` Bearer token
/// via T3 Code's headless OAuth 2.1 + PKCE flow (`/oauth/mcp/register` -> `/oauth/mcp/decision` -> `/oauth/mcp/token`).
async fn exchange_t3_pairing_code(
    client: &reqwest::Client,
    issuer: &str,
    mcp_url: &str,
    code: &str,
    access: &str,
) -> std::result::Result<String, ExchangeErr> {
    let reg_resp = client
        .post(format!("{issuer}/oauth/mcp/register"))
        .json(&json!({
            "client_name": "Maracujá",
            "redirect_uris": [T3_REDIRECT_URI]
        }))
        .send()
        .await
        .map_err(|_| {
            ExchangeErr::Failed(
                "Não foi possível alcançar o T3 Code para registrar a conexão MCP. Confira a URL e se o T3 Connect está ativo.",
            )
        })?;
    let reg_status = reg_resp.status().as_u16();
    if matches!(reg_status, 404 | 405) {
        return Err(ExchangeErr::NotOAuthServer);
    }
    if !(200..=299).contains(&reg_status) {
        return Err(ExchangeErr::Failed(if reg_status >= 500 {
            "O túnel ou servidor do T3 Code não respondeu (HTTP 5xx). Verifique se o T3 Code está aberto e o T3 Connect ativo."
        } else {
            "O T3 Code recusou o registro da conexão MCP."
        }));
    }
    let reg_json: Value = reg_resp
        .json()
        .await
        .map_err(|_| ExchangeErr::Failed("Resposta inesperada ao registrar cliente no T3 Code."))?;
    let client_id = reg_json["client_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(ExchangeErr::Failed(
            "O T3 Code não retornou client_id no registro OAuth.",
        ))?;

    let verifier = random_b64url(32);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random_b64url(16);

    let dec_resp = client
        .post(format!("{issuer}/oauth/mcp/decision"))
        .json(&json!({
            "authorization": {
                "response_type": "code",
                "client_id": client_id,
                "redirect_uri": T3_REDIRECT_URI,
                "code_challenge": challenge,
                "code_challenge_method": "S256",
                "state": state,
                "resource": mcp_url
            },
            "decision": {
                "_tag": "pairing-code",
                "access": access,
                "code": code
            }
        }))
        .send()
        .await
        .map_err(|_| {
            ExchangeErr::Failed("A conexão caiu ao validar o código de aprovação no T3 Code.")
        })?;
    let dec_status = dec_resp.status().as_u16();
    if !(200..=299).contains(&dec_status) {
        return Err(ExchangeErr::Failed(if dec_status >= 500 {
            "O túnel ou servidor do T3 Code retornou erro (HTTP 5xx) ao validar o código."
        } else {
            "Código de aprovação inválido, expirado ou já usado. Gere um novo código no T3 Code (Use in another app -> Get code) e tente novamente."
        }));
    }
    let dec_json: Value = dec_resp
        .json()
        .await
        .map_err(|_| ExchangeErr::Failed("Resposta inesperada ao aprovar código no T3 Code."))?;
    let redirect_to = dec_json["redirectTo"].as_str().ok_or(ExchangeErr::Failed(
        "O T3 Code não retornou o redirecionamento de aprovação.",
    ))?;
    let redirect_url = reqwest::Url::parse(redirect_to)
        .map_err(|_| ExchangeErr::Failed("Endereço de retorno inválido recebido do T3 Code."))?;
    let mut auth_code = None;
    let mut returned_state = None;
    let mut oauth_error = None;
    for (k, v) in redirect_url.query_pairs() {
        match k.as_ref() {
            "code" => auth_code = Some(v.into_owned()),
            "state" => returned_state = Some(v.into_owned()),
            "error" => oauth_error = Some(v.into_owned()),
            _ => {}
        }
    }
    if oauth_error.is_some() || returned_state.as_deref() != Some(state.as_str()) {
        return Err(ExchangeErr::Failed(
            "O T3 Code recusou a autorização. Confira o código de aprovação e tente novamente.",
        ));
    }
    let auth_code = auth_code.ok_or(ExchangeErr::Failed(
        "O T3 Code não retornou o código de autorização OAuth.",
    ))?;

    let token_body = form_urlencoded(&[
        ("grant_type", "authorization_code"),
        ("code", &auth_code),
        ("redirect_uri", T3_REDIRECT_URI),
        ("client_id", client_id),
        ("code_verifier", &verifier),
        ("resource", mcp_url),
    ]);
    let tok_resp = client
        .post(format!("{issuer}/oauth/mcp/token"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(token_body)
        .send()
        .await
        .map_err(|_| {
            ExchangeErr::Failed("A conexão caiu ao trocar o código pelo token no T3 Code.")
        })?;
    if !tok_resp.status().is_success() {
        return Err(ExchangeErr::Failed(
            "O T3 Code recusou a troca do código pelo token MCP. Gere um novo código e tente novamente.",
        ));
    }
    let tok_json: Value = tok_resp
        .json()
        .await
        .map_err(|_| ExchangeErr::Failed("Resposta inválida ao emitir token MCP do T3 Code."))?;
    tok_json["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or(ExchangeErr::Failed("O T3 Code não retornou access_token."))
}

async fn resolve_t3_credential(
    client: &reqwest::Client,
    issuer: &str,
    mcp_url: &str,
    raw_token: &str,
) -> agents::Reply<String> {
    let cred = raw_token.trim_start_matches("Bearer ").trim();
    if cred.is_empty() {
        return Ok(String::new());
    }
    if let Some((access, canonical)) = parse_t3_approval_code(cred) {
        return match exchange_t3_pairing_code(client, issuer, mcp_url, &canonical, access).await {
            Ok(tok) => Ok(tok),
            Err(ExchangeErr::NotOAuthServer) => Err(
                "Este servidor não expõe o fluxo OAuth do T3 Code (/oauth/mcp/register). Confira se a URL aponta para um servidor T3 Code.",
            ),
            Err(ExchangeErr::Failed(msg)) => Err(msg),
        };
    }
    // T3 Code MCP client session tokens are `<payload>.<signature>` (always contain `.`).
    // A bare secret without `.` may be a plain T3 pairing code (`t3 auth pairing create`)
    // or a static Bearer token for a custom/local MCP server.
    if !cred.contains('.') {
        match exchange_t3_pairing_code(client, issuer, mcp_url, cred, "auto").await {
            Ok(tok) => return Ok(tok),
            Err(ExchangeErr::NotOAuthServer) => return Ok(cred.to_string()),
            Err(ExchangeErr::Failed(msg)) => return Err(msg),
        }
    }
    Ok(cred.to_string())
}

async fn revoke_t3_token(client: &reqwest::Client, mcp_url: &str, token: &str) {
    if token.is_empty() {
        return;
    }
    let Ok(parsed) = reqwest::Url::parse(mcp_url) else {
        return;
    };
    let Ok(issuer) = origin_of(&parsed) else {
        return;
    };
    let body = form_urlencoded(&[("token", token), ("token_type_hint", "access_token")]);
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        client
            .post(format!("{issuer}/oauth/mcp/revoke"))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
            .send(),
    )
    .await;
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
            "protocolVersion": T3_PROTOCOL_VERSION,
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
        .filter(|v| {
            matches!(
                *v,
                "2026-07-28" | "2025-11-25" | "2025-06-18" | "2025-03-26"
            )
        })
        .unwrap_or(T3_PROTOCOL_VERSION);
    session.base = session.base.header("MCP-Protocol-Version", version);
    let _ = session
        .send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
        .await;
    Ok(session)
}

fn unwrap_mcp_result(result: &Value) -> agents::Reply<Value> {
    if result["isError"] == true {
        // T3 reports selection failures as text. Never forward provider details to the channel.
        if let Some(detail) = result["content"][0]["text"]
            .as_str()
            .and_then(|s| s.strip_prefix("Model "))
        {
            if detail.contains(" is not advertised by provider ") {
                return Err(
                    "Modelo indisponível nesse provedor. Confira o ID do modelo no T3 Code.",
                );
            }
            if detail.contains(" on provider ") && detail.contains(" rejected options:") {
                return Err(
                    "O T3 Code recusou as opções do modelo. Confira o esforço selecionado.",
                );
            }
        }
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

async fn list_t3_projects(session: &mut Session, names: &[String]) -> Vec<Value> {
    let Some(list_proj) = pick_tool(
        names,
        &[
            "t3_project_list",
            "list_projects",
            "projects_list",
            "get_projects",
        ],
    ) else {
        return vec![];
    };
    let Ok(res) = session
        .call("tools/call", json!({"name": list_proj, "arguments": {}}))
        .await
    else {
        return vec![];
    };
    let Ok(v) = unwrap_mcp_result(&res) else {
        return vec![];
    };
    v.get("projects")
        .and_then(Value::as_array)
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn resolve_project_id(projects: &[Value], wanted: &str) -> Option<String> {
    let needle = wanted.trim();
    if !needle.is_empty() {
        let lower = needle.to_ascii_lowercase();
        for p in projects {
            if let Some(id) = p["id"].as_str()
                && id == needle
            {
                return Some(id.to_string());
            }
        }
        for p in projects {
            let title = p["title"]
                .as_str()
                .or_else(|| p["name"].as_str())
                .unwrap_or("");
            if title.to_ascii_lowercase() == lower
                && let Some(id) = p["id"].as_str()
            {
                return Some(id.to_string());
            }
        }
        for p in projects {
            let hay = format!(
                "{} {}",
                p["title"]
                    .as_str()
                    .or_else(|| p["name"].as_str())
                    .unwrap_or(""),
                p["workspaceRoot"].as_str().unwrap_or("")
            )
            .to_ascii_lowercase();
            if hay.contains(&lower)
                && let Some(id) = p["id"].as_str()
            {
                return Some(id.to_string());
            }
        }
        return Some(needle.to_string());
    }
    projects
        .first()
        .and_then(|p| p["id"].as_str())
        .map(str::to_owned)
}

// Preserve existing remote routes. New connections cannot select the retired CLI.
pub(crate) fn check_new_provider(provider: &str) -> Result<()> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "gemini" | "gemini-cli" | "gemini cli" => {
            Err(Error(400, "CLI descontinuada. Escolha outro provedor."))
        }
        _ => Ok(()),
    }
}

fn apply_provider_target(target: &mut Value, provider: &str) {
    let p = provider.trim();
    if p.is_empty() {
        return;
    }
    match p.to_ascii_lowercase().as_str() {
        "claude" | "claude-code" | "claude code" | "claudeagent" => {
            target["driverKind"] = json!("claudeAgent");
        }
        "codex" => {
            target["driverKind"] = json!("codex");
        }
        "antigravity" | "agy" => {
            target["driverKind"] = json!("antigravity");
        }
        "opencode" => {
            target["driverKind"] = json!("opencode");
        }
        "cursor" => {
            target["driverKind"] = json!("cursor");
        }
        "muse" | "meta muse" | "meta-muse" => {
            target["driverKind"] = json!("muse");
        }
        "copilot" | "github copilot" => {
            target["driverKind"] = json!("copilot");
        }
        "gemini" | "gemini-cli" | "gemini cli" => {
            target["driverKind"] = json!("gemini");
        }
        _ => {
            target["model"] = json!(p);
        }
    }
}

pub(crate) struct T3Turn<'a> {
    pub request_id: &'a str,
    pub existing_thread: Option<&'a str>,
    pub project: &'a str,
    pub driver: &'a str,
    pub model: &'a str,
    pub effort: &'a str,
    pub title: &'a str,
    pub prompt: &'a str,
}

pub(crate) struct BotRun {
    pub thread_id: String,
    pub reply: agents::Reply<String>,
}

// The shared harness catalog and existing profiles use Antigravity's display names.
// Only translate those names at the T3 boundary. Custom IDs must pass through as given.
fn t3_model_id<'a>(driver: &str, model: &'a str) -> &'a str {
    let model = model.trim();
    match (driver, model) {
        ("antigravity", "Gemini 4 Neon") => "gemini-4-neon",
        ("antigravity", "Gemini 4 Carbon") => "gemini-4-carbon",
        ("antigravity", "Gemini 4 Hydrogen") => "gemini-4-hydrogen",
        _ => model,
    }
}

async fn model_selection(
    session: &mut Session,
    names: &[String],
    turn: &T3Turn<'_>,
) -> agents::Reply<Option<Value>> {
    let driver = turn.driver.trim();
    let mut target = json!({});
    apply_provider_target(&mut target, driver);
    let instance = target["driverKind"].as_str().unwrap_or(driver);
    let model = t3_model_id(instance, turn.model);
    if instance.is_empty() && model.is_empty() {
        return Ok(None);
    }
    let mut selection = json!({"instanceId": instance, "model": model});
    if instance.is_empty() || model.is_empty() {
        if !names.iter().any(|s| s == "orchestrator_capabilities") {
            return Err("Especifique o provedor e o modelo do T3 Code.");
        }
        let query = if model.is_empty() {
            json!({})
        } else {
            json!({"search":model})
        };
        let catalog = session.tool("orchestrator_capabilities", query).await?;
        let mut providers = catalog["providers"]
            .as_array()
            .ok_or(agents::FORMAT)?
            .iter()
            .filter(|p| {
                if instance.is_empty() {
                    p["models"]
                        .as_array()
                        .is_some_and(|ms| ms.iter().any(|m| m["id"] == model))
                } else {
                    p["providerInstanceId"] == instance
                }
            });
        let provider = providers
            .next()
            .ok_or("Provedor ou modelo indisponível no T3 Code.")?;
        if providers.next().is_some() {
            return Err(
                "Modelo disponível em mais de um provedor. Especifique o provedor no T3 Code.",
            );
        }
        selection["instanceId"] = json!(
            provider["providerInstanceId"]
                .as_str()
                .ok_or(agents::FORMAT)?
        );
        if model.is_empty() {
            let models = provider["models"].as_array().ok_or(agents::FORMAT)?;
            let picked = models
                .iter()
                .find(|m| m["favorite"] == true)
                .or_else(|| models.first());
            selection["model"] = json!(
                picked
                    .and_then(|m| m["id"].as_str())
                    .ok_or("Informe o modelo do T3 Code.")?
            );
        }
    }
    if !turn.effort.trim().is_empty() {
        let id = match instance {
            "claudeAgent" => "effort",
            "antigravity" => "thought_level",
            "opencode" => "variant",
            _ => "reasoningEffort",
        };
        selection["options"] = json!([{"id":id, "value":turn.effort.trim()}]);
    }
    Ok(Some(selection))
}

async fn launch_external(
    session: &mut Session,
    names: &[String],
    turn: &T3Turn<'_>,
) -> agents::Reply<Value> {
    let mut args = json!({
        "title": turn.title,
        "message": turn.prompt,
        "clientRequestId": turn.request_id
    });
    let project = turn.project.trim();
    if project.is_empty() {
        // An external client has no parent workspace to inherit.
        args["scratch"] = json!(true);
    } else {
        let projects = list_t3_projects(session, names).await;
        let mut matches = projects.iter().filter(|p| {
            ["id", "title", "name", "workspaceRoot"].iter().any(|k| {
                p[*k]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(project))
            })
        });
        let id = matches
            .next()
            .and_then(|p| p["id"].as_str())
            .unwrap_or(project);
        if matches.next().is_some() {
            return Err("Há mais de um projeto com esse nome no T3 Code. Informe o ID.");
        }
        args["projectId"] = json!(id);
    }

    if let Some(selection) = model_selection(session, names, turn).await? {
        args["modelSelection"] = selection;
    }
    session.tool("t3_thread_launch", args).await
}

fn assistant_reply(page: &Value, run: Option<&str>, strict: bool) -> Option<String> {
    for key in ["items", "messages"] {
        let Some(items) = page[key].as_array() else {
            continue;
        };
        for item in items.iter().rev() {
            let id = item["runId"].as_str();
            if (strict || id.is_some()) && id != run {
                continue;
            }
            let role = item["role"]
                .as_str()
                .or_else(|| item["author"].as_str())
                .or_else(|| item["type"].as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                role.as_str(),
                "assistant_message" | "assistant" | "agent" | "model" | "bot"
            ) && let Some(text) = item["text"]
                .as_str()
                .or_else(|| item["content"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(text.chars().take(800).collect());
            }
        }
    }
    None
}

async fn read_bot_reply(
    session: &mut Session,
    thread: &str,
    run: Option<&str>,
    wait: bool,
    strict: bool,
) -> agents::Reply<String> {
    if strict && run.is_none() {
        return Err("O T3 Code abriu a conversa sem iniciar a execução.");
    }
    if wait {
        let mut args = json!({"threadId": thread, "timeoutMs": 45000});
        if let Some(id) = run {
            args["runId"] = json!(id);
        }
        for attempt in 0..2 {
            let status = session.tool("t3_thread_wait", args.clone()).await?;
            if status["timedOut"] == true {
                if attempt == 0 {
                    continue;
                }
                return Err(
                    "Tempo de espera esgotado. Confira a execução no T3 Code antes de repetir.",
                );
            }
            if status["threadId"].as_str().is_some_and(|id| id != thread)
                || run
                    .zip(status["runId"].as_str())
                    .is_some_and(|(a, b)| a != b)
            {
                return Err("O T3 Code retornou outra execução.");
            }
            match status["status"].as_str() {
                Some("completed" | "idle") => (),
                Some("waiting") => return Err("A execução aguarda uma decisão no T3 Code."),
                None if !strict => (),
                _ => {
                    return Err(
                        "A execução não terminou com sucesso. Confira a conversa no T3 Code.",
                    );
                }
            }
            break;
        }
    }
    let page = session
        .tool(
            "t3_thread_read",
            json!({
                "threadId": thread, "view": "messages", "limit": 100, "maxCharsPerItem": 2000
            }),
        )
        .await?;
    if page["thread"]["threadId"]
        .as_str()
        .is_some_and(|id| id != thread)
    {
        return Err("O T3 Code retornou outra conversa.");
    }
    assistant_reply(&page, run, strict).ok_or("O T3 Code não devolveu resposta para esta menção.")
}

pub(crate) async fn run_bot_turn(
    client: &reqwest::Client,
    url: &str,
    token: &str,
    turn: T3Turn<'_>,
) -> agents::Reply<BotRun> {
    let mut session = connect_mcp(client, url, token).await?;
    let names = session.tool_names().await?;
    let has = |name| names.iter().any(|s| s == name);
    let external = has("t3_thread_launch");
    let existing = turn.existing_thread.filter(|s| !s.trim().is_empty());
    if !external && !has("t3_create_threads") && existing.is_none() {
        // Custom gateways that implement a synchronous start tool.
        let (thread_id, summary) =
            start_custom(&mut session, &names, turn.project, turn.driver, turn.prompt).await?;
        return Ok(BotRun {
            thread_id: thread_id.unwrap_or_default(),
            reply: Ok(summary),
        });
    }
    if !has("t3_thread_read") || (external && !has("t3_thread_wait")) {
        return Err("Esta conexão não permite acompanhar respostas no T3 Code.");
    }
    let started = if let Some(thread) = existing {
        // A failed send may have reached T3. Never launch another thread to retry it.
        if !has("t3_thread_send") {
            return Err("Esta conexão não permite continuar a conversa no T3 Code.");
        }
        session.tool("t3_thread_send", json!({
            "threadId":thread, "message":turn.prompt, "mode":"auto", "clientRequestId":turn.request_id
        })).await?
    } else if external {
        launch_external(&mut session, &names, &turn).await?
    } else {
        let projects = list_t3_projects(&mut session, &names).await;
        let project_id = resolve_project_id(&projects, turn.project).ok_or(
            "Nenhum projeto aberto no T3 Code. Abra um projeto lá ou informe o ID do projeto.",
        )?;
        let mut target = json!({"projectId": project_id});
        apply_provider_target(&mut target, turn.driver);
        let model = t3_model_id(text(&target, "driverKind"), turn.model);
        if !model.is_empty() {
            target["model"] = json!(model);
        }
        if !turn.effort.trim().is_empty() {
            let key = match text(&target, "driverKind") {
                "antigravity" => "thought_level",
                "opencode" => "variant",
                _ => "reasoningEffort",
            };
            target["options"] = json!({(key): turn.effort.trim()});
        }
        let v = session
            .tool(
                "t3_create_threads",
                json!({
                    "threads": [{"title":turn.title,"prompt":turn.prompt,"target":target}]
                }),
            )
            .await?;
        v["threads"]
            .as_array()
            .and_then(|arr| arr.first())
            .cloned()
            .unwrap_or(v)
    };
    let thread_id = started["threadId"]
        .as_str()
        .or(existing)
        .or_else(|| started["id"].as_str())
        .filter(|s| !s.trim().is_empty() && s.len() <= 256)
        .ok_or("O T3 Code não devolveu o identificador da thread.")?
        .to_owned();
    if existing.is_some_and(|id| id != thread_id) {
        return Err("O T3 Code retornou outra conversa.");
    }
    let run = started["runId"].as_str().filter(|s| !s.is_empty());
    let reply = read_bot_reply(
        &mut session,
        &thread_id,
        run,
        has("t3_thread_wait"),
        external,
    )
    .await;
    Ok(BotRun { thread_id, reply })
}

async fn probe_t3(client: &reqwest::Client, url: &str, token: &str) -> agents::Reply<Value> {
    let mut session = connect_mcp(client, url, token).await?;
    let names = session.tool_names().await?;
    let projects = list_t3_projects(&mut session, &names).await;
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
    request_id: &str,
) -> agents::Reply<(Option<String>, String)> {
    let mut session = connect_mcp(client, url, token).await?;
    let names = session.tool_names().await?;

    if names.iter().any(|n| n == "t3_thread_launch") {
        let mut target = json!({});
        apply_provider_target(&mut target, provider);
        let turn = T3Turn {
            request_id,
            existing_thread: None,
            project,
            driver: text(&target, "driverKind"),
            model: text(&target, "model"),
            effort: "",
            title: "Maracujá",
            prompt,
        };
        let started = launch_external(&mut session, &names, &turn).await?;
        let tid = text(&started, "threadId");
        if tid.is_empty() || text(&started, "runId").is_empty() {
            return Err("O T3 Code não confirmou o início da execução.");
        }
        return Ok((
            Some(tid.to_owned()),
            "Execução iniciada no T3 Code.".to_owned(),
        ));
    }
    if names.iter().any(|n| n == "t3_create_threads") {
        let projects = list_t3_projects(&mut session, &names).await;
        let project_id = resolve_project_id(&projects, project).ok_or(
            "Nenhum projeto aberto no T3 Code. Abra um projeto lá ou informe o ID do projeto.",
        )?;
        let mut target = json!({"projectId": project_id});
        apply_provider_target(&mut target, provider);
        let raw = session
            .call(
                "tools/call",
                json!({
                    "name": "t3_create_threads",
                    "arguments": {
                        "threads": [{
                            "prompt": prompt,
                            "target": target
                        }]
                    }
                }),
            )
            .await?;
        let v = unwrap_mcp_result(&raw)?;
        let first = v["threads"]
            .as_array()
            .and_then(|arr| arr.first())
            .unwrap_or(&v);
        let thread_id = first["threadId"]
            .as_str()
            .or_else(|| first["id"].as_str())
            .map(|s| s.chars().take(128).collect::<String>());
        let title = first["title"].as_str().unwrap_or("").trim();
        let status = first["status"].as_str().unwrap_or("iniciada").trim();
        let summary = if !title.is_empty() {
            format!("{title} ({status})")
        } else {
            format!("Thread no T3 Code ({status}).")
        }
        .chars()
        .take(500)
        .collect::<String>();
        return Ok((thread_id, summary));
    }

    start_custom(&mut session, &names, project, provider, prompt).await
}

async fn start_custom(
    session: &mut Session,
    names: &[String],
    project: &str,
    provider: &str,
    prompt: &str,
) -> agents::Reply<(Option<String>, String)> {
    let tool = pick_tool(
        names,
        &[
            "start_thread",
            "create_thread",
            "launch_thread",
            "start_task",
            "run_task",
            "send_message",
        ],
    )
    .ok_or("O servidor T3 Code não expôs ferramenta para iniciar threads. Confira o nível de acesso no T3 Code (use Auto ou Supervised, não Read-only).")?;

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
    let names = session.tool_names().await?;

    let (tool, args) = if action == "stop" {
        if names.iter().any(|n| n == "t3_thread_interrupt") {
            (
                "t3_thread_interrupt",
                json!({"threadId": thread_id, "stop": true}),
            )
        } else {
            let found = pick_tool(
                &names,
                &["stop_thread", "cancel_thread", "abort_thread", "stop_task"],
            )
            .ok_or("Ferramenta para interromper threads indisponível neste ambiente T3 Code.")?;
            (found, json!({"threadId": thread_id, "id": thread_id}))
        }
    } else if names.iter().any(|n| n == "t3_thread_send") {
        (
            "t3_thread_send",
            json!({"threadId": thread_id, "message": message}),
        )
    } else {
        let found = pick_tool(
            &names,
            &[
                "message_thread",
                "send_thread_message",
                "send_message",
                "reply_thread",
            ],
        )
        .ok_or("Ferramenta para enviar mensagens indisponível neste ambiente T3 Code.")?;
        (
            found,
            json!({"threadId": thread_id, "id": thread_id, "text": message, "prompt": message}),
        )
    };

    let raw = session
        .call("tools/call", json!({"name": tool, "arguments": args}))
        .await?;
    let v = unwrap_mcp_result(&raw)?;
    Ok(v["summary"]
        .as_str()
        .or_else(|| v["delivery"].as_str())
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

pub(crate) fn load_conn(
    db: &Connection,
    vault: &github::Vault,
    pid: i64,
) -> Result<(String, String)> {
    if let Some((url, secret)) = db
        .query_row(
            "SELECT url,credential FROM t3_connections WHERE pid=?",
            [pid],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
        )
        .optional()?
    {
        let token = vault.open(&format!("t3/{pid}"), secret)?;
        return Ok((url, token));
    }
    let (url, secret, aad): (String, Vec<u8>, String) = db
        .query_row(
            "SELECT url,credential,aad FROM t3_shared WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Error(404, "T3 Code não conectado neste workspace."))?;
    let token = vault.open(&aad, secret)?;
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
            &format!("maracuja:dispatch:{pid}:{run_id}"),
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
    check_new_provider(&provider)?;
    let rid = if req.rid.trim().is_empty() {
        format!("t3-{}", auth::random())
    } else {
        req.rid.trim().chars().take(96).collect()
    };

    let (run_id, existing_status) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let connected = has_connection(&tx, pid)?;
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
                     WHERE (b.token=?1 OR EXISTS(SELECT 1 FROM bot_tokens bt WHERE bt.handle=b.handle AND bt.token=?1))
                       AND b.phase='active'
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
            let (issuer, url) = validate_t3_url(text(&v, "url"), public).await?;
            let raw_token = text(&v, "token").to_string();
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
            let token = tokio::time::timeout(
                Duration::from_secs(20),
                resolve_t3_credential(&app.agents.client, &issuer, &url, &raw_token),
            )
            .await
            .map_err(|_| Error(504, "Tempo esgotado ao autenticar no T3 Code."))?
            .map_err(|s| Error(502, s))?;
            let info = tokio::time::timeout(
                Duration::from_secs(20),
                probe_t3(&app.agents.client, &url, &token),
            )
            .await
            .map_err(|_| Error(504, "Tempo esgotado ao conectar no T3 Code."))?
            .map_err(|s| Error(502, s))?;

            let shared = v["shared"].as_bool().unwrap_or(true);
            let vault = app.vault.clone();
            let actor = u.name.clone();
            let name_copy = label.clone();
            app.sql(move |db| {
                let tx = db.transaction()?;
                if shared {
                    let secret = vault.seal("t3/shared", &token)?;
                    tx.execute("DELETE FROM t3_connections WHERE pid=?", [pid])?;
                    tx.execute(
                        "INSERT OR REPLACE INTO t3_shared(id,name,url,credential,aad,updated) VALUES(1,?,?,?,'t3/shared',?)",
                        params![name_copy, url, secret, now()],
                    )?;
                } else {
                    let secret = vault.seal(&format!("t3/{pid}"), &token)?;
                    tx.execute(
                        "INSERT OR REPLACE INTO t3_connections(pid,name,url,credential,updated) VALUES(?,?,?,?,?)",
                        params![pid, name_copy, url, secret, now()],
                    )?;
                }
                projects::log(&tx, pid, &actor, "Conectou", &name_copy)?;
                bump(&tx, pid)?;
                tx.commit()?;
                Ok(())
            })
            .await?;
            app.notify(if shared { 0 } else { pid });
            json!({"connected": true, "shared": shared, "name": label, "tools": info["tools"], "projects": info["projects"]})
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
            let vault = app.vault.clone();
            let old = app
                .sql(move |db| Ok(load_conn(db, &vault, pid).ok()))
                .await?;
            if let Some((url, token)) = old
                && net::validate_url(&url, public).await.is_ok()
            {
                revoke_t3_token(&app.agents.client, &url, &token).await;
            }
            let actor = u.name.clone();
            let cleared_shared = app
                .sql(move |db| {
                    let tx = db.transaction()?;
                    let removed_dedicated =
                        tx.execute("DELETE FROM t3_connections WHERE pid=?", [pid])?;
                    let mut cleared_shared = false;
                    if removed_dedicated == 0 {
                        cleared_shared = tx.execute("DELETE FROM t3_shared WHERE id=1", [])? > 0;
                        tx.execute("DELETE FROM t3_grants", [])?;
                        tx.execute(
                            "UPDATE t3_runs SET status='cancelled',updated=? WHERE status='pending'",
                            params![now()],
                        )?;
                    } else {
                        tx.execute("DELETE FROM t3_grants WHERE pid=?", [pid])?;
                        tx.execute(
                            "UPDATE t3_runs SET status='cancelled',updated=? WHERE pid=? AND status='pending'",
                            params![now(), pid],
                        )?;
                    }
                    projects::log(&tx, pid, &actor, "Desconectou", "T3 Code")?;
                    bump(&tx, pid)?;
                    tx.commit()?;
                    Ok(cleared_shared)
                })
                .await?;
            app.notify(if cleared_shared { 0 } else { pid });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_labels_are_scoped_to_the_driver() {
        assert_eq!(
            t3_model_id("antigravity", " Gemini 4 Neon "),
            "gemini-4-neon"
        );
        assert_eq!(t3_model_id("other", "Gemini 4 Neon"), "Gemini 4 Neon");
        assert_eq!(
            t3_model_id("antigravity", "Gemini 4 Neon Custom"),
            "Gemini 4 Neon Custom"
        );
    }

    #[test]
    fn parses_t3_approval_codes() {
        assert_eq!(
            parse_t3_approval_code("AUTO-Q8RZ3NWD5KTC"),
            Some(("auto", "AUTO-Q8RZ3NWD5KTC".into()))
        );
        assert_eq!(
            parse_t3_approval_code("  supervised-q8rz3nwd5ktc  "),
            Some(("approval-required", "SUPERVISED-Q8RZ3NWD5KTC".into()))
        );
        assert_eq!(
            parse_t3_approval_code("FULL-ABCDEF123456"),
            Some(("full-access", "FULL-ABCDEF123456".into()))
        );
        assert_eq!(
            parse_t3_approval_code("READ-ABCDEF123456"),
            Some(("read-only", "READ-ABCDEF123456".into()))
        );
        assert_eq!(
            parse_t3_approval_code("EDITS-ABCDEF123456"),
            Some(("auto-accept-edits", "EDITS-ABCDEF123456".into()))
        );
        assert_eq!(parse_t3_approval_code("payload.signature"), None);
        assert_eq!(parse_t3_approval_code("AUTO-123"), None);
    }

    #[test]
    fn normalizes_t3_urls_and_origins() {
        let u1 = reqwest::Url::parse("https://demo.t3.codes").unwrap();
        assert_eq!(
            normalize_t3_url_parsed(u1).unwrap(),
            (
                "https://demo.t3.codes".into(),
                "https://demo.t3.codes/mcp".into()
            )
        );
        let u2 = reqwest::Url::parse("http://127.0.0.1:4123/mcp").unwrap();
        assert_eq!(
            normalize_t3_url_parsed(u2).unwrap(),
            (
                "http://127.0.0.1:4123".into(),
                "http://127.0.0.1:4123/mcp".into()
            )
        );
    }

    #[test]
    fn resolves_project_ids_and_providers() {
        let projects = vec![
            json!({"id": "proj-1", "title": "Maracujá", "workspaceRoot": "/srv/maracuja"}),
            json!({"id": "proj-2", "title": "Site", "workspaceRoot": "/srv/site"}),
        ];
        assert_eq!(resolve_project_id(&projects, ""), Some("proj-1".into()));
        assert_eq!(resolve_project_id(&projects, "site"), Some("proj-2".into()));
        assert_eq!(
            resolve_project_id(&projects, "proj-2"),
            Some("proj-2".into())
        );

        let mut target = json!({"projectId": "proj-1"});
        apply_provider_target(&mut target, "claude");
        assert_eq!(target["driverKind"], "claudeAgent");

        let mut target2 = json!({"projectId": "proj-1"});
        apply_provider_target(&mut target2, "gpt-5.4");
        assert_eq!(target2["model"], "gpt-5.4");
    }
}
