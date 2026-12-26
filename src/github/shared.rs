// Shared registration is installation-wide. An authorization and each resulting
// repository credential remain scoped to an individual Maracujá project.
use super::*;

const EXPIRED: Error = Error(409, "Seleção expirada. Autorize pelo GitHub novamente.");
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

// The browser sees a single-use handle. Never expose an OAuth token to the UI.
pub(super) async fn issue(app: &App, pid: i64, session: Vec<u8>, stored: &str) -> Result<Value> {
    let ticket = auth::random();
    let digest = auth::digest(&ticket);
    let encrypted = app.vault.seal(&format!("picker:{pid}:{ticket}"), stored)?;
    app.sql(move |db| {
        db.execute(
            "INSERT OR REPLACE INTO github_choices VALUES(?,?,?,?,unixepoch()+600)",
            params![session, pid, digest, encrypted],
        )?;
        Ok(())
    })
    .await?;
    Ok(json!({"ticket":ticket}))
}

pub(super) struct Picker {
    pub token: String,
    pub stored: String,
    pub digest: Vec<u8>,
}
pub(super) async fn load(app: &App, pid: i64, session: Vec<u8>, ticket: &str) -> Result<Picker> {
    let digest = auth::digest(ticket);
    let key = digest.clone();
    let encrypted=app.sql(move|db|{
        db.query_row("SELECT credential FROM github_choices WHERE session=? AND pid=? AND ticket=? AND expires>unixepoch()",params![session,pid,key],|r|r.get::<_,Vec<u8>>(0)).optional()?.ok_or(EXPIRED)
    }).await?;
    let stored = app
        .vault
        .open(&format!("picker:{pid}:{ticket}"), encrypted)?;
    let token = if stored.starts_with('{') {
        let record: Value = serde_json::from_str(&stored).map_err(|_| EXPIRED)?;
        if record["expires"].as_u64().unwrap_or_default() <= board::now() / 1000 {
            return Err(EXPIRED);
        }
        text(&record, "access").to_owned()
    } else {
        stored.clone()
    };
    Ok(Picker {
        token,
        stored,
        digest,
    })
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
    let req = app
        .agents
        .client
        .get(format!(
            "https://api.github.com/{path}?per_page={PAGE_SIZE}&page={page}"
        ))
        .bearer_auth(token)
        .header("User-Agent", "Maracuja")
        .header("Accept", "application/vnd.github+json");
    let response = agents::request(req).await.map_err(|e| Error(502, e))?;
    let body = agents::read(response, None).await.map_err(|_| BAD_LIST)?;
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
            if protocol::repo_name(name) {
                entries.push(json!({"name":name,"private":item["private"]!=false}));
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
                "INSERT OR REPLACE INTO github_choices VALUES(?,2,?,x'00',unixepoch()+?)",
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
        let data = json!({"total_count":2,"repositories":[{"full_name":"owner/repo","private":true,"url":"hidden"},{"full_name":"../bad"}]});
        assert_eq!(
            choices(&data, true, 1).unwrap(),
            json!({"repositories":[{"name":"owner/repo","private":true}],"more":false,"page":1})
        );
        assert!(choices(&data, false, 1).is_err());
    }
}
