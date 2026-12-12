//! SQLite connection + versioned migrations (PRAGMA user_version).

use crate::Result;
use rusqlite::Connection;
use std::path::Path;

/// Each entry is applied once, in order. Never edit a shipped migration; append a new one.
const MIGRATIONS: &[&str] = &[
    // v1: history + settings
    r#"
    CREATE TABLE history (
        path        TEXT PRIMARY KEY NOT NULL,
        name        TEXT NOT NULL,
        position_s  REAL NOT NULL DEFAULT 0,
        duration_s  REAL,
        last_played INTEGER NOT NULL,
        play_count  INTEGER NOT NULL DEFAULT 1,
        thumb_path  TEXT,
        missing     INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX idx_history_last_played ON history(last_played DESC);
    CREATE TABLE settings (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );
    "#,
    // v2: per-file preferences (audio/subtitle choice, delays, etc.) + pinned folders
    r#"
    CREATE TABLE file_prefs (
        path  TEXT PRIMARY KEY NOT NULL,
        json  TEXT NOT NULL
    );
    CREATE TABLE pinned_folders (
        path     TEXT PRIMARY KEY NOT NULL,
        position INTEGER NOT NULL DEFAULT 0
    );
    "#,
];

pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64
}

pub struct Database {
    pub(crate) conn: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=3000;",
        )?;
        let mut db = Database { conn };
        db.migrate()?;
        Ok(db)
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }

    fn migrate(&mut self) -> Result<()> {
        let current = self.schema_version()?;
        for (i, sql) in MIGRATIONS.iter().enumerate() {
            let version = i as i64 + 1;
            if version <= current {
                continue;
            }
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", version)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Returns Ok(()) when SQLite's own integrity check passes.
    pub fn integrity_check(&self) -> Result<()> {
        let res: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if res == "ok" {
            Ok(())
        } else {
            Err(crate::NovaError::Invalid(format!(
                "integrity check failed: {res}"
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_fresh_db_to_latest() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), latest_version());
        db.integrity_check().unwrap();
    }

    #[test]
    fn reopening_is_idempotent_and_preserves_data() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("nova.db");
        {
            let db = Database::open(&p).unwrap();
            db.conn
                .execute("INSERT INTO settings(key,value) VALUES('a','1')", [])
                .unwrap();
        }
        let db = Database::open(&p).unwrap();
        let v: String = db
            .conn
            .query_row("SELECT value FROM settings WHERE key='a'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, "1");
        assert_eq!(db.schema_version().unwrap(), latest_version());
    }

    #[test]
    fn upgrades_from_v1() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("old.db");
        {
            let c = Connection::open(&p).unwrap();
            c.execute_batch(MIGRATIONS[0]).unwrap();
            c.pragma_update(None, "user_version", 1).unwrap();
        }
        let db = Database::open(&p).unwrap();
        assert_eq!(db.schema_version().unwrap(), latest_version());
        db.conn
            .execute("INSERT INTO file_prefs(path,json) VALUES('x','{}')", [])
            .unwrap();
    }
}
