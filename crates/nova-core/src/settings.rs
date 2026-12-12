//! Typed application settings persisted as a single JSON document.

use crate::{db::Database, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SubtitleStyle {
    pub font: String,
    pub size: u32,     // mpv sub-font-size (scaled pixels), 20..=120
    pub color: String, // #RRGGBB
    pub outline_color: String,
    pub outline_size: f32, // 0..=8
    pub shadow: f32,       // 0..=8
    pub position: u32,     // sub-pos 0 (top) ..= 100 (bottom)
    pub bold: bool,
    pub override_ass: bool, // force our style onto ASS/SSA subs
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font: "Segoe UI".into(),
            size: 46,
            color: "#FFFFFF".into(),
            outline_color: "#000000".into(),
            outline_size: 2.0,
            shadow: 1.0,
            position: 95,
            bold: false,
            override_ass: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,  // "dark" | "light"
    pub accent: String, // #RRGGBB
    pub volume: u32,    // 0..=130
    pub muted: bool,
    /// "auto" (Nova's planner), "off" (software), or an explicit mpv hwdec value.
    pub hwdec_mode: String,
    /// "quality" | "balanced" | "performance" | "software-safe"
    pub perf_profile: String,
    pub seek_small_s: u32,
    pub seek_large_s: u32,
    pub resume_enabled: bool,
    pub history_enabled: bool,
    pub history_limit: u32,
    pub autoplay_next: bool,
    pub always_on_top: bool,
    pub remember_window: bool,
    pub controls_hide_ms: u32,
    pub audio_device: String,
    pub preferred_audio_langs: Vec<String>,
    pub preferred_sub_langs: Vec<String>,
    pub subtitles_by_default: bool,
    pub thumb_cache_mb: u32,
    pub keymap: BTreeMap<String, String>, // action id -> key combo (overrides)
    pub subtitle_style: SubtitleStyle,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "#7C8CFF".into(),
            volume: 80,
            muted: false,
            hwdec_mode: "auto".into(),
            perf_profile: "balanced".into(),
            seek_small_s: 5,
            seek_large_s: 30,
            resume_enabled: true,
            history_enabled: true,
            history_limit: 200,
            autoplay_next: true,
            always_on_top: false,
            remember_window: true,
            controls_hide_ms: 2500,
            audio_device: "auto".into(),
            preferred_audio_langs: vec!["eng".into()],
            preferred_sub_langs: vec!["eng".into()],
            subtitles_by_default: false,
            thumb_cache_mb: 256,
            keymap: BTreeMap::new(),
            subtitle_style: SubtitleStyle::default(),
        }
    }
}

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Settings {
    /// Clamp/repair every field so a hand-edited or old/corrupt value can never break playback.
    pub fn sanitized(mut self) -> Self {
        let d = Settings::default();
        if self.theme != "dark" && self.theme != "light" {
            self.theme = d.theme;
        }
        if !is_hex_color(&self.accent) {
            self.accent = d.accent;
        }
        self.volume = self.volume.min(130);
        if !["quality", "balanced", "performance", "software-safe"]
            .contains(&self.perf_profile.as_str())
        {
            self.perf_profile = d.perf_profile;
        }
        let hw_ok = self.hwdec_mode == "auto"
            || self.hwdec_mode == "off"
            || [
                "d3d11va",
                "d3d11va-copy",
                "nvdec",
                "nvdec-copy",
                "dxva2",
                "dxva2-copy",
                "vaapi",
                "videotoolbox",
            ]
            .contains(&self.hwdec_mode.as_str());
        if !hw_ok {
            self.hwdec_mode = "auto".into();
        }
        self.seek_small_s = self.seek_small_s.clamp(1, 120);
        self.seek_large_s = self.seek_large_s.clamp(5, 600);
        self.history_limit = self.history_limit.clamp(10, 5000);
        self.controls_hide_ms = self.controls_hide_ms.clamp(800, 10_000);
        self.thumb_cache_mb = self.thumb_cache_mb.clamp(16, 4096);
        let s = &mut self.subtitle_style;
        s.size = s.size.clamp(20, 120);
        s.outline_size = s.outline_size.clamp(0.0, 8.0);
        s.shadow = s.shadow.clamp(0.0, 8.0);
        s.position = s.position.clamp(0, 100);
        if !is_hex_color(&s.color) {
            s.color = "#FFFFFF".into();
        }
        if !is_hex_color(&s.outline_color) {
            s.outline_color = "#000000".into();
        }
        if s.font.trim().is_empty() || s.font.len() > 80 {
            s.font = "Segoe UI".into();
        }
        self
    }
}

impl Database {
    pub fn settings_load(&self) -> Result<Settings> {
        let raw: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key='app'", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(match raw {
            // A corrupt document falls back to defaults instead of bricking startup.
            Some(s) => serde_json::from_str::<Settings>(&s)
                .unwrap_or_default()
                .sanitized(),
            None => Settings::default(),
        })
    }

    pub fn settings_save(&self, s: &Settings) -> Result<Settings> {
        let clean = s.clone().sanitized();
        self.conn.execute(
            "INSERT INTO settings(key,value) VALUES('app',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![serde_json::to_string(&clean)?],
        )?;
        Ok(clean)
    }

    /// Small independent values (e.g. window geometry) that should not rewrite the whole settings blob.
    pub fn kv_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn kv_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_when_empty() {
        let d = Database::open_in_memory().unwrap();
        assert_eq!(d.settings_load().unwrap(), Settings::default());
    }

    #[test]
    fn save_load_roundtrip() {
        let d = Database::open_in_memory().unwrap();
        let mut s = Settings::default();
        s.theme = "light".into();
        s.keymap.insert("play_pause".into(), "k".into());
        d.settings_save(&s).unwrap();
        assert_eq!(d.settings_load().unwrap(), s);
    }

    #[test]
    fn sanitizes_bad_values() {
        let mut s = Settings::default();
        s.volume = 9999;
        s.accent = "red".into();
        s.hwdec_mode = "rm -rf".into();
        s.seek_small_s = 0;
        s.subtitle_style.size = 5;
        let c = s.sanitized();
        assert_eq!(c.volume, 130);
        assert_eq!(c.accent, "#7C8CFF");
        assert_eq!(c.hwdec_mode, "auto");
        assert_eq!(c.seek_small_s, 1);
        assert_eq!(c.subtitle_style.size, 20);
    }

    #[test]
    fn corrupt_json_falls_back() {
        let d = Database::open_in_memory().unwrap();
        d.kv_set("app", "{not json").unwrap();
        assert_eq!(d.settings_load().unwrap(), Settings::default());
    }

    #[test]
    fn partial_json_keeps_new_defaults() {
        let d = Database::open_in_memory().unwrap();
        d.kv_set("app", r#"{"theme":"light"}"#).unwrap();
        let s = d.settings_load().unwrap();
        assert_eq!(s.theme, "light");
        assert_eq!(s.seek_large_s, 30);
    }
}
