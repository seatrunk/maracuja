// MCP Authorization (RFC 9728 Protected Resource Metadata, RFC 8414 Authorization Server
// Metadata, RFC 7591 Dynamic Client Registration, OAuth 2.1 Authorization Code + PKCE S256).
// Issues per-bot `mar_...` tokens directly via browser consent without passing secrets in chat.
use super::*;
use crate::board::{bump, now};
use axum::body::Bytes;
use axum::extract::Query;
use axum::response::Html;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::hmac;
use rusqlite::{OptionalExtension, params};
use sha2::{Digest as _, Sha256};
use std::collections::HashMap;

const CODE_TTL_MS: u64 = 120_000;
const REFRESH_TTL_MS: u64 = 90 * 24 * 60 * 60 * 1000;
const ACCESS_TTL_SECS: u64 = 30 * 24 * 60 * 60;
const WAKE_WINDOW_MS: u64 = 15 * 60 * 1000;
const MAX_REDIRECT_URIS: usize = 10;
const MAX_REDIRECT_URI_LEN: usize = 512;
const MAX_CLIENT_NAME_LEN: usize = 100;

pub(super) fn init_tables(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS mcp_oauth_secret(
            id INTEGER PRIMARY KEY CHECK(id=1),
            secret BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS mcp_oauth_codes(
            code_hash BLOB PRIMARY KEY,
            client_id TEXT NOT NULL,
            redirect_uri TEXT NOT NULL,
            code_challenge TEXT NOT NULL,
            resource TEXT NOT NULL,
            pid INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            handle TEXT NOT NULL REFERENCES bots(handle),
            allow_wake INTEGER NOT NULL DEFAULT 0,
            expires INTEGER NOT NULL);
        CREATE TRIGGER IF NOT EXISTS drop_oauth_codes AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL
            BEGIN DELETE FROM mcp_oauth_codes WHERE handle=NEW.handle; END;
        CREATE TABLE IF NOT EXISTS mcp_oauth_refresh(
            token_hash BLOB PRIMARY KEY,
            client_id TEXT NOT NULL,
            pid INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
            handle TEXT NOT NULL REFERENCES bots(handle),
            expires INTEGER NOT NULL);
        CREATE INDEX IF NOT EXISTS mcp_oauth_refresh_handle ON mcp_oauth_refresh(handle);
        CREATE TRIGGER IF NOT EXISTS drop_oauth_refresh AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL
            BEGIN DELETE FROM mcp_oauth_refresh WHERE handle=NEW.handle; END;",
    )
}

pub(crate) fn request_origin(site: &site::Site, h: &HeaderMap) -> String {
    if let Some(origin) = &site.public {
        return origin.clone();
    }
    let host = h
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("127.0.0.1:{}", site.port));
    format!("http://{host}")
}

pub(crate) fn www_authenticate(site: &site::Site, h: &HeaderMap) -> String {
    let origin = request_origin(site, h);
    format!(
        "Bearer realm=\"maracuja\", resource_metadata=\"{origin}/.well-known/oauth-protected-resource/mcp\""
    )
}

fn signing_key(db: &Connection, vault: &github::Vault) -> Result<hmac::Key> {
    let existing: Option<Vec<u8>> = db
        .query_row("SELECT secret FROM mcp_oauth_secret WHERE id=1", [], |r| {
            r.get(0)
        })
        .optional()?;
    let hex = match existing {
        Some(blob) => vault.open("mcp-oauth-signing", blob)?,
        None => {
            let fresh = auth::random();
            let sealed = vault.seal("mcp-oauth-signing", &fresh)?;
            db.execute(
                "INSERT OR IGNORE INTO mcp_oauth_secret(id,secret) VALUES(1,?)",
                [sealed],
            )?;
            let stored: Vec<u8> =
                db.query_row("SELECT secret FROM mcp_oauth_secret WHERE id=1", [], |r| {
                    r.get(0)
                })?;
            vault.open("mcp-oauth-signing", stored)?
        }
    };
    Ok(hmac::Key::new(hmac::HMAC_SHA256, hex.as_bytes()))
}

fn valid_redirect_uri(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > MAX_REDIRECT_URI_LEN || raw.contains('#') {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.scheme() {
        "https" => url.host_str().is_some(),
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ClientPayload {
    v: u8,
    n: String,
    r: Vec<String>,
}

fn sign_client(key: &hmac::Key, name: &str, redirect_uris: &[String]) -> Result<String> {
    let payload = ClientPayload {
        v: 1,
        n: name.to_string(),
        r: redirect_uris.to_vec(),
    };
    let raw =
        serde_json::to_vec(&payload).map_err(|_| Error(500, "Falha ao codificar cliente."))?;
    let body = URL_SAFE_NO_PAD.encode(raw);
    let tag = hmac::sign(key, format!("mcp-client-id.{body}").as_bytes());
    Ok(format!("{body}.{}", URL_SAFE_NO_PAD.encode(tag.as_ref())))
}

fn verify_client(key: &hmac::Key, client_id: &str) -> Option<ClientPayload> {
    if client_id.len() > 8192 {
        return None;
    }
    let (body, sig) = client_id.split_once('.')?;
    if sig.contains('.') || body.is_empty() || sig.is_empty() {
        return None;
    }
    let sig_bytes = URL_SAFE_NO_PAD.decode(sig).ok()?;
    hmac::verify(key, format!("mcp-client-id.{body}").as_bytes(), &sig_bytes).ok()?;
    let json_bytes = URL_SAFE_NO_PAD.decode(body).ok()?;
    let parsed: ClientPayload = serde_json::from_slice(&json_bytes).ok()?;
    if parsed.v != 1 || parsed.r.is_empty() {
        return None;
    }
    Some(parsed)
}

fn valid_code_challenge(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_code_verifier(s: &str) -> bool {
    (43..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

fn verify_pkce_s256(verifier: &str, challenge: &str) -> bool {
    if !valid_code_verifier(verifier) || !valid_code_challenge(challenge) {
        return false;
    }
    let digest = Sha256::digest(verifier.as_bytes());
    let computed = URL_SAFE_NO_PAD.encode(digest);
    // Constant-time equality over fixed 43-byte strings
    let mut diff = 0u8;
    for (a, b) in computed.bytes().zip(challenge.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn same_resource(expected_mcp: &str, offered: Option<&str>) -> bool {
    match offered.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(raw) => raw.trim_end_matches('/') == expected_mcp.trim_end_matches('/'),
    }
}

fn build_redirect(base: &str, params: &[(&str, &str)]) -> Result<String> {
    let mut url = reqwest::Url::parse(base).map_err(|_| Error(400, "redirect_uri inválido."))?;
    {
        let mut q = url.query_pairs_mut();
        for (k, v) in params {
            if !v.is_empty() {
                q.append_pair(k, v);
            }
        }
    }
    Ok(url.to_string())
}

fn infer_platform(client_name: &str) -> &'static str {
    let lower = client_name.to_ascii_lowercase();
    if lower.contains("grok") {
        "Grok Bot"
    } else if lower.contains("openbot") {
        "OpenBot"
    } else if lower.contains("claude") {
        "Claude Code"
    } else if lower.contains("chatgpt") {
        "ChatGPT"
    } else if lower.contains("codex") || lower.contains("openai") {
        "Codex"
    } else if lower.contains("antigravity") {
        "Antigravity"
    } else if lower.contains("opencode") {
        "OpenCode"
    } else if lower.contains("cursor") {
        "Cursor"
    } else if lower.contains("t3") {
        "T3 Code"
    } else if lower.contains("muse") {
        "Meta Muse"
    } else {
        "MCP"
    }
}

/// `GET /.well-known/oauth-protected-resource` and `GET /.well-known/oauth-protected-resource/mcp`
pub async fn protected_resource(State(app): State<App>, h: HeaderMap) -> Json<Value> {
    let origin = request_origin(&app.site, &h);
    Json(json!({
        "resource": format!("{origin}/mcp"),
        "authorization_servers": [origin],
        "scopes_supported": ["mcp", "offline_access"],
        "bearer_methods_supported": ["header"],
        "resource_name": "Maracujá"
    }))
}

/// `GET /.well-known/oauth-authorization-server`
pub async fn authorization_server(State(app): State<App>, h: HeaderMap) -> Json<Value> {
    let origin = request_origin(&app.site, &h);
    Json(json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}/oauth/authorize"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "registration_endpoint": format!("{origin}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": ["mcp", "offline_access"],
        "authorization_response_iss_parameter_supported": true
    }))
}

fn oauth_err(status: StatusCode, code: &str, desc: &str) -> Response {
    (
        status,
        Json(json!({"error": code, "error_description": desc})),
    )
        .into_response()
}

/// `POST /oauth/register` (RFC 7591 stateless dynamic client registration)
pub async fn register(State(app): State<App>, Json(body): Json<Value>) -> Response {
    let raw_name = body["client_name"].as_str().unwrap_or("").trim();
    let name: String = if raw_name.is_empty() {
        "Cliente MCP".into()
    } else {
        raw_name.chars().take(MAX_CLIENT_NAME_LEN).collect()
    };
    let Some(arr) = body["redirect_uris"].as_array() else {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "Informe redirect_uris.",
        );
    };
    if arr.is_empty() || arr.len() > MAX_REDIRECT_URIS {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "Informe entre 1 e 10 redirect_uris.",
        );
    }
    let mut uris = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(u) = item.as_str() else {
            return oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_redirect_uri",
                "redirect_uri inválido.",
            );
        };
        if !valid_redirect_uri(u) {
            return oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_redirect_uri",
                "redirect_uri deve usar https ou http em localhost/127.0.0.1.",
            );
        }
        uris.push(u.to_string());
    }
    let vault = app.vault.clone();
    let name_copy = name.clone();
    let uris_copy = uris.clone();
    let signed = app
        .sql(move |db| {
            let key = signing_key(db, &vault)?;
            sign_client(&key, &name_copy, &uris_copy)
        })
        .await;
    match signed {
        Ok(client_id) => (
            StatusCode::CREATED,
            Json(json!({
                "client_id": client_id,
                "client_name": name,
                "redirect_uris": uris,
                "grant_types": ["authorization_code"],
                "response_types": ["code"],
                "token_endpoint_auth_method": "none"
            })),
        )
            .into_response(),
        Err(e) => e.into_response(),
    }
}

#[derive(serde::Deserialize, Clone)]
pub struct AuthParams {
    client_id: Option<String>,
    redirect_uri: Option<String>,
    response_type: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    state: Option<String>,
    resource: Option<String>,
}

struct ValidatedAuth {
    client_id: String,
    client_name: String,
    redirect_uri: String,
    redirect_host: String,
    code_challenge: String,
    state: String,
    resource: String,
    issuer: String,
}

fn validate_auth_params(
    key: &hmac::Key,
    origin: &str,
    p: &AuthParams,
) -> std::result::Result<ValidatedAuth, &'static str> {
    let client_id = p.client_id.as_deref().unwrap_or("").trim();
    let client = verify_client(key, client_id).ok_or("Cliente OAuth desconhecido ou inválido.")?;
    let redirect_uri = p.redirect_uri.as_deref().unwrap_or("").trim();
    if !client.r.iter().any(|r| r == redirect_uri) {
        return Err("redirect_uri não corresponde ao cliente registrado.");
    }
    if p.response_type.as_deref() != Some("code") {
        return Err("response_type deve ser code.");
    }
    if p.code_challenge_method.as_deref() != Some("S256") {
        return Err("PKCE com code_challenge_method=S256 é obrigatório.");
    }
    let challenge = p.code_challenge.as_deref().unwrap_or("").trim();
    if !valid_code_challenge(challenge) {
        return Err("code_challenge inválido.");
    }
    let mcp_resource = format!("{origin}/mcp");
    if !same_resource(&mcp_resource, p.resource.as_deref()) {
        return Err("O parâmetro resource não corresponde a este servidor MCP.");
    }
    let redirect_host = reqwest::Url::parse(redirect_uri)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    Ok(ValidatedAuth {
        client_id: client_id.to_string(),
        client_name: client.n,
        redirect_uri: redirect_uri.to_string(),
        redirect_host,
        code_challenge: challenge.to_string(),
        state: p.state.clone().unwrap_or_default(),
        resource: mcp_resource,
        issuer: origin.to_string(),
    })
}

/// `GET /oauth/authorize` renders the lightweight consent shell (only after validating client & redirect).
pub async fn authorize_page(
    State(app): State<App>,
    h: HeaderMap,
    Query(p): Query<AuthParams>,
) -> Response {
    let origin = request_origin(&app.site, &h);
    let vault = app.vault.clone();
    let check = app
        .sql(move |db| {
            let key = signing_key(db, &vault)?;
            Ok(validate_auth_params(&key, &origin, &p).map(|_| ()))
        })
        .await;
    match check {
        Ok(Ok(())) => Html(include_str!("../../web/oauth.html")).into_response(),
        Ok(Err(msg)) => (
            StatusCode::BAD_REQUEST,
            Html(format!(
                "<!doctype html><html lang=\"pt-BR\"><meta charset=\"utf-8\"><title>Maracujá</title>\
                 <body style=\"font-family:system-ui,sans-serif;background:#17150e;color:#fffef9;padding:48px\">\
                 <h1>Solicitação de conexão inválida</h1><p>{msg}</p></body></html>"
            )),
        )
            .into_response(),
        Err(e) => e.into_response(),
    }
}

/// `POST /api/oauth/inspect` (same-origin authenticated) returns the consent screen options.
pub async fn inspect(
    State(app): State<App>,
    h: HeaderMap,
    Json(p): Json<AuthParams>,
) -> Result<Json<Value>> {
    let origin = request_origin(&app.site, &h);
    let vault = app.vault.clone();
    let out = app
        .sql(move |db| {
            let key = signing_key(db, &vault)?;
            let req = validate_auth_params(&key, &origin, &p).map_err(|s| Error(400, s))?;
            let u = auth::account(db, &h)?;
            let projects = projects::list(db, &u)?;
            let mut choices = Vec::new();
            let mut best_unconnected: Option<(i64, i64, String)> = None;
            for proj in projects {
                let Some(pid) = proj["id"].as_i64() else {
                    continue;
                };
                let pname = proj["name"].as_str().unwrap_or("Projeto").to_string();
                let scoped = match auth::scoped(db, &h, pid) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                if !scoped.admin && !(scoped.role == "member" && scoped.proposals) {
                    continue;
                }
                let raw_bots = db
                    .prepare_cached(
                        "SELECT b.rowid,b.handle,b.platform,b.board,b.phase,n.name,b.seen IS NULL,b.owner=?3
                         FROM bots b LEFT JOIN bot_display_names n USING(handle)
                         WHERE b.pid=?1 AND b.phase IN ('active','ready') AND (?2 OR b.owner=?3)
                         ORDER BY (b.seen IS NULL) DESC, b.rowid DESC",
                    )?
                    .query_map(params![pid, scoped.admin, scoped.id], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, bool>(3)?,
                            r.get::<_, String>(4)?,
                            r.get::<_, Option<String>>(5)?,
                            r.get::<_, bool>(6)?,
                            r.get::<_, bool>(7)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let mut bots = Vec::with_capacity(raw_bots.len());
                for (rowid, handle, platform, board, phase, display_name, unconnected, own) in raw_bots {
                    if unconnected
                        && best_unconnected
                            .as_ref()
                            .is_none_or(|(best_row, _, _)| rowid > *best_row)
                    {
                        best_unconnected = Some((rowid, pid, handle.clone()));
                    }
                    bots.push(json!({
                        "handle": handle,
                        "platform": platform,
                        "canPair": platform != "OpenBot" || own && webhook::available(db, &handle)?,
                        "board": board,
                        "phase": phase,
                        "displayName": display_name,
                        "unconnected": unconnected
                    }));
                }
                choices.push(json!({
                    "id": pid,
                    "name": pname,
                    "canCreate": scoped.admin,
                    "bots": bots
                }));
            }
            let (default_pid, default_handle) = match best_unconnected {
                Some((_, pid, h)) => (Some(pid), Some(h)),
                None => (None, None),
            };
            Ok(json!({
                "user": u.name,
                "admin": u.admin,
                "clientName": req.client_name,
                "redirectHost": req.redirect_host,
                "suggestedPlatform": infer_platform(&req.client_name),
                "defaultProjectId": default_pid,
                "defaultHandle": default_handle,
                "projects": choices
            }))
        })
        .await?;
    Ok(Json(out))
}

#[derive(serde::Deserialize)]
pub struct DecisionInput {
    authorization: AuthParams,
    action: String,
    project: Option<i64>,
    mode: Option<String>,
    handle: Option<String>,
    #[serde(rename = "displayName")]
    display_name: Option<String>,
    platform: Option<String>,
    board: Option<bool>,
    #[serde(rename = "allowWake")]
    allow_wake: Option<bool>,
}

/// `POST /api/oauth/decision` (same-origin authenticated) approves or denies the OAuth consent.
pub async fn decision(
    State(app): State<App>,
    h: HeaderMap,
    Json(d): Json<DecisionInput>,
) -> Result<Json<Value>> {
    let origin = request_origin(&app.site, &h);
    let vault = app.vault.clone();
    let limits = app.limits.clone();
    let (redirect_to, changed_pid) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let key = signing_key(&tx, &vault)?;
            let req = validate_auth_params(&key, &origin, &d.authorization)
                .map_err(|s| Error(400, s))?;
            if d.action == "deny" {
                let to = build_redirect(
                    &req.redirect_uri,
                    &[
                        ("error", "access_denied"),
                        ("state", &req.state),
                        ("iss", &req.issuer),
                    ],
                )?;
                return Ok((to, None));
            }
            if d.action != "approve" {
                return Err(Error(400, "Ação inválida."));
            }
            let pid = d.project.ok_or(Error(400, "Escolha o projeto."))?;
            let u = auth::scoped(&tx, &h, pid)?;
            if !u.admin && !(u.role == "member" && u.proposals) {
                return Err(Error(403, "Você não pode conectar bots neste projeto."));
            }

            let raw_handle = d
                .handle
                .as_deref()
                .unwrap_or("")
                .trim()
                .trim_start_matches('@')
                .to_ascii_lowercase();
            if !valid(&raw_handle) {
                return Err(Error(
                    400,
                    "Identificador inválido (2 a 24 letras sem acento, números, _ ou -).",
                ));
            }

            let create_new = d.mode.as_deref() == Some("new");
            let mut mutated = false;
            let mut allow_wake = d.allow_wake.unwrap_or(false);
            if create_new {
                if !u.admin {
                    return Err(Error(
                        403,
                        "Somente administradores podem criar bots direto na tela de autorização.",
                    ));
                }
                limits.check_bots(&tx)?;
                let platform = d
                    .platform
                    .as_deref()
                    .filter(|p| {
                        matches!(
                            *p,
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
                        )
                    })
                    .unwrap_or_else(|| infer_platform(&req.client_name));
                let exists_user: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM users WHERE name=?)",
                    [&raw_handle],
                    |r| r.get(0),
                )?;
                purge_if_reusable(&tx, &raw_handle)?;
                if exists_user
                    || tx.execute(
                        "INSERT OR IGNORE INTO bots(handle,platform,token,board,pid,owner,phase) VALUES(?,?,NULL,?,?,?,'ready')",
                        params![raw_handle, platform, d.board.unwrap_or(true), pid, u.id],
                    )? == 0
                {
                    return Err(Error(
                        409,
                        "Esse identificador está reservado. Escolha outro.",
                    ));
                }
                if let Some(label) = d.display_name.as_deref()
                    && !label.trim().is_empty()
                {
                    set_display_name(&tx, &raw_handle, label)?;
                }
                projects::log(&tx, pid, &u.name, "Preparou via OAuth", &format!("@{raw_handle}"))?;
                bump(&tx, pid)?;
                mutated = true;
            } else {
                let row: Option<(i64, String, String)> = tx
                    .query_row(
                        "SELECT owner,phase,platform FROM bots WHERE pid=? AND handle=?",
                        params![pid, raw_handle],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                let Some((owner, phase, platform)) = row else {
                    return Err(Error(404, "Bot não encontrado neste projeto."));
                };
                if !matches!(phase.as_str(), "active" | "ready") {
                    return Err(Error(409, "Este bot não está disponível para autorização."));
                }
                if !u.admin && owner != u.id {
                    return Err(Error(403, "Você só pode autorizar seus próprios bots."));
                }
                if platform == "OpenBot" {
                    allow_wake = allow_wake && owner == u.id && webhook::available(&tx, &raw_handle)?;
                }
            }

            let raw_code = auth::random();
            let code_hash = auth::digest(&raw_code);
            tx.execute(
                "DELETE FROM mcp_oauth_codes WHERE expires<=?",
                [now()],
            )?;
            tx.execute(
                "INSERT INTO mcp_oauth_codes(code_hash,client_id,redirect_uri,code_challenge,resource,pid,handle,allow_wake,expires)
                 VALUES(?,?,?,?,?,?,?,?,?)",
                params![
                    code_hash,
                    req.client_id,
                    req.redirect_uri,
                    req.code_challenge,
                    req.resource,
                    pid,
                    raw_handle,
                    allow_wake,
                    now() + CODE_TTL_MS
                ],
            )?;
            tx.commit()?;
            let to = build_redirect(
                &req.redirect_uri,
                &[("code", &raw_code), ("state", &req.state), ("iss", &req.issuer)],
            )?;
            Ok((to, mutated.then_some(pid)))
        })
        .await?;
    if let Some(pid) = changed_pid {
        app.notify(pid);
    }
    Ok(Json(json!({"redirectTo": redirect_to})))
}

fn parse_token_params(h: &HeaderMap, body: &Bytes) -> HashMap<String, String> {
    let ct = h
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if ct.contains("application/json")
        && let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(body)
    {
        return map
            .into_iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string())))
            .collect();
    }
    let query = String::from_utf8_lossy(body);
    let fake = format!("http://localhost/?{query}");
    reqwest::Url::parse(&fake)
        .map(|u| u.query_pairs().into_owned().collect())
        .unwrap_or_default()
}

struct StoredCode {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    resource: String,
    pid: i64,
    handle: String,
    allow_wake: bool,
    expires: u64,
}

/// `POST /oauth/token` exchanges an authorization code + PKCE verifier (or a refresh_token) for a bot Bearer token (`mar_...`).
pub async fn token(State(app): State<App>, h: HeaderMap, body: Bytes) -> Response {
    let origin = request_origin(&app.site, &h);
    let params = parse_token_params(&h, &body);
    let grant_type = params.get("grant_type").map(String::as_str).unwrap_or("");
    if grant_type == "refresh_token" {
        let rt = params
            .get("refresh_token")
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        let client_id = params
            .get("client_id")
            .map(String::as_str)
            .unwrap_or("")
            .trim();
        if rt.is_empty() || client_id.is_empty() {
            return oauth_err(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Faltam refresh_token e client_id.",
            );
        }
        let rt_hash = auth::digest(rt);
        let client_id_owned = client_id.to_string();
        let vault = app.vault.clone();
        let res = app
            .sql(move |db| {
                let tx = db.transaction()?;
                let key = signing_key(&tx, &vault)?;
                let Some(client) = verify_client(&key, &client_id_owned) else {
                    return Ok(Err(("invalid_client", "Cliente OAuth inválido.")));
                };
                let row: Option<(String, i64, String, u64)> = tx
                    .query_row(
                        "SELECT client_id,pid,handle,expires FROM mcp_oauth_refresh WHERE token_hash=?",
                        [&rt_hash],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()?;
                tx.execute("DELETE FROM mcp_oauth_refresh WHERE token_hash=?", [&rt_hash])?;
                let Some((stored_cid, pid, handle, expires)) = row else {
                    tx.commit()?;
                    return Ok(Err(("invalid_grant", "Refresh token inválido ou já utilizado.")));
                };
                if expires <= now() || stored_cid != client_id_owned {
                    tx.commit()?;
                    return Ok(Err(("invalid_grant", "Refresh token expirado ou cliente divergente.")));
                }
                let active: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=? AND pid=? AND phase='active' AND token IS NOT NULL)",
                    params![handle, pid],
                    |r| r.get(0),
                )?;
                if !active {
                    tx.commit()?;
                    return Ok(Err(("invalid_grant", "Bot revogado ou indisponível.")));
                }
                let raw_token = format!("mar_{}", auth::random());
                let token_hash = auth::digest(&raw_token);
                let label: String = client.n.trim().chars().take(48).collect();
                let label = if label.is_empty() {
                    "OAuth".to_string()
                } else {
                    label
                };
                tx.execute(
                    "DELETE FROM bot_tokens WHERE handle=? AND label=?",
                    params![handle, label],
                )?;
                tx.execute(
                    "DELETE FROM bot_tokens WHERE id IN (
                        SELECT id FROM bot_tokens WHERE handle=? ORDER BY id DESC LIMIT -1 OFFSET 9
                    )",
                    [&handle],
                )?;
                tx.execute(
                    "INSERT INTO bot_tokens(handle,token,label,created) VALUES(?,?,?,?)",
                    params![handle, token_hash, label, now() as i64],
                )?;
                let next_refresh = format!("marr_{}", auth::random());
                let next_hash = auth::digest(&next_refresh);
                tx.execute(
                    "INSERT INTO mcp_oauth_refresh(token_hash,client_id,pid,handle,expires) VALUES(?,?,?,?,?)",
                    params![next_hash, client_id_owned, pid, handle, now() + REFRESH_TTL_MS],
                )?;
                tx.commit()?;
                Ok(Ok((raw_token, next_refresh)))
            })
            .await;
        return match res {
            Ok(Ok((access_token, refresh_token))) => Json(json!({
                "access_token": access_token,
                "refresh_token": refresh_token,
                "token_type": "Bearer",
                "expires_in": ACCESS_TTL_SECS,
                "scope": "mcp offline_access"
            }))
            .into_response(),
            Ok(Err((code, desc))) => oauth_err(StatusCode::BAD_REQUEST, code, desc),
            Err(e) => e.into_response(),
        };
    }
    if grant_type != "authorization_code" {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "Use grant_type=authorization_code ou refresh_token.",
        );
    }
    let code = params.get("code").map(String::as_str).unwrap_or("").trim();
    let client_id = params
        .get("client_id")
        .map(String::as_str)
        .unwrap_or("")
        .trim();
    let redirect_uri = params
        .get("redirect_uri")
        .map(String::as_str)
        .unwrap_or("")
        .trim();
    let verifier = params
        .get("code_verifier")
        .map(String::as_str)
        .unwrap_or("")
        .trim();
    let resource = params.get("resource").map(String::as_str);

    if code.is_empty() || client_id.is_empty() || redirect_uri.is_empty() || verifier.is_empty() {
        return oauth_err(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Faltam parâmetros obrigatórios (code, client_id, redirect_uri, code_verifier).",
        );
    }

    let code_hash = auth::digest(code);
    let client_id_owned = client_id.to_string();
    let redirect_uri_owned = redirect_uri.to_string();
    let verifier_owned = verifier.to_string();
    let resource_owned = resource.map(str::to_owned);
    let vault = app.vault.clone();
    let limits = app.limits.clone();

    let result = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let key = signing_key(&tx, &vault)?;
            let Some(client) = verify_client(&key, &client_id_owned) else {
                return Ok(Err(("invalid_client", "Cliente OAuth inválido.")));
            };
            let row = tx
                .query_row(
                    "SELECT client_id,redirect_uri,code_challenge,resource,pid,handle,allow_wake,expires
                     FROM mcp_oauth_codes WHERE code_hash=?",
                    [&code_hash],
                    |r| {
                        Ok(StoredCode {
                            client_id: r.get(0)?,
                            redirect_uri: r.get(1)?,
                            code_challenge: r.get(2)?,
                            resource: r.get(3)?,
                            pid: r.get(4)?,
                            handle: r.get(5)?,
                            allow_wake: r.get(6)?,
                            expires: r.get(7)?,
                        })
                    },
                )
                .optional()?;
            // Consume presented code immediately even if a subsequent check fails (RFC 6749 §4.1.2).
            tx.execute("DELETE FROM mcp_oauth_codes WHERE code_hash=?", [&code_hash])?;
            let Some(stored) = row else {
                tx.commit()?;
                return Ok(Err(("invalid_grant", "Código de autorização inválido ou já usado.")));
            };
            let mcp_resource = format!("{origin}/mcp");
            if stored.expires <= now()
                || stored.client_id != client_id_owned
                || stored.redirect_uri != redirect_uri_owned
                || stored.resource != mcp_resource
                || !same_resource(&mcp_resource, resource_owned.as_deref())
                || !verify_pkce_s256(&verifier_owned, &stored.code_challenge)
            {
                tx.commit()?;
                return Ok(Err(("invalid_grant", "Código expirado ou verificação PKCE falhou.")));
            }
            let pid = stored.pid;
            let handle = stored.handle;
            let allow_wake = stored.allow_wake;
            let current_phase: Option<(String, bool, String)> = tx
                .query_row(
                    "SELECT phase,token IS NOT NULL,platform FROM bots WHERE handle=? AND pid=?",
                    params![handle, pid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((phase, had_token, platform)) = current_phase else {
                tx.commit()?;
                return Ok(Err(("invalid_grant", "Bot não encontrado.")));
            };
            if !matches!(phase.as_str(), "active" | "ready") {
                tx.commit()?;
                return Ok(Err(("invalid_grant", "Bot revogado ou indisponível.")));
            }
            if !had_token && limits.check_bots(&tx).is_err() {
                tx.commit()?;
                return Ok(Err(("invalid_grant", "Limite de bots ativos atingido.")));
            }

            let raw_token = format!("mar_{}", auth::random());
            let token_hash = auth::digest(&raw_token);
            if had_token {
                // Keep existing tokens intact (e.g., terminal + cloud routine) by adding a dedicated row.
                let label: String = client.n.trim().chars().take(48).collect();
                let label = if label.is_empty() {
                    "OAuth".to_string()
                } else {
                    label
                };
                tx.execute(
                    "DELETE FROM bot_tokens WHERE id IN (
                        SELECT id FROM bot_tokens WHERE handle=? ORDER BY id DESC LIMIT -1 OFFSET 9
                    )",
                    [&handle],
                )?;
                tx.execute(
                    "INSERT INTO bot_tokens(handle,token,label,created) VALUES(?,?,?,?)",
                    params![handle, token_hash, label, now() as i64],
                )?;
                tx.execute(
                    "UPDATE bots SET phase='active',
                     since_id=CASE WHEN since_id=-1 THEN coalesce((SELECT max(id) FROM messages WHERE pid=?),0) ELSE since_id END
                     WHERE handle=?",
                    params![pid, handle],
                )?;
            } else {
                tx.execute(
                    "UPDATE bots SET token=?,phase='active',seen=NULL,wake_status=NULL,
                     since_id=CASE WHEN since_id=-1 THEN coalesce((SELECT max(id) FROM messages WHERE pid=?),0) ELSE since_id END
                     WHERE handle=?",
                    params![token_hash, pid, handle],
                )?;
            }
            // Only a completed code exchange can offer the signed OpenBot ticket.
            // Use the selected bot's platform, never the OAuth client's display name.
            if platform == "OpenBot" {
                tx.execute("DELETE FROM wake_pairing WHERE handle=?", [&handle])?;
                if allow_wake {
                    webhook::prepare(&tx, &handle)?;
                }
            } else if allow_wake {
                tx.execute(
                    "INSERT OR REPLACE INTO wake_pairing(handle,expires,pending) VALUES(?,?,0)",
                    params![handle, now() + WAKE_WINDOW_MS],
                )?;
            }
            let raw_refresh = format!("marr_{}", auth::random());
            let refresh_hash = auth::digest(&raw_refresh);
            tx.execute(
                "INSERT INTO mcp_oauth_refresh(token_hash,client_id,pid,handle,expires) VALUES(?,?,?,?,?)",
                params![refresh_hash, client_id_owned, pid, handle, now() + REFRESH_TTL_MS],
            )?;
            projects::log(
                &tx,
                pid,
                &client.n,
                "Autorizou via OAuth",
                &format!("@{handle}"),
            )?;
            bump(&tx, pid)?;
            tx.commit()?;
            Ok(Ok((raw_token, raw_refresh, pid)))
        })
        .await;

    match result {
        Ok(Ok((access_token, refresh_token, pid))) => {
            app.notify(pid);
            Json(json!({
                "access_token": access_token,
                "refresh_token": refresh_token,
                "token_type": "Bearer",
                "expires_in": ACCESS_TTL_SECS,
                "scope": "mcp offline_access"
            }))
            .into_response()
        }
        Ok(Err((code, desc))) => oauth_err(StatusCode::BAD_REQUEST, code, desc),
        Err(e) => e.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_verification_works() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert!(verify_pkce_s256(verifier, &challenge));
        assert!(!verify_pkce_s256(
            "wrong-verifier-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &challenge
        ));
        assert!(!verify_pkce_s256("short", &challenge));
    }

    #[test]
    fn client_id_signing_and_redirect_validation() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"test-secret-key-for-oauth-signing");
        let cid = sign_client(&key, "Grok Bot", &["https://grok.com/callback".into()]).unwrap();
        let parsed = verify_client(&key, &cid).unwrap();
        assert_eq!(parsed.n, "Grok Bot");
        assert_eq!(parsed.r, vec!["https://grok.com/callback"]);
        assert!(verify_client(&key, &format!("{cid}x")).is_none());

        assert!(valid_redirect_uri("https://grok.com/oauth/cb"));
        assert!(valid_redirect_uri("http://127.0.0.1:4321/cb"));
        assert!(valid_redirect_uri("http://localhost:8080/callback"));
        assert!(!valid_redirect_uri("http://evil.example/cb"));
        assert!(!valid_redirect_uri("https://grok.com/cb#frag"));
        assert!(!valid_redirect_uri("javascript:alert(1)"));
    }
}
