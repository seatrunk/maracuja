// The app is server-wide. Accounts belong to users and grants to project repositories.
use super::*;

const EXPIRED: Error = Error(409, "Seleção expirada. Reabra a lista de repositórios.");
const BAD_LIST: Error = Error(
    502,
    "Não foi possível listar os acessos do GitHub. Confira a instalação e tente novamente.",
);
const PAGE_SIZE: u64 = 30;

pub(super) fn summary(db: &Connection) -> Result<Option<Value>> {
    Ok(db
        .query_row(
            "SELECT account,slug FROM github_shared WHERE id=1",
            [],
            |r| Ok(json!({"account":r.get::<_,String>(0)?,"slug":r.get::<_,String>(1)?})),
        )
        .optional()?)
}

pub(super) fn save(
    db: &mut Connection,
    vault: &Vault,
    u: &auth::User,
    account: &str,
    slug: &str,
    id: &str,
    secret: &str,
) -> Result<Value> {
    let encrypted = vault.seal(&format!("shared:{account}:{id}"), secret)?;
    let tx = db.transaction()?;
    if tx.execute(
        "INSERT OR IGNORE INTO github_shared VALUES(1,?,?,?,?)",
        params![account, slug, id, encrypted],
    )? != 1
    {
        return Err(Error(
            409,
            "Este servidor já tem um GitHub App compartilhado.",
        ));
    }
    log(
        &tx,
        u.pid,
        &u.name,
        "Registrou o aplicativo compartilhado do GitHub",
        slug,
    )?;
    tx.commit()?;
    Ok(json!({"registered":true,"shared":true}))
}

pub(super) fn is_client(db: &Connection, id: &str) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM github_shared WHERE client=?)",
        [id],
        |r| r.get(0),
    )?)
}
pub(super) fn client(db: &Connection, vault: &Vault) -> Result<(String, String)> {
    let (account, id, sealed): (String, String, Vec<u8>) = db
        .query_row(
            "SELECT account,client,secret FROM github_shared WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Error(409, "Cadastre o aplicativo compartilhado primeiro."))?;
    let secret = vault.open(&format!("shared:{account}:{id}"), sealed)?;
    Ok((id, secret))
}

pub(super) fn account(db: &Connection, uid: i64) -> Result<Option<Value>> {
    Ok(db.query_row("SELECT a.id,a.login,COUNT(l.repo),COUNT(DISTINCT r.pid) FROM github_accounts a LEFT JOIN github_links l ON l.account=a.id LEFT JOIN repos r ON r.id=l.repo WHERE a.uid=? GROUP BY a.id",
        [uid],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"login":r.get::<_,String>(1)?,"links":r.get::<_,usize>(2)?,"projects":r.get::<_,usize>(3)?}))).optional()?)
}

const RECONNECT: Error = Error(409, "Reconecte a conta do GitHub para continuar.");

async fn get(app: &App, key: &str, path: &str) -> Result<Value> {
    let req = app
        .agents
        .client
        .get(format!("https://api.github.com/{path}"))
        .bearer_auth(key)
        .header("User-Agent", "Maracuja")
        .header("Accept", "application/vnd.github+json");
    let response = req.send().await;
    if response.as_ref().is_ok_and(|r| r.status() == 401) {
        return Err(RECONNECT);
    }
    let resp = agents::check_response(response).map_err(|e| Error(502, e))?;
    agents::read(resp, None).await.map_err(|_| BAD_LIST)
}

pub(super) async fn remember(
    app: &App,
    u: &auth::User,
    session: Vec<u8>,
    credentials: (String, String),
) -> Result<Value> {
    let profile = get(app, &credentials.0, "user").await?;
    let login = text(&profile, "login").to_owned();
    let gid = profile["id"].as_i64().filter(|n| *n > 0).ok_or(BAD_LIST)?;
    if !agents::valid_id(&login) {
        return Err(BAD_LIST);
    }
    let (uid, pid, name) = (u.id, u.pid, u.name.clone());
    let encrypted = app
        .vault
        .seal(&format!("github-user:{uid}:{gid}"), &credentials.1)?;
    let _rotation = connect::ROTATION.lock().await;
    app.sql(move|db|{
        let tx=db.transaction()?;
        if tx.execute("INSERT INTO github_accounts(uid,github_id,login,credential) VALUES(?,?,?,?)
            ON CONFLICT(uid) DO UPDATE SET credential=excluded.credential,login=excluded.login WHERE github_accounts.github_id=excluded.github_id",
            params![uid,gid,login,encrypted])? !=1 {
            return Err(Error(409,"Outra conta está vinculada. Desconecte-a antes de trocar de usuário."));
        }
        tx.execute("DELETE FROM github_choices WHERE account=(SELECT id FROM github_accounts WHERE uid=?)",[uid])?;
        log(&tx,pid,&name,"Autorizou GitHub",&login)?;
        tx.commit()?;
        Ok(())
    }).await?;
    let mut result = issue(app, u, session).await?;
    result["accountChanged"] = json!(true);
    Ok(result)
}

// An account owns one encrypted copy of the rotating token, regardless of
// how many projects or selected repositories use it.
pub(super) async fn token(app: &App, account: i64) -> Result<String> {
    let mut guard = None;
    loop {
        let (uid, gid, sealed): (i64, i64, Vec<u8>) = app
            .sql(move |db| {
                db.query_row(
                    "SELECT uid,github_id,credential FROM github_accounts WHERE id=?",
                    [account],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(RECONNECT)
            })
            .await?;
        let context = format!("github-user:{uid}:{gid}");
        let raw = app.vault.open(&context, sealed.clone())?;
        if !raw.starts_with('{') {
            return Ok(raw);
        }
        let record: Value = serde_json::from_str(&raw).map_err(|_| RECONNECT)?;
        if record["expires"].as_u64().unwrap_or(0) > board::now() / 1000 + 120 {
            return Ok(text(&record, "access").to_owned());
        }
        if guard.is_none() {
            guard = Some(connect::ROTATION.lock().await);
            continue;
        }
        let vault = app.vault.clone();
        let (client, secret) = app.sql(move |db| client(db, &vault)).await?;
        let (access, stored) = connect::renew(app, &client, &secret, &record).await?;
        let next = app.vault.seal(&context, &stored)?;
        app.sql(move |db| {
            if db.execute(
                "UPDATE github_accounts SET credential=? WHERE id=? AND credential=?",
                params![next, account, sealed],
            )? != 1
            {
                return Err(RECONNECT);
            }
            Ok(())
        })
        .await?;
        return Ok(access);
    }
}

pub(super) async fn issue(app: &App, u: &auth::User, session: Vec<u8>) -> Result<Value> {
    let ticket = auth::random();
    let key = auth::digest(&ticket);
    let (uid, pid) = (u.id, u.pid);
    app.sql(move|db|{
        db.execute("DELETE FROM github_choices WHERE expires<=unixepoch()",[])?;
        if db.execute("INSERT OR REPLACE INTO github_choices SELECT ?,?,?,id,unixepoch()+600 FROM github_accounts WHERE uid=?",params![session,pid,key,uid])?!=1 {return Err(RECONNECT);}
        Ok(())
    }).await?;
    Ok(json!({"ticket":ticket}))
}

pub(super) async fn disconnect(app: &App, u: auth::User, v: &Value) -> Result<Value> {
    let id = v["account"].as_i64().ok_or(BAD)?;
    let count = v["links"].as_u64().ok_or(BAD)?;
    let _guard = connect::ROTATION.lock().await;
    app.sql(move|db|{
        let tx=db.transaction()?;
        let saved=account(&tx,u.id)?.ok_or(DENIED)?;
        if saved["id"]!=id || saved["links"]!=count {return Err(Error(409,"Os vínculos mudaram. Confira e tente novamente."));}
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM proposals p JOIN github_links l ON l.repo=p.repo WHERE l.account=? AND p.status='sending')",[id],|r|r.get::<_,bool>(0))? {return Err(Error(409,"Aguarde o envio em andamento."));}
        let projects=tx.prepare("SELECT DISTINCT pid FROM repos r JOIN github_links l ON r.id=l.repo WHERE account=? UNION SELECT ?")?.query_map(params![id,u.pid],|r|r.get::<_,i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        for pid in projects {log(&tx,pid,&u.name,"Desconectou GitHub",text(&saved,"login"))?;}
        tx.execute("DELETE FROM repos WHERE id IN (SELECT repo FROM github_links WHERE account=?)",[id])?;
        tx.execute("DELETE FROM github_choices WHERE account=?",[id])?;
        tx.execute("DELETE FROM oauth WHERE session IN (SELECT token FROM sessions WHERE uid=?) AND repo=''",[u.id])?;
        tx.execute("DELETE FROM github_accounts WHERE id=? AND uid=?",params![id,u.id])?;
        tx.commit()?;
        Ok(json!({"accountChanged":true}))
    }).await
}

pub(super) async fn picker(app: &App, u: auth::User, session: Vec<u8>, v: &Value) -> Result<Value> {
    let (pid, uid) = (u.pid, u.id);
    let key = auth::digest(text(v, "ticket"));
    let digest = key.clone();
    let sid = session.clone();
    let account=app.sql(move|db|{
        db.query_row("SELECT account FROM github_choices c JOIN github_accounts a ON c.account=a.id WHERE session=? AND pid=? AND ticket=? AND a.uid=? AND expires>unixepoch()",params![sid,pid,key,uid],|r|r.get::<_,i64>(0)).optional()?.ok_or(EXPIRED)
    }).await?;
    let access = token(app, account).await?;
    if v["action"] == "browse" {
        return browse(app, &access, v).await;
    }
    let selected = v["repositories"]
        .as_array()
        .filter(|x| !x.is_empty() && x.len() <= 50)
        .ok_or(BAD)?;
    let mut by_page = std::collections::BTreeMap::new();
    let mut unique = std::collections::HashSet::new();
    for entry in selected {
        let installation = entry["installation"]
            .as_i64()
            .filter(|x| *x > 0)
            .ok_or(BAD)?;
        let page = entry["page"]
            .as_u64()
            .filter(|n| (1..=10000).contains(n))
            .ok_or(BAD)?;
        let remote = entry["id"].as_i64().filter(|x| *x > 0).ok_or(BAD)?;
        let name = text(entry, "name");
        if !protocol::repo_name(name) || !unique.insert(remote) {
            return Err(BAD);
        }
        by_page
            .entry((installation, page))
            .or_insert_with(Vec::new)
            .push((remote, name.to_owned()));
    }
    let mut verified = Vec::new();
    for ((installation, page), rows) in by_page {
        let data = browse(
            app,
            &access,
            &json!({"installation":installation,"page":page}),
        )
        .await?;
        let allowed = data["repositories"].as_array().ok_or(BAD_LIST)?;
        for (remote, name) in rows {
            if !allowed
                .iter()
                .any(|r| r["id"] == remote && r["name"] == name)
            {
                return Err(Error(
                    403,
                    "A seleção mudou ou o acesso foi removido. Atualize a lista de repositórios.",
                ));
            }
            verified.push((installation, remote, name));
        }
    }
    // Check read access before starting the atomic database change.
    for chunk in verified.chunks(3) {
        let key = &access;
        futures_util::future::try_join_all(chunk.iter().map(|(_, _, name)| async move {
            query(&app.agents, key, name, "pulls", &json!({}))
                .await
                .map(|_| ())
                .map_err(|e| Error(502, e))
        }))
        .await?;
    }
    app.sql(move |db| {
        let tx = db.transaction()?;
        consume(&tx, pid, &session, &digest)?;
        for (installation, remote, name) in &verified {
            if tx.execute(
                "INSERT OR IGNORE INTO repos(pid,name,credential) VALUES(?,?,x'')",
                params![pid, name],
            )? != 1
            {
                return Err(Error(
                    409,
                    "Um dos repositórios já está conectado. Atualize a seleção.",
                ));
            }
            let repo = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO github_links VALUES(?,?,?,?)",
                params![repo, account, installation, remote],
            )?;
            log(&tx, pid, &u.name, "Conectou GitHub", name)?;
        }
        tx.commit()?;
        Ok(json!({"connected":verified.len()}))
    })
    .await
}

pub(super) fn consume(db: &Connection, pid: i64, session: &[u8], ticket: &[u8]) -> Result<()> {
    if db.execute(
        "DELETE FROM github_choices WHERE session=? AND pid=? AND ticket=? AND expires>unixepoch()",
        params![session, pid, ticket],
    )? != 1
    {
        return Err(EXPIRED);
    }
    Ok(())
}

pub(super) async fn browse(app: &App, token: &str, request: &Value) -> Result<Value> {
    let page = request["page"].as_u64().unwrap_or(1);
    if !(1..=10000).contains(&page) {
        return Err(BAD);
    }
    let installation = request["installation"].as_u64().filter(|n| *n > 0);
    let path = match installation {
        Some(id) => format!("user/installations/{id}/repositories"),
        None => "user/installations".to_owned(),
    };
    let body = get(
        app,
        token,
        &format!("{path}?per_page={PAGE_SIZE}&page={page}"),
    )
    .await?;
    choices(&body, installation.is_some(), page)
}

fn choices(body: &Value, repos: bool, page: u64) -> Result<Value> {
    let key = if repos {
        "repositories"
    } else {
        "installations"
    };
    let mut entries = vec![];
    let rows = body[key].as_array().ok_or(BAD_LIST)?;
    for item in rows {
        if repos {
            let name = text(item, "full_name");
            if protocol::repo_name(name) && item["id"].as_i64().is_some_and(|n| n > 0) {
                entries.push(json!({"id":item["id"],"name":name,"private":item["private"]!=false}));
            }
        } else if item["suspended_at"].is_null() {
            let account = text(&item["account"], "login");
            if let Some(id) = item["id"].as_u64().filter(|_| !account.is_empty()) {
                entries.push(json!({"id":id,"name":account}));
            }
        }
    }
    let next = body["total_count"]
        .as_u64()
        .is_some_and(|total| page * PAGE_SIZE < total);
    Ok(json!({(key):entries,"more":next,"page":page}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_is_bound_single_use_and_expires() {
        let mut db = Connection::open_in_memory().unwrap();
        board::init(&mut db).unwrap();
        let session = b"same session";
        let key = b"temporary handle";
        for lifetime in [-1, 60] {
            db.execute(
                "INSERT OR REPLACE INTO github_choices VALUES(?,2,?,1,unixepoch()+?)",
                params![session, key, lifetime],
            )
            .unwrap();
            assert!(consume(&db, 1, session, key).is_err());
            assert!(consume(&db, 2, b"other session", key).is_err());
            assert!(consume(&db, 2, session, b"other handle").is_err());
            assert_eq!(consume(&db, 2, session, key).is_ok(), lifetime > 0);
            assert!(consume(&db, 2, session, key).is_err());
        }
    }
    #[test]
    fn picker_returns_only_safe_fields() {
        let data = json!({"total_count":31,"installations":[{"id":5,"account":{"login":"owner"},"secret":"hidden"},{"id":7,"account":{"login":"paused"},"suspended_at":"2026-12-10"}]});
        assert_eq!(
            choices(&data, false, 1).unwrap(),
            json!({"installations":[{"id":5,"name":"owner"}],"more":true,"page":1})
        );
        let data = json!({"total_count":2,"repositories":[{"id":7,"full_name":"owner/repo","private":true,"url":"hidden"},{"full_name":"../bad"}]});
        assert_eq!(
            choices(&data, true, 1).unwrap(),
            json!({"repositories":[{"id":7,"name":"owner/repo","private":true}],"more":false,"page":1})
        );
        assert!(choices(&data, false, 1).is_err());
    }
}
