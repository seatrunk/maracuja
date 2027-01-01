mod agents;
mod attempts;
mod auth;
mod board;
mod bots;
mod channels;
mod chat;
mod decisions;
mod github;
mod limits;
mod mail;
mod mentions;
mod net;
mod projects;
mod requests;
mod site;
mod t3;
mod watcher;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Semaphore, broadcast};
use tokio_stream::{StreamExt, wrappers::BroadcastStream};

#[derive(Clone)]
struct App {
    site: Arc<site::Site>,
    db: Arc<Mutex<Connection>>,
    data_dir: std::path::PathBuf,
    cli_auth: bots::runtime::AuthFlows,
    snapshot: board::Cache,
    changes: broadcast::Sender<i64>,
    reads: broadcast::Sender<(i64, i64)>,
    typing: broadcast::Sender<(i64, String)>,
    hashes: Arc<Semaphore>,
    slots: Arc<Semaphore>,
    agents: Arc<agents::Providers>,
    mail: Option<Arc<mail::Mail>>,
    vault: Arc<github::Vault>,
    limits: Arc<limits::Limits>,
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug)]
struct Error(u16, &'static str);
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("SQLite: {e}");
        Error(500, "Erro no armazenamento.")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap(),
            Json(json!({"error":self.1})),
        )
            .into_response()
    }
}
impl App {
    async fn sql<T: Send + 'static>(
        &self,
        op: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || {
            let mut db = db.lock().map_err(|_| Error(500, "Banco indisponível."))?;
            op(&mut db)
        })
        .await
        .map_err(|_| Error(500, "Operação interrompida."))?
    }
    fn notify(&self, pid: i64) {
        let _ = self.changes.send(pid);
    }
}
fn asset(mime: &'static str, bytes: &'static [u8]) -> axum::routing::MethodRouter<App> {
    use sha2::{Digest, Sha256};
    let tag = format!(r#""{:x}""#, Sha256::digest(bytes));
    get(move |headers: HeaderMap| {
        let tag = tag.clone();
        async move {
            let unchanged = headers
                .get_all(header::IF_NONE_MATCH)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|v| v.split(','))
                .map(str::trim)
                .any(|v| v == "*" || v.strip_prefix("W/").unwrap_or(v) == tag);
            let mut response = if unchanged {
                StatusCode::NOT_MODIFIED.into_response()
            } else {
                ([(header::CONTENT_TYPE, mime)], bytes).into_response()
            };
            response
                .headers_mut()
                .insert(header::ETAG, tag.parse().unwrap());
            response
        }
    })
}

async fn guard(State(site): State<Arc<site::Site>>, req: Request, next: Next) -> Response {
    if !site.accepts(&req) {
        return Error(403, "Origem inválida.").into_response();
    }
    let icon = matches!(req.uri().path(), "/favicon.svg" | "/favicon.ico");
    let worker = req.uri().path() == "/voice/worker.mjs";
    let home = req.uri().path() == "/";
    let mut response = next.run(req).await;
    let cache = if icon && response.status().is_success() {
        "public, max-age=86400"
    } else if response.headers().contains_key(header::ETAG) {
        "no-cache"
    } else {
        "no-store"
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, cache.parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());
    headers.insert(
        axum::http::HeaderName::from_static("permissions-policy"),
        if home {
            "camera=(), microphone=(self), geolocation=()"
        } else {
            "camera=(), microphone=(), geolocation=()"
        }
        .parse()
        .unwrap(),
    );
    if site.public.is_some() {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains; preload"
                .parse()
                .unwrap(),
        );
    }
    let policy = if worker {
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'; frame-ancestors 'none'"
    } else {
        "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self' https://github.com"
    };
    headers.insert(header::CONTENT_SECURITY_POLICY, policy.parse().unwrap());
    response
}
#[derive(serde::Deserialize)]
struct Subscription {
    project: Option<i64>,
}
async fn events(
    State(app): State<App>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<Subscription>,
) -> Result<Response> {
    let rx = app.changes.subscribe();
    let reads = app.reads.subscribe();
    let notices = app.typing.subscribe();
    let pid = q.project.unwrap_or(1);
    let headers = h.clone();
    let uid = app.sql(move |db| auth::scoped(db, &headers, pid)).await?.id;
    let typing = BroadcastStream::new(notices)
        .filter_map(move |notice| notice.ok().filter(|(id, _)| *id == pid))
        .then(move |(_, data)| {
            let (app, h) = (app.clone(), h.clone());
            async move {
                app.sql(move |db| auth::scoped(db, &h, pid)).await.ok()?;
                Some(Event::default().event("typing").data(data))
            }
        })
        .filter_map(|event| event);
    // Only a refresh hint and typing notices travel over SSE. Data reads and each notice always recheck the session.
    let stream = tokio_stream::once(())
        .chain(
            BroadcastStream::new(rx)
                .filter(move |p| !matches!(p,Ok(id) if *id!=pid && *id!=0))
                .map(|_| ()),
        )
        .merge(
            BroadcastStream::new(reads)
                .filter(move |r| !matches!(r, Ok(pair) if *pair != (uid,pid)))
                .map(|_| ()),
        )
        .map(|_| Event::default().data("refresh"))
        .merge(typing)
        .map(Ok::<_, std::convert::Infallible>);
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}
#[tokio::main(worker_threads = 2)]
async fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if let Some(cmd) = env::args().nth(1) {
        if cmd == "watch" {
            return watcher::start().await;
        }
        let result = agents::Providers::load()?.discover(&cmd).await?;
        println!("{result}");
        return Ok(());
    }
    let port = env::var("PORT")
        .unwrap_or_else(|_| "8713".into())
        .parse::<u16>()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    let site = Arc::new(site::Site::load(port)?);
    let dir =
        std::path::PathBuf::from(env::var_os("MARACUJA_DATA").unwrap_or_else(|| "data".into()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    let mut db = Connection::open(dir.join("maracuja.sqlite"))?;
    board::init(&mut db)?;
    // A single state refresh prepares more statements than rusqlite's default cache.
    db.set_prepared_statement_cache_capacity(64);
    let app = App {
        site: site.clone(),
        mail: mail::Mail::load(&site).map(Arc::new),
        db: Arc::new(Mutex::new(db)),
        data_dir: dir.clone(),
        cli_auth: bots::runtime::AuthFlows::default(),
        snapshot: Default::default(),
        changes: broadcast::channel(32).0,
        reads: broadcast::channel(32).0,
        typing: broadcast::channel(32).0,
        hashes: Arc::new(Semaphore::new(1)),
        slots: Arc::new(Semaphore::new(3)),
        vault: Arc::new(github::Vault::load(&dir)?),
        agents: Arc::new(agents::Providers::load()?),
        limits: Arc::new(limits::Limits::load()),
    };
    board::recover(&app).await.map_err(|e| e.1)?;
    bots::start(&app);
    let routes = Router::new()
        .route("/mcp", post(bots::mcp).get(bots::mcp_get))
        .route("/mcp/pending", get(bots::mcp_pending))
        .route("/mcp/watch", post(bots::watch::endpoint))
        .route(
            "/.well-known/oauth-protected-resource",
            get(bots::oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(bots::oauth::protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(bots::oauth::authorization_server),
        )
        .route("/oauth/register", post(bots::oauth::register))
        .route("/oauth/authorize", get(bots::oauth::authorize_page))
        .route("/oauth/token", post(bots::oauth::token))
        .route("/api/oauth/inspect", post(bots::oauth::inspect))
        .route("/api/oauth/decision", post(bots::oauth::decision))
        .route(
            "/oauth.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/oauth.mjs"),
            ),
        )
        .route("/hooks/openbot/pair", post(bots::pair))
        .route("/api/channels", post(channels::manage))
        .route("/api/typing", post(channels::typing))
        .route("/api/attempts", get(attempts::list))
        .route("/api/projects", post(projects::manage))
        .route("/api/bots", post(bots::manage))
        .route("/api/bots/openbot", post(bots::configure))
        .route("/api/bots/profile", post(bots::save_profile))
        .route("/api/bots/model", post(bots::configure_model))
        .route("/api/bots/grok", post(bots::configure_grok))
        .route("/api/bots/t3", post(bots::configure_t3_route))
        .route("/api/bots/runtime/status", get(bots::runtime::status))
        .route("/api/bots/runtime/auth", post(bots::runtime::auth_api))
        .route(
            "/api/bots/memory",
            get(bots::memory_get).post(bots::memory_manage),
        )
        .route("/api/catalog", get(bots::catalog))
        .route("/api/t3", post(t3::api))
        .route(
            "/favicon.svg",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/svg+xml")],
                    include_str!("../web/favicon.svg"),
                )
            }),
        )
        .route(
            "/favicon.ico",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "image/x-icon")],
                    include_bytes!("../web/favicon.ico").as_slice(),
                )
            }),
        )
        .route(
            "/gabarito.woff2",
            asset("font/woff2", include_bytes!("../web/gabarito.woff2")),
        )
        .route(
            "/",
            get(|| async { axum::response::Html(include_str!("../web/index.html")) }),
        )
        .route(
            "/app.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/app.mjs"),
            ),
        )
        .route(
            "/i18n.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/i18n.mjs"),
            ),
        )
        .route(
            "/en.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/en.mjs"),
            ),
        )
        .route(
            "/zh.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/zh.mjs"),
            ),
        )
        .route(
            "/guide.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/guide.mjs"),
            ),
        )
        .route(
            "/guide-art.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/guide-art.mjs"),
            ),
        )
        .route(
            "/guide.css",
            asset(
                "text/css; charset=utf-8",
                include_bytes!("../web/guide.css"),
            ),
        )
        .route(
            "/openbot.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/openbot.mjs"),
            ),
        )
        .route(
            "/maracujas.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/maracujas.mjs"),
            ),
        )
        .route(
            "/style.css",
            asset(
                "text/css; charset=utf-8",
                include_bytes!("../web/style.css"),
            ),
        )
        .route(
            "/api/session",
            get(auth::session).post(auth::enter).delete(auth::logout),
        )
        .route("/api/account/email", post(auth::set_email))
        .route("/api/account/profile", post(auth::update_profile))
        .route(
            "/api/account/avatar",
            post(auth::set_avatar).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/api/account/password", post(auth::change_password))
        .route("/api/account/2fa", post(auth::manage_2fa))
        .route("/api/password/request", post(auth::request_reset))
        .route("/api/password/reset", post(auth::confirm_reset))
        .route("/api/invite", post(mail::invite))
        .route("/api/invite/cancel", post(mail::cancel))
        .route("/api/invite/preview", post(auth::preview))
        .route("/api/invite/accept", post(auth::accept))
        .route("/api/events", get(events))
        .route("/api/state", get(board::state))
        .route("/api/mentions/read", post(mentions::read))
        .route("/api/messages/{id}/context", get(board::context))
        .route("/api/chat", post(chat::send))
        .route("/api/chat/{id}", post(chat::change))
        .route("/api/media/{pid}/{id}", get(chat::media::read))
        .route("/api/voice/model", post(chat::voice::model))
        .route(
            "/voice/licenses.txt",
            asset(
                "text/plain; charset=utf-8",
                concat!(
                    "TinyASR — https://github.com/dkaraush/tinyasr\n",
                    include_str!("../licenses/TinyASR.txt"),
                    "\nSilero VAD — https://github.com/snakers4/silero-vad\n",
                    include_str!("../licenses/Silero-VAD.txt")
                )
                .as_bytes(),
            ),
        )
        .route(
            "/voice/engine.wasm",
            asset(
                "application/wasm",
                include_bytes!("../web/voice/engine.wasm"),
            ),
        )
        .route(
            "/voice/detector.gz",
            asset(
                "application/gzip",
                include_bytes!("../web/voice/detector.gz"),
            ),
        )
        .route(
            "/voice/worker.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/voice/worker.mjs"),
            ),
        )
        .route(
            "/chat.mjs",
            asset(
                "text/javascript; charset=utf-8",
                include_bytes!("../web/chat.mjs"),
            ),
        )
        .route(
            "/chat.css",
            asset("text/css; charset=utf-8", include_bytes!("../web/chat.css")),
        )
        .route("/api/commands", post(board::command))
        .route("/api/agents/check", post(agents::test_connection))
        .route("/api/github", post(agents::github))
        .route("/api/repos", post(github::api))
        .route(
            "/hooks/github/{id}",
            post(github::hook).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(site, guard))
        .with_state(app);
    println!("Maracujá • http://127.0.0.1:{port}");
    axum::serve(listener, routes).await?;
    Ok(())
}
