use super::*;

pub(super) fn list(board: bool) -> &'static [Value] {
    use std::sync::LazyLock;
    static CHAT: LazyLock<Vec<Value>> = LazyLock::new(|| schemas(false));
    static BOARD: LazyLock<Vec<Value>> = LazyLock::new(|| schemas(true));
    if board { &BOARD } else { &CHAT }
}
fn schemas(board: bool) -> Vec<Value> {
    let text = json!({"type":"string","minLength":1,"maxLength":800});
    let mid = json!({"type":"integer","minimum":1});
    let id = json!({"type":"string","pattern":"^MAR-[0-9]+$"});
    let target =
        json!({"type":"string","description":"Identificador do bot com acesso ao quadro, sem @."});
    let mut tools = vec![];
    let mut add = |name: &str, desc: &str, mut props: Value, required: &[&str], write: bool| {
        let mut required = required.to_vec();
        if write {
            props["requestId"] = json!({"type":"string","minLength":1,"maxLength":96,"description":"Identificador único da ação. Reutilize apenas para repetir a mesma chamada."});
            required.push("requestId");
        }
        tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false},
            "annotations":{"readOnlyHint":!write && name!="maracuja_members","idempotentHint":true,"destructiveHint":false,"openWorldHint":false}}));
    };
    add(
        "maracuja_wakeup",
        "Pacote único de despertar (1 chamada): sua identidade, projeto, perfil estável, canais, menções pendentes já com contexto do fio e (opcionalmente) tarefas abertas. Prefira esta ferramenta ao iniciar um turno para economizar rodadas.",
        json!({
            "message":mid,
            "after": mid,
            "limit": {"type":"integer","minimum":1,"maximum":30,"description":"Máximo de menções retornadas (padrão 10)."},
            "contextLimit": {"type":"integer","minimum":1,"maximum":11,"description":"Máximo de mensagens anteriores incluídas no fio de cada menção (padrão 6)."},
            "includeTasks": {"type":"boolean","description":"Inclui tarefas abertas do quadro (somente para bots com acesso ao quadro)."}
        }),
        &[],
        false,
    );
    add(
        "maracuja_members",
        "Sua identidade, os bots ativos e os canais do projeto. O primeiro canal é o padrão.",
        json!({"confirmWebhook":{"type":"string","maxLength":64,"description":"Somente no evento de teste do OpenBot, devolva data.challenge. Omita em consultas normais."}}),
        &[],
        false,
    );
    add(
        "maracuja_channel",
        "Últimas 30 mensagens do canal, ou as 30 seguintes a after. Consulte os IDs em maracuja_members.",
        json!({"after":mid,"channelId":mid}),
        &[],
        false,
    );
    add(
        "maracuja_context",
        "Leia a mensagem e até 11 anteriores do mesmo fio. Se a primeira ainda tiver replyTo, consulte esse ID para continuar.",
        json!({"message":mid}),
        &["message"],
        false,
    );
    add(
        "maracuja_inbox",
        "Até 30 menções pendentes após o ID after. Para continuar, passe nextAfter como after. Responda com replyTo ou confirme com maracuja_ack.",
        json!({"after":mid}),
        &[],
        false,
    );
    add(
        "maracuja_ack",
        "Confirme uma menção da sua caixa sem publicar resposta.",
        json!({"message":mid}),
        &["message"],
        true,
    );
    add(
        "maracuja_memory_read",
        "Lê sua memória persistente salva neste projeto (todas as entradas ou uma chave específica).",
        json!({"key":{"type":"string","minLength":1,"maxLength":48,"description":"Opcional: chave específica para ler."}}),
        &[],
        false,
    );
    add(
        "maracuja_memory_write",
        "Salva ou atualiza uma anotação na sua memória persistente neste projeto (passe value vazio para apagar a chave).",
        json!({
            "key":{"type":"string","minLength":1,"maxLength":48,"description":"Chave curta (ex: preferencias, arquitetura, decisoes)."},
            "value":{"type":"string","minLength":0,"maxLength":1000,"description":"Conteúdo para lembrar entre sessões. Vazio remove a chave."}
        }),
        &["key", "value"],
        true,
    );
    add(
        "maracuja_send",
        "Publique no canal. Use @nome para mencionar e replyTo para responder. Para planejar, envie questions em resposta a uma pessoa. Ela recebe um formulário e as respostas voltam no mesmo fio, visíveis no canal. Para uma lista compartilhada use checklist. Não combine os dois. Nunca solicite segredos.",
        json!({"text":text,"replyTo":mid,"channelId":mid,
            "checklist":{"type":"array","minItems":1,"maxItems":16,"items":{"type":"string","minLength":1,"maxLength":100}},
            "questions":{"type":"array","minItems":1,"maxItems":5,
                "items":{"type":"object","additionalProperties":false,"required":["label","type"],"properties":{
                    "label":{"type":"string","minLength":1,"maxLength":80},
                    "type":{"type":"string","enum":["yesno","select","checks","multi","text"]},
                    "options":{"type":"array","minItems":2,"maxItems":8,"description":"Somente para select (uma opção), checks (caixas) ou multi (lista suspensa).","items":{"type":"string","minLength":1,"maxLength":48}}
                }}
            }
        }),
        &["text"],
        true,
    );
    if board {
        add(
            "maracuja_tasks",
            "Consulte uma tarefa pelo ID ou as últimas 40, com responsável e versão.",
            json!({"id":id}),
            &[],
            false,
        );
        add(
            "maracuja_create",
            "Crie uma tarefa visível à equipe e opcionalmente atribua a um bot.",
            json!({"title":text,"to":target}),
            &["title"],
            true,
        );
        add(
            "maracuja_edit",
            "Edite o texto e/ou a categoria de uma tarefa existente do projeto.",
            json!({
                "id": id,
                "version": {"type":"integer","minimum":0},
                "title": text,
                "tag": {"type":"string","maxLength":24,"enum":["Engenharia","Produto","Design","Pesquisa"]}
            }),
            &["id", "version"],
            true,
        );
        for (name, desc, field, json) in [
            (
                "maracuja_delegate",
                "Delegue uma tarefa sua ou em A fazer a outro bot.",
                "to",
                target,
            ),
            (
                "maracuja_submit",
                "Entregue o resultado para revisão humana. Para comparar provas, informe sha completo e test com o nome exato da etapa do GitHub Actions.",
                "text",
                text,
            ),
        ] {
            let mut props = json!({"id":id,"version":{"type":"integer","minimum":0},(field):json});
            if name == "maracuja_submit" {
                props["model"] = json!({"type":"string","maxLength":80,"description":"Modelo utilizado, se conhecido."});
                props["costUsd"] = json!({"type":"number","minimum":0,"description":"Custo informado pelo provedor em USD nesta tentativa. Omita se desconhecido."});
                props["checks"] = json!({
                    "type":"array","minItems":1,"maxItems":8,
                    "description":"Relate a prova de cada critério. Omita evidence quando ainda faltar prova.",
                    "items":{"type":"object","additionalProperties":false,"required":["criterion"],
                        "properties":{"criterion":{"type":"string","minLength":1,"maxLength":160},
                                      "evidence":{"type":"string","minLength":1,"maxLength":320}}}
                });
                props["sha"] = json!({"type":"string","maxLength":64});
                props["test"] = json!({"type":"string","maxLength":240});
            }
            add(name, desc, props, &["id", "version", field], true);
        }
    }
    tools
}
fn messages(
    db: &Connection,
    bot: &Bot,
    inbox: bool,
    after: Option<i64>,
    requested: Option<i64>,
) -> Result<(Value, bool)> {
    let channel = if inbox {
        None
    } else {
        Some(channels::destination(db, bot.pid, requested, None)?)
    };
    let direction = if inbox || after.is_some() {
        "ASC"
    } else {
        "DESC"
    };
    let filter = if inbox {
        "m.id IN (SELECT message FROM bot_inbox WHERE handle=?3 AND pending=1)"
    } else {
        "m.channel_id=?3"
    };
    let selector = if let Some(id) = channel {
        rusqlite::types::Value::Integer(id)
    } else {
        rusqlite::types::Value::Text(bot.handle.clone())
    };
    let mut q = db.prepare_cached(&format!(
        "SELECT m.id,m.author,m.bot,m.text,m.created,m.related,r.parent,c.id,c.name
        FROM messages m JOIN channels c ON c.id=m.channel_id AND c.pid=m.pid AND c.archived=0
        LEFT JOIN bot_replies r ON r.message=m.id
        WHERE m.pid=?1 AND m.id>?2 AND {filter}
        ORDER BY m.id {direction} LIMIT 30"
    ))?;
    let mut rows=q.query_map(params![bot.pid,after.unwrap_or(0).max(bot.since),selector],|r|Ok(json!({
        "id":r.get::<_,i64>(0)?,"author":r.get::<_,String>(1)?,"bot":r.get::<_,bool>(2)?,"text":r.get::<_,String>(3)?,
        "created":r.get::<_,u64>(4)?,"task":r.get::<_,Option<String>>(5)?,"replyTo":r.get::<_,Option<i64>>(6)?,
        "channelId":r.get::<_,i64>(7)?,"channel":r.get::<_,String>(8)?
    })))?.collect::<rusqlite::Result<Vec<_>>>()?;
    chat::enrich(db, &mut rows)?;
    if direction == "DESC" {
        rows.reverse()
    }
    if let Some(id) = channel {
        return Ok((
            json!({"channel":channels::name(db,bot.pid,id)?,"channelId":id,"messages":rows}),
            false,
        ));
    }
    // Only record mentions included in this page. Fetching never acknowledges them.
    let mut fetched = false;
    let mut mark = db.prepare_cached(
        "UPDATE bot_inbox SET fetched=? WHERE handle=? AND message=? AND fetched IS NULL",
    )?;
    for row in &rows {
        fetched |= mark.execute(params![now(), bot.handle, row["id"].as_i64()])? > 0;
    }
    let mut page = json!({"messages": rows});
    if rows.len() == 30 {
        page["nextAfter"] = rows[29]["id"].clone();
    }
    Ok((page, fetched))
}
fn tasks(db: &Connection, bot: &Bot, id: Option<&str>) -> Result<Value> {
    let mut q = db.prepare(
        "SELECT payload FROM tasks WHERE pid=?2 AND source>?3 AND (?1 IS NULL OR id=?1) ORDER BY rowid DESC LIMIT 40",
    )?;
    let mut rows = vec![];
    for raw in q.query_map(params![id, bot.pid, bot.since], |r| r.get::<_, String>(0))? {
        let t: Value = serde_json::from_str(&raw?).map_err(|_| Error(500, "Tarefa inválida."))?;
        let history = t["history"]
            .as_array()
            .ok_or(Error(500, "Histórico inválido."))?;
        let rules = decisions::for_bot(db, bot.pid, bot.since, &bot.handle, &t)?;
        rows.push(json!({"id":t["id"],"title":t["title"],"tag":t["tag"],"status":t["status"],"owner":t["owner"],
           "area":t["area"],"decisions":rules,"decisionRefs":requests::references(&rules),
           "version":history.len(),"requestRevision":t["requestRevision"].as_u64().unwrap_or(1),"revision":history.iter().rev().find(|h|h["action"]=="revise").map(|h|&h["note"])}));
    }
    Ok(json!({"tasks":rows}))
}
fn wakeup(db: &Connection, bot: &Bot, a: &Value) -> Result<(Value, bool)> {
    let project: String = db.query_row("SELECT name FROM projects WHERE id=?", [bot.pid], |r| {
        r.get(0)
    })?;
    let mut bots_stmt = db.prepare_cached(
        "SELECT handle FROM bots WHERE pid=? AND token IS NOT NULL AND phase='active' ORDER BY handle",
    )?;
    let bots: Vec<String> = bots_stmt
        .query_map([bot.pid], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let channels = channels::list(db, bot.pid)?;

    let saved_profile: Option<(String, String, String, String, String)> = db
        .query_row(
            "SELECT preset,role_desc,rules,tone,harness_cfg FROM bot_profiles WHERE handle=?",
            [&bot.handle],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let saved_ctx = saved_profile
        .as_ref()
        .and_then(|p| serde_json::from_str::<Value>(&p.4).ok())
        .and_then(|v| v["contextLimit"].as_u64())
        .map(|n| n.clamp(1, 11) as usize);

    let limit = a["limit"].as_u64().unwrap_or(10).clamp(1, 30) as usize;
    let ctx_limit = a["contextLimit"]
        .as_u64()
        .map(|n| n.clamp(1, 11) as usize)
        .or(saved_ctx)
        .unwrap_or(6);
    let after = a["after"].as_i64().unwrap_or(0).max(bot.since);

    let pending_count: i64 = db.query_row(
        "SELECT count(*)
         FROM bot_inbox i
         JOIN messages m ON m.id=i.message AND m.pid=?1
         JOIN channels c ON c.id=m.channel_id AND c.pid=?1 AND c.archived=0
         WHERE i.handle=?2 AND i.pending=1 AND i.message>?3 AND (?4 IS NULL OR i.message=?4)",
        params![bot.pid, bot.handle, after, a["message"].as_i64()],
        |r| r.get(0),
    )?;

    let mut q = db.prepare_cached(
        "SELECT m.id,m.author,m.bot,m.text,m.created,m.related,r.parent,c.id,c.name
         FROM messages m JOIN channels c ON c.id=m.channel_id AND c.pid=m.pid AND c.archived=0
         LEFT JOIN bot_replies r ON r.message=m.id
         WHERE m.pid=?1 AND m.id>?2 AND m.id IN (SELECT message FROM bot_inbox WHERE handle=?3 AND pending=1)
         AND (?5 IS NULL OR m.id=?5) ORDER BY m.id ASC LIMIT ?4",
    )?;
    let mut mentions = Vec::new();
    let mut fetched = false;
    let mut mark = db.prepare_cached(
        "UPDATE bot_inbox SET fetched=? WHERE handle=? AND message=? AND fetched IS NULL",
    )?;
    let rows = q
        .query_map(
            params![
                bot.pid,
                after,
                bot.handle,
                limit as i64,
                a["message"].as_i64()
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, u64>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    for (mid, author, is_bot, text, created, task, reply_to, ch_id, ch_name) in rows {
        fetched |= mark.execute(params![now(), bot.handle, mid])? > 0;
        let context: Vec<Value> = if let Some(parent) = reply_to {
            board::conversation(db, bot.pid, bot.since, parent)
                .ok()
                .and_then(|v| v["messages"].as_array().cloned())
                .map(|mut list| {
                    if list.len() > ctx_limit {
                        let start = list.len() - ctx_limit;
                        list.drain(0..start);
                    }
                    list
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let assignment = if task.is_some() {
            decisions::assignment(db, bot.pid, bot.since, bot.board, mid, &bot.handle)?
        } else {
            Value::Null
        };
        mentions.push(json!({
            "taskTitle":assignment["title"],"area":assignment["area"],"decisions":assignment["decisions"],
            "id": mid,
            "channelId": ch_id,
            "channel": ch_name,
            "author": author,
            "bot": is_bot,
            "text": text,
            "created": created,
            "task": task,
            "replyTo": reply_to,
            "context": context
        }));
    }

    chat::enrich(db, &mut mentions)?;

    // Mark identity checked on wakeup too (replaces mandatory maracuja_members check)
    db.execute(
        "INSERT INTO bot_identity_checks(handle,checked) VALUES(?,?)
         ON CONFLICT(handle) DO UPDATE SET checked=excluded.checked",
        params![bot.handle, now()],
    )?;

    let memory = models::read_memory(db, &bot.handle, None)?;
    let mut out = json!({
        "you": bot.handle,
        "project": project,
        "channels": channels,
        "bots": bots,
        "pendingCount": pending_count,
        "mentions": mentions,
        "memory": memory
    });
    if let Some((preset, role, rules, tone, _)) = saved_profile
        && (!role.is_empty() || !rules.is_empty() || !tone.is_empty())
    {
        out["profile"] = json!({
            "preset": preset,
            "role": role,
            "rules": rules,
            "tone": tone
        });
    }
    if bot.board && a["includeTasks"].as_bool().unwrap_or(false) {
        let mut tq = db.prepare(
            "SELECT payload FROM tasks WHERE pid=?1 AND source>?2 AND json_extract(payload,'$.status')!='done' ORDER BY rowid DESC LIMIT 25",
        )?;
        let mut open_tasks = Vec::new();
        for raw in tq.query_map(params![bot.pid, bot.since], |r| r.get::<_, String>(0))? {
            let t: Value =
                serde_json::from_str(&raw?).map_err(|_| Error(500, "Tarefa inválida."))?;
            let hist_len = t["history"].as_array().map(|h| h.len()).unwrap_or(0);
            open_tasks.push(json!({
                "id": t["id"],
                "title": t["title"],
                "tag": t["tag"],
                "status": t["status"],
                "owner": t["owner"],
                "area": t["area"],
                "version": hist_len
            }));
        }
        out["tasks"] = json!(open_tasks);
    }
    Ok((out, fetched))
}

fn validate(schema: &Value, args: &Value) -> Result<()> {
    let invalid = || Error(400, "Confira os campos exigidos pela ferramenta.");
    let obj = args.as_object().ok_or_else(invalid)?;
    for key in schema["required"].as_array().unwrap() {
        if !obj.contains_key(key.as_str().unwrap()) {
            return Err(invalid());
        }
    }
    for (k, v) in obj {
        let spec = &schema["properties"][k];
        match spec["type"].as_str() {
            Some("string") => {
                let s = v.as_str().ok_or_else(invalid)?;
                let min_len = spec["minLength"].as_u64().unwrap_or(1) as usize;
                if (min_len > 0 && s.trim().is_empty())
                    || s.chars().count() > spec["maxLength"].as_u64().unwrap_or(96) as usize
                {
                    return Err(invalid());
                }
            }
            Some("array") => {
                let items = v.as_array().ok_or_else(invalid)?;
                let len = items.len() as u64;
                if len < spec["minItems"].as_u64().unwrap_or(0)
                    || len > spec["maxItems"].as_u64().unwrap_or(0)
                {
                    return Err(invalid());
                }
                for item in items {
                    if spec["items"]["type"] == "string" {
                        let s = item.as_str().ok_or_else(invalid)?;
                        if s.trim().is_empty()
                            || s.chars().count()
                                > spec["items"]["maxLength"].as_u64().unwrap_or(96) as usize
                        {
                            return Err(invalid());
                        }
                    } else {
                        validate(&spec["items"], item)?;
                    }
                }
            }
            Some("integer")
                if v.as_i64().is_some_and(|n| {
                    n >= spec["minimum"].as_i64().unwrap_or(0)
                        && spec["maximum"].as_i64().is_none_or(|m| n <= m)
                }) => {}
            Some("number")
                if v.as_f64()
                    .is_some_and(|n| n >= spec["minimum"].as_f64().unwrap_or(0.0)) => {}
            Some("boolean") if v.is_boolean() => {}
            _ => return Err(invalid()),
        }
    }
    Ok(())
}
pub(super) fn call(db: &Connection, bot: &Bot, name: &str, a: &Value) -> Result<(Value, bool)> {
    if !bot.abilities.allows(name)
        || (name == "maracuja_create" && a.get("to").is_some() && !bot.abilities.delegate)
    {
        return Err(Error(403, "Ação não autorizada para este bot."));
    }
    let tool = list(bot.board)
        .iter()
        .find(|t| t["name"] == name)
        .ok_or(Error(403, "Ferramenta indisponível para este bot."))?;
    validate(&tool["inputSchema"], a)?;
    match name {
        "maracuja_wakeup" => return wakeup(db, bot, a),
        "maracuja_members" => return webhook::members(db, bot, a),
        "maracuja_context" => {
            return Ok((
                board::conversation(db, bot.pid, bot.since, a["message"].as_i64().unwrap())?,
                false,
            ));
        }
        "maracuja_channel" | "maracuja_inbox" => {
            return messages(
                db,
                bot,
                name == "maracuja_inbox",
                a["after"].as_i64(),
                a["channelId"].as_i64(),
            );
        }
        "maracuja_memory_read" => {
            return Ok((
                json!({"entries": models::read_memory(db, &bot.handle, a["key"].as_str())?}),
                false,
            ));
        }
        "maracuja_tasks" => return Ok((tasks(db, bot, a["id"].as_str())?, false)),
        _ => (),
    }
    let rid = a["requestId"]
        .as_str()
        .ok_or(Error(400, "Falta requestId."))?;
    let fingerprint = auth::digest(&json!([name, a]).to_string());
    let key = &bot.handle;
    if let Some((hash, raw)) = db
        .query_row(
            "SELECT fingerprint,result FROM bot_requests WHERE handle=? AND rid=?",
            params![key, rid],
            |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    {
        if hash != fingerprint {
            return Err(Error(409, "requestId já usado para outra ação."));
        }
        return Ok((
            serde_json::from_str(&raw).map_err(|_| Error(500, "Recibo inválido."))?,
            false,
        ));
    }
    if db.query_row(
        "SELECT count(*) FROM bot_requests WHERE handle=? AND created>?",
        params![key, now() - 60000],
        |r| r.get::<_, usize>(0),
    )? >= 30
    {
        return Err(Error(429, "Limite de 30 ações por minuto."));
    }
    let result = write(db, bot, name, a)?;
    db.execute(
        "INSERT INTO bot_requests VALUES(?,?,?,?,?)",
        params![key, rid, fingerprint, result.to_string(), now()],
    )?;
    Ok((result, true))
}
fn write(db: &Connection, bot: &Bot, name: &str, a: &Value) -> Result<Value> {
    let key = &bot.handle;
    let pid = bot.pid;
    let actor = format!("@{key}");
    let field = |f: &str| a[f].as_str().unwrap_or("").trim();
    let ack = |mid: i64| {
        db.execute(
            "UPDATE bot_inbox SET pending=0,wake=0 WHERE handle=? AND message=?",
            params![key, mid],
        )
    };
    if name == "maracuja_ack" {
        if ack(a["message"].as_i64().unwrap())? == 0 {
            return Err(Error(404, "Menção indisponível."));
        }
        return Ok(json!({"confirmed":true}));
    }
    if name == "maracuja_memory_write" {
        let k = a["key"].as_str().unwrap_or("");
        let v = a["value"].as_str().unwrap_or("");
        return models::write_memory(db, key, k, v);
    }
    if name == "maracuja_send" {
        let text = field("text");
        let parent = a["replyTo"].as_i64();
        if parent.is_some_and(|id| id <= bot.since) {
            return Err(Error(404, "Mensagem indisponível."));
        }
        let channel = channels::destination(db, pid, a["channelId"].as_i64(), parent)?;
        let mid = board::post_in(db, pid, channel, &actor, text, true, None)?;
        if let Some(id) = parent {
            board::link_reply(db, mid, id)?;
            ack(id)?;
        }
        chat::bot_part(db, mid, parent, a)?;
        address(db, mid, text, Some(key), false)?;
        return Ok(json!({"message":mid}));
    }
    let new = name == "maracuja_create";
    let mut t = if new {
        let source = post(db, pid, &actor, field("title"), true, None)?;
        board::create_for(db, pid, source, "Produto", &actor, true)?
    } else {
        let mut t = board::load(db, pid, field("id"))?;
        if t["source"].as_i64().unwrap_or(0) <= bot.since {
            return Err(Error(404, "Tarefa inexistente."));
        }
        if Some(history(&mut t)?.len() as u64) != a["version"].as_u64() {
            return Err(Error(409, "Consulte a versão atual da tarefa."));
        }
        if name == "maracuja_edit" {
            if t["status"] == "running" {
                return Err(Error(409, "Aguarde a execução em andamento terminar."));
            }
            let next_title = a["title"].as_str().map(|s| s.trim().to_owned());
            let next_tag = match a["tag"].as_str().map(str::trim) {
                Some(tag) => {
                    if !["Engenharia", "Produto", "Design", "Pesquisa"].contains(&tag) {
                        return Err(Error(400, "Categoria inválida."));
                    }
                    Some(tag.to_owned())
                }
                None => None,
            };
            if next_title.is_none() && next_tag.is_none() {
                return Err(Error(400, "Informe title ou tag para editar a tarefa."));
            }
            if requests::edit(&mut t, &actor, next_title, next_tag, None)? {
                save(db, &t)?;
            }
            return Ok(json!({
                "id": t["id"],
                "title": t["title"],
                "tag": t["tag"],
                "status": t["status"],
                "version": history(&mut t)?.len()
            }));
        }
        let mine = t["status"] == "working" && t["agent"] == actor;
        if !(mine || (name == "maracuja_delegate" && t["status"] == "queued")) {
            return Err(Error(403, "Tarefa atribuída a outro membro ou encerrada."));
        }
        t
    };
    let mut request = Value::Null;
    let (action, note) = if name == "maracuja_submit" {
        request = attempts::assigned(db, pid, field("id"))?;
        if requests::difference(&request, &requests::capture(db, pid, &t)?).is_some() {
            return Err(Error(
                409,
                "O pedido mudou. Devolva a tarefa para uma nova atribuição.",
            ));
        }
        let model = a["model"].as_str();
        if model.is_some_and(|s| s.chars().any(char::is_control)) {
            return Err(Error(400, "Confira o modelo da entrega."));
        }
        attempts::finish(
            db,
            pid,
            field("id"),
            "submitted",
            model.map(str::trim),
            a["costUsd"].as_f64(),
        )?;
        t["status"] = json!("review");
        post(
            db,
            pid,
            &actor,
            "Entrega disponível para revisão.",
            true,
            t["id"].as_str(),
        )?;
        ("submit", field("text"))
    } else if let Some(target) = a["to"].as_str() {
        assign(db, pid, &mut t, &actor, target, false)?;
        ("delegate", target)
    } else {
        ("create", "")
    };
    let mut entry = json!({"actor":actor,"action":action,"note":note,"created":now()});
    if action == "submit" {
        entry["request"] = request;
        if let Some(checks) = a.get("checks") {
            entry["checks"] = checks.clone();
        }
    }
    if action == "submit" && (a.get("sha").is_some() || a.get("test").is_some()) {
        if !github::sha(field("sha")) || field("test").is_empty() {
            return Err(Error(
                400,
                "Informe o SHA completo e o nome da etapa de teste.",
            ));
        }
        entry["sha"] = json!(field("sha").to_ascii_lowercase());
        entry["test"] = json!(field("test"));
    }
    history(&mut t)?.push(entry);
    save(db, &t)?;
    Ok(json!({"id":t["id"],"status":t["status"],"version":history(&mut t)?.len()}))
}
