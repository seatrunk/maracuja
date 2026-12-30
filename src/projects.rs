use super::*;
use rusqlite::{OptionalExtension, params};

// This migration is part of the startup transaction. Never re-grant access on restart.
pub fn init(db: &Connection) -> rusqlite::Result<()> {
    if db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='projects')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    db.execute_batch("
    CREATE TABLE projects(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, revision INTEGER NOT NULL DEFAULT 0);
    INSERT INTO projects SELECT 1,'Maracujá Core',revision FROM meta;
    CREATE TABLE access(pid INTEGER REFERENCES projects(id),uid INTEGER REFERENCES users(id),role TEXT NOT NULL CHECK(role IN ('member','viewer')), proposals INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(pid,uid));
    INSERT INTO access(pid,uid,role) SELECT 1,id,'member' FROM users WHERE admin=0;
    ALTER TABLE invites ADD COLUMN pid INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE invites ADD COLUMN role TEXT NOT NULL DEFAULT 'member';
    ALTER TABLE invites ADD COLUMN proposals INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE messages ADD COLUMN pid INTEGER NOT NULL DEFAULT 1;
    CREATE INDEX project_messages ON messages(pid,id);
    ALTER TABLE tasks ADD COLUMN pid INTEGER NOT NULL DEFAULT 1;
    CREATE INDEX project_tasks ON tasks(pid);
    ALTER TABLE bots ADD COLUMN pid INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE bots ADD COLUMN owner INTEGER REFERENCES users(id);
    ALTER TABLE bots ADD COLUMN since_id INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE bots ADD COLUMN phase TEXT NOT NULL DEFAULT 'active';
    UPDATE bots SET owner=(SELECT id FROM users WHERE admin=1 ORDER BY id LIMIT 1),
        phase=CASE WHEN token IS NULL THEN 'revoked' ELSE 'active' END;
    CREATE INDEX project_bots ON bots(pid,owner);
    CREATE TABLE access_log(id INTEGER PRIMARY KEY,pid INTEGER REFERENCES projects(id),created INTEGER NOT NULL, actor TEXT NOT NULL, action TEXT NOT NULL, subject TEXT NOT NULL);
    CREATE INDEX project_log ON access_log(pid,id);
    ")
}

pub fn log(
    db: &Connection,
    pid: i64,
    actor: &str,
    action: &str,
    subject: &str,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO access_log(pid,created,actor,action,subject) VALUES(?,?,?,?,?)",
        params![pid, board::now(), actor, action, subject],
    )?;
    Ok(())
}
fn rows(db: &Connection, sql: &str, args: impl rusqlite::Params) -> rusqlite::Result<Vec<Value>> {
    db.prepare_cached(sql)?
        .query_map(args, |r| {
            let raw: String = r.get(0)?;
            serde_json::from_str(&raw).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })
        })?
        .collect()
}
pub fn list(db: &Connection, u: &auth::User) -> rusqlite::Result<Vec<Value>> {
    rows(
        db,
        "SELECT json_object('id',id,'name',name) FROM projects WHERE ? OR id IN (SELECT pid FROM access WHERE uid=?) ORDER BY id",
        params![u.admin, u.id],
    )
}
pub fn details(db: &Connection, u: &auth::User) -> rusqlite::Result<Value> {
    let pid = u.pid;
    let requests=rows(db,"SELECT json_object('handle',b.handle,'platform',platform,'owner',u.name,'board',board,'phase',phase,'history',since_id=0,'displayName',n.name)
      FROM bots b JOIN users u ON u.id=b.owner LEFT JOIN bot_display_names n USING(handle)
      WHERE pid=? AND phase IN ('pending','ready','denied') AND (owner=? OR (? AND phase!='denied')) ORDER BY b.rowid",params![pid,u.id,u.admin])?;
    let squads = rows(
        db,
        "SELECT json_object('name',name,'handles',json_group_array(handle)) FROM squads WHERE pid=? GROUP BY name ORDER BY name",
        [pid],
    )?;
    let mut data =
        json!({"squads":squads,"id":pid,"role":u.role,"proposals":u.proposals,"requests":requests});
    data["shareDecisions"] = json!(db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM decision_pauses WHERE pid=?)",
        [pid],
        |row| row.get::<_, bool>(0)
    )?);
    if u.admin {
        data["invitations"]=json!(rows(db,"SELECT json_object('id',e.id,'email',e.recipient,'expires',i.expires,'role',i.role,'proposals',i.proposals)
            FROM email_invites e JOIN invites i USING(token) WHERE e.pid=? AND i.expires>unixepoch() ORDER BY e.id DESC",[pid])?);
        data["directory"]=json!(rows(db,"SELECT json_object('name',u.name,'role',a.role,'proposals',a.proposals)
            FROM users u LEFT JOIN access a ON a.uid=u.id AND a.pid=? WHERE u.admin=0 ORDER BY u.name",[pid])?);
        data["log"] = json!(rows(
            db,
            "SELECT json_object('actor',actor,'action',action,'subject',subject,'created',created)
            FROM access_log WHERE pid=? ORDER BY id DESC LIMIT 200",
            [pid]
        )?);
    }
    Ok(data)
}
#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    role: Option<String>,
    #[serde(default)]
    proposals: bool,
}
impl Grant {
    pub fn checked(&self) -> Result<(&str, bool)> {
        match self.role.as_deref().unwrap_or("member") {
            "member" => Ok(("member", self.proposals)),
            "viewer" if !self.proposals => Ok(("viewer", false)),
            _ => Err(Error(400, "Permissão inválida.")),
        }
    }
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    action: String,
    #[serde(default)]
    name: String,
    enabled: Option<bool>,
    grant: Option<Grant>,
    handles: Option<Vec<String>>,
}
pub async fn manage(
    State(app): State<App>,
    h: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Value>> {
    let limits = app.limits.clone();
    let pid = app
        .sql(move |db| apply_change(db, &h, change, &limits))
        .await?;
    // Other tabs may be viewing a different project. Refresh the list without sending names.
    app.notify(0);
    Ok(Json(json!({"id":pid})))
}
fn apply_change(
    db: &mut Connection,
    h: &HeaderMap,
    change: Change,
    limits: &limits::Limits,
) -> Result<i64> {
    let tx = db.transaction()?;
    let u = auth::user(&tx, h)?;
    if !u.admin {
        return Err(Error(403, "Apenas o administrador gerencia projetos."));
    }
    let name = change.name.trim();
    let mut pid = u.pid;
    if change.enabled.is_some() && change.action != "shareDecisions" {
        return Err(Error(400, "Opção de projeto inválida."));
    }
    match change.action.as_str() {
        "shareDecisions" => {
            let enabled = change
                .enabled
                .ok_or(Error(400, "Confirme a opção de compartilhamento."))?;
            let changed = if enabled {
                tx.execute("DELETE FROM decision_pauses WHERE pid=?", [pid])?
            } else {
                tx.execute(
                    "INSERT OR IGNORE INTO decision_pauses(pid) VALUES(?)",
                    [pid],
                )?
            };
            if changed == 0 {
                return Ok(pid);
            }
            log(
                &tx,
                pid,
                &u.name,
                if enabled {
                    "Retomou o compartilhamento de"
                } else {
                    "Pausou o compartilhamento de"
                },
                "decisões com agentes",
            )?;
        }
        "create" | "rename" => {
            if !(2..=48).contains(&name.chars().count()) || name.chars().any(char::is_control) {
                return Err(Error(400, "Use de 2 a 48 caracteres."));
            }
            if change.action == "create" {
                limits.check_projects(&tx)?;
                if tx.execute("INSERT OR IGNORE INTO projects(name) VALUES(?)", [name])? == 0 {
                    return Err(Error(409, "Nome já utilizado."));
                }
                pid = tx.last_insert_rowid();
                log(&tx, pid, &u.name, "Criou o projeto", name)?;
            } else {
                if tx.execute(
                    "UPDATE OR IGNORE projects SET name=? WHERE id=?",
                    params![name, pid],
                )? == 0
                {
                    return Err(Error(409, "Nome já utilizado."));
                }
                log(&tx, pid, &u.name, "Renomeou o projeto", name)?;
            }
        }
        "squad" => {
            let handles = change.handles.ok_or(Error(400, "Selecione os bots."))?;
            if handles.len() > 20
                || !(2..=32).contains(&name.chars().count())
                || name.chars().any(char::is_control)
            {
                return Err(Error(400, "Use de 2 a 32 caracteres e até 20 bots."));
            }
            tx.execute(
                "DELETE FROM squads WHERE pid=? AND name=?",
                params![pid, name],
            )?;
            for handle in &handles {
                if tx.execute("INSERT OR IGNORE INTO squads SELECT pid,?,handle FROM bots WHERE pid=? AND handle=? AND token IS NOT NULL",params![name,pid,handle])?!=1{return Err(Error(409,"Confira os bots ativos neste projeto."))}
            }
            log(
                &tx,
                pid,
                &u.name,
                if handles.is_empty() {
                    "Removeu a equipe"
                } else {
                    "Salvou a equipe"
                },
                name,
            )?;
        }
        "grant" | "remove" => {
            let uid = tx
                .query_row(
                    "SELECT id FROM users WHERE name=? AND admin=0",
                    [name],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .ok_or(Error(404, "Membro indisponível."))?;
            let mut keep = false;
            if change.action == "remove" {
                if tx.execute(
                    "DELETE FROM access WHERE pid=? AND uid=?",
                    params![pid, uid],
                )? == 0
                {
                    return Err(Error(404, "Pessoa sem acesso."));
                }
                tx.execute(
                    "DELETE FROM unread_mentions WHERE uid=? AND pid=?",
                    [uid, pid],
                )?;
                log(&tx, pid, &u.name, "Removeu o acesso de", name)?;
            } else {
                let grant = change.grant.ok_or(Error(400, "Informe as permissões."))?;
                let (role, proposals) = grant.checked()?;
                tx.execute("INSERT INTO access VALUES(?,?,?,?) ON CONFLICT(pid,uid) DO UPDATE SET role=excluded.role, proposals=excluded.proposals",params![pid,uid,role,proposals])?;
                keep = proposals;
                log(
                    &tx,
                    pid,
                    &u.name,
                    match (role, proposals) {
                        ("viewer", _) => "Concedeu leitura a",
                        (_, true) => "Autorizou colaboração e bots de",
                        _ => "Autorizou colaboração de",
                    },
                    name,
                )?;
            }
            if !keep {
                let handles: Vec<String> = {
                    let mut q = tx.prepare("SELECT handle FROM bots WHERE pid=? AND owner=?")?;
                    q.query_map(params![pid, uid], |r| r.get(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                for handle in handles {
                    bots::purge_bot(&tx, &handle)?;
                }
            }
        }
        _ => return Err(Error(400, "Ação desconhecida.")),
    }
    board::bump(&tx, pid)?;
    tx.commit()?;
    Ok(pid)
}
