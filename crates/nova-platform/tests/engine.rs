//! Integration tests against the REAL libmpv (headless: vo=null, ao=null) and real ffmpeg-generated media.
//! They skip (with a message) when libmpv or ffmpeg is not installed, so CI on bare machines stays green.

use nova_core::mediainfo::tracks_from_mpv;
use nova_platform::ffmpeg;
use nova_platform::mpv::{EndReason, Engine, Event, MpvLib};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn engine() -> Option<Arc<Engine>> {
    let lib = match MpvLib::load(&[]) {
        Ok(l) => Arc::new(l),
        Err(e) => {
            eprintln!("SKIP: {e}");
            return None;
        }
    };
    let opts: Vec<(&str, String)> = [
        ("config", "no"),
        ("vo", "null"),
        ("ao", "null"),
        ("idle", "yes"),
        ("keep-open", "yes"),
        ("terminal", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("hwdec", "no"),
        ("sub-auto", "no"),
        ("input-default-bindings", "no"),
    ]
    .iter()
    .map(|(k, v)| (*k, v.to_string()))
    .collect();
    let e = Engine::new(lib, &opts).expect("engine init");
    for p in ["time-pos", "duration", "pause", "eof-reached", "track-list"] {
        e.observe(1, p).unwrap();
    }
    e.request_log_messages("warn").unwrap();
    Some(e)
}

fn make_video(dir: &Path, secs: u32) -> Option<PathBuf> {
    let ff = ffmpeg::find_tool("ffmpeg", &[])?;
    let out = dir.join("clip ü 映画.mp4"); // spaces + unicode on purpose
    let st = Command::new(ff)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc=duration={secs}:size=320x240:rate=25"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={secs}"))
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&out)
        .status()
        .ok()?;
    st.success().then_some(out)
}

/// Pump events until `pred` returns Some or the timeout expires.
fn wait_for<T>(e: &Engine, secs: u64, mut pred: impl FnMut(&Event) -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        let ev = e.wait_event(0.1);
        if let Some(t) = pred(&ev) {
            return Some(t);
        }
    }
    None
}

#[test]
fn plays_seeks_reads_tracks_and_ends() {
    let Some(e) = engine() else { return };
    let dir = tempfile::tempdir().unwrap();
    let Some(video) = make_video(dir.path(), 3) else {
        eprintln!("SKIP: ffmpeg not available");
        return;
    };
    let vs = video.to_string_lossy().into_owned();
    e.command(&["loadfile", &vs, "replace"]).unwrap();
    wait_for(&e, 15, |ev| matches!(ev, Event::FileLoaded).then_some(())).expect("FileLoaded");

    let dur = e.get_f64("duration").expect("duration");
    assert!((dur - 3.0).abs() < 0.3, "duration {dur}");

    // Track list -> nova-core parser -> UI tracks.
    let tracks = tracks_from_mpv(&e.get_property("track-list").unwrap()).unwrap();
    assert_eq!(tracks.iter().filter(|t| t.kind == "video").count(), 1);
    assert_eq!(tracks.iter().filter(|t| t.kind == "audio").count(), 1);
    let v = tracks.iter().find(|t| t.kind == "video").unwrap();
    assert_eq!(v.detail.as_deref(), Some("320×240 · 25 fps"));

    // Software decoding is reported honestly.
    assert!(matches!(
        e.get_property("hwdec-current").as_deref(),
        None | Some("no") | Some("")
    ));
    assert_eq!(e.get_property("video-params/w").as_deref(), Some("320"));

    // Seek.
    e.set_property("pause", "yes").unwrap();
    e.command(&["seek", "1.5", "absolute+exact"]).unwrap();
    wait_for(&e, 10, |ev| {
        matches!(ev, Event::PlaybackRestart).then_some(())
    })
    .expect("PlaybackRestart after seek");
    let pos = e.get_f64("time-pos").unwrap();
    assert!((pos - 1.5).abs() < 0.1, "pos {pos}");

    // Speed, volume, A-B loop props round-trip.
    e.set_property("speed", "2").unwrap();
    assert_eq!(e.get_f64("speed"), Some(2.0));
    e.set_property("ab-loop-a", "0.5").unwrap();
    e.set_property("ab-loop-b", "1.0").unwrap();
    assert_eq!(e.get_f64("ab-loop-b"), Some(1.0));
    e.set_property("ab-loop-a", "no").unwrap();
    e.set_property("ab-loop-b", "no").unwrap();

    // Frame stepping advances by one frame (1/25 s).
    let before = e.get_f64("time-pos").unwrap();
    e.command(&["frame-step"]).unwrap();
    wait_for(&e, 5, |ev| {
        matches!(ev, Event::PlaybackRestart).then_some(())
    });
    let after = e.get_f64("time-pos").unwrap();
    assert!(
        after > before && after - before < 0.2,
        "{before} -> {after}"
    );

    // External subtitle.
    let srt = dir.path().join("clip.srt");
    std::fs::write(&srt, "1\n00:00:00,500 --> 00:00:02,000\nHello Nova\n").unwrap();
    e.command(&["sub-add", &srt.to_string_lossy(), "select"])
        .unwrap();
    let tracks = tracks_from_mpv(&e.get_property("track-list").unwrap()).unwrap();
    let sub = tracks
        .iter()
        .find(|t| t.kind == "sub")
        .expect("subtitle track added");
    assert!(sub.external && sub.selected);
    e.set_property("sub-delay", "0.25").unwrap();
    assert_eq!(e.get_f64("sub-delay"), Some(0.25));
    e.set_property("sid", "no").unwrap();

    // Play out: with keep-open the end shows up as eof-reached, not end-file.
    e.set_property("speed", "1").unwrap();
    e.command(&["seek", "2.5", "absolute+exact"]).unwrap();
    e.set_property("pause", "no").unwrap();
    let mut eof = false;
    wait_for(&e, 10, |ev| {
        if let Event::PropertyChange { name, value } = ev {
            if name == "eof-reached" && value.as_deref() == Some("yes") {
                eof = true;
                return Some(());
            }
        }
        None
    });
    assert!(eof, "eof-reached never became yes");
}

#[test]
fn missing_file_reports_error_and_log() {
    let Some(e) = engine() else { return };
    e.command(&["loadfile", "/definitely/not/here.mp4", "replace"])
        .unwrap();
    let mut logs: Vec<String> = vec![];
    let end = wait_for(&e, 10, |ev| match ev {
        Event::Log { text, .. } => {
            logs.push(text.clone());
            None
        }
        Event::EndFile { reason, error } => Some((*reason, error.clone())),
        _ => None,
    })
    .expect("EndFile");
    assert_eq!(end.0, EndReason::Error);
    assert!(end.1.is_some());
}

#[test]
fn garbage_file_is_rejected_with_explainable_error() {
    let Some(e) = engine() else { return };
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("not video.mkv");
    std::fs::write(&p, b"this is definitely not a video container").unwrap();
    e.command(&["loadfile", &p.to_string_lossy(), "replace"])
        .unwrap();
    let mut logs: Vec<String> = vec![];
    let end = wait_for(&e, 10, |ev| match ev {
        Event::Log { text, .. } => {
            logs.push(text.clone());
            None
        }
        Event::EndFile { reason, error } => Some((*reason, error.clone())),
        _ => None,
    })
    .expect("EndFile");
    assert_eq!(end.0, EndReason::Error);
    let err = end.1.expect("error text");
    // Drain trailing log lines (they may arrive after end-file).
    wait_for(&e, 1, |ev| {
        if let Event::Log { text, .. } = ev {
            logs.push(text.clone());
        }
        None::<()>
    });
    let x = nova_core::explain::explain_failure(&err, &logs, None);
    assert_eq!(x.code, "format", "error={err:?} logs={logs:?}");
}

#[test]
fn nul_bytes_are_rejected_not_crashing() {
    let Some(e) = engine() else { return };
    assert!(e.command(&["loadfile", "a\0b"]).is_err());
    assert!(e.set_property("volume", "50").is_ok());
    assert!(e.set_property("no-such-property", "1").is_err());
}

#[test]
fn ffprobe_and_thumbnails_work() {
    let (Some(ffmpeg_bin), Some(ffprobe_bin)) = (
        ffmpeg::find_tool("ffmpeg", &[]),
        ffmpeg::find_tool("ffprobe", &[]),
    ) else {
        eprintln!("SKIP: ffmpeg/ffprobe missing");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let Some(video) = make_video(dir.path(), 6) else {
        return;
    };
    let info = ffmpeg::probe(&ffprobe_bin, &video, Duration::from_secs(20)).unwrap();
    assert_eq!(info.video[0].codec, "h264");
    assert_eq!((info.video[0].width, info.video[0].height), (320, 240));
    assert_eq!(info.audio[0].codec, "aac");
    assert!((info.duration_s.unwrap() - 6.0).abs() < 0.3);

    let t = dir.path().join("t.jpg");
    ffmpeg::thumbnail(&ffmpeg_bin, &video, &t, 1.0, 160, Duration::from_secs(20)).unwrap();
    assert!(std::fs::metadata(&t).unwrap().len() > 100);

    let sp = ffmpeg::sprite(
        &ffmpeg_bin,
        &video,
        &dir.path().join("s.jpg"),
        6.0,
        320.0 / 240.0,
        Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(
        (sp.cols, sp.rows, sp.thumb_w, sp.thumb_h),
        (10, 10, 160, 120)
    );
    assert!(sp.count >= 5);

    // Probing garbage must give a clear error, never a panic.
    let junk = dir.path().join("junk.mp4");
    std::fs::write(&junk, b"nope").unwrap();
    assert!(ffmpeg::probe(&ffprobe_bin, &junk, Duration::from_secs(10)).is_err());
}
