//! The player controller: owns the libmpv engine, runs the event loop, persists history/preferences, plans hardware
//! decoding, and reports diagnostics. UI-framework independent: events go out through an `Emit` callback, so the
//! whole thing is tested headlessly against the real libmpv.

mod cmd;

pub use cmd::{
    build_af, crop_rect, sharpen_shader, valid_aspect, valid_channels, PlayerCmd, EQ_FREQS,
};

use crate::ffmpeg::{self, Sprite};
use crate::mpv::{EndReason, Engine, Event, MpvError, MpvLib};
use nova_core::db::Database;
use nova_core::diag::{self, DiagInput, Sample, Verdict};
use nova_core::explain::{explain_failure, Explanation};
use nova_core::history::{HistoryEntry, PositionSaver};
use nova_core::hwdec::{self, HwdecPlan, PerfProfile, PlanInput, Platform, SystemInfo};
use nova_core::mediainfo::{tracks_from_mpv, MediaInfo, Track, VideoStream};
use nova_core::prefs::{pick_audio, pick_subtitle, FilePrefs};
use nova_core::settings::Settings;
use nova_core::{paths, thumbcache, NovaError, Result};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub type Emit = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

#[derive(Debug, Clone, Default)]
pub struct Tools {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
}

pub struct PlayerConfig {
    /// Native window handle for embedding (Windows). None = let mpv create its own window (dev/testing).
    pub wid: Option<i64>,
    /// vo=null/ao=null: for automated tests only.
    pub headless: bool,
    pub thumbs_dir: PathBuf,
    pub shots_dir: PathBuf,
    pub shader_dir: PathBuf,
    pub libmpv_path: String,
}

pub struct Shared {
    pub db: Arc<Mutex<Database>>,
    pub emit: Emit,
    pub tools: Tools,
    pub system: SystemInfo,
}

struct Current {
    path: String,
    info: Option<MediaInfo>,
    plan: HwdecPlan,
}

struct State {
    current: Option<Current>,
    samples: VecDeque<Sample>,
    logs: VecDeque<String>,
    saver: PositionSaver,
    last_time_emit: Option<Instant>,
    last_verdict: Option<Verdict>,
    profile: PerfProfile,
    eq: Vec<f32>,
    normalize: bool,
    sharpen: u8,
    filters_active: bool,
    paused: bool,
    speed: f64,
    started: Instant,
}

pub struct Player {
    engine: Arc<Engine>,
    shared: Shared,
    cfg: PlayerConfig,
    state: Mutex<State>,
    stop: AtomicBool,
    inflight: Arc<Mutex<Vec<String>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    // Keeps the native surface alive as long as the engine is (dropped after the engine).
    _keepalive: Mutex<Option<Box<dyn std::any::Any + Send>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenResult {
    pub path: String,
    pub name: String,
    pub resume_s: Option<f64>,
    pub media_info: Option<MediaInfo>,
    pub plan: HwdecPlan,
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub system: SystemInfo,
    pub plan: Option<HwdecPlan>,
    pub profile: PerfProfile,
    pub props: BTreeMap<String, String>,
    pub verdict: Option<Verdict>,
    pub logs: Vec<String>,
    pub libmpv_path: String,
    pub mpv_version: Option<String>,
    pub api_version: (u32, u32),
    pub has_ffmpeg: bool,
    pub has_ffprobe: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioDevice {
    pub name: String,
    pub description: String,
}

fn mp<T>(r: std::result::Result<T, MpvError>) -> Result<T> {
    r.map_err(|e| NovaError::Invalid(e.to_string()))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Properties the UI follows. Pushed to the frontend as `player:prop`.
const OBSERVED: &[&str] = &[
    "time-pos",
    "duration",
    "pause",
    "volume",
    "mute",
    "speed",
    "eof-reached",
    "hwdec-current",
    "ab-loop-a",
    "ab-loop-b",
    "paused-for-cache",
    "core-idle",
    "chapter-list",
    "sub-delay",
    "audio-delay",
    "idle-active",
    "seekable",
    "video-rotate",
    "brightness",
    "contrast",
    "saturation",
    "gamma",
    "hue",
];

impl Player {
    /// Builds the engine (the only moment `wid` and other init-only options can be set) and starts the event thread.
    pub fn start(
        lib: Arc<MpvLib>,
        cfg: PlayerConfig,
        shared: Shared,
        keepalive: Option<Box<dyn std::any::Any + Send>>,
    ) -> Result<Arc<Player>> {
        let settings = lock(&shared.db).settings_load()?;
        let profile = PerfProfile::parse(&settings.perf_profile);
        let mut opts: Vec<(&str, String)> = vec![
            // Reproducible, safe defaults: no user mpv.conf, no Lua/JS scripts, no youtube-dl exec.
            ("config", "no".into()),
            ("load-scripts", "no".into()),
            ("ytdl", "no".into()),
            ("terminal", "no".into()),
            ("osc", "no".into()),
            ("osd-level", "0".into()),
            ("input-default-bindings", "no".into()),
            ("input-vo-keyboard", "no".into()),
            ("input-cursor", "no".into()),
            ("cursor-autohide", "no".into()),
            ("idle", "yes".into()),
            ("keep-open", "yes".into()),
            ("force-window", "yes".into()),
            ("sub-auto", "no".into()),
            ("volume-max", "130".into()),
            ("audio-client-name", "Nova Video".into()),
            ("save-position-on-quit", "no".into()),
            ("screenshot-format", "png".into()),
            ("hr-seek", "yes".into()),
            ("cache", "yes".into()),
            ("demuxer-max-bytes", "150MiB".into()),
            ("demuxer-max-back-bytes", "50MiB".into()),
            ("title", "Nova Video".into()),
        ];
        if let Some(w) = cfg.wid {
            opts.push(("wid", w.to_string()));
        }
        if cfg.headless {
            opts.push(("vo", "null".into()));
            opts.push(("ao", "null".into()));
            opts.push(("hwdec", "no".into()));
        } else {
            for (k, v) in hwdec::profile_options(profile) {
                opts.push((k, v.to_string()));
            }
            opts.push(("hwdec", "no".into())); // replaced per file by the planner
        }
        let engine = mp(Engine::new(lib, &opts))?;
        for (i, p) in OBSERVED.iter().chain(["track-list"].iter()).enumerate() {
            mp(engine.observe(i as u64 + 1, p))?;
        }
        let _ = engine.request_log_messages("warn");

        let player = Arc::new(Player {
            engine,
            shared,
            cfg,
            state: Mutex::new(State {
                current: None,
                samples: VecDeque::new(),
                logs: VecDeque::new(),
                saver: PositionSaver::new(),
                last_time_emit: None,
                last_verdict: None,
                profile,
                eq: vec![0.0; 10],
                normalize: false,
                sharpen: 0,
                filters_active: false,
                paused: true,
                speed: 1.0,
                started: Instant::now(),
            }),
            inflight: Arc::new(Mutex::new(vec![])),
            stop: AtomicBool::new(false),
            thread: Mutex::new(None),
            _keepalive: Mutex::new(keepalive),
        });
        player.apply_settings(&settings);
        let p2 = player.clone();
        let handle = std::thread::Builder::new()
            .name("nova-mpv-events".into())
            .spawn(move || p2.event_loop())
            .map_err(NovaError::Io)?;
        *lock(&player.thread) = Some(handle);
        Ok(player)
    }

    fn emit(&self, name: &str, payload: serde_json::Value) {
        (self.shared.emit)(name, payload);
    }

    fn db(&self) -> MutexGuard<'_, Database> {
        lock(&self.shared.db)
    }

    // ---------------------------------------------------------------- settings

    pub fn apply_settings(&self, s: &Settings) {
        let e = &self.engine;
        let _ = e.set_property("volume", &s.volume.to_string());
        let _ = e.set_property("mute", if s.muted { "yes" } else { "no" });
        if s.audio_device != "auto" && !s.audio_device.is_empty() {
            let _ = e.set_property("audio-device", &s.audio_device);
        }
        self.apply_subtitle_style(s);
    }

    pub fn apply_subtitle_style(&self, s: &Settings) {
        let st = &s.subtitle_style;
        let e = &self.engine;
        let _ = e.set_property("sub-font", &st.font);
        let _ = e.set_property("sub-font-size", &st.size.to_string());
        let _ = e.set_property("sub-color", &st.color);
        let _ = e.set_property("sub-border-color", &st.outline_color);
        let _ = e.set_property("sub-border-size", &format!("{:.1}", st.outline_size));
        let _ = e.set_property("sub-shadow-offset", &format!("{:.1}", st.shadow));
        let _ = e.set_property("sub-pos", &st.position.to_string());
        let _ = e.set_property("sub-bold", if st.bold { "yes" } else { "no" });
        let _ = e.set_property(
            "sub-ass-override",
            if st.override_ass { "force" } else { "no" },
        );
    }

    fn apply_profile(&self, p: PerfProfile) {
        for (k, v) in hwdec::profile_options(p) {
            // vo/gpu-api can be changed live in current libmpv; failures here are not fatal.
            let _ = self.engine.set_property(k, v);
        }
    }

    // ---------------------------------------------------------------- open

    pub fn open(&self, path: &str, start_s: Option<f64>, paused: bool) -> Result<OpenResult> {
        let p = paths::validate_media_path(Path::new(path))?;
        if let Ok(m) = std::fs::metadata(&p).and_then(|m| m.modified()) {
            if m.elapsed()
                .map(|d| d < Duration::from_secs(10))
                .unwrap_or(false)
                && paths::is_still_growing(&p, Duration::from_millis(250))
            {
                return Err(NovaError::NotMedia(format!(
                    "{} is still being copied or downloaded",
                    p.display()
                )));
            }
        }
        let path_s = paths::strip_verbatim(&p.to_string_lossy());
        let settings = self.db().settings_load()?;

        // Pre-play probe is optional: it improves the decoder plan but never blocks playback.
        let info = self
            .shared
            .tools
            .ffprobe
            .as_ref()
            .and_then(|ff| ffmpeg::probe(ff, &p, Duration::from_secs(10)).ok());
        let unknown = VideoStream {
            codec: "unknown".into(),
            bit_depth: 8,
            ..Default::default()
        };
        let (profile, filters_active) = {
            let s = lock(&self.state);
            (s.profile, s.filters_active)
        };
        let plan = hwdec::plan(&PlanInput {
            video: info
                .as_ref()
                .and_then(|i| i.primary_video())
                .unwrap_or(&unknown),
            gpu: self.shared.system.primary_gpu(),
            platform: if cfg!(windows) {
                Platform::Windows
            } else if cfg!(target_os = "macos") {
                Platform::MacOs
            } else {
                Platform::Linux
            },
            mode: &settings.hwdec_mode,
            needs_cpu_filters: filters_active,
            cpu_threads: self.shared.system.cpu_threads,
        });
        if !self.cfg.headless {
            self.apply_profile(profile);
            mp(self.engine.set_property("hwdec", &plan.mpv_value))?;
        }

        let name = paths::display_name(&path_s);
        let (resume, per_file) = {
            let db = self.db();
            let resume = if settings.resume_enabled {
                db.history_get(&path_s)?.and_then(|h| h.resume_position())
            } else {
                None
            };
            if settings.history_enabled {
                db.history_record_open(
                    &path_s,
                    &name,
                    info.as_ref().and_then(|i| i.duration_s),
                    now_unix(),
                )?;
                let _ = db.history_trim(settings.history_limit as usize);
            }
            (resume, db.prefs_get(&path_s)?.unwrap_or_default())
        };
        let start = start_s.or(resume).filter(|s| *s > 0.0);

        // Per-file picture settings are applied before load so the first frame is already correct.
        self.apply_video_adjust(&per_file);
        mp(self.engine.set_property(
            "start",
            &start
                .map(|s| format!("{s:.3}"))
                .unwrap_or_else(|| "0".into()),
        ))?;
        mp(self
            .engine
            .set_property("pause", if paused { "yes" } else { "no" }))?;
        mp(self
            .engine
            .set_property("speed", &format!("{:.3}", per_file.speed.unwrap_or(1.0))))?;
        {
            let mut s = lock(&self.state);
            s.samples.clear();
            s.logs.clear();
            s.saver.reset();
            s.last_verdict = None;
            s.current = Some(Current {
                path: path_s.clone(),
                info: info.clone(),
                plan: plan.clone(),
            });
        }
        mp(self.engine.command(&["loadfile", &path_s, "replace"]))?;
        Ok(OpenResult {
            path: path_s,
            name,
            resume_s: start,
            media_info: info,
            plan,
        })
    }

    fn apply_video_adjust(&self, p: &FilePrefs) {
        for (k, v) in [
            ("brightness", p.brightness),
            ("contrast", p.contrast),
            ("saturation", p.saturation),
            ("gamma", p.gamma),
        ] {
            let _ = self.engine.set_property(k, &v.to_string());
        }
    }

    // ---------------------------------------------------------------- commands

    fn current_path(&self) -> Option<String> {
        lock(&self.state).current.as_ref().map(|c| c.path.clone())
    }

    fn update_prefs(&self, f: impl FnOnce(&mut FilePrefs)) {
        let Some(path) = self.current_path() else {
            return;
        };
        let db = self.db();
        let mut p = db.prefs_get(&path).ok().flatten().unwrap_or_default();
        f(&mut p);
        let _ = db.prefs_set(&path, &p);
    }

    pub fn handle(&self, cmd: PlayerCmd) -> Result<()> {
        use PlayerCmd::*;
        let e = &self.engine;
        match cmd {
            TogglePause => mp(e.command(&["cycle", "pause"])),
            SetPause { value } => mp(e.set_property("pause", yn(value))),
            Stop => {
                self.flush_position();
                lock(&self.state).current = None;
                mp(e.command(&["stop"]))
            }
            SeekAbs { seconds, exact } => mp(e.command(&[
                "seek",
                &format!("{:.3}", seconds.max(0.0)),
                if exact {
                    "absolute+exact"
                } else {
                    "absolute+keyframes"
                },
            ])),
            SeekRel { seconds } => {
                mp(e.command(&["seek", &format!("{seconds:.3}"), "relative+exact"]))
            }
            SeekChapter { delta } => mp(e.command(&["add", "chapter", &delta.to_string()])),
            SetVolume { value } => {
                let v = value.min(130);
                mp(e.set_property("volume", &v.to_string()))?;
                let db = self.db();
                if let Ok(mut s) = db.settings_load() {
                    s.volume = v;
                    let _ = db.settings_save(&s);
                }
                Ok(())
            }
            SetMute { value } => mp(e.set_property("mute", yn(value))),
            SetSpeed { value } => {
                let v = value.clamp(0.1, 8.0);
                mp(e.set_property("speed", &format!("{v:.3}")))?;
                lock(&self.state).speed = v;
                self.update_prefs(|p| {
                    p.speed = if (v - 1.0).abs() < 0.001 {
                        None
                    } else {
                        Some(v)
                    }
                });
                Ok(())
            }
            SetAudioTrack { id } => {
                mp(e.set_property("aid", &id.to_string()))?;
                self.update_prefs(|p| p.audio_track = Some(id));
                Ok(())
            }
            SetSubTrack { id } => {
                mp(e.set_property(
                    "sid",
                    &if id <= 0 {
                        "no".to_string()
                    } else {
                        id.to_string()
                    },
                ))?;
                self.update_prefs(|p| p.sub_track = Some(id.max(0)));
                Ok(())
            }
            SetSubDelay { seconds } => {
                let v = seconds.clamp(-600.0, 600.0);
                mp(e.set_property("sub-delay", &format!("{v:.3}")))?;
                self.update_prefs(|p| p.sub_delay_s = v);
                Ok(())
            }
            SetAudioDelay { seconds } => {
                let v = seconds.clamp(-60.0, 60.0);
                mp(e.set_property("audio-delay", &format!("{v:.3}")))?;
                self.update_prefs(|p| p.audio_delay_s = v);
                Ok(())
            }
            AddSubtitle { path } => {
                let p = Path::new(&path);
                if !p.is_file() || !paths::is_subtitle_ext(p) {
                    return Err(NovaError::NotMedia(format!(
                        "{path} is not a subtitle file"
                    )));
                }
                mp(e.command(&["sub-add", &path, "select"]))?;
                self.emit("player:tracks", json!({ "tracks": self.tracks() }));
                Ok(())
            }
            ApplySubtitleStyle => {
                let s = self.db().settings_load()?;
                self.apply_subtitle_style(&s);
                Ok(())
            }
            FrameStep => {
                let _ = e.set_property("pause", "yes");
                mp(e.command(&["frame-step"]))
            }
            FrameBack => {
                let _ = e.set_property("pause", "yes");
                mp(e.command(&["frame-back-step"]))
            }
            AbCycle => mp(e.command(&["ab-loop"])),
            AbSet { a, b } => {
                mp(e.set_property(
                    "ab-loop-a",
                    &a.map(|v| format!("{v:.3}")).unwrap_or_else(|| "no".into()),
                ))?;
                mp(e.set_property(
                    "ab-loop-b",
                    &b.map(|v| format!("{v:.3}")).unwrap_or_else(|| "no".into()),
                ))
            }
            SetVideoAdjust { name, value } => {
                if !["brightness", "contrast", "saturation", "gamma", "hue"]
                    .contains(&name.as_str())
                {
                    return Err(NovaError::Invalid(format!(
                        "unknown video adjustment '{name}'"
                    )));
                }
                let v = value.clamp(-100, 100);
                mp(e.set_property(&name, &v.to_string()))?;
                self.update_prefs(|p| match name.as_str() {
                    "brightness" => p.brightness = v,
                    "contrast" => p.contrast = v,
                    "saturation" => p.saturation = v,
                    "gamma" => p.gamma = v,
                    _ => {}
                });
                Ok(())
            }
            ResetVideoAdjust => {
                for k in ["brightness", "contrast", "saturation", "gamma", "hue"] {
                    let _ = e.set_property(k, "0");
                }
                self.update_prefs(|p| {
                    p.brightness = 0;
                    p.contrast = 0;
                    p.saturation = 0;
                    p.gamma = 0;
                });
                Ok(())
            }
            SetAspect { value } => {
                let v = valid_aspect(&value)
                    .ok_or_else(|| NovaError::Invalid(format!("invalid aspect ratio '{value}'")))?;
                mp(e.set_property("video-aspect-override", &v))
            }
            SetRotate { degrees } => {
                if ![0, 90, 180, 270].contains(&degrees) {
                    return Err(NovaError::Invalid(
                        "rotation must be 0, 90, 180 or 270".into(),
                    ));
                }
                mp(e.set_property("video-rotate", &degrees.to_string()))
            }
            SetCrop { preset } => {
                let (w, h) = (
                    e.get_u64("video-params/w").unwrap_or(0) as u32,
                    e.get_u64("video-params/h").unwrap_or(0) as u32,
                );
                let value = if w == 0 || h == 0 {
                    String::new()
                } else {
                    crop_rect(&preset, w, h).unwrap_or_default()
                };
                // `video-crop` needs mpv >= 0.38 (all current Windows builds). Report clearly if it is missing.
                e.set_property("video-crop", &value).map_err(|er| {
                    NovaError::Invalid(format!(
                        "This libmpv build does not support cropping ({er})"
                    ))
                })
            }
            SetZoom { percent } => {
                let p = percent.clamp(25.0, 400.0);
                mp(e.set_property("video-zoom", &format!("{:.4}", (p / 100.0).log2())))
            }
            SetDeinterlace { value } => match value.as_str() {
                "on" => mp(e.set_property("deinterlace", "yes")),
                "off" => mp(e.set_property("deinterlace", "no")),
                "auto" => {
                    let interlaced = lock(&self.state)
                        .current
                        .as_ref()
                        .and_then(|c| c.info.as_ref())
                        .and_then(|i| i.primary_video().map(|v| v.interlaced))
                        .unwrap_or(false);
                    mp(e.set_property("deinterlace", yn(interlaced)))
                }
                _ => Err(NovaError::Invalid(
                    "deinterlace must be auto, on or off".into(),
                )),
            },
            SetSharpen { level } => {
                let level = level.min(3);
                if level == 0 {
                    mp(e.set_property("glsl-shaders", ""))?;
                } else {
                    std::fs::create_dir_all(&self.cfg.shader_dir)?;
                    let f = self
                        .cfg
                        .shader_dir
                        .join(format!("nova-sharpen-{level}.glsl"));
                    std::fs::write(&f, sharpen_shader(level))?;
                    mp(e.set_property("glsl-shaders", &f.to_string_lossy()))?;
                }
                let mut s = lock(&self.state);
                s.sharpen = level;
                s.filters_active = level > 0;
                Ok(())
            }
            SetAudioDevice { name } => {
                mp(e.set_property("audio-device", &name))?;
                let db = self.db();
                if let Ok(mut s) = db.settings_load() {
                    s.audio_device = name;
                    let _ = db.settings_save(&s);
                }
                Ok(())
            }
            SetEqualizer { gains } => {
                let af = {
                    let mut s = lock(&self.state);
                    s.eq = gains
                        .iter()
                        .take(10)
                        .map(|g| g.clamp(-12.0, 12.0))
                        .collect();
                    build_af(&s.eq, s.normalize)
                };
                mp(e.set_property("af", &af))
            }
            SetNormalize { value } => {
                let af = {
                    let mut s = lock(&self.state);
                    s.normalize = value;
                    build_af(&s.eq, s.normalize)
                };
                mp(e.set_property("af", &af))
            }
            SetAudioChannels { mode } => {
                let m = valid_channels(&mode).ok_or_else(|| {
                    NovaError::Invalid(format!("unknown channel layout '{mode}'"))
                })?;
                mp(e.set_property("audio-channels", m))
            }
            SetHwdec { mode } => {
                {
                    let db = self.db();
                    let mut s = db.settings_load()?;
                    s.hwdec_mode = mode;
                    db.settings_save(&s)?; // sanitizes: an invalid mode falls back to "auto"
                }
                self.reload_current()
            }
            SetProfile { profile } => {
                lock(&self.state).profile = profile;
                {
                    let db = self.db();
                    let mut s = db.settings_load()?;
                    s.perf_profile = match profile {
                        PerfProfile::Quality => "quality",
                        PerfProfile::Balanced => "balanced",
                        PerfProfile::Performance => "performance",
                        PerfProfile::SoftwareSafe => "software-safe",
                    }
                    .into();
                    db.settings_save(&s)?;
                }
                self.apply_profile(profile);
                Ok(())
            }
            SetLoopFile { value } => {
                mp(e.set_property("loop-file", if value { "inf" } else { "no" }))
            }
        }
    }

    /// Re-open the current file at the current position (decoder / profile changes take effect on load).
    pub fn reload_current(&self) -> Result<()> {
        let Some(path) = self.current_path() else {
            return Ok(());
        };
        let pos = self.engine.get_f64("time-pos");
        let paused = self.engine.get_bool("pause").unwrap_or(false);
        self.open(&path, pos, paused).map(|_| ())
    }

    // ---------------------------------------------------------------- queries

    /// Read-only access to an mpv property (diagnostics and tests).
    pub fn get_property(&self, name: &str) -> Option<String> {
        self.engine.get_property(name)
    }

    pub fn tracks(&self) -> Vec<Track> {
        self.engine
            .get_property("track-list")
            .and_then(|j| tracks_from_mpv(&j).ok())
            .unwrap_or_default()
    }

    pub fn media_info(&self) -> Option<MediaInfo> {
        lock(&self.state)
            .current
            .as_ref()
            .and_then(|c| c.info.clone())
    }

    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        let Some(j) = self.engine.get_property("audio-device-list") else {
            return vec![];
        };
        serde_json::from_str::<Vec<serde_json::Value>>(&j)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| {
                Some(AudioDevice {
                    name: d.get("name")?.as_str()?.into(),
                    description: d
                        .get("description")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .into(),
                })
            })
            .collect()
    }

    pub fn snapshot(&self) -> Snapshot {
        let g = |n: &str| self.engine.get_property(n);
        let mut props = BTreeMap::new();
        for n in [
            "hwdec",
            "hwdec-current",
            "current-vo",
            "video-format",
            "video-codec",
            "container-fps",
            "estimated-vf-fps",
            "frame-drop-count",
            "decoder-frame-drop-count",
            "vo-delayed-frame-count",
            "avsync",
            "file-format",
            "video-params/w",
            "video-params/h",
            "video-params/pixelformat",
            "video-params/hw-pixelformat",
            "video-params/colormatrix",
            "video-params/primaries",
            "video-params/gamma",
            "audio-codec-name",
            "current-ao",
            "audio-params/hr-channels",
            "audio-params/samplerate",
            "gpu-api",
            "scale",
            "demuxer-cache-duration",
            "file-size",
            "video-bitrate",
            "audio-bitrate",
        ] {
            if let Some(v) = g(n) {
                props.insert(n.to_string(), v);
            }
        }
        let s = lock(&self.state);
        Snapshot {
            system: self.shared.system.clone(),
            plan: s.current.as_ref().map(|c| c.plan.clone()),
            profile: s.profile,
            props,
            verdict: s.last_verdict.clone(),
            logs: s.logs.iter().cloned().collect(),
            libmpv_path: self.cfg.libmpv_path.clone(),
            mpv_version: g("mpv-version"),
            api_version: self.engine.api_version(),
            has_ffmpeg: self.shared.tools.ffmpeg.is_some(),
            has_ffprobe: self.shared.tools.ffprobe.is_some(),
        }
    }

    pub fn screenshot(&self) -> Result<String> {
        let (name, pos) = {
            let s = lock(&self.state);
            (
                s.current
                    .as_ref()
                    .map(|c| paths::display_name(&c.path))
                    .unwrap_or_else(|| "Nova".into()),
                self.engine.get_f64("time-pos").unwrap_or(0.0),
            )
        };
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' || c == '.' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        std::fs::create_dir_all(&self.cfg.shots_dir)?;
        let (h, m, sec) = (
            (pos / 3600.0) as u32,
            ((pos % 3600.0) / 60.0) as u32,
            (pos % 60.0) as u32,
        );
        let mut file = self
            .cfg
            .shots_dir
            .join(format!("{safe} {h:02}-{m:02}-{sec:02}.png"));
        let mut n = 2;
        while file.exists() {
            file = self
                .cfg
                .shots_dir
                .join(format!("{safe} {h:02}-{m:02}-{sec:02} ({n}).png"));
            n += 1;
        }
        let f = file.to_string_lossy().into_owned();
        mp(self.engine.command(&["screenshot-to-file", &f, "video"]))?;
        Ok(f)
    }

    pub fn flush_position(&self) {
        let (path, saved) = {
            let mut s = lock(&self.state);
            let Some(c) = s.current.as_ref() else { return };
            let path = c.path.clone();
            let pos = self.engine.get_f64("time-pos");
            let now = s.started.elapsed().as_secs_f64();
            (path, pos.filter(|p| s.saver.should_write(now, *p, true)))
        };
        if let Some(pos) = saved {
            let dur = self.engine.get_f64("duration");
            let _ = self.db().history_save_position(&path, pos, dur);
        }
    }

    pub fn shutdown(&self) {
        self.flush_position();
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.engine.command(&["quit"]);
        self.engine.wakeup();
        if let Some(h) = lock(&self.thread).take() {
            let _ = h.join();
        }
    }

    // ---------------------------------------------------------------- event loop

    fn event_loop(self: Arc<Self>) {
        let mut last_tick = Instant::now();
        while !self.stop.load(Ordering::SeqCst) {
            let ev = self.engine.wait_event(0.25);
            match ev {
                Event::Shutdown => break,
                Event::None => {}
                Event::PropertyChange { name, value } => self.on_property(&name, value),
                Event::FileLoaded => self.on_file_loaded(),
                Event::EndFile { reason, error } => self.on_end_file(reason, error),
                Event::Log {
                    level,
                    prefix,
                    text,
                } => {
                    let mut s = lock(&self.state);
                    s.logs.push_back(format!("[{level}] {prefix}: {text}"));
                    while s.logs.len() > 60 {
                        s.logs.pop_front();
                    }
                }
                Event::Seek => self.emit("player:seeking", json!({})),
                Event::PlaybackRestart => self.emit("player:restart", json!({})),
                _ => {}
            }
            if last_tick.elapsed() >= Duration::from_secs(1) {
                last_tick = Instant::now();
                self.on_tick();
            }
        }
    }

    fn on_property(&self, name: &str, value: Option<String>) {
        match name {
            "time-pos" => {
                let Some(pos) = value.as_deref().and_then(|v| v.parse::<f64>().ok()) else {
                    return;
                };
                let (emit_now, save) = {
                    let mut s = lock(&self.state);
                    let emit_now = s
                        .last_time_emit
                        .is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
                    if emit_now {
                        s.last_time_emit = Some(Instant::now());
                    }
                    let now = s.started.elapsed().as_secs_f64();
                    let save = s
                        .current
                        .as_ref()
                        .map(|c| c.path.clone())
                        .filter(|_| s.saver.should_write(now, pos, false));
                    (emit_now, save)
                };
                if let Some(path) = save {
                    let dur = self.engine.get_f64("duration");
                    let _ = self.db().history_save_position(&path, pos, dur);
                }
                if emit_now {
                    self.emit("player:prop", json!({ "name": name, "value": value }));
                }
            }
            "pause" => {
                let paused = value.as_deref() == Some("yes");
                lock(&self.state).paused = paused;
                if paused {
                    self.flush_position();
                }
                self.emit("player:prop", json!({ "name": name, "value": value }));
            }
            "eof-reached" => {
                self.emit("player:prop", json!({ "name": name, "value": value }));
                if value.as_deref() == Some("yes") {
                    self.flush_position();
                    // Finished: store position 0 so the next open starts over rather than "resuming" at the end.
                    if let Some(path) = self.current_path() {
                        let _ = self.db().history_save_position(&path, 0.0, None);
                    }
                    self.emit("player:ended", json!({}));
                }
            }
            "track-list" => self.emit("player:tracks", json!({ "tracks": self.tracks() })),
            _ => self.emit("player:prop", json!({ "name": name, "value": value })),
        }
    }

    fn on_file_loaded(&self) {
        let Some((path, info)) = lock(&self.state)
            .current
            .as_ref()
            .map(|c| (c.path.clone(), c.info.clone()))
        else {
            return;
        };
        let settings = self.db().settings_load().unwrap_or_default();
        let prefs = self.db().prefs_get(&path).ok().flatten();

        // External subtitles next to the file are added (cached, not selected) so our own selection logic decides.
        for sub in paths::find_external_subs(Path::new(&path)) {
            let _ = self
                .engine
                .command(&["sub-add", &sub.to_string_lossy(), "cached"]);
        }
        let tracks = self.tracks();
        let audio: Vec<_> = tracks
            .iter()
            .filter(|t| t.kind == "audio")
            .map(|t| t.lite())
            .collect();
        let subs: Vec<_> = tracks
            .iter()
            .filter(|t| t.kind == "sub")
            .map(|t| t.lite())
            .collect();

        if let Some(id) = pick_audio(
            &audio,
            prefs.as_ref().and_then(|p| p.audio_track),
            &settings.preferred_audio_langs,
        ) {
            let _ = self.engine.set_property("aid", &id.to_string());
        }
        let mut sid = pick_subtitle(
            &subs,
            prefs.as_ref().and_then(|p| p.sub_track),
            &settings.preferred_sub_langs,
            settings.subtitles_by_default,
        );
        if sid == 0
            && settings.subtitles_by_default
            && prefs.as_ref().and_then(|p| p.sub_track).is_none()
        {
            if let Some(ext) = tracks.iter().find(|t| t.kind == "sub" && t.external) {
                sid = ext.id;
            }
        }
        let _ = self.engine.set_property(
            "sid",
            &if sid == 0 {
                "no".to_string()
            } else {
                sid.to_string()
            },
        );

        if let Some(p) = &prefs {
            if p.sub_delay_s != 0.0 {
                let _ = self
                    .engine
                    .set_property("sub-delay", &format!("{:.3}", p.sub_delay_s));
            }
            if p.audio_delay_s != 0.0 {
                let _ = self
                    .engine
                    .set_property("audio-delay", &format!("{:.3}", p.audio_delay_s));
            }
        } else {
            let _ = self.engine.set_property("sub-delay", "0");
            let _ = self.engine.set_property("audio-delay", "0");
        }

        let duration = self.engine.get_f64("duration");
        if let Some(d) = duration {
            let db = self.db();
            let _ = db.history_save_position(
                &path,
                db.history_get(&path)
                    .ok()
                    .flatten()
                    .map(|h| h.position_s)
                    .unwrap_or(0.0),
                Some(d),
            );
        }
        let tracks = self.tracks();
        let plan = lock(&self.state).current.as_ref().map(|c| c.plan.clone());
        self.emit(
            "player:loaded",
            json!({
                "path": path,
                "name": paths::display_name(&path),
                "duration": duration,
                "tracks": tracks,
                "plan": plan,
                "media_info": info,
                "chapters": self.engine.get_property("chapter-list").and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()),
            }),
        );
        self.spawn_thumbnails(path, duration, info);
    }

    /// Dashboard thumbnail + timeline sprite, generated once per file in a low-priority background thread.
    fn spawn_thumbnails(&self, path: String, duration: Option<f64>, info: Option<MediaInfo>) {
        let Some(ffmpeg_bin) = self.shared.tools.ffmpeg.clone() else {
            return;
        };
        let Some(duration) = duration.filter(|d| *d > 1.0) else {
            return;
        };
        // Audio-only files have nothing to thumbnail.
        let video = info.as_ref().and_then(|i| i.primary_video().cloned());
        if info.is_some() && video.is_none() {
            return;
        }
        {
            let mut inflight = lock(&self.inflight);
            if inflight.contains(&path) {
                return;
            }
            inflight.push(path.clone());
        }
        let inflight = self.inflight.clone();
        let (dir, emit, db, settings_mb) = (
            self.cfg.thumbs_dir.clone(),
            self.shared.emit.clone(),
            self.shared.db.clone(),
            self.db()
                .settings_load()
                .map(|s| s.thumb_cache_mb)
                .unwrap_or(256),
        );
        let aspect = video
            .as_ref()
            .filter(|v| v.height > 0)
            .map(|v| v.width as f64 / v.height as f64)
            .unwrap_or(16.0 / 9.0);
        let _ = std::thread::Builder::new()
            .name("nova-thumbs".into())
            .spawn(move || {
                let meta = std::fs::metadata(&path).ok();
                let mtime = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let size = meta.map(|m| m.len()).unwrap_or(0);
                let thumb = dir.join(format!(
                    "{}.jpg",
                    thumbcache::cache_key(&path, mtime, size, "poster")
                ));
                let sprite = dir.join(format!(
                    "{}.jpg",
                    thumbcache::cache_key(&path, mtime, size, "sprite")
                ));
                if !thumb.exists()
                    && ffmpeg::thumbnail(
                        &ffmpeg_bin,
                        Path::new(&path),
                        &thumb,
                        (duration * 0.1).min(60.0),
                        480,
                        Duration::from_secs(30),
                    )
                    .is_err()
                {
                    // Some files have no decodable frame at 10 %; try the very start before giving up.
                    let _ = ffmpeg::thumbnail(
                        &ffmpeg_bin,
                        Path::new(&path),
                        &thumb,
                        0.0,
                        480,
                        Duration::from_secs(30),
                    );
                }
                if thumb.exists() {
                    let t = thumb.to_string_lossy().into_owned();
                    let _ = lock(&db).history_set_thumb(&path, Some(&t));
                    emit("player:thumb", json!({ "path": path, "thumb": t }));
                }
                let sp: Option<Sprite> = if sprite.exists() {
                    // Recompute metadata for an existing sprite (geometry is deterministic from duration/aspect).
                    ffmpeg::sprite_meta(&sprite, duration, aspect)
                } else {
                    ffmpeg::sprite(
                        &ffmpeg_bin,
                        Path::new(&path),
                        &sprite,
                        duration,
                        aspect,
                        Duration::from_secs(180),
                    )
                    .ok()
                };
                if let Some(sp) = sp {
                    emit("player:sprite", json!({ "path": path, "sprite": sp }));
                }
                let _ = thumbcache::enforce_limit(&dir, settings_mb as u64 * 1024 * 1024);
                lock(&inflight).retain(|p| *p != path);
            });
    }

    fn on_end_file(&self, reason: EndReason, error: Option<String>) {
        if reason != EndReason::Error {
            return;
        }
        let (logs, info, path) = {
            let s = lock(&self.state);
            (
                s.logs.iter().cloned().collect::<Vec<_>>(),
                s.current.as_ref().and_then(|c| c.info.clone()),
                s.current.as_ref().map(|c| c.path.clone()),
            )
        };
        let err = error.unwrap_or_else(|| "unknown error".into());
        let x: Explanation = explain_failure(&err, &logs, info.as_ref());
        self.emit(
            "player:error",
            json!({ "path": path, "error": err, "explanation": x, "logs": logs }),
        );
    }

    fn on_tick(&self) {
        let playing =
            !lock(&self.state).paused && self.engine.get_bool("idle-active") != Some(true);
        if !playing {
            return;
        }
        let e = &self.engine;
        let sample = {
            let s = lock(&self.state);
            Sample {
                t_s: s.started.elapsed().as_secs_f64(),
                frames: e.get_u64("estimated-frame-number").unwrap_or(0),
                vo_drops: e.get_u64("frame-drop-count").unwrap_or(0),
                dec_drops: e.get_u64("decoder-frame-drop-count").unwrap_or(0),
                avsync_s: e.get_f64("avsync"),
            }
        };
        let hw_cur = e.get_property("hwdec-current");
        let verdict = {
            let mut s = lock(&self.state);
            s.samples.push_back(sample);
            while s.samples.len() > 40 {
                s.samples.pop_front();
            }
            let Some(cur) = s.current.as_ref() else {
                return;
            };
            let samples: Vec<Sample> = s.samples.iter().cloned().collect();
            let requested = e.get_property("hwdec").unwrap_or_default();
            let v = diag::analyze(&DiagInput {
                samples: &samples,
                video: cur.info.as_ref().and_then(|i| i.primary_video()),
                hwdec_requested: &requested,
                hwdec_current: hw_cur.as_deref(),
                expect_software: cur.plan.expect_software,
                profile: s.profile,
                speed: s.speed,
                filters_active: s.filters_active,
                playing: true,
            });
            s.last_verdict = Some(v.clone());
            v
        };
        self.emit(
            "player:stats",
            json!({
                "verdict": verdict,
                "hwdec_current": hw_cur,
                "vo": e.get_property("current-vo"),
                "fps": e.get_f64("estimated-vf-fps"),
            }),
        );
    }

    pub fn recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        self.db().history_recent(limit)
    }
}

fn yn(b: bool) -> &'static str {
    if b {
        "yes"
    } else {
        "no"
    }
}
