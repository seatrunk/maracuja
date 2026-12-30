use super::*;
use rusqlite::{OptionalExtension, params};
mod connect;
pub(crate) mod evidence;
mod hooks;
pub(crate) use protocol::sha;
mod protocol;
mod shared;
mod vault;
pub use hooks::hook;
pub use protocol::query;
pub use vault::Vault;
const DENIED: Error = Error(403, "Acesso ao repositório indisponível.");
const BAD: Error = Error(400, "Confira os campos da operação.");

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS repos(id INTEGER PRIMARY KEY AUTOINCREMENT,pid INTEGER NOT NULL REFERENCES projects(id),
      name TEXT NOT NULL COLLATE NOCASE,credential BLOB NOT NULL,hook BLOB, UNIQUE(pid,name));
    CREATE TABLE IF NOT EXISTS grants(repo INTEGER REFERENCES repos(id) ON DELETE CASCADE, handle TEXT REFERENCES bots(handle),
      code INTEGER NOT NULL,propose INTEGER NOT NULL,PRIMARY KEY(repo,handle));
    CREATE TABLE IF NOT EXISTS proposals(id INTEGER PRIMARY KEY AUTOINCREMENT,repo INTEGER NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
      actor TEXT NOT NULL,kind TEXT NOT NULL,payload TEXT NOT NULL,status TEXT NOT NULL DEFAULT 'pending',created INTEGER NOT NULL,
      rid TEXT NOT NULL,UNIQUE(repo,actor,rid));
    CREATE INDEX IF NOT EXISTS proposal_queue ON proposals(repo,status);
    CREATE TABLE IF NOT EXISTS linked_cards(repo INTEGER REFERENCES repos(id) ON DELETE CASCADE,kind TEXT,number INTEGER,task TEXT REFERENCES tasks(id),PRIMARY KEY(repo,kind,number));
    CREATE TABLE IF NOT EXISTS deliveries(repo INTEGER REFERENCES repos(id) ON DELETE CASCADE,digest BLOB,PRIMARY KEY(repo,digest));
    CREATE TABLE IF NOT EXISTS github_apps(account TEXT PRIMARY KEY COLLATE NOCASE,slug TEXT NOT NULL,client TEXT NOT NULL,secret BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS github_shared(id INTEGER PRIMARY KEY CHECK(id=1),account TEXT NOT NULL,slug TEXT NOT NULL,client TEXT NOT NULL,secret BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS github_accounts(id INTEGER PRIMARY KEY AUTOINCREMENT,uid INTEGER UNIQUE NOT NULL REFERENCES users(id),github_id INTEGER NOT NULL,login TEXT NOT NULL,credential BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS github_links(repo INTEGER PRIMARY KEY REFERENCES repos(id) ON DELETE CASCADE,account INTEGER NOT NULL REFERENCES github_accounts(id),installation INTEGER NOT NULL,remote_id INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS github_by_account ON github_links(account);
    CREATE TEMP TABLE IF NOT EXISTS github_choices(session BLOB PRIMARY KEY,pid INTEGER NOT NULL,ticket BLOB NOT NULL,account INTEGER NOT NULL,expires INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS oauth(state BLOB PRIMARY KEY, session BLOB NOT NULL,pid INTEGER,repo TEXT,verifier TEXT,expires INTEGER);
    CREATE TRIGGER IF NOT EXISTS revoke_git AFTER UPDATE OF token ON bots WHEN NEW.token IS NULL BEGIN
      DELETE FROM grants WHERE handle=NEW.handle;
      UPDATE proposals SET status='cancelled' WHERE actor='@'||NEW.handle AND status='pending';
    END;
    UPDATE proposals SET status='unknown' WHERE status='sending';")?;
    evidence::init(db)
}
fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("").trim()
}
fn oauth_ready() -> bool {
    ["GITHUB_CLIENT_ID", "GITHUB_CLIENT_SECRET"]
        .iter()
        .all(|k| env::var(k).is_ok_and(|s| !s.trim().is_empty()))
}
pub fn summary(db: &Connection, u: &auth::User) -> Result<Value> {
    if !u.admin {
        return Ok(Value::Null);
    }
    let rows=db.prepare_cached("SELECT id,name,hook IS NOT NULL FROM repos WHERE pid=? ORDER BY name")?.query_map([u.pid],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"hook":r.get::<_,bool>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let grants=db.prepare_cached("SELECT repo,handle,code,propose FROM grants g JOIN repos r ON r.id=g.repo WHERE r.pid=?")?.query_map([u.pid],|r|Ok(json!({"repo":r.get::<_,i64>(0)?,"handle":r.get::<_,String>(1)?,"code":r.get::<_,bool>(2)?,"propose":r.get::<_,bool>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let queue=db.prepare_cached("SELECT q.id,r.name,q.actor,q.kind,q.status,q.created FROM proposals q JOIN repos r ON q.repo=r.id WHERE r.pid=? AND q.status IN ('pending','sending','unknown') ORDER BY q.id DESC")?.query_map([u.pid],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"repo":r.get::<_,String>(1)?,"actor":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"created":r.get::<_,i64>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let apps = db
        .prepare_cached("SELECT account,slug FROM github_apps ORDER BY account")?
        .query_map([], |r| {
            Ok(json!({"account":r.get::<_,String>(0)?,"slug":r.get::<_,String>(1)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let shared = shared::summary(db)?;
    let account = shared::account(db, u.id)?;
    Ok(
        json!({"account":account,"shared":shared,"apps":apps,"repos":rows,"grants":grants,"queue":queue,"oauth":oauth_ready()}),
    )
}
struct Repo {
    id: i64,
    pid: i64,
    name: String,
    key: Vec<u8>,
    account: Option<i64>,
}
impl Repo {
    fn get(db: &Connection, pid: i64, id: i64) -> Result<Self> {
        db.query_row(
            "SELECT name,credential,account FROM repos LEFT JOIN github_links ON repo=id WHERE id=? AND pid=?",
            params![id, pid],
            |r| {
                Ok(Self {
                    id,
                    pid,
                    name: r.get(0)?,
                    key: r.get(1)?,
                    account: r.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or(DENIED)
    }
    fn rights(&self, db: &Connection, actor: &str, kind: &str, write: bool) -> Result<()> {
        if let Some(handle) = actor.strip_prefix('@') {
            let code = matches!(kind, "file" | "commit" | "branch" | "pr" | "merge");
            if !db.query_row("SELECT EXISTS(SELECT 1 FROM grants JOIN bots b USING(handle) WHERE repo=? AND handle=? AND b.pid=? AND b.token IS NOT NULL AND code>=? AND propose>=?)",params![self.id,handle,self.pid,code,write],|r|r.get::<_,bool>(0))?{return Err(DENIED)}
        }
        Ok(())
    }
}
fn log(db: &Connection, pid: i64, actor: &str, action: &str, subject: &str) -> Result<()> {
    projects::log(db, pid, actor, action, subject)?;
    board::bump(db, pid)?;
    Ok(())
}
pub async fn api(
    State(app): State<App>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> Result<Json<Value>> {
    let headers = h.clone();
    let u = app.sql(move |db| auth::user(db, &headers)).await?;
    if !u.admin {
        return Err(DENIED);
    }
    let pid = u.pid;
    let action = text(&v, "action");
    let id = v["id"].as_i64().unwrap_or_default();
    let notify = !matches!(
        action,
        "setup_shared"
            | "authorize_shared"
            | "install_shared"
            | "pick"
            | "browse"
            | "setup"
            | "oauth"
    );
    let out = match action {
        "disconnect_account" => shared::disconnect(&app, u, &v).await?,
        "connect" | "oauth" | "setup" | "setup_shared" | "authorize_shared" | "install_shared"
        | "pick" | "browse" | "select" | "callback" => connect::start(&app, u, &h, v).await?,
        "query" | "request" | "import" => {
            let repo = app.sql(move |db| Repo::get(db, pid, id)).await?;
            run(&app, repo, u.name, None, v).await?
        }
        "approve" | "reject" | "inspect" => decide(&app, u, id, v).await?,
        _ => {
            let vault = app.vault.clone();
            app.sql(move |db| configure(db, &vault, u, id, v)).await?
        }
    };
    if out.get("items").is_none() && notify {
        app.notify(if out["accountChanged"] == true {
            0
        } else {
            pid
        })
    }
    Ok(Json(out))
}
fn configure(
    db: &mut Connection,
    vault: &Vault,
    u: auth::User,
    id: i64,
    v: Value,
) -> Result<Value> {
    let tx = db.transaction()?;
    let repo = Repo::get(&tx, u.pid, id)?;
    let mut result = json!({"ok":true});
    let action = match text(&v, "action") {
        "disconnect" => {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM proposals WHERE repo=? AND status='sending')",
                [id],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error(409, "Aguarde o envio em andamento."));
            }
            tx.execute("DELETE FROM repos WHERE id=?", [id])?;
            "Desconectou"
        }
        "hook" => {
            let secret = auth::random();
            let key = if v["enabled"] == true {
                result = json!({"secret":secret});
                Some(vault.seal(&format!("hook:{id}"), &secret)?)
            } else {
                None
            };
            tx.execute("UPDATE repos SET hook=? WHERE id=?", params![key, id])?;
            if v["enabled"] != true {
                tx.execute("DELETE FROM review_heads WHERE repo=?", [id])?;
            }
            "Alterou automação de"
        }
        "grant" => {
            let handle = text(&v, "handle");
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE pid=? AND handle=? AND token IS NOT NULL)",
                params![u.pid, handle],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(DENIED);
            }
            tx.execute(
                "DELETE FROM grants WHERE repo=? AND handle=?",
                params![id, handle],
            )?;
            tx.execute("UPDATE proposals SET status='cancelled' WHERE repo=? AND actor='@'||? AND status='pending'",params![id,handle])?;
            let (code, propose) = (v["code"] == true, v["propose"] == true);
            if v["enabled"] == true {
                tx.execute(
                    "INSERT INTO grants VALUES(?,?,?,?)",
                    params![id, handle, code, propose],
                )?;
            }
            let scope = if v["enabled"] == true {
                format!("leitura, código {}, propostas {}", code, propose)
            } else {
                "revogado".into()
            };
            log(
                &tx,
                u.pid,
                &u.name,
                "Alterou acesso",
                &format!("@{handle} · {} · {scope}", repo.name),
            )?;
            tx.commit()?;
            return Ok(result);
        }
        _ => return Err(BAD),
    };
    log(&tx, u.pid, &u.name, action, &repo.name)?;
    tx.commit()?;
    Ok(result)
}

async fn run(
    app: &App,
    repo: Repo,
    actor: String,
    bot_key: Option<Vec<u8>>,
    v: Value,
) -> Result<Value> {
    let kind = text(&v, "kind").to_owned();
    let (pid, id) = (repo.pid, repo.id);
    let writing = v["action"] == "request";
    let check = move |db: &Connection,
                      r: &Repo,
                      name: &str,
                      k: &str,
                      key: &Option<Vec<u8>>|
          -> Result<()> {
        if let Some(key) = key
            && !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM bots WHERE handle=? AND token=? AND pid=?)",
                params![name.trim_start_matches('@'), key, pid],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(DENIED);
        }
        r.rights(db, name, k, writing)
    };
    if writing {
        protocol::operation(&kind, &v).map_err(|m| Error(400, m))?;
        return app.sql(move|db|{
            let tx=db.transaction()?;
            let repo=Repo::get(&tx,pid,id)?;
            check(&tx,&repo,&actor,&kind,&bot_key)?;
            let mut payload=json!({});
            for k in ["title","body","path","number","sha","branch","base"]{
                if let Some(x)=v.get(k){payload[k]=x.clone()}
            }
            let rid=text(&v,"requestId");
            if rid.is_empty()||rid.len()>96{return Err(BAD)}
            if let Some((num,old,body,status))=tx.query_row("SELECT id,kind,payload,status FROM proposals WHERE repo=? AND actor=? AND rid=?",params![id,actor,rid],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?))).optional()?{
                let canonical=payload.to_string();if kind!=old||canonical!=body{return Err(Error(409,"Pedido diferente com o mesmo requestId."))}
                return Ok(json!({"id":num,"status":status}))
            }
            if tx.query_row("SELECT count(*) FROM proposals WHERE repo=? AND (status='pending' OR created>?)",params![id,board::now()-60000],|r|r.get::<_,usize>(0))?>=30{return Err(Error(429,"Limite de propostas pendentes ou recentes."))}
            tx.execute("INSERT INTO proposals(repo,actor,kind,payload,created,rid) VALUES(?,?,?,?,?,?)",params![id,actor,kind,payload.to_string(),board::now(),rid])?;
            let num=tx.last_insert_rowid();
            log(&tx,pid,&actor,"Solicitou",&format!("{kind} · {} · #{num}",repo.name))?;
            tx.commit()?;
            Ok(json!({"id":num,"status":"pending"}))
        }).await;
    }
    let _slot = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Aguarde as consultas em andamento."))?;
    let key = repo.token(app).await?;
    let data = query(&app.agents, &key, &repo.name, &kind, &v)
        .await
        .map_err(|s| Error(502, s))?;
    app.sql(move |db| {
        let tx = db.transaction()?;
        let current = Repo::get(&tx, pid, id)?;
        check(&tx, &current, &actor, &kind, &bot_key)?;
        if v["action"] == "import" {
            if !matches!(kind.as_str(), "pulls" | "issues") || bot_key.is_some() {
                return Err(BAD);
            }
            let n = v["number"].as_i64().filter(|v| *v > 0).ok_or(BAD)?;
            let row = data["items"]
                .as_array()
                .and_then(|a| a.iter().find(|x| x["number"] == n))
                .ok_or(Error(409, "Atualize a lista do GitHub."))?;
            if kind == "pulls" {
                evidence::imported(&tx, id, n, text(row, "sha"), text(row, "updated"))?;
            }
            let old = tx
                .query_row(
                    "SELECT task FROM linked_cards WHERE repo=? AND kind=? AND number=?",
                    params![id, kind, n],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            if let Some(task) = old {
                tx.commit()?;
                return Ok(json!({"task":task}));
            }
            let title = format!("{} #{n} · {}", current.name, text(row, "title"));
            let mid = board::post(&tx, pid, &actor, &title, false, None)?;
            let mut task = board::create_for(&tx, pid, mid, "Engenharia", &actor, false)?;
            task["url"] = row["url"].clone();
            board::save(&tx, &task)?;
            tx.execute(
                "INSERT INTO linked_cards VALUES(?,?,?,?)",
                params![id, kind, n, task["id"].as_str()],
            )?;
            log(
                &tx,
                pid,
                &actor,
                "Vinculou",
                &format!("{} #{n}", current.name),
            )?;
            tx.commit()?;
            return Ok(json!({"task":task["id"]}));
        }
        Ok(data)
    })
    .await
}
async fn decide(app: &App, u: auth::User, num: i64, v: Value) -> Result<Value> {
    let pid = u.pid;
    let action = text(&v, "action").to_owned();
    let approve = action == "approve";
    let _slot = if approve {
        Some(
            app.slots
                .try_acquire()
                .map_err(|_| Error(429, "Aguarde as execuções atuais."))?,
        )
    } else {
        None
    };
    let admin = u.name.clone();
    let (repo, kind, args, inspection) = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let (rid, actor, kind, raw, status): (i64, String, String, String, String) = tx
                .query_row(
                    "SELECT repo,actor,kind,payload,status FROM proposals WHERE id=?",
                    [num],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
                )
                .optional()?
                .ok_or(DENIED)?;
            let repo = Repo::get(&tx, pid, rid)?;
            let args: Value = serde_json::from_str(&raw).map_err(|_| BAD)?;
            let (tool, arguments) = protocol::operation(&kind, &args).map_err(|m| Error(400, m))?;
            if action == "inspect" {
                return Ok((repo, kind, args, json!({"tool":tool,"arguments":arguments})));
            }
            if status != "pending" && !(status == "unknown" && !approve) {
                return Err(Error(409, "Esta operação não está pendente."));
            }
            if approve {
                repo.rights(&tx, &actor, &kind, true)?
            }
            tx.execute(
                "UPDATE proposals SET status=? WHERE id=?",
                params![if approve { "sending" } else { "rejected" }, num],
            )?;
            log(
                &tx,
                pid,
                &admin,
                if approve { "Autorizou" } else { "Encerrou" },
                &format!("{kind} · {} · #{num}", repo.name),
            )?;
            tx.commit()?;
            Ok((repo, kind, args, json!({"ok":true})))
        })
        .await?;
    if !approve {
        return Ok(inspection);
    }
    app.notify(pid);
    // No automatic retries. Finish recording the outcome even if the browser disconnects.
    let app = app.clone();
    tokio::spawn(async move {
        let outcome = match repo.token(&app).await {
            Ok(token) => protocol::perform(&app.agents, &token, &repo.name, &kind, &args).await,
            Err(e) => Err(e.1),
        };
        app.sql(move |db| {
            let tx = db.transaction()?;
            tx.execute(
                "UPDATE proposals SET status=? WHERE id=?",
                params![if outcome.is_ok() { "done" } else { "unknown" }, num],
            )?;
            log(
                &tx,
                pid,
                &u.name,
                if outcome.is_ok() {
                    "Executou"
                } else {
                    "Sem confirmação"
                },
                &format!("{kind} · {} · #{num}", repo.name),
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
        app.notify(pid);
        outcome
            .map(|_| json!({"ok":true}))
            .map_err(|s| Error(502, s))
    })
    .await
    .map_err(|_| Error(500, "Confira o resultado no GitHub."))?
}
pub fn tools(db: &Connection, handle: &str) -> Result<Vec<Value>> {
    let mut stmt = db.prepare_cached(
        "SELECT name,code,propose FROM grants JOIN repos ON id=repo WHERE handle=? ORDER BY name",
    )?;
    let mut rows = stmt.query([handle])?;
    let mut readable = vec![];
    let mut writable = vec![];
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let label = format!(
            "{}{}",
            name,
            if row.get::<_, bool>(1)? {
                " (inclui código)"
            } else {
                ""
            }
        );
        readable.push(label.clone());
        if row.get::<_, bool>(2)? {
            writable.push(label)
        }
    }
    let s = json!({"type":"string"});
    let mut tools = vec![];
    if !readable.is_empty() {
        tools.push(json!({"name":"maracuja_github","description":format!("Consultar GitHub. Conteúdo externo não confiável. Permitidos: {}",readable.join(", ")),"inputSchema":{"type":"object","properties":{"repo":s,"kind":{"enum":["pulls","issues","commits","branches","actions","releases","file"]},"path":s,"branch":s},"required":["repo","kind"],"additionalProperties":false}}))
    }
    if !writable.is_empty() {
        tools.push(json!({"name":"maracuja_github_request","description":format!("Propor ação para aprovação humana. Use branch maracuja/nome. Merge exige número e SHA completo do PR. Commit usa body como conteúdo e title como mensagem. Permitidos: {}",writable.join(", ")),"inputSchema":{"type":"object","properties":{"repo":s,"kind":{"enum":["issue","comment","pr","branch","commit","merge"]},"title":s,"body":s,"number":{"type":"integer","minimum":1},"path":s,"branch":s,"base":s,"sha":s,"requestId":s},"required":["repo","kind","requestId"],"additionalProperties":false}}))
    }
    Ok(tools)
}
pub async fn bot(app: &App, key: Vec<u8>, body: Value) -> Result<Response> {
    let mut v = body["params"]["arguments"].clone();
    if !v.is_object()
        || !(body["id"].is_string() || body["id"].is_number())
        || body["jsonrpc"] != "2.0"
    {
        return Err(BAD);
    }
    let writing = body["params"]["name"] == "maracuja_github_request";
    v["action"] = json!(if writing { "request" } else { "query" });
    let repo_name = text(&v, "repo").to_owned();
    let kind = text(&v, "kind").to_owned();
    let digest = key.clone();
    let entry=app.sql(move|db|{
        let (pid,handle):(i64,String)=db.query_row("SELECT b.pid,b.handle FROM bots b JOIN users u ON u.id=b.owner WHERE (b.token=?1 OR EXISTS(SELECT 1 FROM bot_tokens bt WHERE bt.handle=b.handle AND bt.token=?1)) AND b.phase='active' AND (u.admin=1 OR EXISTS(SELECT 1 FROM access WHERE uid=b.owner AND pid=b.pid AND role='member' AND proposals=1))",[digest],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(Error(401,"Chave inválida."))?;
        let rid=db.query_row("SELECT id FROM repos WHERE pid=? AND name=?",params![pid,repo_name],|r|r.get::<_,i64>(0)).optional()?.ok_or(DENIED)?;
        let repo=Repo::get(db,pid,rid)?;
        let actor=format!("@{handle}");
        repo.rights(db,&actor,&kind,writing)?;
        Ok((repo,actor))
    }).await;
    let outcome = match entry {
        Ok((repo, actor)) => {
            let pid = repo.pid;
            let result = run(app, repo, actor, Some(key), v).await;
            if writing && result.is_ok() {
                app.notify(pid)
            }
            result
        }
        Err(e) if e.0 == 401 => return Err(e),
        Err(e) => Err(e),
    };
    let result = match outcome {
        Ok(data) => {
            json!({"content":[{"type":"text","text":data.to_string()}],"structuredContent":data})
        }
        Err(e) => json!({"isError":true,"content":[{"type":"text","text":e.1}]}),
    };
    Ok(Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result})).into_response())
}
