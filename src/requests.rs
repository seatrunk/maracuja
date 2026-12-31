// Card versions guard concurrent writes. The request records what was evaluated,
// including changes which do not append an event to this particular card.
use super::*;
use rusqlite::params;

pub fn references(rules: &[Value]) -> Value {
    Value::Array(
        rules
            .iter()
            .map(|d| json!([d["task"], d["origin"], d["version"]]))
            .collect(),
    )
}

pub fn capture(db: &Connection, pid: i64, t: &Value) -> Result<Value> {
    Ok(with_rules(t, &decisions::active(db, pid, 0, t)?))
}

pub fn with_rules(t: &Value, rules: &[Value]) -> Value {
    let adjustment = t["history"]
        .as_array()
        .and_then(|h| h.iter().rev().find(|e| e["action"] == "revise"));
    json!({
        "revision":t["requestRevision"].as_u64().unwrap_or(1),
        "title":t["title"], "area":t["area"].as_str().unwrap_or_default(),
        "adjustment":adjustment.map(|e| &e["note"]), "rules":references(rules)
    })
}

pub fn advance(t: &mut Value) {
    t["requestRevision"] = json!(t["requestRevision"].as_u64().unwrap_or(1) + 1);
}

pub fn edit(
    t: &mut Value,
    actor: &str,
    title: Option<String>,
    tag: Option<String>,
    area: Option<String>,
) -> Result<bool> {
    let mut changes = Vec::new();
    let mut material = false;
    for (field, label, value) in [
        ("title", "Pedido", title),
        ("area", "Área", area),
        ("tag", "Categoria", tag),
    ] {
        let Some(next) = value else { continue };
        let old = t[field].as_str().unwrap_or_default();
        if old != next {
            changes.push(format!(
                "{label} · {} → {}",
                if old.is_empty() { "—" } else { old },
                if next.is_empty() { "—" } else { &next }
            ));
            material |= field != "tag";
            t[field] = json!(next);
        }
    }
    if changes.is_empty() {
        return Ok(false);
    }
    if material {
        advance(t)
    }
    let entry = json!({"actor":actor,"action":"edit","note":changes.join("\n"),"attempt":t["attempt"],
        "revision":t["requestRevision"].as_u64().unwrap_or(1), "created":board::now()});
    board::history(t)?.push(entry);
    Ok(true)
}

pub fn difference(previous: &Value, current: &Value) -> Option<&'static str> {
    if previous.is_null() {
        Some("Pedido anterior sem revisão registrada.")
    } else if previous["title"] != current["title"] {
        Some("O texto do pedido mudou.")
    } else if previous["area"] != current["area"] {
        Some("A área do pedido mudou.")
    } else if previous["rules"] != current["rules"] {
        Some("As decisões da área ou seu compartilhamento mudaram.")
    } else if previous != current {
        Some("O pedido foi revisado.")
    } else {
        None
    }
}

pub fn review_issue(db: &Connection, pid: i64, t: &Value) -> Result<Option<&'static str>> {
    let Some(proposal) = t["history"]
        .as_array()
        .and_then(|h| h.iter().rev().find(|e| e["action"] == "submit"))
    else {
        return Ok(Some("Proposta indisponível."));
    };
    if let Some(reason) = difference(&proposal["request"], &capture(db, pid, t)?) {
        return Ok(Some(reason));
    }
    let actor = if proposal["actor"] == "GitHub" {
        &t["agent"]
    } else {
        &proposal["actor"]
    };
    if let Some(bot) = actor.as_str().and_then(|s| s.strip_prefix('@'))
        && !bots::can_submit(db, pid, bot, t)?
    {
        return Ok(Some("O bot perdeu a permissão de entrega."));
    }
    Ok(None)
}

// Calculated once per project snapshot, not per connected client.
pub fn stale(db: &Connection, pid: i64) -> Result<Value> {
    let mut issues = json!({});
    let mut q = db.prepare_cached(
        "SELECT payload FROM tasks WHERE pid=? AND (json_extract(payload,'$.status')='review'
         OR (json_extract(payload,'$.status')='working' AND json_extract(payload,'$.agent') LIKE '@%'))",
    )?;
    for raw in q.query_map([pid], |r| r.get::<_, String>(0))? {
        let t: Value =
            serde_json::from_str(&raw?).map_err(|_| Error(500, "Cartão inconsistente."))?;
        let id = t["id"].as_str().unwrap_or_default();
        let issue = if t["status"] == "working" {
            difference(&attempts::assigned(db, pid, id)?, &capture(db, pid, &t)?)
        } else {
            review_issue(db, pid, &t)?
        };
        if let Some(reason) = issue {
            issues[id] = json!(reason);
        }
    }
    Ok(issues)
}

// Accept references only. The client cannot inject text or select a sibling,
// a different channel, the source itself or a message outside the bounded chain.
pub fn context(
    db: &Connection,
    pid: i64,
    t: &Value,
    selection: Option<&[i64]>,
) -> Result<Vec<Value>> {
    let source = t["source"]
        .as_i64()
        .ok_or(Error(400, "Origem indisponível."))?;
    if selection.is_none()
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM bot_replies WHERE message=?)",
            params![source],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Err(Error(
            409,
            "Confira quais mensagens do fio enviar ao planejador.",
        ));
    }
    let ids = selection.unwrap_or_default();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let thread = board::conversation(db, pid, 0, source)?;
    let selected: Vec<_> = thread["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            m["id"]
                .as_i64()
                .is_some_and(|id| id != source && ids.contains(&id))
        })
        .map(|m| json!({"id":m["id"],"text":m["text"]}))
        .collect();
    if ids.len() != selected.len() {
        return Err(Error(400, "Selecione mensagens anteriores deste fio."));
    }
    Ok(selected)
}
