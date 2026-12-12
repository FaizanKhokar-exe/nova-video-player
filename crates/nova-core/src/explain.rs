//! Turns mpv end-file errors and log lines into a plain-language explanation with next steps.

use crate::mediainfo::MediaInfo;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Explanation {
    pub code: String,
    pub title: String,
    pub detail: String,
    pub suggestions: Vec<String>,
}

fn has(hay: &[String], needle: &str) -> bool {
    hay.iter().any(|l| l.to_ascii_lowercase().contains(needle))
}

fn ex(code: &str, title: &str, detail: &str, sug: &[&str]) -> Explanation {
    Explanation {
        code: code.into(),
        title: title.into(),
        detail: detail.into(),
        suggestions: sug.iter().map(|s| s.to_string()).collect(),
    }
}

pub fn explain_failure(error: &str, logs: &[String], info: Option<&MediaInfo>) -> Explanation {
    let e = error.to_ascii_lowercase();
    if has(logs, "permission denied") {
        return ex(
            "permission",
            "Nova isn't allowed to read this file",
            "Windows refused access to the file.",
            &[
                "Check the file's permissions",
                "Copy it to a folder you own (for example Videos) and try again",
            ],
        );
    }
    if has(logs, "no such file") || has(logs, "cannot open file") && has(logs, "not found") {
        return ex(
            "missing",
            "The file can't be found",
            "It may have been moved, renamed, deleted, or its drive is disconnected.",
            &[
                "Reconnect the drive if it is removable or a network share",
                "Remove it from Recent and open it again from its new location",
            ],
        );
    }
    if has(logs, "moov atom not found") {
        return ex("truncated", "This MP4 file is incomplete", "The file's index (moov atom) is missing, which usually means the download or recording was cut short.", &["Re-download the file", "If it was recorded, the recording may not have finished writing"]);
    }
    if e.contains("video output initialization failed")
        || has(logs, "failed to initialize") && has(logs, "d3d11")
    {
        return ex(
            "vo_init",
            "The video renderer couldn't start",
            "Nova couldn't set up GPU rendering with the current settings or driver.",
            &[
                "Open Settings → Performance and choose the Software-safe profile",
                "Update your graphics driver",
            ],
        );
    }
    if e.contains("audio output initialization failed") {
        return ex(
            "ao_init",
            "No audio output could be opened",
            "The selected audio device is unavailable.",
            &[
                "Pick another output in Audio → Device",
                "Check Windows sound settings",
            ],
        );
    }
    if has(logs, "could not open codec")
        || has(logs, "unsupported codec")
        || has(logs, "failed to open codec")
        || has(logs, "no decoder")
    {
        let codec = info
            .and_then(|i| i.primary_video())
            .map(|v| v.codec.clone());
        let detail = match codec {
            Some(c) => format!("The file uses the '{c}' video codec (or one of its audio codecs), which this build of Nova's playback engine cannot decode."),
            None => "The file uses a codec this build of Nova's playback engine cannot decode.".to_string(),
        };
        return ex(
            "codec",
            "Nova can't decode this codec",
            &detail,
            &[
                "Try a libmpv build with more codecs enabled",
                "Convert the file with a tool such as HandBrake",
            ],
        );
    }
    if e.contains("unrecognized file format") || has(logs, "failed to recognize file format") {
        return ex("format", "Nova doesn't recognise this file", "It isn't a media container the playback engine understands, or it is damaged or still being written.", &["Check that it plays in another player", "If it is still downloading or copying, wait until it finishes", "The extension may not match the contents"]);
    }
    if e.contains("nothing to play") {
        return ex(
            "empty",
            "There is nothing to play in this file",
            "The container opened but has no audio or video streams.",
            &[
                "The file may be corrupt",
                "It may be a subtitle or data-only file",
            ],
        );
    }
    if has(logs, "invalid data found") {
        return ex(
            "corrupt",
            "The file appears to be damaged",
            "The decoder hit invalid data it could not recover from.",
            &[
                "Re-download or re-copy the file",
                "Try a different copy of the video",
            ],
        );
    }
    if has(logs, "protocol not found") || has(logs, "connection refused") || has(logs, "timed out")
    {
        return ex(
            "network",
            "The network location couldn't be reached",
            "The path points to a network resource that didn't respond.",
            &["Check your connection", "Open a local copy instead"],
        );
    }
    ex(
        "unknown",
        "Playback failed",
        &format!("The playback engine reported: {error}."),
        &["Open Help → Diagnostics and copy the details when reporting this"],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l<const N: usize>(s: [&str; N]) -> Vec<String> {
        s.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn maps_known_failures() {
        assert_eq!(
            explain_failure("unrecognized file format", &[], None).code,
            "format"
        );
        assert_eq!(
            explain_failure(
                "loading failed",
                &l(["Cannot open file '/x': No such file or directory"]),
                None
            )
            .code,
            "missing"
        );
        assert_eq!(
            explain_failure("loading failed", &l(["Permission denied"]), None).code,
            "permission"
        );
        assert_eq!(
            explain_failure("loading failed", &l(["moov atom not found"]), None).code,
            "truncated"
        );
        assert_eq!(
            explain_failure("video output initialization failed", &[], None).code,
            "vo_init"
        );
        assert_eq!(
            explain_failure("audio output initialization failed", &[], None).code,
            "ao_init"
        );
        assert_eq!(explain_failure("nothing to play", &[], None).code, "empty");
        assert_eq!(explain_failure("weird", &[], None).code, "unknown");
    }

    #[test]
    fn codec_message_names_the_codec() {
        let info = MediaInfo {
            video: vec![crate::mediainfo::VideoStream {
                codec: "prores".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let x = explain_failure("loading failed", &l(["Could not open codec."]), Some(&info));
        assert_eq!(x.code, "codec");
        assert!(x.detail.contains("prores"));
    }

    #[test]
    fn every_explanation_has_suggestions() {
        for e in ["unrecognized file format", "nothing to play", "x"] {
            assert!(!explain_failure(e, &[], None).suggestions.is_empty());
        }
    }
}
