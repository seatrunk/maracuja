use super::*;
use axum::body::Bytes;
use axum::extract::Path;
use ring::hmac;
pub async fn hook(
    State(app): State<App>,
    Path(id): Path<i64>,
    h: HeaderMap,
    raw: Bytes,
) -> Result<StatusCode> {
    let fail = || Error(403, "Assinatura inválida.");
    let header = h
        .get("x-hub-signature-256")
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.strip_prefix("sha256="))
        .filter(|s| s.len() == 64 && s.is_ascii())
        .ok_or_else(fail)?;
    let mut mac = [0u8; 32];
    for (i, b) in mac.iter_mut().enumerate() {
        *b = u8::from_str_radix(&header[i * 2..i * 2 + 2], 16).map_err(|_| fail())?
    }
    let vault = app.vault.clone();
    let changed = app
        .sql(move |db| {
            let tx = db.transaction()?;
            let (pid, name, secret): (i64, String, Vec<u8>) = tx
                .query_row(
                    "SELECT pid,name,hook FROM repos WHERE id=? AND hook IS NOT NULL",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or_else(fail)?;
            let secret = vault.open(&format!("hook:{id}"), secret)?;
            hmac::verify(
                &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
                &raw,
                &mac,
            )
            .map_err(|_| fail())?;
            let data: Value = serde_json::from_slice(&raw).map_err(|_| BAD)?;
            if !text(&data["repository"], "full_name").eq_ignore_ascii_case(&name) {
                return Err(fail());
            }
            // A replay of A → B must not move the PR back to B after B → A
            // in the same timestamp. Closed events share the existing receipt below.
            if data["action"] == "synchronize"
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM deliveries WHERE repo=? AND digest=?)",
                    params![id, mac.as_slice()],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Ok(None);
            }
            let changed = evidence::observe(&tx, id, &data)?;
            if changed {
                if data["action"] == "synchronize" {
                    tx.execute(
                        "INSERT OR IGNORE INTO deliveries VALUES(?,?)",
                        params![id, mac.as_slice()],
                    )?;
                }
                board::bump(&tx, pid)?;
            }
            if data["action"] != "closed" {
                tx.commit()?;
                return Ok(changed.then_some(pid));
            }
            let (kind, row) = if data["pull_request"]["merged"] == true {
                ("pulls", &data["pull_request"])
            } else if data["issue"]["state_reason"] == "completed" {
                ("issues", &data["issue"])
            } else {
                tx.commit()?;
                return Ok(changed.then_some(pid));
            };
            let n = row["number"].as_i64().ok_or(BAD)?;
            let Some(task) = tx
                .query_row(
                    "SELECT task FROM linked_cards WHERE repo=? AND kind=? AND number=?",
                    params![id, kind, n],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            else {
                return Ok(None);
            };
            if tx.execute(
                "INSERT OR IGNORE INTO deliveries VALUES(?,?)",
                params![id, mac.as_slice()],
            )? == 0
            {
                return Ok(None);
            }
            let mut t = board::load(&tx, pid, &task)?;
            if matches!(t["status"].as_str(), Some("queued" | "working")) {
                let request = if t["status"] == "working"
                    && t["agent"].as_str().is_some_and(|s| s.starts_with('@'))
                {
                    let assigned = attempts::assigned(&tx, pid, &task)?;
                    attempts::finish(&tx, pid, &task, "submitted", None, None)?;
                    assigned
                } else {
                    requests::capture(&tx, pid, &t)?
                };
                t["status"] = json!("review");
                let note = format!("{name} #{n} concluído no GitHub. Confira a entrega.");
                board::history(&mut t)?.push(
                    json!({"actor":"GitHub","action":"submit","request":request,"created":board::now(),"note":note}),
                );
                board::save(&tx, &t)?;
                board::post(&tx, pid, "GitHub", &note, true, Some(&task))?;
                log(&tx, pid, "GitHub", "Enviou para revisão", &task)?;
            }
            tx.commit()?;
            Ok(Some(pid))
        })
        .await?;
    if let Some(pid) = changed {
        app.notify(pid)
    }
    Ok(StatusCode::NO_CONTENT)
}
