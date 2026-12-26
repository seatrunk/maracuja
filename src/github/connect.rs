use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
pub(super) async fn start(app: &App, u: auth::User, h: &HeaderMap, v: Value) -> Result<Value> {
    let pid = u.pid;
    let mut name = text(&v, "repo").to_owned();
    let action = text(&v, "action");
    if action != "callback" && !protocol::repo_name(&name) {
        return Err(Error(400, "Use organização/repositório."));
    }
    let _slot = app
        .slots
        .try_acquire()
        .map_err(|_| Error(429, "Aguarde as consultas em andamento."))?;
    let mut token = text(&v, "token").to_owned();
    if action != "connect" {
        if !oauth_ready() {
            return Err(Error(409, "OAuth não configurado nesta instalação."));
        }
        let session = auth::cookie(h);
        let client = env::var("GITHUB_CLIENT_ID").unwrap_or_default();
        let redirect = format!(
            "{}/",
            app.site
                .public
                .clone()
                .unwrap_or_else(|| format!("http://127.0.0.1:{}", app.site.port))
        );
        if action == "oauth" {
            let verifier = auth::random();
            let challenge = URL_SAFE_NO_PAD.encode(auth::digest(&verifier));
            let state = auth::random();
            let key = auth::digest(&state);
            app.sql(move |db| {
                db.execute(
                    "DELETE FROM oauth WHERE expires<=unixepoch() OR session=?",
                    [&session],
                )?;
                db.execute(
                    "INSERT INTO oauth VALUES(?,?,?,?,?,unixepoch()+600)",
                    params![key, session, pid, name, verifier],
                )?;
                Ok(())
            })
            .await?;
            let mut url = reqwest::Url::parse("https://github.com/login/oauth/authorize").unwrap();
            url.query_pairs_mut()
                .append_pair("client_id", &client)
                .append_pair("redirect_uri", &redirect)
                .append_pair("scope", "repo")
                .append_pair("state", &state)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            return Ok(json!({"url":url.as_str()}));
        }
        let state = auth::digest(text(&v, "state"));
        let (target,verifier)=app.sql(move|db|{
            db.query_row("DELETE FROM oauth WHERE state=? AND session=? AND pid=? AND expires>unixepoch() RETURNING repo,verifier",params![state,session,pid],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?.ok_or(DENIED)
        }).await?;
        name = target;
        let secret = env::var("GITHUB_CLIENT_SECRET").unwrap_or_default();
        let res = agents::request(
            app.agents
                .client
                .post("https://github.com/login/oauth/access_token")
                .header("Accept", "application/json")
                .form(&[
                    ("client_id", client.as_str()),
                    ("client_secret", &secret),
                    ("code", text(&v, "code")),
                    ("redirect_uri", &redirect),
                    ("code_verifier", &verifier),
                ]),
        )
        .await
        .map_err(|m| Error(502, m))?;
        let body = agents::read(res, None).await.map_err(|m| Error(502, m))?;
        token = text(&body, "access_token").to_owned()
    }
    if token.len() < 8 || !token.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(Error(400, "Confira a credencial do GitHub."));
    }
    query(&app.agents, &token, &name, "pulls", &json!({}))
        .await
        .map_err(|s| Error(502, s))?;
    let encrypted = app.vault.seal(&format!("{pid}:{name}"), &token)?;
    app.sql(move |db| {
        let tx = db.transaction()?;
        if tx.execute(
            "INSERT OR IGNORE INTO repos(pid,name,credential) VALUES(?,?,?)",
            params![pid, name, encrypted],
        )? == 0
        {
            return Err(Error(409, "Este repositório já está conectado."));
        }
        let id = tx.last_insert_rowid();
        log(&tx, pid, &u.name, "Conectou GitHub", &name)?;
        tx.commit()?;
        Ok(json!({"id":id}))
    })
    .await
}
