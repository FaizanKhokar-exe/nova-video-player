//! Media information: parsing ffprobe JSON (pre-play probe) and mpv's `track-list` (live tracks).

use crate::prefs::TrackLite;
use crate::{NovaError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VideoStream {
    pub index: i64,
    pub codec: String,
    pub profile: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: Option<f64>,
    pub bit_depth: u8,
    pub pix_fmt: Option<String>,
    pub chroma: Option<String>,
    pub hdr: Option<String>, // "HDR10" | "HLG" | "Dolby Vision" | "HDR10+" (not detected) ...
    pub color_primaries: Option<String>,
    pub color_transfer: Option<String>,
    pub bitrate: Option<u64>,
    pub interlaced: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AudioStream {
    pub index: i64,
    pub codec: String,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub bitrate: Option<u64>,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub default: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SubStream {
    pub index: i64,
    pub codec: String,
    pub lang: Option<String>,
    pub title: Option<String>,
    pub default: bool,
    pub forced: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MediaInfo {
    pub container: String,
    pub container_long: Option<String>,
    pub duration_s: Option<f64>,
    pub size_bytes: Option<u64>,
    pub bitrate: Option<u64>,
    pub video: Vec<VideoStream>,
    pub audio: Vec<AudioStream>,
    pub subtitles: Vec<SubStream>,
    pub chapters: usize,
}

impl MediaInfo {
    pub fn primary_video(&self) -> Option<&VideoStream> {
        self.video.first()
    }
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(|x| x.as_str())
        .map(|x| x.to_string())
        .filter(|x| !x.is_empty())
}
fn num_str<T: std::str::FromStr>(v: &Value, k: &str) -> Option<T> {
    match v.get(k)? {
        Value::String(x) => x.parse().ok(),
        Value::Number(n) => n.to_string().parse().ok(),
        _ => None,
    }
}
fn tag(v: &Value, k: &str) -> Option<String> {
    v.get("tags").and_then(|t| {
        // ffprobe tag keys vary in case (e.g. "LANGUAGE" from some muxers).
        t.as_object()?
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(k))
            .and_then(|(_, val)| val.as_str().map(String::from))
    })
}
fn disp(v: &Value, k: &str) -> bool {
    v.get("disposition")
        .and_then(|d| d.get(k))
        .and_then(|x| x.as_i64())
        .unwrap_or(0)
        != 0
}

/// "24000/1001" -> 23.976...
pub fn parse_rate(r: &str) -> Option<f64> {
    let (n, d) = r.split_once('/')?;
    let (n, d): (f64, f64) = (n.parse().ok()?, d.parse().ok()?);
    (d != 0.0 && n > 0.0).then(|| n / d)
}

/// Bits per component from an FFmpeg pixel-format name.
pub fn bit_depth_from_pix_fmt(p: &str) -> u8 {
    let p = p.to_ascii_lowercase();
    // Semi-planar high bit depth: p010le / p012le / p016le
    if p.len() >= 4 && p.starts_with('p') && p[1..4].chars().all(|c| c.is_ascii_digit()) {
        return match &p[1..4] {
            "010" => 10,
            "012" => 12,
            "016" => 16,
            _ => 8,
        };
    }
    // nv12/nv16/nv21/nv24 are 8-bit; their trailing digits are not a bit depth.
    if p.starts_with("nv") {
        return 8;
    }
    // yuv420p10le, yuv444p12be, gbrp10, rgb48...
    let digits: String = p
        .trim_end_matches("le")
        .trim_end_matches("be")
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse::<u8>().unwrap_or(8)
}

pub fn chroma_from_pix_fmt(p: &str) -> Option<String> {
    let p = p.to_ascii_lowercase();
    let c = if p.starts_with("yuv420")
        || p.starts_with("yuvj420")
        || p.starts_with("nv12")
        || p.starts_with("p01")
    {
        "4:2:0"
    } else if p.starts_with("yuv422")
        || p.starts_with("yuvj422")
        || p.starts_with("p21")
        || p.starts_with("nv16")
    {
        "4:2:2"
    } else if p.starts_with("yuv444")
        || p.starts_with("yuvj444")
        || p.starts_with("gbr")
        || p.starts_with("rgb")
    {
        "4:4:4"
    } else if p.starts_with("yuv411") {
        "4:1:1"
    } else if p.starts_with("gray") {
        "4:0:0"
    } else {
        return None;
    };
    Some(c.into())
}

fn detect_hdr(stream: &Value, transfer: Option<&str>) -> Option<String> {
    let has_dovi = stream
        .get("side_data_list")
        .and_then(|l| l.as_array())
        .is_some_and(|l| {
            l.iter()
                .any(|d| s(d, "side_data_type").is_some_and(|t| t.contains("DOVI")))
        });
    if has_dovi {
        return Some("Dolby Vision".into());
    }
    match transfer {
        Some("smpte2084") => Some("HDR10".into()),
        Some("arib-std-b67") => Some("HLG".into()),
        _ => None,
    }
}

pub fn from_ffprobe_json(json: &str) -> Result<MediaInfo> {
    let root: Value = serde_json::from_str(json)?;
    let fmt = root
        .get("format")
        .ok_or_else(|| NovaError::Invalid("ffprobe output has no format section".into()))?;
    let mut info = MediaInfo {
        container: s(fmt, "format_name").unwrap_or_default(),
        container_long: s(fmt, "format_long_name"),
        duration_s: num_str::<f64>(fmt, "duration").filter(|d| d.is_finite() && *d > 0.0),
        size_bytes: num_str(fmt, "size"),
        bitrate: num_str(fmt, "bit_rate"),
        chapters: root
            .get("chapters")
            .and_then(|c| c.as_array())
            .map_or(0, |c| c.len()),
        ..Default::default()
    };
    for st in root
        .get("streams")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        let index = st.get("index").and_then(|i| i.as_i64()).unwrap_or(-1);
        let codec = s(st, "codec_name").unwrap_or_else(|| "unknown".into());
        match s(st, "codec_type").as_deref() {
            Some("video") => {
                // Cover art / thumbnails inside audio files are exposed as video streams: skip them.
                if disp(st, "attached_pic") {
                    continue;
                }
                let pix = s(st, "pix_fmt");
                let transfer = s(st, "color_transfer");
                let bit_depth = num_str::<u8>(st, "bits_per_raw_sample")
                    .filter(|d| *d > 0)
                    .or_else(|| pix.as_deref().map(bit_depth_from_pix_fmt))
                    .unwrap_or(8);
                info.video.push(VideoStream {
                    index,
                    codec,
                    profile: s(st, "profile"),
                    width: num_str(st, "width").unwrap_or(0),
                    height: num_str(st, "height").unwrap_or(0),
                    fps: s(st, "avg_frame_rate")
                        .and_then(|r| parse_rate(&r))
                        .or_else(|| s(st, "r_frame_rate").and_then(|r| parse_rate(&r))),
                    bit_depth,
                    chroma: pix.as_deref().and_then(chroma_from_pix_fmt),
                    pix_fmt: pix,
                    hdr: detect_hdr(st, transfer.as_deref()),
                    color_primaries: s(st, "color_primaries"),
                    color_transfer: transfer,
                    bitrate: num_str(st, "bit_rate"),
                    interlaced: matches!(
                        s(st, "field_order").as_deref(),
                        Some("tt" | "bb" | "tb" | "bt")
                    ),
                });
            }
            Some("audio") => info.audio.push(AudioStream {
                index,
                codec,
                channels: num_str(st, "channels"),
                channel_layout: s(st, "channel_layout"),
                sample_rate: num_str(st, "sample_rate"),
                bitrate: num_str(st, "bit_rate"),
                lang: tag(st, "language"),
                title: tag(st, "title"),
                default: disp(st, "default"),
            }),
            Some("subtitle") => info.subtitles.push(SubStream {
                index,
                codec,
                lang: tag(st, "language"),
                title: tag(st, "title"),
                default: disp(st, "default"),
                forced: disp(st, "forced"),
            }),
            _ => {}
        }
    }
    Ok(info)
}

/// Track as exposed to the UI (live, from mpv). `id` is the mpv track id used with `aid`/`sid`/`vid`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: String, // "video" | "audio" | "sub"
    pub lang: Option<String>,
    pub title: Option<String>,
    pub codec: Option<String>,
    pub default: bool,
    pub forced: bool,
    pub external: bool,
    pub selected: bool,
    pub detail: Option<String>, // e.g. "1920x1080 · 23.976 fps" or "5.1 · 48 kHz"
}

impl Track {
    pub fn lite(&self) -> TrackLite {
        TrackLite {
            id: self.id,
            lang: self.lang.clone(),
            title: self.title.clone(),
            default: self.default,
            forced: self.forced,
        }
    }
    /// Label for menus: "English · AC3 5.1 · Commentary".
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = vec![];
        parts.push(self.lang.clone().unwrap_or_else(|| "Unknown".into()));
        if let Some(d) = &self.detail {
            parts.push(d.clone());
        } else if let Some(c) = &self.codec {
            parts.push(c.to_uppercase());
        }
        if let Some(t) = &self.title {
            parts.push(t.clone());
        }
        if self.forced {
            parts.push("Forced".into());
        }
        if self.external {
            parts.push("External".into());
        }
        parts.join(" · ")
    }
}

pub fn tracks_from_mpv(json: &str) -> Result<Vec<Track>> {
    let v: Value = serde_json::from_str(json)?;
    let arr = v
        .as_array()
        .ok_or_else(|| NovaError::Invalid("track-list is not an array".into()))?;
    Ok(arr
        .iter()
        .filter_map(|t| {
            let kind = s(t, "type")?;
            let id = t.get("id")?.as_i64()?;
            let detail = match kind.as_str() {
                "video" => match (
                    t.get("demux-w").and_then(|x| x.as_i64()),
                    t.get("demux-h").and_then(|x| x.as_i64()),
                ) {
                    (Some(w), Some(h)) => {
                        let fps = t
                            .get("demux-fps")
                            .and_then(|x| x.as_f64())
                            .filter(|f| *f > 0.0);
                        Some(match fps {
                            Some(f) => format!("{w}×{h} · {} fps", trim_float(f)),
                            None => format!("{w}×{h}"),
                        })
                    }
                    _ => None,
                },
                "audio" => {
                    let ch = t
                        .get("demux-channel-count")
                        .and_then(|x| x.as_i64())
                        .map(channel_label);
                    let sr = t
                        .get("demux-samplerate")
                        .and_then(|x| x.as_i64())
                        .map(|r| format!("{} kHz", trim_float(r as f64 / 1000.0)));
                    let codec = s(t, "codec").map(|c| c.to_uppercase());
                    let v: Vec<String> = [codec, ch, sr].into_iter().flatten().collect();
                    (!v.is_empty()).then(|| v.join(" "))
                }
                _ => None,
            };
            Some(Track {
                id,
                kind,
                lang: s(t, "lang"),
                title: s(t, "title"),
                codec: s(t, "codec"),
                default: t.get("default").and_then(|x| x.as_bool()).unwrap_or(false),
                forced: t.get("forced").and_then(|x| x.as_bool()).unwrap_or(false),
                external: t.get("external").and_then(|x| x.as_bool()).unwrap_or(false),
                selected: t.get("selected").and_then(|x| x.as_bool()).unwrap_or(false),
                detail,
            })
        })
        .collect())
}

fn trim_float(f: f64) -> String {
    let s = format!("{f:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn channel_label(n: i64) -> String {
    match n {
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n}ch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "streams":[
        {"index":0,"codec_name":"hevc","codec_type":"video","profile":"Main 10","width":3840,"height":2160,
         "pix_fmt":"yuv420p10le","avg_frame_rate":"24000/1001","color_transfer":"smpte2084","color_primaries":"bt2020",
         "field_order":"progressive","bits_per_raw_sample":"10","disposition":{"default":1}},
        {"index":1,"codec_name":"eac3","codec_type":"audio","channels":6,"channel_layout":"5.1(side)","sample_rate":"48000",
         "tags":{"language":"eng","title":"Surround"},"disposition":{"default":1}},
        {"index":2,"codec_name":"aac","codec_type":"audio","channels":2,"tags":{"LANGUAGE":"jpn"},"disposition":{}},
        {"index":3,"codec_name":"subrip","codec_type":"subtitle","tags":{"language":"eng"},"disposition":{"forced":1}},
        {"index":4,"codec_name":"mjpeg","codec_type":"video","disposition":{"attached_pic":1}}
      ],
      "chapters":[{},{}],
      "format":{"format_name":"matroska,webm","format_long_name":"Matroska / WebM","duration":"7261.504000","size":"52428800000","bit_rate":"57760000"}
    }"#;

    #[test]
    fn parses_ffprobe() {
        let m = from_ffprobe_json(SAMPLE).unwrap();
        assert_eq!(m.container, "matroska,webm");
        assert_eq!(m.chapters, 2);
        assert_eq!(m.duration_s, Some(7261.504));
        assert_eq!(m.video.len(), 1, "attached picture skipped");
        let v = &m.video[0];
        assert_eq!((v.width, v.height, v.bit_depth), (3840, 2160, 10));
        assert!((v.fps.unwrap() - 23.976).abs() < 0.001);
        assert_eq!(v.hdr.as_deref(), Some("HDR10"));
        assert_eq!(v.chroma.as_deref(), Some("4:2:0"));
        assert!(!v.interlaced);
        assert_eq!(m.audio.len(), 2);
        assert_eq!(
            m.audio[1].lang.as_deref(),
            Some("jpn"),
            "case-insensitive tag keys"
        );
        assert!(m.subtitles[0].forced);
    }

    #[test]
    fn dolby_vision_detected() {
        let j = r#"{"format":{"format_name":"mov"},"streams":[{"index":0,"codec_type":"video","codec_name":"hevc","width":1920,"height":1080,
          "pix_fmt":"yuv420p10le","side_data_list":[{"side_data_type":"DOVI configuration record"}]}]}"#;
        assert_eq!(
            from_ffprobe_json(j).unwrap().video[0].hdr.as_deref(),
            Some("Dolby Vision")
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(from_ffprobe_json("not json").is_err());
        assert!(from_ffprobe_json("{}").is_err());
    }

    #[test]
    fn pixel_formats() {
        assert_eq!(bit_depth_from_pix_fmt("yuv420p"), 8);
        assert_eq!(bit_depth_from_pix_fmt("yuv420p10le"), 10);
        assert_eq!(bit_depth_from_pix_fmt("yuv444p12be"), 12);
        assert_eq!(bit_depth_from_pix_fmt("p010le"), 10);
        assert_eq!(bit_depth_from_pix_fmt("nv12"), 8);
        assert_eq!(chroma_from_pix_fmt("yuv422p10le").as_deref(), Some("4:2:2"));
        assert_eq!(chroma_from_pix_fmt("nv12").as_deref(), Some("4:2:0"));
        assert_eq!(parse_rate("0/0"), None);
        assert_eq!(parse_rate("30/1"), Some(30.0));
    }

    #[test]
    fn mpv_track_list() {
        let j = r#"[{"id":1,"type":"video","codec":"h264","demux-w":1920,"demux-h":1080,"demux-fps":23.976,"selected":true,"default":true},
                    {"id":1,"type":"audio","codec":"ac3","lang":"eng","demux-channel-count":6,"demux-samplerate":48000,"selected":true},
                    {"id":2,"type":"sub","lang":"fra","title":"Signs","forced":true,"external":true}]"#;
        let t = tracks_from_mpv(j).unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].detail.as_deref(), Some("1920×1080 · 23.976 fps"));
        assert_eq!(t[1].label(), "eng · AC3 5.1 48 kHz");
        assert_eq!(t[2].label(), "fra · Signs · Forced · External");
    }
}
