// Installation-wide mail transport. No mail credentials or provider errors cross the web API.
use super::*;
use reqwest::{Client, Url};
use rusqlite::params;

pub struct Mail {
    key: String,
    from: String,
    origin: String,
    endpoint: String,
}

pub(crate) fn valid_address(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    value.len() <= 254
        && (1..=64).contains(&local.len())
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && domain.contains('.')
        && domain.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Mail {
    pub fn load(site: &site::Site) -> Option<Self> {
        let from = env::var("MARACUJA_MAIL_FROM").ok()?.trim().to_owned();
        let path = env::var_os("CREDENTIALS_DIRECTORY")
            .map(std::path::PathBuf::from)?
            .join("resend.key");
        let key = std::fs::read_to_string(path).ok()?.trim().to_owned();
        if !valid_address(&from)
            || key.is_empty()
            || key.len() > 512
            || !key.bytes().all(|b| b.is_ascii_graphic())
        {
            return None;
        }
        let (origin, endpoint) = if let Some(url) = &site.public {
            (url.clone(), "https://api.resend.com/emails".to_owned())
        } else {
            // Only a loopback fixture, never an alternative host for production mail.
            let url = Url::parse(&env::var("MARACUJA_TEST_MAIL_URL").ok()?).ok()?;
            if key != "test-provider"
                || url.host_str() != Some("127.0.0.1")
                || url.scheme() != "http"
            {
                return None;
            }
            (format!("http://127.0.0.1:{}", site.port), url.to_string())
        };
        Some(Self {
            key,
            from,
            origin,
            endpoint,
        })
    }

    async fn deliver(
        &self,
        client: &Client,
        email: &str,
        subject: &str,
        text: &str,
        html: &str,
        fail_msg: &'static str,
    ) -> Result<()> {
        let failed = || Error(502, fail_msg);
        let response = client
            .post(&self.endpoint)
            .bearer_auth(&self.key)
            .timeout(Duration::from_secs(12))
            .json(&json!({"from":format!("Maracujá <{}>",self.from),"to":[email],"subject":subject,"text":text,"html":html}))
            .send()
            .await
            .map_err(|_| failed())?;
        if !response.status().is_success() {
            return Err(failed());
        }
        let result: Value = response.json().await.map_err(|_| failed())?;
        if !result["id"].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(failed());
        }
        Ok(())
    }

    async fn send(
        &self,
        client: &Client,
        email: &str,
        project: &str,
        inviter: &str,
        code: &str,
    ) -> Result<()> {
        let link = format!("{}/#invite={code}", self.origin);
        let title = format!("{inviter} convidou você para o projeto {project}");
        let text = format!(
            "{title} no Maracujá.\n\nAceite o convite em até 7 dias. O link é de uso único.\n{link}\n\nSe você não esperava o convite, ignore esta mensagem."
        );
        let heading = title
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let html = format!(
            r#"<div lang="pt-BR" style="background:#111215;padding:36px 24px;color:#f7f6f3;font:16px/1.55 Arial,sans-serif">
<div style="max-width:480px;margin:auto"><strong style="font-size:21px;color:#ffda61">maracujá</strong>
<h1 style="font-size:26px;line-height:1.25;margin:30px 0 16px">{heading}</h1>
<p>Entre para conversar com a equipe e acompanhar as tarefas do projeto.</p>
<p style="margin:28px 0"><a href="{link}" style="display:inline-block;background:#ffda61;color:#211c10;padding:12px 20px;border-radius:10px;text-decoration:none;font-weight:bold">Aceitar convite</a></p>
<p style="font-size:13px;color:#bcbcc6">O link vale por 7 dias e só pode ser usado uma vez. Se você não esperava o convite, ignore esta mensagem.</p></div></div>"#
        );
        self.deliver(
            client,
            email,
            &title,
            &text,
            &html,
            "Não foi possível enviar o convite. Tente novamente ou compartilhe um link.",
        )
        .await
    }

    pub(crate) async fn send_reset(
        &self,
        client: &Client,
        email: &str,
        user: &str,
        code: &str,
    ) -> Result<()> {
        let link = format!("{}/#reset={code}", self.origin);
        let title = "Redefinir sua senha no Maracujá";
        let text = format!(
            "Olá {user},\n\nRecebemos um pedido para redefinir sua senha no Maracujá.\nUse o link de uso único abaixo em até 30 minutos:\n{link}\n\nSe você não pediu esta troca, ignore esta mensagem."
        );
        let safe_user = user
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        let html = format!(
            r#"<div lang="pt-BR" style="background:#111215;padding:36px 24px;color:#f7f6f3;font:16px/1.55 Arial,sans-serif">
<div style="max-width:480px;margin:auto"><strong style="font-size:21px;color:#ffda61">maracujá</strong>
<h1 style="font-size:26px;line-height:1.25;margin:30px 0 16px">Redefinir sua senha</h1>
<p>Olá {safe_user}, recebemos um pedido para trocar a senha da sua conta.</p>
<p style="margin:28px 0"><a href="{link}" style="display:inline-block;background:#ffda61;color:#211c10;padding:12px 20px;border-radius:10px;text-decoration:none;font-weight:bold">Escolher nova senha</a></p>
<p style="font-size:13px;color:#bcbcc6">O link vale por 30 minutos e só pode ser usado uma vez. Se você não pediu esta troca, ignore esta mensagem.</p></div></div>"#
        );
        self.deliver(
            client,
            email,
            title,
            &text,
            &html,
            "Não foi possível enviar o e-mail de redefinição. Tente novamente em instantes.",
        )
        .await
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invitation {
    #[serde(flatten)]
    grant: projects::Grant,
    email: Option<String>,
}

pub async fn invite(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Invitation>,
) -> Result<Json<Value>> {
    let headers = h.clone();
    let (u, project) = app
        .sql(move |db| {
            let u = auth::user(db, &headers)?;
            if !u.admin {
                return Err(Error(403, "Apenas o administrador pode convidar."));
            }
            let name = db.query_row("SELECT name FROM projects WHERE id=?", [u.pid], |r| {
                r.get::<_, String>(0)
            })?;
            Ok((u, name))
        })
        .await?;
    let pid = u.pid;
    let (role, proposals) = input.grant.checked()?;
    let role = role.to_owned();
    let code = auth::random();
    let digest = auth::digest(&code);
    let sent = input.email.is_some();
    let _permit = if let Some(address) = &input.email {
        if !valid_address(address) {
            return Err(Error(400, "Informe um endereço de e-mail válido."));
        }
        let mail = app.mail.as_ref().ok_or(Error(
            503,
            "Envio por e-mail indisponível. Compartilhe um link.",
        ))?;
        let permit = app
            .slots
            .try_acquire()
            .map_err(|_| Error(429, "Tente novamente em instantes."))?;
        let limits = app.limits.clone();
        app.sql(move |db| limits.reserve_mail(db)).await?;
        mail.send(&app.agents.client, address, &project, &u.name, &code)
            .await?;
        Some(permit)
    } else {
        None
    };
    app.sql(move|db|{
        let tx=db.transaction()?;
        let current=auth::user(&tx,&h)?;
        if current.id!=u.id || !current.admin || current.pid!=pid{return Err(Error(403,"Sessão alterada."))}
        tx.execute("DELETE FROM invites WHERE expires<=unixepoch()",[])?;
        if let Some(email)=&input.email{
            tx.execute("DELETE FROM invites WHERE token IN (SELECT token FROM email_invites WHERE pid=? AND recipient=? COLLATE NOCASE)",params![pid,email])?;
        }
        tx.execute("INSERT INTO invites(token,expires,pid,role,proposals) VALUES(?,unixepoch()+?,?,?,?)",
            params![digest,if sent{604800}else{1800},pid,role,proposals])?;
        if let Some(email)=input.email{
            tx.execute("INSERT INTO email_invites(token,pid,recipient) VALUES(?,?,?)",params![digest,pid,email])?;
            board::bump(&tx,pid)?;
        }
        tx.commit()?;
        Ok(())
    }).await?;
    Ok(if sent {
        app.notify(pid);
        Json(json!({"sent":true}))
    } else {
        Json(json!({"code":code}))
    })
}

#[derive(serde::Deserialize)]
pub struct Cancel {
    id: i64,
}

pub async fn cancel(
    State(app): State<App>,
    h: HeaderMap,
    Json(input): Json<Cancel>,
) -> Result<Json<Value>> {
    let pid=app.sql(move|db|{
        let tx=db.transaction()?;
        let u=auth::user(&tx,&h)?;
        if !u.admin{return Err(Error(403,"Apenas o administrador pode cancelar convites."))}
        if tx.execute("DELETE FROM invites WHERE token IN (SELECT token FROM email_invites WHERE id=? AND pid=?)",params![input.id,u.pid])?==0{
            return Err(Error(404,"Convite indisponível."))
        }
        board::bump(&tx,u.pid)?;
        tx.commit()?;
        Ok(u.pid)
    }).await?;
    app.notify(pid);
    Ok(Json(json!({"cancelled":true})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_recipient_only() {
        assert!(valid_address("dev+ultra@team.example"));
        for bad in [
            "",
            "a@example",
            "a@b..net",
            "a@example.org,b@example.com",
            "a@b.co\r\nBcc: z@example.org",
            "<a@example.co>",
            "x@y@example.org",
        ] {
            assert!(!valid_address(bad));
        }
    }
}
