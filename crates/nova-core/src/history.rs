//! Recently-played history with resume positions.

use crate::{db::Database, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HistoryEntry {
    pub path: String,
    pub name: String,
    pub position_s: f64,
    pub duration_s: Option<f64>,
    pub last_played: i64,
    pub play_count: i64,
    pub thumb_path: Option<String>,
    pub missing: bool,
}

impl HistoryEntry {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(HistoryEntry {
            path: r.get("path")?,
            name: r.get("name")?,
            position_s: r.get("position_s")?,
            duration_s: r.get("duration_s")?,
            last_played: r.get("last_played")?,
            play_count: r.get("play_count")?,
            thumb_path: r.get("thumb_path")?,
            missing: r.get::<_, i64>("missing")? != 0,
        })
    }

    /// Position to resume from, or None if starting over makes more sense
    /// (less than 5 s in, or within the last 5 % of the file / last 10 s of a long one).
    pub fn resume_position(&self) -> Option<f64> {
        resume_position(self.position_s, self.duration_s)
    }

    /// 0.0..=1.0 for progress bars.
    pub fn progress(&self) -> f64 {
        match self.duration_s {
            Some(d) if d > 0.0 => (self.position_s / d).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

pub fn resume_position(position: f64, duration: Option<f64>) -> Option<f64> {
    if position < 5.0 {
        return None;
    }
    if let Some(d) = duration {
        if d > 0.0 && (position >= d * 0.95 || d - position < (d * 0.1).min(10.0)) {
            return None;
        }
    }
    Some(position)
}

/// Throttles position writes: avoids hammering SQLite while a video plays.
pub struct PositionSaver {
    last_write_at: Option<f64>,
    last_pos: f64,
    min_interval_s: f64,
    min_delta_s: f64,
}

impl PositionSaver {
    pub fn new() -> Self {
        Self {
            last_write_at: None,
            last_pos: 0.0,
            min_interval_s: 5.0,
            min_delta_s: 2.0,
        }
    }
    /// `now` is any monotonic clock in seconds. `force` is for pause/stop/close.
    pub fn should_write(&mut self, now: f64, position: f64, force: bool) -> bool {
        let due = match self.last_write_at {
            None => true,
            Some(t) => {
                now - t >= self.min_interval_s
                    && (position - self.last_pos).abs() >= self.min_delta_s
            }
        };
        if due || (force && (position - self.last_pos).abs() > 0.5) {
            self.last_write_at = Some(now);
            self.last_pos = position;
            true
        } else {
            false
        }
    }
    pub fn reset(&mut self) {
        self.last_write_at = None;
        self.last_pos = 0.0;
    }
}

impl Default for PositionSaver {
    fn default() -> Self {
        Self::new()
    }
}

impl Database {
    /// Called when a file starts playing. Keeps the stored position (for resume).
    pub fn history_record_open(
        &self,
        path: &str,
        name: &str,
        duration_s: Option<f64>,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO history(path,name,duration_s,last_played) VALUES(?1,?2,?3,?4)
             ON CONFLICT(path) DO UPDATE SET
               name=excluded.name,
               duration_s=COALESCE(excluded.duration_s, history.duration_s),
               last_played=excluded.last_played,
               play_count=history.play_count+1,
               missing=0",
            params![path, name, duration_s, now],
        )?;
        Ok(())
    }

    pub fn history_save_position(
        &self,
        path: &str,
        position_s: f64,
        duration_s: Option<f64>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE history SET position_s=?2, duration_s=COALESCE(?3,duration_s) WHERE path=?1",
            params![path, position_s.max(0.0), duration_s],
        )?;
        Ok(())
    }

    pub fn history_set_thumb(&self, path: &str, thumb: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE history SET thumb_path=?2 WHERE path=?1",
            params![path, thumb],
        )?;
        Ok(())
    }

    pub fn history_get(&self, path: &str) -> Result<Option<HistoryEntry>> {
        Ok(self
            .conn
            .query_row(
                "SELECT * FROM history WHERE path=?1",
                params![path],
                HistoryEntry::from_row,
            )
            .optional()?)
    }

    pub fn history_recent(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        let mut st = self
            .conn
            .prepare("SELECT * FROM history ORDER BY last_played DESC LIMIT ?1")?;
        let rows = st.query_map(params![limit as i64], HistoryEntry::from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn history_remove(&self, path: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM history WHERE path=?1", params![path])?
            > 0)
    }

    pub fn history_clear(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM history", [])?)
    }

    /// Re-checks the newest `limit` entries with the supplied existence test and flags moved/deleted files.
    /// Returns the number whose flag changed. The check is injected so it can be tested and run off-thread.
    pub fn history_refresh_missing(
        &self,
        limit: usize,
        exists: impl Fn(&str) -> bool,
    ) -> Result<usize> {
        let entries = self.history_recent(limit)?;
        let mut changed = 0;
        for e in entries {
            let missing = !exists(&e.path);
            if missing != e.missing {
                self.conn.execute(
                    "UPDATE history SET missing=?2 WHERE path=?1",
                    params![e.path, missing as i64],
                )?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Keep the table bounded.
    pub fn history_trim(&self, keep: usize) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM history WHERE path NOT IN (SELECT path FROM history ORDER BY last_played DESC LIMIT ?1)",
            params![keep as i64],
        )?)
    }

    pub fn pinned_list(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT path FROM pinned_folders ORDER BY position, path")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
    pub fn pinned_add(&self, path: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO pinned_folders(path,position) VALUES(?1,(SELECT COALESCE(MAX(position),0)+1 FROM pinned_folders))",
            params![path],
        )?;
        Ok(())
    }
    pub fn pinned_remove(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM pinned_folders WHERE path=?1", params![path])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().unwrap()
    }

    #[test]
    fn record_and_list_orders_by_recency() {
        let d = db();
        d.history_record_open("a.mp4", "a", Some(100.0), 1).unwrap();
        d.history_record_open("b.mp4", "b", None, 2).unwrap();
        d.history_record_open("a.mp4", "a", None, 3).unwrap();
        let r = d.history_recent(10).unwrap();
        assert_eq!(
            r.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            ["a.mp4", "b.mp4"]
        );
        assert_eq!(r[0].play_count, 2);
        assert_eq!(
            r[0].duration_s,
            Some(100.0),
            "duration kept when later open has none"
        );
    }

    #[test]
    fn position_roundtrip_and_resume_rules() {
        let d = db();
        d.history_record_open("a.mp4", "a", Some(1000.0), 1)
            .unwrap();
        d.history_save_position("a.mp4", 300.0, None).unwrap();
        assert_eq!(
            d.history_get("a.mp4").unwrap().unwrap().resume_position(),
            Some(300.0)
        );
        d.history_save_position("a.mp4", 3.0, None).unwrap();
        assert_eq!(
            d.history_get("a.mp4").unwrap().unwrap().resume_position(),
            None
        );
        d.history_save_position("a.mp4", 980.0, None).unwrap();
        assert_eq!(
            d.history_get("a.mp4").unwrap().unwrap().resume_position(),
            None,
            "near the end starts over"
        );
    }

    #[test]
    fn reopen_keeps_position_for_resume() {
        let d = db();
        d.history_record_open("a.mp4", "a", Some(500.0), 1).unwrap();
        d.history_save_position("a.mp4", 120.0, None).unwrap();
        d.history_record_open("a.mp4", "a", None, 9).unwrap();
        assert_eq!(d.history_get("a.mp4").unwrap().unwrap().position_s, 120.0);
    }

    #[test]
    fn remove_clear_trim() {
        let d = db();
        for i in 0..10 {
            d.history_record_open(&format!("{i}.mp4"), "x", None, i)
                .unwrap();
        }
        assert_eq!(d.history_trim(3).unwrap(), 7);
        assert!(d.history_remove("9.mp4").unwrap());
        assert!(!d.history_remove("9.mp4").unwrap());
        assert_eq!(d.history_clear().unwrap(), 2);
        assert!(d.history_recent(5).unwrap().is_empty());
    }

    #[test]
    fn missing_flag_tracks_existence() {
        let d = db();
        d.history_record_open("gone.mp4", "g", None, 1).unwrap();
        d.history_record_open("here.mp4", "h", None, 2).unwrap();
        assert_eq!(
            d.history_refresh_missing(10, |p| p == "here.mp4").unwrap(),
            1
        );
        assert!(d.history_get("gone.mp4").unwrap().unwrap().missing);
        assert_eq!(
            d.history_refresh_missing(10, |p| p == "here.mp4").unwrap(),
            0,
            "no churn on rerun"
        );
        d.history_record_open("gone.mp4", "g", None, 5).unwrap();
        assert!(
            !d.history_get("gone.mp4").unwrap().unwrap().missing,
            "reopening clears flag"
        );
    }

    #[test]
    fn unicode_and_spaces_in_paths() {
        let d = db();
        let p = r"D:\Vidéos\映画 テスト\my file.mkv";
        d.history_record_open(p, "my file", None, 1).unwrap();
        assert_eq!(d.history_get(p).unwrap().unwrap().path, p);
    }

    #[test]
    fn position_saver_throttles() {
        let mut s = PositionSaver::new();
        assert!(s.should_write(0.0, 10.0, false));
        assert!(!s.should_write(1.0, 11.0, false));
        assert!(!s.should_write(4.9, 14.9, false));
        assert!(s.should_write(5.0, 15.0, false));
        assert!(
            !s.should_write(6.0, 15.0, true),
            "forced but unchanged => skip"
        );
        assert!(s.should_write(6.0, 17.0, true), "forced and moved => write");
    }

    #[test]
    fn pinned_folders() {
        let d = db();
        d.pinned_add("C:/a").unwrap();
        d.pinned_add("C:/b").unwrap();
        d.pinned_add("C:/a").unwrap();
        assert_eq!(d.pinned_list().unwrap(), ["C:/a", "C:/b"]);
        d.pinned_remove("C:/a").unwrap();
        assert_eq!(d.pinned_list().unwrap(), ["C:/b"]);
    }
}
