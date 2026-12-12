//! Path validation, media-file detection, command-line parsing, playlists, external subtitles.

use crate::{NovaError, Result};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Extensions we *offer* in the open dialog / associate with. Playback is decided by libmpv, not by this list:
/// `validate_media_path` accepts any readable file, because an extension never tells the whole story.
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv", "f4v", "ts", "m2ts", "mts", "mpg",
    "mpeg", "vob", "3gp", "3g2", "ogv", "ogm", "asf", "rm", "rmvb", "divx", "mxf", "hevc", "h264",
    "av1", "ivf",
];
pub const AUDIO_EXTS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "opus", "m4a", "aac", "wma", "ac3", "dts", "mka", "ape",
    "alac", "aiff",
];
pub const SUBTITLE_EXTS: &[&str] = &[
    "srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi", "ttml",
];
const INCOMPLETE_EXTS: &[&str] = &[
    "part",
    "crdownload",
    "tmp",
    "download",
    "partial",
    "!ut",
    "aria2",
];

fn ext_lower(p: &Path) -> Option<String> {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

pub fn is_video_ext(p: &Path) -> bool {
    ext_lower(p).is_some_and(|e| VIDEO_EXTS.contains(&e.as_str()))
}
pub fn is_audio_ext(p: &Path) -> bool {
    ext_lower(p).is_some_and(|e| AUDIO_EXTS.contains(&e.as_str()))
}
pub fn is_subtitle_ext(p: &Path) -> bool {
    ext_lower(p).is_some_and(|e| SUBTITLE_EXTS.contains(&e.as_str()))
}
pub fn is_media_ext(p: &Path) -> bool {
    is_video_ext(p) || is_audio_ext(p)
}
pub fn looks_incomplete(p: &Path) -> bool {
    ext_lower(p).is_some_and(|e| INCOMPLETE_EXTS.contains(&e.as_str()))
}

/// Remove the Windows verbatim prefix (`\\?\C:\x` -> `C:\x`, `\\?\UNC\srv\share` -> `\\srv\share`) for display and
/// history keys. Plain strings only, so it is testable on any OS.
pub fn strip_verbatim(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.to_string()
    }
}

/// Human-friendly file name without extension.
pub fn display_name(p: &str) -> String {
    let file = p.rsplit(['\\', '/']).next().unwrap_or(p);
    match file.rfind('.') {
        Some(i) if i > 0 => file[..i].to_string(),
        _ => file.to_string(),
    }
}

/// Check the path is something we can hand to the player. Returns a precise error for each failure mode.
pub fn validate_media_path(p: &Path) -> Result<PathBuf> {
    let shown = p.display().to_string();
    let meta = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) => {
            return Err(match e.kind() {
                std::io::ErrorKind::NotFound => NovaError::NotFound(shown),
                std::io::ErrorKind::PermissionDenied => NovaError::PermissionDenied(shown),
                _ => NovaError::Io(e),
            })
        }
    };
    if meta.is_dir() {
        return Err(NovaError::NotMedia(format!("{shown} is a folder")));
    }
    if meta.len() == 0 {
        return Err(NovaError::NotMedia(format!("{shown} is empty (0 bytes)")));
    }
    if looks_incomplete(p) {
        return Err(NovaError::NotMedia(format!(
            "{shown} looks like an unfinished download"
        )));
    }
    // Opening for read surfaces permission errors that metadata() hides.
    if let Err(e) = std::fs::File::open(p) {
        return Err(match e.kind() {
            std::io::ErrorKind::PermissionDenied => NovaError::PermissionDenied(shown),
            _ => NovaError::Io(e),
        });
    }
    Ok(p.to_path_buf())
}

/// True when the file size changes over `interval` (still being copied/downloaded).
pub fn is_still_growing(p: &Path, interval: std::time::Duration) -> bool {
    let a = std::fs::metadata(p).map(|m| m.len()).ok();
    std::thread::sleep(interval);
    let b = std::fs::metadata(p).map(|m| m.len()).ok();
    a != b
}

/// Parse process arguments (without argv[0]). Keeps existing files that are media or have an unknown extension,
/// drops flags, folders and subtitle-only args. Order is preserved.
pub fn media_args<I: IntoIterator<Item = String>>(args: I) -> Vec<PathBuf> {
    args.into_iter()
        .filter(|a| !a.starts_with("--") && !(a.starts_with('-') && a.len() == 2))
        .map(PathBuf::from)
        .filter(|p| p.is_file() && !is_subtitle_ext(p))
        .collect()
}

/// Case-insensitive natural ordering: "ep2" < "ep10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ai.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ai.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = bi.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        bi.next();
                    } else {
                        break;
                    }
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let (lx, ly) = (
                    x.to_lowercase().next().unwrap_or(x),
                    y.to_lowercase().next().unwrap_or(y),
                );
                if lx != ly {
                    return lx.cmp(&ly);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Other playable files in the same folder, in natural order. Used for previous/next.
pub fn sibling_playlist(file: &Path) -> Vec<PathBuf> {
    let Some(dir) = file.parent() else {
        return vec![file.to_path_buf()];
    };
    let mut v: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_media_ext(p))
            .collect(),
        Err(_) => vec![],
    };
    if !v.iter().any(|p| p == file) {
        v.push(file.to_path_buf());
    }
    v.sort_by(|a, b| {
        natural_cmp(
            &a.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            &b.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    });
    v
}

/// Subtitle files sitting next to the video whose name starts with the video's stem
/// (`movie.mkv` -> `movie.srt`, `movie.en.srt`, `movie.forced.ass`).
pub fn find_external_subs(video: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(stem)) = (
        video.parent(),
        video
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase()),
    ) else {
        return vec![];
    };
    let mut v: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && is_subtitle_ext(p)
                    && p.file_stem()
                        .is_some_and(|s| s.to_string_lossy().to_lowercase().starts_with(&stem))
            })
            .collect(),
        Err(_) => vec![],
    };
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn extension_classification() {
        assert!(is_video_ext(Path::new("A.MKV")));
        assert!(is_audio_ext(Path::new("x.flac")));
        assert!(!is_media_ext(Path::new("x.txt")));
        assert!(looks_incomplete(Path::new("movie.mkv.part")));
    }

    #[test]
    fn verbatim_prefix() {
        assert_eq!(strip_verbatim(r"\\?\C:\a\b.mkv"), r"C:\a\b.mkv");
        assert_eq!(
            strip_verbatim(r"\\?\UNC\nas\share\b.mkv"),
            r"\\nas\share\b.mkv"
        );
        assert_eq!(strip_verbatim("/home/x"), "/home/x");
    }

    #[test]
    fn names() {
        assert_eq!(
            display_name(r"C:\Movies\Big.Buck.Bunny.mp4"),
            "Big.Buck.Bunny"
        );
        assert_eq!(display_name("/a/b/映画.mkv"), "映画");
        assert_eq!(display_name("noext"), "noext");
    }

    #[test]
    fn validation_errors_are_specific() {
        let d = tempfile::tempdir().unwrap();
        assert!(matches!(
            validate_media_path(&d.path().join("nope.mp4")),
            Err(NovaError::NotFound(_))
        ));
        assert!(matches!(
            validate_media_path(d.path()),
            Err(NovaError::NotMedia(_))
        ));
        let empty = d.path().join("e.mp4");
        fs::write(&empty, b"").unwrap();
        assert!(matches!(
            validate_media_path(&empty),
            Err(NovaError::NotMedia(_))
        ));
        let part = d.path().join("f.mkv.part");
        fs::write(&part, b"x").unwrap();
        assert!(matches!(
            validate_media_path(&part),
            Err(NovaError::NotMedia(_))
        ));
        let ok = d.path().join("ok file ü 映画.mp4");
        fs::write(&ok, b"data").unwrap();
        assert!(validate_media_path(&ok).is_ok());
    }

    #[test]
    fn natural_sort() {
        let mut v = vec!["ep10", "Ep2", "ep1", "ep02b"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["ep1", "Ep2", "ep02b", "ep10"]);
    }

    #[test]
    fn playlist_and_subs() {
        let d = tempfile::tempdir().unwrap();
        for n in [
            "show 10.mkv",
            "show 2.mkv",
            "show 2.en.srt",
            "show 2.ass",
            "notes.txt",
            "show 1.mp4",
        ] {
            fs::write(d.path().join(n), b"x").unwrap();
        }
        let pl = sibling_playlist(&d.path().join("show 2.mkv"));
        let names: Vec<_> = pl
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["show 1.mp4", "show 2.mkv", "show 10.mkv"]);
        let subs = find_external_subs(&d.path().join("show 2.mkv"));
        let sn: Vec<_> = subs
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(sn, ["show 2.ass", "show 2.en.srt"]);
    }

    #[test]
    fn argv_parsing() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a b.mkv");
        fs::write(&f, b"x").unwrap();
        let s = d.path().join("a b.srt");
        fs::write(&s, b"x").unwrap();
        let got = media_args(vec![
            "--flag".into(),
            f.to_string_lossy().into_owned(),
            s.to_string_lossy().into_owned(),
            d.path().to_string_lossy().into_owned(),
            "missing.mp4".into(),
        ]);
        assert_eq!(got, vec![f]);
    }

    #[test]
    fn growing_file_detected() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.mp4");
        fs::write(&f, b"x").unwrap();
        assert!(!is_still_growing(&f, std::time::Duration::from_millis(20)));
    }
}
