// Keep provider details out of the shared board snapshot and agent prompts.
// A row is one assignment. Handoffs, retries and failed plans remain distinct.
use super::*;
use axum::extract::Query;
use rusqlite::{OptionalExtension, params};

pub fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS task_attempts(
            id INTEGER PRIMARY KEY, pid INTEGER NOT NULL REFERENCES projects(id),
            task TEXT NOT NULL REFERENCES tasks(id), number INTEGER NOT NULL,
            tag TEXT NOT NULL, area TEXT, agent TEXT NOT NULL, model TEXT,
            shared INTEGER NOT NULL, started INTEGER NOT NULL, elapsed_ms INTEGER,
            adjustments INTEGER NOT NULL, result TEXT NOT NULL, cost_usd REAL,
            reported INTEGER NOT NULL DEFAULT 0, UNIQUE(pid,task,number));
         CREATE INDEX IF NOT EXISTS attempts_project ON task_attempts(pid,id);
         CREATE TABLE IF NOT EXISTS attempt_contexts(
            attempt INTEGER NOT NULL REFERENCES task_attempts(id) ON DELETE CASCADE,
            revision INTEGER NOT NULL, refs TEXT NOT NULL, prepared INTEGER NOT NULL,
            UNIQUE(attempt,revision,refs));",
    )?;
    for col in ["request", "closed_by"] {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('task_attempts') WHERE name=?)",
            [col],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute(
                &format!("ALTER TABLE task_attempts ADD COLUMN {col} TEXT"),
                [],
            )?;
        }
    }
    // Older versions left the assignment open on manual completion. Use the
    // recorded event time, never startup time, even after a later title edit.
    db.execute_batch(
        "UPDATE task_attempts AS a SET result='manual',
             closed_by=json_extract(e.value,'$.actor'),
             elapsed_ms=max(0,json_extract(e.value,'$.created')-a.started)
         FROM tasks t, json_each(t.payload,'$.history') e
         WHERE a.pid=t.pid AND a.task=t.id AND a.result='assigned'
           AND json_extract(t.payload,'$.status')='done'
           AND json_extract(e.value,'$.action')='complete'
           AND json_extract(e.value,'$.created')>=a.started;",
    )
}

pub fn assigned(db: &Connection, pid: i64, task: &str) -> Result<Value> {
    let raw: Option<String> = db
        .query_row(
            "SELECT request FROM task_attempts WHERE pid=? AND task=? AND result='assigned'
             ORDER BY number DESC LIMIT 1",
            params![pid, task],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    match raw {
        Some(s) => serde_json::from_str(&s).map_err(|_| Error(500, "Revisão inválida.")),
        None => Ok(Value::Null),
    }
}

// Record the distinct versions prepared for the assignee, including an
// empty selection when sharing is paused. This is not a read receipt.
pub fn prepared(db: &Connection, pid: i64, t: &Value, agent: &str, rules: &[Value]) -> Result<()> {
    if t["agent"] != agent || !matches!(t["status"].as_str(), Some("running" | "working")) {
        return Ok(());
    }
    db.prepare_cached(
        "INSERT OR IGNORE INTO attempt_contexts(attempt,revision,refs,prepared)
         SELECT id,?4,?5,?6 FROM task_attempts
         WHERE pid=?1 AND task=?2 AND agent=?3 AND result='assigned'",
    )?
    .execute(params![
        pid,
        t["id"].as_str(),
        agent,
        t["requestRevision"].as_u64().unwrap_or(1),
        requests::references(rules).to_string(),
        board::now()
    ])?;
    Ok(())
}

pub fn complete(db: &Connection, pid: i64, task: &str, actor: &str) -> Result<()> {
    db.execute(
        "UPDATE task_attempts SET result='manual',closed_by=?3,elapsed_ms=max(0,?4-started)
                WHERE pid=?1 AND task=?2 AND result='assigned'",
        params![pid, task, actor, board::now()],
    )?;
    Ok(())
}

pub fn start(db: &Connection, pid: i64, t: &Value, plan_model: Option<&str>) -> Result<()> {
    let agent = t["agent"].as_str().ok_or(Error(500, "Falta o agente."))?;
    let task = t["id"].as_str().ok_or(Error(500, "Falta a tarefa."))?;
    let model = if let Some(handle) = agent.strip_prefix('@') {
        db.query_row(
            "SELECT model FROM bot_models WHERE handle=?1 AND enabled=1
             UNION ALL SELECT model FROM bot_cli_runtimes WHERE handle=?1 AND enabled=1 AND signed_in=1
             UNION ALL SELECT model FROM bot_t3_routes WHERE handle=?1 AND enabled=1
             UNION ALL SELECT json_extract(harness_cfg,'$.model') FROM bot_profiles
                WHERE handle=?1 AND json_valid(harness_cfg) AND json_type(harness_cfg,'$.model')='text'
             LIMIT 1",
            [handle], |row| row.get::<_, String>(0)
        ).optional()?
    } else {
        plan_model.map(str::to_owned)
    };
    let adjustments = t["history"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["action"] == "revise")
        .count();
    let now = board::now();
    db.execute(
        "UPDATE task_attempts SET result='handedOff',elapsed_ms=max(0,?3-started)
         WHERE pid=?1 AND task=?2 AND result='assigned'",
        params![pid, task, now],
    )?;
    db.execute(
        "INSERT INTO task_attempts(pid,task,number,tag,area,agent,model,shared,started,adjustments,result,request)
         SELECT ?1,?2,coalesce(max(number),0)+1,?3,?4,?5,nullif(?6,''),
            NOT EXISTS(SELECT 1 FROM decision_pauses WHERE pid=?1),?7,?8,'assigned',?9
         FROM task_attempts WHERE pid=?1 AND task=?2",
        params![
            pid, task, t["tag"].as_str().unwrap_or_default(), t["area"].as_str(),
            agent, model, now, adjustments, requests::capture(db, pid, t)?.to_string()
        ],
    )?;
    Ok(())
}

pub fn finish(
    db: &Connection,
    pid: i64,
    task: &str,
    result: &str,
    model: Option<&str>,
    cost: Option<f64>,
) -> Result<()> {
    // Pre-upgrade tasks do not have a measured start. Never invent an elapsed time.
    db.execute(
        "UPDATE task_attempts SET result=?3,elapsed_ms=max(0,?4-started),
            model=coalesce(?5,model),reported=(?5 IS NOT NULL),cost_usd=?6
         WHERE pid=?1 AND task=?2 AND result='assigned'",
        params![pid, task, result, board::now(), model, cost],
    )?;
    Ok(())
}

pub fn review(db: &Connection, pid: i64, task: &str, accepted: bool) -> Result<()> {
    db.execute(
        "UPDATE task_attempts SET result=?3 WHERE pid=?1 AND task=?2 AND result='submitted'",
        params![pid, task, if accepted { "accepted" } else { "revised" }],
    )?;
    Ok(())
}

#[derive(serde::Deserialize)]
pub struct Page {
    before: Option<i64>,
}

pub async fn list(
    State(app): State<App>,
    h: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Value>> {
    app.sql(move |db|{
        let user = auth::user(db,&h)?;
        if !user.admin {
            return Err(Error(403, "Somente o administrador pode consultar as tentativas."));
        }
        let mut q = db.prepare_cached(
            "SELECT id,task,number,tag,area,agent,model,shared,started,elapsed_ms,adjustments,result,cost_usd,reported,
                    CASE WHEN request IS NOT NULL THEN
                        json_object('revision',json_extract(request,'$.revision'),'rules',json_extract(request,'$.rules'))
                    END,closed_by,
                    (SELECT json_group_array(json_object('revision',c.revision,'rules',json(c.refs),'at',c.prepared) ORDER BY c.rowid)
                     FROM attempt_contexts c WHERE c.attempt=a.id)
             FROM task_attempts a WHERE pid=?1 AND id<?2 ORDER BY id DESC LIMIT 51"
        )?;
        let mut rows = q.query_map(params![user.pid,page.before.unwrap_or(i64::MAX)], |r|{
            Ok(json!({
                "id":r.get::<_,i64>(0)?, "task":r.get::<_,String>(1)?, "number":r.get::<_,i64>(2)?,
                "tag":r.get::<_,String>(3)?, "area":r.get::<_,Option<String>>(4)?, "agent":r.get::<_,String>(5)?,
                "model":r.get::<_,Option<String>>(6)?, "sharingAtStart":r.get::<_,bool>(7)?, "started":r.get::<_,i64>(8)?,
                "elapsedMs":r.get::<_,Option<i64>>(9)?, "adjustments":r.get::<_,i64>(10)?, "result":r.get::<_,String>(11)?,
                "costUsd":r.get::<_,Option<f64>>(12)?, "modelReported":r.get::<_,bool>(13)?,
                "request":r.get::<_,Option<String>>(14)?.and_then(|s|serde_json::from_str::<Value>(&s).ok()),
                "closedBy":r.get::<_,Option<String>>(15)?,
                "contexts":serde_json::from_str::<Value>(&r.get::<_,String>(16)?).unwrap_or_default()
            }))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let more = rows.len()>50;
        rows.truncate(50);
        let next = rows.last().filter(|_| more).map(|row|row["id"].clone());
        Ok(Json(json!({"items":rows,"nextBefore":next})))
    }).await
}
