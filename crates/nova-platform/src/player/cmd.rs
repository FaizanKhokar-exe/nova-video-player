//! Commands the UI may send to the player. A closed, typed set: the frontend can never send raw mpv commands.

use nova_core::hwdec::PerfProfile;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PlayerCmd {
    TogglePause,
    SetPause {
        value: bool,
    },
    Stop,
    SeekAbs {
        seconds: f64,
        exact: bool,
    },
    SeekRel {
        seconds: f64,
    },
    SeekChapter {
        delta: i32,
    },
    SetVolume {
        value: u32,
    },
    SetMute {
        value: bool,
    },
    SetSpeed {
        value: f64,
    },
    SetAudioTrack {
        id: i64,
    },
    /// 0 turns subtitles off.
    SetSubTrack {
        id: i64,
    },
    SetSubDelay {
        seconds: f64,
    },
    SetAudioDelay {
        seconds: f64,
    },
    AddSubtitle {
        path: String,
    },
    ApplySubtitleStyle,
    FrameStep,
    FrameBack,
    AbCycle,
    AbSet {
        a: Option<f64>,
        b: Option<f64>,
    },
    SetVideoAdjust {
        name: String,
        value: i32,
    },
    ResetVideoAdjust,
    SetAspect {
        value: String,
    },
    SetRotate {
        degrees: i32,
    },
    SetCrop {
        preset: String,
    },
    SetZoom {
        percent: f64,
    },
    SetDeinterlace {
        value: String,
    },
    SetSharpen {
        level: u8,
    },
    SetAudioDevice {
        name: String,
    },
    SetEqualizer {
        gains: Vec<f32>,
    },
    SetNormalize {
        value: bool,
    },
    SetAudioChannels {
        mode: String,
    },
    SetHwdec {
        mode: String,
    },
    SetProfile {
        profile: PerfProfile,
    },
    SetLoopFile {
        value: bool,
    },
}

pub const EQ_FREQS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

/// Build the `af` value for the equalizer and normaliser. Empty string clears the chain.
pub fn build_af(gains: &[f32], normalize: bool) -> String {
    let mut parts: Vec<String> = vec![];
    for (i, g) in gains.iter().take(EQ_FREQS.len()).enumerate() {
        let g = g.clamp(-12.0, 12.0);
        if g.abs() >= 0.05 {
            parts.push(format!("equalizer=f={}:t=o:w=1:g={:.1}", EQ_FREQS[i], g));
        }
    }
    if normalize {
        parts.push("dynaudnorm=f=250:g=15".into());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("lavfi=[{}]", parts.join(","))
    }
}

pub fn valid_aspect(v: &str) -> Option<String> {
    match v {
        "auto" => Some("-1".into()),
        "16:9" | "4:3" | "21:9" | "1:1" | "2.35:1" | "16:10" | "5:4" => Some(v.to_string()),
        _ => v
            .strip_prefix("custom:")
            .and_then(|n| n.parse::<f64>().ok())
            .filter(|n| *n > 0.2 && *n < 6.0)
            .map(|n| format!("{n:.4}")),
    }
}

pub fn valid_channels(v: &str) -> Option<&'static str> {
    match v {
        "auto" => Some("auto-safe"),
        "stereo" => Some("stereo"),
        "mono" => Some("mono"),
        "5.1" => Some("5.1"),
        "7.1" => Some("7.1"),
        _ => None,
    }
}

/// Centre-crop rectangle `WxH+X+Y` for a target aspect inside a `w`×`h` frame. `none` returns None.
pub fn crop_rect(preset: &str, w: u32, h: u32) -> Option<String> {
    let target = match preset {
        "16:9" => 16.0 / 9.0,
        "2.35:1" => 2.35,
        "4:3" => 4.0 / 3.0,
        "1:1" => 1.0,
        _ => return None,
    };
    let frame = w as f64 / h as f64;
    let (cw, ch) = if target > frame {
        (w, ((w as f64 / target) / 2.0).round() as u32 * 2)
    } else {
        (((h as f64 * target) / 2.0).round() as u32 * 2, h)
    };
    let (cw, ch) = (cw.min(w), ch.min(h));
    Some(format!("{cw}x{ch}+{}+{}", (w - cw) / 2, (h - ch) / 2))
}

/// Unsharp-mask shader for mpv (`glsl-shaders`). `level` 1..=3.
pub fn sharpen_shader(level: u8) -> String {
    let amount = match level {
        1 => 0.35,
        2 => 0.7,
        _ => 1.1,
    };
    format!(
        "//!HOOK LUMA\n//!BIND HOOKED\n//!DESC Nova sharpen\nvec4 hook() {{\n    vec4 c = HOOKED_texOff(vec2(0.0, 0.0));\n    vec4 n = HOOKED_texOff(vec2(0.0, -1.0)) + HOOKED_texOff(vec2(0.0, 1.0)) + HOOKED_texOff(vec2(-1.0, 0.0)) + HOOKED_texOff(vec2(1.0, 0.0));\n    return c + (c * 4.0 - n) * {amount:.2} * 0.25;\n}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af_chain() {
        assert_eq!(build_af(&[0.0; 10], false), "");
        let s = build_af(&[0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -20.0], true);
        assert!(s.starts_with(
            "lavfi=[equalizer=f=125:t=o:w=1:g=3.0,equalizer=f=16000:t=o:w=1:g=-12.0,dynaudnorm"
        ));
        assert_eq!(build_af(&[], true), "lavfi=[dynaudnorm=f=250:g=15]");
    }

    #[test]
    fn aspect_validation() {
        assert_eq!(valid_aspect("auto").as_deref(), Some("-1"));
        assert_eq!(valid_aspect("16:9").as_deref(), Some("16:9"));
        assert_eq!(valid_aspect("custom:1.85").as_deref(), Some("1.8500"));
        assert!(valid_aspect("custom:abc").is_none());
        assert!(valid_aspect("a=b;rm").is_none());
    }

    #[test]
    fn crop_math() {
        // 1920x1080 -> 4:3 pillar crop
        assert_eq!(
            crop_rect("4:3", 1920, 1080).as_deref(),
            Some("1440x1080+240+0")
        );
        // 1920x1080 -> 2.35:1 letterbox crop
        assert_eq!(
            crop_rect("2.35:1", 1920, 1080).as_deref(),
            Some("1920x818+0+131")
        );
        assert!(crop_rect("none", 1920, 1080).is_none());
    }

    #[test]
    fn channels_allowlist() {
        assert_eq!(valid_channels("auto"), Some("auto-safe"));
        assert!(valid_channels("../x").is_none());
    }

    #[test]
    fn shader_has_hook_header() {
        for l in 1..=3 {
            assert!(sharpen_shader(l).starts_with("//!HOOK LUMA"));
        }
    }
}
