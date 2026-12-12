//! End-to-end tests of the player controller against the real libmpv (headless) and real media.

use nova_core::db::Database;
use nova_core::hwdec::SystemInfo;
use nova_core::settings::Settings;
use nova_platform::ffmpeg;
use nova_platform::mpv::MpvLib;
use nova_platform::player::{Emit, Player, PlayerCmd, PlayerConfig, Shared, Tools};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Events = Arc<Mutex<Vec<(String, Value)>>>;

struct Rig {
    player: Arc<Player>,
    events: Events,
    db: Arc<Mutex<Database>>,
    dir: tempfile::TempDir,
}

fn rig(settings: Option<Settings>) -> Option<Rig> {
    let lib = Arc::new(MpvLib::load(&[]).map_err(|e| eprintln!("SKIP: {e}")).ok()?);
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Mutex::new(
        Database::open(&dir.path().join("nova.db")).unwrap(),
    ));
    if let Some(s) = settings {
        db.lock().unwrap().settings_save(&s).unwrap();
    }
    let events: Events = Arc::new(Mutex::new(vec![]));
    let ev2 = events.clone();
    let emit: Emit = Arc::new(move |n, v| ev2.lock().unwrap().push((n.to_string(), v)));
    let tools = Tools {
        ffmpeg: ffmpeg::find_tool("ffmpeg", &[]),
        ffprobe: ffmpeg::find_tool("ffprobe", &[]),
    };
    let system: SystemInfo = nova_platform::sysinfo::collect();
    let cfg = PlayerConfig {
        wid: None,
        headless: true,
        thumbs_dir: dir.path().join("thumbs"),
        shots_dir: dir.path().join("shots"),
        shader_dir: dir.path().join("shaders"),
        libmpv_path: lib.loaded_from.clone(),
    };
    let player = Player::start(
        lib,
        cfg,
        Shared {
            db: db.clone(),
            emit,
            tools,
            system,
        },
        None,
    )
    .unwrap();
    Some(Rig {
        player,
        events,
        db,
        dir,
    })
}

fn wait_event(events: &Events, name: &str, secs: u64, from: usize) -> Option<(usize, Value)> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        {
            let ev = events.lock().unwrap();
            if let Some((i, (_, v))) = ev
                .iter()
                .enumerate()
                .skip(from)
                .find(|(_, (n, _))| n == name)
            {
                return Some((i, v.clone()));
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

fn count(events: &Events) -> usize {
    events.lock().unwrap().len()
}

/// 20 s clip with two audio tracks (eng, jpn) and an external .srt beside it.
fn make_clip(dir: &Path) -> Option<PathBuf> {
    let ff = ffmpeg::find_tool("ffmpeg", &[])?;
    let out = dir.join("Show S01E02 ü.mkv");
    let ok = Command::new(ff)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=20:size=640x360:rate=25",
        ])
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=20",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880:duration=20",
        ])
        .args([
            "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-pix_fmt", "yuv420p",
            "-c:a", "aac",
        ])
        .args([
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=jpn",
        ])
        .arg(&out)
        .status()
        .ok()?
        .success();
    if !ok {
        return None;
    }
    std::fs::write(
        dir.path_ext("Show S01E02 ü.en.srt"),
        "1\n00:00:00,500 --> 00:00:03,000\nHello\n",
    )
    .unwrap();
    Some(out)
}

trait PathExt {
    fn path_ext(&self, n: &str) -> PathBuf;
}
impl PathExt for Path {
    fn path_ext(&self, n: &str) -> PathBuf {
        self.join(n)
    }
}

#[test]
fn open_play_remember_resume() {
    let Some(r) = rig(None) else { return };
    let Some(clip) = make_clip(r.dir.path()) else {
        return eprintln!("SKIP: no ffmpeg");
    };
    let path = clip.to_string_lossy().into_owned();

    let res = r.player.open(&path, None, false).unwrap();
    assert_eq!(res.name, "Show S01E02 ü");
    assert!(res.media_info.is_some(), "ffprobe pre-probe used");
    assert!(res.plan.expect_software || res.plan.candidates.contains(&"no".to_string()));

    let (_, loaded) = wait_event(&r.events, "player:loaded", 15, 0).expect("player:loaded");
    let tracks = loaded["tracks"].as_array().unwrap();
    assert_eq!(tracks.iter().filter(|t| t["kind"] == "audio").count(), 2);
    let sub = tracks
        .iter()
        .find(|t| t["kind"] == "sub")
        .expect("external subtitle auto-added");
    assert_eq!(sub["external"], true);
    assert!((loaded["duration"].as_f64().unwrap() - 20.0).abs() < 0.5);

    // Default selection follows preferred language (eng): first audio track selected, subtitles off by default.
    let sel: Vec<_> = r
        .player
        .tracks()
        .into_iter()
        .filter(|t| t.selected)
        .map(|t| (t.kind, t.id))
        .collect();
    assert!(sel.contains(&("audio".into(), 1)));
    assert!(!sel.iter().any(|(k, _)| k == "sub"));

    // History row exists.
    assert_eq!(
        r.db.lock().unwrap().history_recent(5).unwrap()[0].path,
        path
    );

    // User picks Japanese audio -> remembered per file.
    r.player.handle(PlayerCmd::SetAudioTrack { id: 2 }).unwrap();
    r.player
        .handle(PlayerCmd::SetSubDelay { seconds: 1.25 })
        .unwrap();
    assert_eq!(
        r.db.lock()
            .unwrap()
            .prefs_get(&path)
            .unwrap()
            .unwrap()
            .audio_track,
        Some(2)
    );

    // Seek, then the position is persisted on pause/flush and offered for resume.
    r.player
        .handle(PlayerCmd::SeekAbs {
            seconds: 8.0,
            exact: true,
        })
        .unwrap();
    wait_event(&r.events, "player:restart", 10, 0).unwrap();
    r.player
        .handle(PlayerCmd::SetPause { value: true })
        .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    r.player.flush_position();
    let h = r.db.lock().unwrap().history_get(&path).unwrap().unwrap();
    assert!((h.position_s - 8.0).abs() < 0.3, "saved {}", h.position_s);
    assert!(h.resume_position().is_some(), "entry: {h:?}");

    // Reopen: resumes, restores Japanese audio and the subtitle delay.
    let from = count(&r.events);
    let res = r.player.open(&path, None, true).unwrap();
    assert!((res.resume_s.unwrap() - 8.0).abs() < 0.3);
    wait_event(&r.events, "player:loaded", 15, from).expect("second load");
    let sel: Vec<_> = r
        .player
        .tracks()
        .into_iter()
        .filter(|t| t.selected && t.kind == "audio")
        .map(|t| t.id)
        .collect();
    assert_eq!(sel, vec![2], "remembered audio track restored");
    assert_eq!(
        r.player
            .get_property("sub-delay")
            .and_then(|v| v.parse::<f64>().ok()),
        Some(1.25)
    );
    let pos: f64 = r.player.get_property("time-pos").unwrap().parse().unwrap();
    assert!((pos - 8.0).abs() < 0.5, "resumed at {pos}");

    // Thumbnails are generated in the background and the history row points at one.
    let (_, th) = wait_event(&r.events, "player:thumb", 30, 0).expect("player:thumb");
    assert!(Path::new(th["thumb"].as_str().unwrap()).is_file());
    let (_, sp) = wait_event(&r.events, "player:sprite", 60, 0).expect("player:sprite");
    assert_eq!(sp["sprite"]["cols"], 10);

    r.player.shutdown();
}

#[test]
fn controls_validate_and_apply() {
    let Some(r) = rig(None) else { return };
    let Some(clip) = make_clip(r.dir.path()) else {
        return eprintln!("SKIP: no ffmpeg");
    };
    let path = clip.to_string_lossy().into_owned();
    r.player.open(&path, None, true).unwrap();
    wait_event(&r.events, "player:loaded", 15, 0).expect("loaded");

    let p = &r.player;
    p.handle(PlayerCmd::SetSpeed { value: 1.5 }).unwrap();
    assert_eq!(
        p.get_property("speed").unwrap().parse::<f64>().unwrap(),
        1.5
    );
    p.handle(PlayerCmd::SetVolume { value: 9999 }).unwrap();
    assert_eq!(
        p.get_property("volume").unwrap().parse::<f64>().unwrap(),
        130.0,
        "volume clamped to 130"
    );
    p.handle(PlayerCmd::SetVideoAdjust {
        name: "brightness".into(),
        value: 20,
    })
    .unwrap();
    assert_eq!(
        p.get_property("brightness")
            .unwrap()
            .parse::<f64>()
            .unwrap(),
        20.0
    );
    assert!(
        p.handle(PlayerCmd::SetVideoAdjust {
            name: "vf".into(),
            value: 1
        })
        .is_err(),
        "unknown adjustment rejected"
    );
    p.handle(PlayerCmd::SetAspect {
        value: "16:9".into(),
    })
    .unwrap();
    assert!(p
        .handle(PlayerCmd::SetAspect {
            value: "x;y".into()
        })
        .is_err());
    p.handle(PlayerCmd::SetRotate { degrees: 90 }).unwrap();
    assert!(p.handle(PlayerCmd::SetRotate { degrees: 45 }).is_err());
    p.handle(PlayerCmd::SetAudioChannels {
        mode: "stereo".into(),
    })
    .unwrap();
    assert!(p
        .handle(PlayerCmd::SetAudioChannels {
            mode: "bogus".into()
        })
        .is_err());
    p.handle(PlayerCmd::SetDeinterlace { value: "on".into() })
        .unwrap();
    p.handle(PlayerCmd::SetZoom { percent: 200.0 }).unwrap();
    assert!(
        (p.get_property("video-zoom")
            .unwrap()
            .parse::<f64>()
            .unwrap()
            - 1.0)
            .abs()
            < 0.01
    );
    p.handle(PlayerCmd::AbSet {
        a: Some(1.0),
        b: Some(2.0),
    })
    .unwrap();
    assert_eq!(
        p.get_property("ab-loop-b").unwrap().parse::<f64>().unwrap(),
        2.0
    );
    p.handle(PlayerCmd::AbSet { a: None, b: None }).unwrap();

    // Equalizer builds a filter chain that libmpv accepts; zero gains clear it again.
    p.handle(PlayerCmd::SetEqualizer {
        gains: vec![0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -3.0],
    })
    .unwrap();
    assert!(p.get_property("af").unwrap_or_default().contains("lavfi"));
    p.handle(PlayerCmd::SetNormalize { value: true }).unwrap();
    p.handle(PlayerCmd::SetEqualizer {
        gains: vec![0.0; 10],
    })
    .unwrap();
    p.handle(PlayerCmd::SetNormalize { value: false }).unwrap();

    // Frame stepping leaves the player paused.
    p.handle(PlayerCmd::FrameStep).unwrap();
    p.handle(PlayerCmd::FrameBack).unwrap();
    assert_eq!(p.get_property("pause").as_deref(), Some("yes"));

    // Subtitle add rejects non-subtitle files.
    let junk = r.dir.path().join("x.txt");
    std::fs::write(&junk, "x").unwrap();
    assert!(p
        .handle(PlayerCmd::AddSubtitle {
            path: junk.to_string_lossy().into_owned()
        })
        .is_err());
    p.handle(PlayerCmd::ApplySubtitleStyle).unwrap();

    // Sharpen writes a shader and points mpv at it, 0 clears.
    p.handle(PlayerCmd::SetSharpen { level: 2 }).unwrap();
    assert!(r.dir.path().join("shaders/nova-sharpen-2.glsl").is_file());
    p.handle(PlayerCmd::SetSharpen { level: 0 }).unwrap();

    let snap = p.snapshot();
    assert_eq!(
        snap.props.get("current-vo").map(String::as_str),
        Some("null")
    );
    assert!(snap.mpv_version.unwrap().starts_with("mpv"));
    assert!(snap.plan.is_some());
    p.shutdown();
}

#[test]
fn errors_are_explained() {
    let Some(r) = rig(None) else { return };
    let missing = r.dir.path().join("nope.mp4");
    assert!(matches!(
        r.player.open(&missing.to_string_lossy(), None, false),
        Err(nova_core::NovaError::NotFound(_))
    ));
    assert!(
        r.player
            .open(&r.dir.path().to_string_lossy(), None, false)
            .is_err(),
        "folders rejected"
    );

    let junk = r.dir.path().join("fake video.mkv");
    std::fs::write(&junk, b"definitely not matroska").unwrap();
    r.player.open(&junk.to_string_lossy(), None, false).unwrap();
    let (_, err) = wait_event(&r.events, "player:error", 15, 0).expect("player:error");
    assert_eq!(err["explanation"]["code"], "format", "{err}");
    assert!(!err["explanation"]["suggestions"]
        .as_array()
        .unwrap()
        .is_empty());
    r.player.shutdown();
}

#[test]
fn history_disabled_and_stats_flow() {
    let mut s = Settings::default();
    s.history_enabled = false;
    let Some(r) = rig(Some(s)) else { return };
    let Some(clip) = make_clip(r.dir.path()) else {
        return eprintln!("SKIP: no ffmpeg");
    };
    r.player.open(&clip.to_string_lossy(), None, false).unwrap();
    wait_event(&r.events, "player:loaded", 15, 0).expect("loaded");
    assert!(
        r.db.lock().unwrap().history_recent(5).unwrap().is_empty(),
        "privacy setting respected"
    );
    // While playing, diagnostics arrive roughly once a second.
    let (_, st) = wait_event(&r.events, "player:stats", 8, 0).expect("player:stats");
    assert_eq!(st["verdict"]["level"], "ok");
    r.player.shutdown();
}
