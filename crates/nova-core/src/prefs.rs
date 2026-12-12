//! Per-file playback preferences (remembered audio/subtitle choice, delays, picture adjustments).

use crate::{db::Database, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FilePrefs {
    pub audio_track: Option<i64>,
    pub sub_track: Option<i64>, // None = unset, Some(0) = explicitly off
    pub sub_delay_s: f64,
    pub audio_delay_s: f64,
    pub speed: Option<f64>,
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub gamma: i32,
}

impl Database {
    pub fn prefs_get(&self, path: &str) -> Result<Option<FilePrefs>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT json FROM file_prefs WHERE path=?1",
                params![path],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn prefs_set(&self, path: &str, p: &FilePrefs) -> Result<()> {
        self.conn.execute(
            "INSERT INTO file_prefs(path,json) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET json=excluded.json",
            params![path, serde_json::to_string(p)?],
        )?;
        Ok(())
    }

    pub fn prefs_delete(&self, path: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM file_prefs WHERE path=?1", params![path])?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrackLite {
    pub id: i64,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
}

/// Choose an audio track: remembered id > preferred language order > container default > first.
pub fn pick_audio(
    tracks: &[TrackLite],
    remembered: Option<i64>,
    preferred_langs: &[String],
) -> Option<i64> {
    if let Some(id) = remembered {
        if tracks.iter().any(|t| t.id == id) {
            return Some(id);
        }
    }
    for lang in preferred_langs {
        if let Some(t) = tracks
            .iter()
            .find(|t| lang_matches(t.lang.as_deref(), lang))
        {
            return Some(t.id);
        }
    }
    tracks
        .iter()
        .find(|t| t.default)
        .or_else(|| tracks.first())
        .map(|t| t.id)
}

/// Choose a subtitle track. Returns Some(0) for "off". Forced subtitles in the preferred language win even when
/// subtitles are otherwise off, because they translate on-screen foreign dialogue.
pub fn pick_subtitle(
    tracks: &[TrackLite],
    remembered: Option<i64>,
    preferred_langs: &[String],
    subtitles_by_default: bool,
) -> i64 {
    if let Some(id) = remembered {
        if id == 0 || tracks.iter().any(|t| t.id == id) {
            return id;
        }
    }
    for lang in preferred_langs {
        if let Some(t) = tracks
            .iter()
            .find(|t| t.forced && lang_matches(t.lang.as_deref(), lang))
        {
            return t.id;
        }
    }
    if subtitles_by_default {
        for lang in preferred_langs {
            if let Some(t) = tracks
                .iter()
                .find(|t| lang_matches(t.lang.as_deref(), lang))
            {
                return t.id;
            }
        }
    }
    0
}

/// Accepts "en"/"eng"/"English" style matches against an ISO-639 code from the container.
pub fn lang_matches(track_lang: Option<&str>, wanted: &str) -> bool {
    let Some(t) = track_lang else { return false };
    let t = t.trim().to_ascii_lowercase();
    let w = wanted.trim().to_ascii_lowercase();
    if t.is_empty() || w.is_empty() {
        return false;
    }
    if t == w {
        return true;
    }
    let norm = |s: &str| -> String {
        match s {
            "en" | "eng" | "english" => "eng",
            "fr" | "fra" | "fre" | "french" => "fra",
            "de" | "deu" | "ger" | "german" => "deu",
            "es" | "spa" | "spanish" => "spa",
            "ja" | "jpn" | "japanese" => "jpn",
            "ar" | "ara" | "arabic" => "ara",
            "ur" | "urd" | "urdu" => "urd",
            "hi" | "hin" | "hindi" => "hin",
            "zh" | "zho" | "chi" | "chinese" => "zho",
            "ko" | "kor" | "korean" => "kor",
            "ru" | "rus" | "russian" => "rus",
            "it" | "ita" | "italian" => "ita",
            "pt" | "por" | "portuguese" => "por",
            other => other,
        }
        .to_string()
    };
    norm(&t) == norm(&w)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: i64, lang: &str, default: bool, forced: bool) -> TrackLite {
        TrackLite {
            id,
            lang: Some(lang.into()),
            title: None,
            default,
            forced,
        }
    }

    #[test]
    fn prefs_roundtrip() {
        let d = Database::open_in_memory().unwrap();
        assert!(d.prefs_get("x").unwrap().is_none());
        let p = FilePrefs {
            audio_track: Some(2),
            sub_delay_s: -1.5,
            ..Default::default()
        };
        d.prefs_set("x", &p).unwrap();
        assert_eq!(d.prefs_get("x").unwrap().unwrap(), p);
    }

    #[test]
    fn audio_priority() {
        let tr = [t(1, "jpn", true, false), t(2, "eng", false, false)];
        assert_eq!(pick_audio(&tr, None, &["en".into()]), Some(2));
        assert_eq!(pick_audio(&tr, Some(1), &["en".into()]), Some(1));
        assert_eq!(
            pick_audio(&tr, Some(9), &["fr".into()]),
            Some(1),
            "falls to container default"
        );
        assert_eq!(pick_audio(&[], None, &[]), None);
    }

    #[test]
    fn subtitle_rules() {
        let tr = [t(1, "eng", false, false), t(2, "eng", false, true)];
        assert_eq!(
            pick_subtitle(&tr, None, &["eng".into()], false),
            2,
            "forced wins"
        );
        assert_eq!(pick_subtitle(&tr[..1], None, &["eng".into()], false), 0);
        assert_eq!(pick_subtitle(&tr[..1], None, &["eng".into()], true), 1);
        assert_eq!(
            pick_subtitle(&tr, Some(0), &["eng".into()], true),
            0,
            "explicit off is remembered"
        );
    }

    #[test]
    fn language_aliases() {
        assert!(lang_matches(Some("eng"), "en"));
        assert!(lang_matches(Some("fre"), "fra"));
        assert!(!lang_matches(Some("eng"), "jpn"));
        assert!(!lang_matches(None, "eng"));
    }
}
