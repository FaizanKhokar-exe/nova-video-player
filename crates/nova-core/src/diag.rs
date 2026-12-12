//! Playback diagnostics: turns raw mpv counters into an honest, explained verdict plus actionable suggestions.

use crate::hwdec::PerfProfile;
use crate::mediainfo::VideoStream;
use serde::{Deserialize, Serialize};

/// One reading of mpv counters. `t_s` is any monotonic clock (seconds). Counters are cumulative since file start.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sample {
    pub t_s: f64,
    pub frames: u64,    // frames presented so far (estimated-frame-number)
    pub vo_drops: u64,  // frame-drop-count
    pub dec_drops: u64, // decoder-frame-drop-count
    pub avsync_s: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Ok,
    Warn,
    Struggling,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    SwitchHwdec { mode: String, label: String },
    UseProfile { profile: PerfProfile, label: String },
    DisableFilters { label: String },
    RetryHardware { label: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub message: String,
    pub action: Option<Action>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub level: Level,
    pub drop_rate: f64, // fraction of frames dropped in the analysed window
    pub window_s: f64,
    pub findings: Vec<Finding>,
}

pub struct DiagInput<'a> {
    pub samples: &'a [Sample],
    pub video: Option<&'a VideoStream>,
    pub hwdec_requested: &'a str,
    pub hwdec_current: Option<&'a str>,
    pub expect_software: bool,
    pub profile: PerfProfile,
    pub speed: f64,
    pub filters_active: bool,
    pub playing: bool,
}

/// Minimum observation window before we judge anything (seeking/start-up produces transient drops).
pub const MIN_WINDOW_S: f64 = 4.0;

pub fn software_active(current: Option<&str>) -> bool {
    matches!(current, None | Some("") | Some("no"))
}

pub fn analyze(i: &DiagInput) -> Verdict {
    let mut findings = vec![];
    let (drop_rate, window_s, dec_share) = window_stats(i.samples);

    let hw_wanted = i.hwdec_requested != "no" && !i.expect_software;
    let sw = software_active(i.hwdec_current);

    if i.playing && window_s >= MIN_WINDOW_S && hw_wanted && sw {
        findings.push(Finding {
            code: "hwdec_fell_back".into(),
            message: "Hardware decoding was requested but mpv is decoding in software. The GPU or driver refused this stream, so the CPU is doing the work.".into(),
            action: Some(Action::RetryHardware { label: "Retry with a different hardware decoder".into() }),
        });
    }

    let mut level = Level::Ok;
    if i.playing && window_s >= MIN_WINDOW_S {
        if drop_rate >= 0.10 {
            level = Level::Struggling;
        } else if drop_rate >= 0.02 {
            level = Level::Warn;
        }
    }

    if level != Level::Ok {
        let pct = drop_rate * 100.0;
        let decoder_bound = dec_share >= 0.6;
        if decoder_bound {
            findings.push(Finding {
                code: "decoder_bound".into(),
                message: format!(
                    "{pct:.1}% of frames are being dropped, mostly by the decoder. {}",
                    if sw {
                        "Software decoding of this stream is heavier than this CPU can sustain."
                    } else {
                        "The hardware decoder cannot keep up with this stream."
                    }
                ),
                action: if sw && i.hwdec_requested == "no" {
                    Some(Action::SwitchHwdec { mode: "auto".into(), label: "Turn hardware decoding on".into() })
                } else if !sw {
                    Some(Action::SwitchHwdec { mode: "d3d11va-copy".into(), label: "Try D3D11VA (copy)".into() })
                } else {
                    Some(Action::UseProfile { profile: PerfProfile::SoftwareSafe, label: "Use the software-safe profile (skips loop filter on non-reference frames)".into() })
                },
            });
        } else {
            findings.push(Finding {
                code: "render_bound".into(),
                message: format!("{pct:.1}% of frames are being dropped at display time. The GPU or renderer cannot present frames fast enough."),
                action: if i.profile != PerfProfile::Performance {
                    Some(Action::UseProfile { profile: PerfProfile::Performance, label: "Switch to the Performance profile (cheaper scaling)".into() })
                } else {
                    None
                },
            });
        }
        if i.filters_active {
            findings.push(Finding {
                code: "filters_active".into(),
                message: "Video filters/shaders are active and add rendering cost.".into(),
                action: Some(Action::DisableFilters {
                    label: "Turn off video filters".into(),
                }),
            });
        }
        if i.speed > 1.01 {
            findings.push(Finding {
                code: "speed".into(),
                message: format!("Playing at {:.2}× multiplies the decoding load.", i.speed),
                action: None,
            });
        }
        if let Some(v) = i.video {
            if v.width.max(v.height) >= 7680 {
                findings.push(Finding {
                    code: "8k".into(),
                    message: "This is an 8K stream. Smooth playback needs a recent GPU decoder, driver support and enough memory bandwidth. This machine may not be able to play it in real time.".into(),
                    action: None,
                });
            }
        }
    }

    if let Some(a) = i.samples.last().and_then(|s| s.avsync_s) {
        if a.abs() > 0.15 && i.playing && window_s >= MIN_WINDOW_S {
            findings.push(Finding {
                code: "avsync".into(),
                message: format!("Audio and video are {:.0} ms out of sync, usually a symptom of dropped frames.", a.abs() * 1000.0),
                action: None,
            });
        }
    }

    Verdict {
        level,
        drop_rate,
        window_s,
        findings,
    }
}

/// (drop_rate, window_seconds, decoder_share_of_drops) over the trailing ~10 s of samples.
fn window_stats(samples: &[Sample]) -> (f64, f64, f64) {
    let Some(last) = samples.last() else {
        return (0.0, 0.0, 0.0);
    };
    // Use the oldest sample within 10 s of the newest. Counters reset when a new file starts, so stop at a decrease.
    let mut first = last;
    for s in samples.iter().rev() {
        if s.frames > last.frames || s.vo_drops > last.vo_drops || s.dec_drops > last.dec_drops {
            break;
        }
        if last.t_s - s.t_s > 10.0 {
            break;
        }
        first = s;
    }
    let window = last.t_s - first.t_s;
    let frames = last.frames.saturating_sub(first.frames);
    let vo = last.vo_drops.saturating_sub(first.vo_drops);
    let dec = last.dec_drops.saturating_sub(first.dec_drops);
    let drops = vo + dec;
    let total = frames + drops;
    if total == 0 {
        return (0.0, window, 0.0);
    }
    (
        drops as f64 / total as f64,
        window,
        if drops == 0 {
            0.0
        } else {
            dec as f64 / drops as f64
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(rate_frames: u64, vo: u64, dec: u64, secs: u32) -> Vec<Sample> {
        (0..=secs)
            .map(|t| Sample {
                t_s: t as f64,
                frames: rate_frames * t as u64,
                vo_drops: vo * t as u64,
                dec_drops: dec * t as u64,
                avsync_s: Some(0.0),
            })
            .collect()
    }

    fn input<'a>(s: &'a [Sample], cur: Option<&'a str>) -> DiagInput<'a> {
        DiagInput {
            samples: s,
            video: None,
            hwdec_requested: "d3d11va,no",
            hwdec_current: cur,
            expect_software: false,
            profile: PerfProfile::Balanced,
            speed: 1.0,
            filters_active: false,
            playing: true,
        }
    }

    #[test]
    fn smooth_playback_is_ok() {
        let s = samples(24, 0, 0, 10);
        let v = analyze(&input(&s, Some("d3d11va")));
        assert_eq!(v.level, Level::Ok);
        assert!(v.findings.is_empty());
    }

    #[test]
    fn too_little_data_is_not_judged() {
        let s = samples(10, 10, 0, 2);
        assert_eq!(analyze(&input(&s, Some("d3d11va"))).level, Level::Ok);
    }

    #[test]
    fn decoder_bound_software() {
        let s = samples(10, 0, 10, 10); // 50% drops, all decoder
        let mut i = input(&s, Some("no"));
        i.hwdec_requested = "no";
        i.expect_software = true;
        let v = analyze(&i);
        assert_eq!(v.level, Level::Struggling);
        assert!(v.findings.iter().any(|f| f.code == "decoder_bound"));
        assert!(
            !v.findings.iter().any(|f| f.code == "hwdec_fell_back"),
            "expected software, so no fallback finding"
        );
    }

    #[test]
    fn silent_hw_fallback_is_called_out() {
        let s = samples(24, 0, 0, 10);
        let v = analyze(&input(&s, Some("no")));
        assert!(v.findings.iter().any(|f| f.code == "hwdec_fell_back"));
        let none = analyze(&input(&s, None));
        assert!(none.findings.iter().any(|f| f.code == "hwdec_fell_back"));
    }

    #[test]
    fn render_bound_suggests_performance_profile() {
        let s = samples(20, 4, 0, 10); // ~17% drops at the VO
        let v = analyze(&input(&s, Some("d3d11va")));
        assert_eq!(v.level, Level::Struggling);
        let f = v
            .findings
            .iter()
            .find(|f| f.code == "render_bound")
            .unwrap();
        assert!(matches!(
            f.action,
            Some(Action::UseProfile {
                profile: PerfProfile::Performance,
                ..
            })
        ));
    }

    #[test]
    fn warn_band() {
        let s = samples(40, 1, 0, 10); // ~2.4%
        let v = analyze(&input(&s, Some("d3d11va")));
        assert_eq!(v.level, Level::Warn);
    }

    #[test]
    fn paused_is_never_flagged() {
        let s = samples(5, 20, 0, 10);
        let mut i = input(&s, Some("d3d11va"));
        i.playing = false;
        assert_eq!(analyze(&i).level, Level::Ok);
    }

    #[test]
    fn counter_reset_between_files_does_not_underflow() {
        let mut s = samples(24, 0, 0, 5);
        s.extend((0..=5).map(|t| Sample {
            t_s: 6.0 + t as f64,
            frames: 24 * t,
            vo_drops: 0,
            dec_drops: 0,
            avsync_s: None,
        }));
        let v = analyze(&input(&s, Some("d3d11va")));
        assert_eq!(v.level, Level::Ok);
    }

    #[test]
    fn eight_k_gets_honest_message() {
        let s = samples(5, 0, 10, 10);
        let vs = VideoStream {
            codec: "hevc".into(),
            width: 7680,
            height: 4320,
            ..Default::default()
        };
        let mut i = input(&s, Some("d3d11va"));
        i.video = Some(&vs);
        let v = analyze(&i);
        assert!(v.findings.iter().any(|f| f.code == "8k"));
    }

    #[test]
    fn software_active_helper() {
        assert!(software_active(None));
        assert!(software_active(Some("no")));
        assert!(!software_active(Some("nvdec")));
    }
}
