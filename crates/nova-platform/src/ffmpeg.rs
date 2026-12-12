//! Optional ffprobe/ffmpeg sidecars: pre-play probing, dashboard thumbnails, timeline preview sprites.
//! Nothing here is required for playback; callers degrade gracefully when the tools are absent.
//! Processes are spawned directly with an argument vector (no shell), hidden on Windows, at below-normal priority,
//! and killed on timeout.

use nova_core::mediainfo::{from_ffprobe_json, MediaInfo};
use nova_core::{NovaError, Result};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

/// Look in each directory (and its `bin/` subfolder), then on PATH.
pub fn find_tool(base: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let name = exe_name(base);
    for d in dirs {
        for p in [d.join(&name), d.join("bin").join(&name)] {
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

fn configure(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

pub struct Output {
    pub status_ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

pub fn run(mut cmd: Command, timeout: Duration) -> Result<Output> {
    configure(&mut cmd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut so = child.stdout.take().expect("piped");
    let mut se = child.stderr.take().expect("piped");
    let t_out = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = so.read_to_end(&mut v);
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = vec![];
        let _ = se.read_to_end(&mut v);
        v
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).into_owned();
    match status {
        Some(s) => Ok(Output {
            status_ok: s.success(),
            stdout,
            stderr,
        }),
        None => Err(NovaError::Invalid(format!(
            "tool timed out after {}s",
            timeout.as_secs()
        ))),
    }
}

pub fn probe(ffprobe: &Path, file: &Path, timeout: Duration) -> Result<MediaInfo> {
    let mut c = Command::new(ffprobe);
    c.args([
        "-v",
        "error",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        "-show_chapters",
        "-i",
    ])
    .arg(file);
    let out = run(c, timeout)?;
    if !out.status_ok {
        return Err(NovaError::NotMedia(format!(
            "ffprobe could not read the file: {}",
            out.stderr.lines().next().unwrap_or("unknown error")
        )));
    }
    from_ffprobe_json(&String::from_utf8_lossy(&out.stdout))
}

/// One JPEG frame at `at_s`, `width` px wide.
pub fn thumbnail(
    ffmpeg: &Path,
    file: &Path,
    out: &Path,
    at_s: f64,
    width: u32,
    timeout: Duration,
) -> Result<()> {
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut c = Command::new(ffmpeg);
    c.args([
        "-v",
        "error",
        "-y",
        "-ss",
        &format!("{:.3}", at_s.max(0.0)),
        "-i",
    ])
    .arg(file)
    .args([
        "-frames:v",
        "1",
        "-an",
        "-sn",
        "-dn",
        "-vf",
        &format!("scale={}:-2", width.clamp(32, 1920)),
        "-q:v",
        "4",
    ])
    .arg(out);
    let o = run(c, timeout)?;
    if !o.status_ok || !out.is_file() {
        return Err(NovaError::Invalid(format!(
            "thumbnail failed: {}",
            o.stderr.lines().last().unwrap_or("")
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sprite {
    pub path: String,
    pub cols: u32,
    pub rows: u32,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub interval_s: f64,
    pub count: u32,
}

/// Deterministic tile geometry for a given duration and aspect ratio.
fn sprite_geometry(duration_s: f64, aspect: f64) -> (u32, u32, u32, u32, f64, u32) {
    let (cols, rows, thumb_w) = (10u32, 10u32, 160u32);
    let interval = (duration_s / (cols * rows) as f64).max(1.0);
    let count = ((duration_s / interval).floor() as u32).clamp(1, cols * rows);
    let thumb_h = (((thumb_w as f64 / aspect.max(0.1)) / 2.0).round() as u32 * 2).max(2);
    (cols, rows, thumb_w, thumb_h, interval, count)
}

/// Metadata for a sprite that already exists on disk.
pub fn sprite_meta(path: &Path, duration_s: f64, aspect: f64) -> Option<Sprite> {
    if !path.is_file() {
        return None;
    }
    let (cols, rows, thumb_w, thumb_h, interval_s, count) = sprite_geometry(duration_s, aspect);
    Some(Sprite {
        path: path.to_string_lossy().into_owned(),
        cols,
        rows,
        thumb_w,
        thumb_h,
        interval_s,
        count,
    })
}

/// A single tiled JPEG of evenly spaced frames, for hover previews on the timeline.
pub fn sprite(
    ffmpeg: &Path,
    file: &Path,
    out: &Path,
    duration_s: f64,
    aspect: f64,
    timeout: Duration,
) -> Result<Sprite> {
    let (cols, rows, thumb_w, thumb_h, interval, _) = sprite_geometry(duration_s, aspect);
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let vf = format!("fps=1/{interval:.3},scale={thumb_w}:{thumb_h},tile={cols}x{rows}");
    let mut c = Command::new(ffmpeg);
    c.args(["-v", "error", "-y", "-i"])
        .arg(file)
        .args([
            "-an",
            "-sn",
            "-dn",
            "-threads",
            "2",
            "-vf",
            &vf,
            "-frames:v",
            "1",
            "-q:v",
            "6",
        ])
        .arg(out);
    let o = run(c, timeout)?;
    if !o.status_ok || !out.is_file() {
        return Err(NovaError::Invalid(format!(
            "sprite failed: {}",
            o.stderr.lines().last().unwrap_or("")
        )));
    }
    sprite_meta(out, duration_s, aspect)
        .ok_or_else(|| NovaError::Invalid("sprite missing after generation".into()))
}
