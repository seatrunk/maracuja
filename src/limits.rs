// Optional workspace quotas for managed hosting. Unset or 0 means unlimited (self-host default).
use super::*;
use rusqlite::Connection;

#[derive(Clone, Debug, Default)]
pub struct Limits {
    pub max_users: Option<usize>,
    pub max_bots: Option<usize>,
    pub max_projects: Option<usize>,
    pub max_mail_per_day: Option<usize>,
    pub max_db_mb: Option<u64>,
}

fn parse_usize(name: &str) -> Option<usize> {
    env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
}

fn parse_u64(name: &str) -> Option<u64> {
    env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| n > 0)
}

impl Limits {
    pub fn load() -> Self {
        Self {
            max_users: parse_usize("MARACUJA_MAX_USERS"),
            max_bots: parse_usize("MARACUJA_MAX_BOTS"),
            max_projects: parse_usize("MARACUJA_MAX_PROJECTS"),
            max_mail_per_day: parse_usize("MARACUJA_MAX_MAIL_PER_DAY"),
            max_db_mb: parse_u64("MARACUJA_MAX_DB_MB"),
        }
    }

    pub fn check_users(&self, db: &Connection) -> Result<()> {
        if let Some(max) = self.max_users {
            let count: usize = db.query_row("SELECT count(*) FROM users", [], |r| r.get(0))?;
            if count >= max {
                return Err(Error(409, "Limite de contas deste workspace atingido."));
            }
        }
        Ok(())
    }

    pub fn check_bots(&self, db: &Connection) -> Result<()> {
        if let Some(max) = self.max_bots {
            let count: usize = db.query_row(
                "SELECT count(*) FROM bots WHERE token IS NOT NULL",
                [],
                |r| r.get(0),
            )?;
            if count >= max {
                return Err(Error(
                    409,
                    "Limite de bots ativos deste workspace atingido.",
                ));
            }
        }
        Ok(())
    }

    pub fn check_projects(&self, db: &Connection) -> Result<()> {
        if let Some(max) = self.max_projects {
            let count: usize = db.query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
            if count >= max {
                return Err(Error(409, "Limite de projetos deste workspace atingido."));
            }
        }
        Ok(())
    }

    pub fn check_storage(&self, db: &Connection) -> Result<()> {
        if let Some(max_mb) = self.max_db_mb {
            let pages: u64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
            let size: u64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
            if pages.saturating_mul(size) >= max_mb.saturating_mul(1024 * 1024) {
                return Err(Error(
                    507,
                    "Limite de armazenamento deste workspace atingido.",
                ));
            }
        }
        Ok(())
    }

    pub fn reserve_mail(&self, db: &Connection) -> Result<()> {
        db.execute("DELETE FROM mail_log WHERE sent<=unixepoch()-86400", [])?;
        if let Some(max) = self.max_mail_per_day {
            let count: usize = db.query_row("SELECT count(*) FROM mail_log", [], |r| r.get(0))?;
            if count >= max {
                return Err(Error(
                    429,
                    "Limite diário de e-mails deste workspace atingido.",
                ));
            }
        }
        db.execute("INSERT INTO mail_log(sent) VALUES(unixepoch())", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotas_enforce_configured_caps() {
        let mut db = Connection::open_in_memory().unwrap();
        board::init(&mut db).unwrap();
        let limits = Limits {
            max_users: Some(1),
            max_bots: Some(2),
            max_projects: Some(1),
            max_mail_per_day: Some(2),
            max_db_mb: Some(500),
        };
        assert!(Limits::default().check_bots(&db).is_ok());
        assert!(limits.check_bots(&db).is_ok());
        limits.check_users(&db).unwrap();
        limits.check_storage(&db).unwrap();
        // Project 1 already exists from init
        assert_eq!(limits.check_projects(&db).unwrap_err().0, 409);
        limits.reserve_mail(&db).unwrap();
        limits.reserve_mail(&db).unwrap();
        assert_eq!(limits.reserve_mail(&db).unwrap_err().0, 429);
    }
}
