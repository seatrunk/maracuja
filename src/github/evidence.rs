// Only data authenticated by the repository hook can supply a step result.
// A bot submission is just a reference (full commit + exact step title).
use super::*;
use rusqlite::params;

pub(super) fn init(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("
      CREATE TABLE IF NOT EXISTS review_heads(
        repo INTEGER NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
        number INTEGER NOT NULL, sha TEXT NOT NULL, previous TEXT, updated TEXT NOT NULL,
        PRIMARY KEY(repo,number));
      CREATE TABLE IF NOT EXISTS review_jobs(
        repo INTEGER NOT NULL,number INTEGER NOT NULL,sha TEXT NOT NULL,
        workflow TEXT NOT NULL, job TEXT NOT NULL, run INTEGER NOT NULL,
        job_id INTEGER NOT NULL, attempt INTEGER NOT NULL, status TEXT NOT NULL, steps TEXT NOT NULL,
        PRIMARY KEY(repo,number,sha,workflow,job),
        FOREIGN KEY(repo,number) REFERENCES review_heads(repo,number) ON DELETE CASCADE);
      CREATE INDEX IF NOT EXISTS review_commit ON review_heads(repo,sha);")
}

pub(super) fn imported(db: &Connection, repo: i64, n: i64, sha: &str) -> Result<()> {
    if protocol::sha(sha) {
        db.execute(
            "INSERT OR IGNORE INTO review_heads(repo,number,sha,updated) VALUES(?,?,?,'')",
            params![repo, n, sha.to_ascii_lowercase()],
        )?;
    }
    Ok(())
}

pub(super) fn observe(db: &Connection, repo: i64, data: &Value) -> Result<bool> {
    let pr = &data["pull_request"];
    let head = text(&pr["head"], "sha").to_ascii_lowercase();
    if let Some(number) = pr["number"].as_i64().filter(|_| protocol::sha(&head)) {
        let updated = text(pr, "updated_at");
        let before = text(data, "before").to_ascii_lowercase();
        if updated.is_empty() || updated.len() > 40 {
            return Ok(false);
        }
        let changed=db.execute(
            "INSERT INTO review_heads(repo,number,sha,updated)
             SELECT ?1,?2,?3,?4 WHERE EXISTS(SELECT 1 FROM linked_cards WHERE repo=?1 AND kind='pulls' AND number=?2)
             ON CONFLICT(repo,number) DO UPDATE SET
               previous=CASE WHEN sha!=excluded.sha THEN sha ELSE previous END,sha=excluded.sha,updated=excluded.updated
             WHERE (excluded.updated>updated OR (excluded.updated=updated AND ?5=sha AND ?5!=excluded.sha))
               AND (updated!='' OR ?5='' OR ?5=sha OR excluded.sha=sha)",
            params![repo,number,head,updated,before])?>0;
        if changed {
            db.execute("DELETE FROM review_jobs WHERE repo=?1 AND number=?2 AND sha NOT IN
              (SELECT sha FROM review_heads WHERE repo=?1 AND number=?2 UNION SELECT coalesce(previous,'') FROM review_heads WHERE repo=?1 AND number=?2)",
              params![repo,number])?;
        }
        return Ok(changed);
    }
    let job = &data["workflow_job"];
    let sha = text(job, "head_sha").to_ascii_lowercase();
    let workflow = text(job, "workflow_name");
    let name = text(job, "name");
    let status = text(job, "status");
    let number = |k: &str| job[k].as_i64().filter(|n| *n > 0);
    let (Some(run), Some(id)) = (number("run_id"), number("id")) else {
        return Ok(false);
    };
    if !protocol::sha(&sha)
        || workflow.is_empty()
        || name.is_empty()
        || workflow.len() > 240
        || name.len() > 240
        || !matches!(status, "queued" | "in_progress" | "completed")
    {
        return Ok(false);
    }
    let mut steps = serde_json::Map::new();
    if status == "completed" {
        for step in job["steps"].as_array().into_iter().flatten() {
            let name = text(step, "name");
            let result = text(step, "conclusion");
            if name.is_empty()
                || name.len() > 240
                || step["status"] != "completed"
                || !matches!(result, "success" | "failure")
            {
                continue;
            }
            let Some(n) = step["number"].as_i64().filter(|n| *n > 0) else {
                continue;
            };
            // Repeated step titles in one job are ambiguous.
            if steps.contains_key(name) {
                steps.insert(name.into(), Value::Null);
            } else {
                steps.insert(name.into(), json!({"result":result,"number":n}));
            }
        }
    }
    let n=db.execute(
        "INSERT INTO review_jobs(repo,number,sha,workflow,job,run,job_id,attempt,status,steps)
         SELECT repo,number,sha,?3,?4,?5,?6,?7,?8,?9 FROM review_heads WHERE repo=?1 AND sha=?2
         ON CONFLICT(repo,number,sha,workflow,job) DO UPDATE SET run=excluded.run,job_id=excluded.job_id,
            attempt=excluded.attempt,status=excluded.status,steps=excluded.steps
         WHERE (excluded.run,excluded.attempt,excluded.job_id)>(run,attempt,job_id)
            OR ((excluded.run,excluded.attempt,excluded.job_id)=(run,attempt,job_id)
             AND status!='completed' AND excluded.status='completed')",
        params![repo,sha,workflow,name,run,id,number("run_attempt").unwrap_or(1),status,Value::Object(steps).to_string()])?;
    Ok(n > 0)
}

fn step(repo: &str, sha: &str, run: i64, job: i64, steps: String, test: &str) -> Result<Value> {
    let steps: Value = serde_json::from_str(&steps).map_err(|_| BAD)?;
    let result = &steps[test];
    let Some(number) = result["number"].as_i64() else {
        return Ok(Value::Null);
    };
    Ok(json!({"result":result["result"],"sha":sha,
        "url":format!("https://github.com/{repo}/actions/runs/{run}/job/{job}#step:{number}:1")}))
}

pub(crate) fn for_project(db: &Connection, pid: i64) -> Result<Value> {
    let mut q = db.prepare_cached(
        "SELECT l.task,r.name,h.sha,h.previous,j.workflow,j.job,j.run,j.job_id,j.steps,
                p.run,p.job_id,p.steps,json_extract(s.value,'$.test'),json_extract(s.value,'$.sha')
         FROM linked_cards l JOIN repos r ON l.repo=r.id AND r.hook IS NOT NULL
         JOIN tasks t ON t.id=l.task AND t.pid=r.pid
         JOIN json_each(t.payload,'$.history') s ON s.key=(
             SELECT max(k.key) FROM json_each(t.payload,'$.history') k WHERE json_extract(k.value,'$.action')='submit')
         JOIN review_heads h ON h.repo=l.repo AND h.number=l.number
         LEFT JOIN review_jobs j ON j.repo=h.repo AND j.number=h.number AND j.sha=h.sha
         LEFT JOIN review_jobs p ON p.repo=j.repo AND p.number=j.number AND p.sha=h.previous
              AND p.workflow=j.workflow AND p.job=j.job
         WHERE r.pid=? AND l.kind='pulls' AND json_extract(t.payload,'$.status')='review'
             AND json_extract(s.value,'$.test') IS NOT NULL ORDER BY l.task,j.workflow,j.job",
    )?;
    let mut rows = q.query([pid])?;
    let mut out = json!({});
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let repo: String = row.get(1)?;
        let sha: String = row.get(2)?;
        let Some(test) = row.get::<_, Option<String>>(12)? else {
            continue;
        };
        let expected: Option<String> = row.get(13)?;
        if out[&id].is_null() {
            out[&id] = json!({"head":sha,"repo":repo,"runs":[]});
        }
        if expected.as_deref() != Some(&sha) {
            continue;
        }
        let Some(steps) = row.get::<_, Option<String>>(8)? else {
            continue;
        };
        let current = step(&repo, &sha, row.get(6)?, row.get(7)?, steps, &test)?;
        if current.is_null() {
            continue;
        }
        let previous = if let Some(prev) = row.get::<_, Option<String>>(11)? {
            step(
                &repo,
                &row.get::<_, String>(3)?,
                row.get(9)?,
                row.get(10)?,
                prev,
                &test,
            )?
        } else {
            Value::Null
        };
        out[&id]["runs"].as_array_mut().unwrap().push(json!({
            "current":current,"previous":previous,"workflow":row.get::<_,String>(4)?,"job":row.get::<_,String>(5)?
        }));
    }
    Ok(out)
}
