//! Smart Playback Optimisation: decide which hardware decoders are worth *trying* for a stream, and which mpv
//! options each performance profile implies. This module only plans — the real decoder in use is read back from
//! mpv (`hwdec-current`) and reported by `diag`. A plan is a ranked list, never a promise.

use crate::mediainfo::VideoStream;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Other,
    Unknown,
}

impl GpuVendor {
    /// From a PCI vendor id (as reported by DXGI) or an adapter name.
    pub fn detect(pci_vendor_id: Option<u32>, name: &str) -> GpuVendor {
        match pci_vendor_id {
            Some(0x10DE) => return GpuVendor::Nvidia,
            Some(0x1002) | Some(0x1022) => return GpuVendor::Amd,
            Some(0x8086) => return GpuVendor::Intel,
            Some(0x1414) => return GpuVendor::Other, // Microsoft Basic Render / WARP
            _ => {}
        }
        let n = name.to_ascii_lowercase();
        if n.contains("nvidia")
            || n.contains("geforce")
            || n.contains("quadro")
            || n.contains("rtx")
        {
            GpuVendor::Nvidia
        } else if n.contains("amd") || n.contains("radeon") || n.contains("ati ") {
            GpuVendor::Amd
        } else if n.contains("intel") || n.contains("uhd graphics") || n.contains("iris") {
            GpuVendor::Intel
        } else if n.is_empty() {
            GpuVendor::Unknown
        } else {
            GpuVendor::Other
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GpuInfo {
    pub name: String,
    pub vendor: GpuVendor,
    pub dedicated_vram_mb: Option<u64>,
    pub driver_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SystemInfo {
    pub os: String,
    pub cpu_name: String,
    pub cpu_threads: u32,
    pub ram_mb: u64,
    pub gpus: Vec<GpuInfo>,
}

impl SystemInfo {
    /// The adapter most likely to render: prefer a discrete-looking one (largest VRAM).
    pub fn primary_gpu(&self) -> Option<&GpuInfo> {
        self.gpus
            .iter()
            .max_by_key(|g| g.dedicated_vram_mb.unwrap_or(0))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HwdecPlan {
    /// Ranked candidates in mpv syntax, ending with "no" when software is an acceptable last resort.
    pub candidates: Vec<String>,
    /// Value for mpv's `hwdec` option (comma-separated list).
    pub mpv_value: String,
    /// True when hardware decoding is not expected to work for this stream.
    pub expect_software: bool,
    /// Plain-language reasons shown in the diagnostics panel.
    pub rationale: Vec<String>,
    /// Warnings the UI may surface before playback (e.g. 8K on a weak CPU).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,
    Linux,
}

#[derive(Debug, Clone)]
pub struct PlanInput<'a> {
    pub video: &'a VideoStream,
    pub gpu: Option<&'a GpuInfo>,
    pub platform: Platform,
    /// User setting: "auto" | "off" | explicit mpv value.
    pub mode: &'a str,
    /// CPU filters (vf) force copy-back decoders because GPU surfaces cannot be filtered on the CPU.
    pub needs_cpu_filters: bool,
    pub cpu_threads: u32,
}

/// Which codecs a GPU's fixed-function decoder *can possibly* handle at a profile. Deliberately conservative:
/// where support depends on GPU generation, we still try (mpv falls back automatically) but add a warning.
fn codec_support(v: &VideoStream) -> Support {
    let codec = v.codec.to_ascii_lowercase();
    let profile = v.profile.clone().unwrap_or_default().to_ascii_lowercase();
    let chroma = v.chroma.as_deref().unwrap_or("4:2:0");
    let (w, h) = (v.width, v.height);
    let big = w.max(h);
    match codec.as_str() {
        "h264" | "avc" => {
            if chroma != "4:2:0" {
                Support::No("H.264 4:2:2 / 4:4:4 is not supported by consumer GPU decoders".into())
            } else if v.bit_depth > 8 {
                Support::No("10-bit H.264 (Hi10P) is not supported by consumer GPU decoders".into())
            } else if big > 4096 {
                Support::No(
                    "H.264 hardware decoders are limited to 4096 px; this stream is larger".into(),
                )
            } else {
                Support::Yes
            }
        }
        "hevc" | "h265" => {
            if chroma != "4:2:0" && !(chroma == "4:4:4" && profile.contains("rext")) {
                Support::No(format!(
                    "HEVC {chroma} is not supported by most GPU decoders"
                ))
            } else if chroma == "4:4:4" || v.bit_depth > 10 {
                Support::Maybe("HEVC 4:4:4 / 12-bit needs a recent GPU generation".into())
            } else if big > 4096 {
                Support::Maybe("8K HEVC hardware decoding needs a recent GPU generation".into())
            } else {
                Support::Yes
            }
        }
        "vp9" => {
            if v.bit_depth > 10 || chroma != "4:2:0" {
                Support::No(
                    "This VP9 profile (4:4:4 / 12-bit) has no common hardware decoder".into(),
                )
            } else if big > 4096 || v.bit_depth == 10 {
                Support::Maybe("VP9 10-bit / 8K needs a recent GPU".into())
            } else {
                Support::Yes
            }
        }
        "av1" => {
            if chroma != "4:2:0" {
                Support::No("AV1 4:4:4 / 4:2:2 has no common hardware decoder".into())
            } else {
                Support::Maybe("AV1 hardware decoding needs RTX 30+/RDNA2+/Intel Xe or newer, plus the driver's AV1 support".into())
            }
        }
        "mpeg2video" | "mpeg2" | "vc1" | "wmv3" => {
            if big > 2048 {
                Support::No("Legacy codec above 2K is not hardware decoded".into())
            } else {
                Support::Yes
            }
        }
        "mpeg4" | "msmpeg4v3" | "flv1" | "vp8" | "theora" | "prores" | "dnxhd" | "mjpeg"
        | "rv40" | "wmv2" | "wmv1" => Support::No(format!(
            "{codec} has no mainstream GPU decoder; software decoding is normal"
        )),
        _ => Support::Maybe(
            "Unknown codec; trying hardware, software will take over if refused".into(),
        ),
    }
}

enum Support {
    Yes,
    Maybe(String),
    No(String),
}

pub fn plan(input: &PlanInput) -> HwdecPlan {
    let v = input.video;
    let mut rationale = vec![];
    let mut warnings = vec![];

    match input.mode {
        "off" => {
            return HwdecPlan {
                candidates: vec!["no".into()],
                mpv_value: "no".into(),
                expect_software: true,
                rationale: vec!["Hardware decoding is turned off in settings.".into()],
                warnings: software_warnings(v, input.cpu_threads),
            }
        }
        m if m != "auto" => {
            return HwdecPlan {
                candidates: vec![m.to_string()],
                mpv_value: m.to_string(),
                expect_software: false,
                rationale: vec![format!("Decoder forced to '{m}' in settings; mpv will fall back to software if it is refused.")],
                warnings: vec![],
            }
        }
        _ => {}
    }

    let support = codec_support(v);
    let (usable, expect_software) = match &support {
        Support::Yes => (true, false),
        Support::Maybe(why) => {
            warnings.push(why.clone());
            (true, false)
        }
        Support::No(why) => {
            rationale.push(why.clone());
            (false, true)
        }
    };

    if !usable {
        rationale.push("Using software decoding for this stream.".into());
        warnings.extend(software_warnings(v, input.cpu_threads));
        return HwdecPlan {
            candidates: vec!["no".into()],
            mpv_value: "no".into(),
            expect_software,
            rationale,
            warnings,
        };
    }

    let vendor = input.gpu.map(|g| g.vendor).unwrap_or(GpuVendor::Unknown);
    let copy = input.needs_cpu_filters;
    let mut c: Vec<&str> = vec![];
    match input.platform {
        Platform::Windows => {
            // D3D11VA works across all three vendors and is the best general choice; NVDEC is a strong
            // second on NVIDIA; DXVA2 is legacy and only useful on old drivers.
            let (d3d, d3d_alt) = if copy {
                ("d3d11va-copy", "d3d11va")
            } else {
                ("d3d11va", "d3d11va-copy")
            };
            if vendor == GpuVendor::Nvidia {
                c.extend([d3d, if copy { "nvdec-copy" } else { "nvdec" }, d3d_alt]);
                rationale.push("NVIDIA GPU detected: trying D3D11VA, then NVDEC.".into());
            } else {
                c.extend([d3d, d3d_alt]);
                rationale.push(match vendor {
                    GpuVendor::Amd => "AMD GPU detected: using D3D11VA.".to_string(),
                    GpuVendor::Intel => {
                        "Intel GPU detected: using D3D11VA (Quick Sync via the Windows driver)."
                            .to_string()
                    }
                    _ => "GPU vendor unknown: trying D3D11VA.".to_string(),
                });
            }
            if matches!(
                v.codec.as_str(),
                "h264" | "mpeg2video" | "vc1" | "wmv3" | "hevc"
            ) {
                c.push("dxva2-copy");
            }
        }
        Platform::MacOs => c.push(if copy {
            "videotoolbox-copy"
        } else {
            "videotoolbox"
        }),
        Platform::Linux => c.extend(["vaapi", "nvdec", "vaapi-copy"]),
    }
    if copy {
        rationale.push("CPU video filters are active, so copy-back decoders are preferred (slightly higher CPU cost).".into());
    }
    c.push("no");
    let candidates: Vec<String> = c.iter().map(|s| s.to_string()).collect();
    if v.width.max(v.height) >= 7680 {
        warnings.push("8K stream: playback depends heavily on your GPU generation, driver, and memory bandwidth.".into());
    }
    HwdecPlan {
        mpv_value: candidates.join(","),
        candidates,
        expect_software,
        rationale,
        warnings,
    }
}

/// Rough heuristic only: how likely is it that *software* decoding keeps up? Used for warnings, never for refusing.
fn software_warnings(v: &VideoStream, cpu_threads: u32) -> Vec<String> {
    let px_rate = v.width as f64 * v.height as f64 * v.fps.unwrap_or(30.0);
    let mut w = vec![];
    let threads = cpu_threads.max(1) as f64;
    // ~ pixels/second a modern thread can software-decode for efficient codecs (very rough, conservative).
    let per_thread = match v.codec.as_str() {
        "av1" | "hevc" | "h265" => 25e6,
        "vp9" => 35e6,
        _ => 60e6,
    };
    if px_rate > per_thread * threads.min(8.0) {
        w.push(format!(
            "Software decoding of {}×{} @ {:.0} fps ({}) may be too heavy for this CPU. Expect dropped frames.",
            v.width,
            v.height,
            v.fps.unwrap_or(0.0),
            v.codec
        ));
    }
    w
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PerfProfile {
    Quality,
    Balanced,
    Performance,
    SoftwareSafe,
}

impl PerfProfile {
    pub fn parse(s: &str) -> PerfProfile {
        match s {
            "quality" => PerfProfile::Quality,
            "performance" => PerfProfile::Performance,
            "software-safe" => PerfProfile::SoftwareSafe,
            _ => PerfProfile::Balanced,
        }
    }
}

/// mpv options implied by a profile. Applied before `loadfile`; every option is a documented mpv option.
pub fn profile_options(p: PerfProfile) -> Vec<(&'static str, &'static str)> {
    match p {
        PerfProfile::Quality => vec![
            ("vo", "gpu-next"),
            ("gpu-api", "d3d11"),
            ("scale", "ewa_lanczossharp"),
            ("cscale", "spline36"),
            ("dscale", "mitchell"),
            ("dither-depth", "auto"),
            ("deband", "no"),
            ("video-sync", "audio"),
            ("interpolation", "no"),
            ("tone-mapping", "auto"),
            ("hdr-compute-peak", "auto"),
        ],
        PerfProfile::Balanced => vec![
            ("vo", "gpu"),
            ("gpu-api", "d3d11"),
            ("scale", "spline36"),
            ("cscale", "bilinear"),
            ("dscale", "bilinear"),
            ("dither-depth", "auto"),
            ("deband", "no"),
            ("video-sync", "audio"),
            ("interpolation", "no"),
        ],
        PerfProfile::Performance => vec![
            ("vo", "gpu"),
            ("gpu-api", "d3d11"),
            ("scale", "bilinear"),
            ("cscale", "bilinear"),
            ("dscale", "bilinear"),
            ("dither", "no"),
            ("correct-downscaling", "no"),
            ("deband", "no"),
            ("video-sync", "audio"),
            ("framedrop", "vo"),
            ("hdr-compute-peak", "no"),
            ("sws-fast", "yes"),
        ],
        PerfProfile::SoftwareSafe => vec![
            ("vo", "gpu"),
            ("gpu-api", "auto"),
            ("scale", "bilinear"),
            ("cscale", "bilinear"),
            ("dscale", "bilinear"),
            ("dither", "no"),
            ("deband", "no"),
            ("video-sync", "audio"),
            ("framedrop", "decoder+vo"),
            ("vd-lavc-threads", "0"),
            ("vd-lavc-fast", "yes"),
            ("vd-lavc-skiploopfilter", "nonref"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(codec: &str, w: u32, h: u32, depth: u8, chroma: &str) -> VideoStream {
        VideoStream {
            codec: codec.into(),
            width: w,
            height: h,
            bit_depth: depth,
            chroma: Some(chroma.into()),
            fps: Some(24.0),
            ..Default::default()
        }
    }
    fn gpu(v: GpuVendor) -> GpuInfo {
        GpuInfo {
            name: "x".into(),
            vendor: v,
            dedicated_vram_mb: None,
            driver_version: None,
        }
    }
    fn plan_for(v: &VideoStream, vendor: GpuVendor, mode: &str, filters: bool) -> HwdecPlan {
        let g = gpu(vendor);
        plan(&PlanInput {
            video: v,
            gpu: Some(&g),
            platform: Platform::Windows,
            mode,
            needs_cpu_filters: filters,
            cpu_threads: 8,
        })
    }

    #[test]
    fn vendor_detection() {
        assert_eq!(GpuVendor::detect(Some(0x10DE), ""), GpuVendor::Nvidia);
        assert_eq!(
            GpuVendor::detect(None, "AMD Radeon RX 6600"),
            GpuVendor::Amd
        );
        assert_eq!(
            GpuVendor::detect(None, "Intel(R) UHD Graphics 620"),
            GpuVendor::Intel
        );
        assert_eq!(
            GpuVendor::detect(Some(0x1414), "Microsoft Basic Render Driver"),
            GpuVendor::Other
        );
        assert_eq!(GpuVendor::detect(None, ""), GpuVendor::Unknown);
    }

    #[test]
    fn h264_1080p_uses_d3d11va_first() {
        let p = plan_for(
            &video("h264", 1920, 1080, 8, "4:2:0"),
            GpuVendor::Intel,
            "auto",
            false,
        );
        assert_eq!(p.candidates[0], "d3d11va");
        assert_eq!(p.candidates.last().unwrap(), "no");
        assert!(!p.expect_software);
    }

    #[test]
    fn nvidia_adds_nvdec() {
        let p = plan_for(
            &video("hevc", 3840, 2160, 10, "4:2:0"),
            GpuVendor::Nvidia,
            "auto",
            false,
        );
        assert_eq!(&p.candidates[..3], ["d3d11va", "nvdec", "d3d11va-copy"]);
        let a = plan_for(
            &video("hevc", 3840, 2160, 10, "4:2:0"),
            GpuVendor::Amd,
            "auto",
            false,
        );
        assert!(
            !a.candidates.contains(&"nvdec".to_string()),
            "never offer NVDEC on a non-NVIDIA GPU"
        );
    }

    #[test]
    fn hi10p_h264_is_software() {
        let p = plan_for(
            &video("h264", 1920, 1080, 10, "4:2:0"),
            GpuVendor::Nvidia,
            "auto",
            false,
        );
        assert!(p.expect_software);
        assert_eq!(p.mpv_value, "no");
        assert!(p.rationale.iter().any(|r| r.contains("Hi10P")));
    }

    #[test]
    fn h264_over_4096_is_software() {
        let p = plan_for(
            &video("h264", 7680, 4320, 8, "4:2:0"),
            GpuVendor::Nvidia,
            "auto",
            false,
        );
        assert!(p.expect_software);
    }

    #[test]
    fn eight_k_hevc_tries_hw_with_warning() {
        let p = plan_for(
            &video("hevc", 7680, 4320, 10, "4:2:0"),
            GpuVendor::Nvidia,
            "auto",
            false,
        );
        assert!(!p.expect_software);
        assert!(p.warnings.iter().any(|w| w.contains("8K")));
    }

    #[test]
    fn cpu_filters_prefer_copy() {
        let p = plan_for(
            &video("h264", 1920, 1080, 8, "4:2:0"),
            GpuVendor::Amd,
            "auto",
            true,
        );
        assert_eq!(p.candidates[0], "d3d11va-copy");
    }

    #[test]
    fn user_modes_are_respected() {
        let v = video("h264", 1920, 1080, 8, "4:2:0");
        assert_eq!(plan_for(&v, GpuVendor::Intel, "off", false).mpv_value, "no");
        assert_eq!(
            plan_for(&v, GpuVendor::Intel, "nvdec", false).mpv_value,
            "nvdec"
        );
    }

    #[test]
    fn legacy_codecs_are_software() {
        assert!(
            plan_for(
                &video("mpeg4", 720, 480, 8, "4:2:0"),
                GpuVendor::Nvidia,
                "auto",
                false
            )
            .expect_software
        );
        assert!(
            !plan_for(
                &video("mpeg2video", 720, 480, 8, "4:2:0"),
                GpuVendor::Nvidia,
                "auto",
                false
            )
            .expect_software
        );
    }

    #[test]
    fn heavy_software_stream_warns() {
        let mut v = video("av1", 7680, 4320, 10, "4:4:4");
        v.fps = Some(60.0);
        let g = gpu(GpuVendor::Intel);
        let p = plan(&PlanInput {
            video: &v,
            gpu: Some(&g),
            platform: Platform::Windows,
            mode: "off",
            needs_cpu_filters: false,
            cpu_threads: 4,
        });
        assert!(p.warnings.iter().any(|w| w.contains("too heavy")));
    }

    #[test]
    fn every_profile_has_vo_and_is_nonempty() {
        for p in [
            PerfProfile::Quality,
            PerfProfile::Balanced,
            PerfProfile::Performance,
            PerfProfile::SoftwareSafe,
        ] {
            let o = profile_options(p);
            assert!(o.iter().any(|(k, _)| *k == "vo"));
            let mut keys: Vec<_> = o.iter().map(|(k, _)| *k).collect();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), o.len(), "no duplicate option keys in {p:?}");
        }
        assert_eq!(PerfProfile::parse("performance"), PerfProfile::Performance);
        assert_eq!(PerfProfile::parse("garbage"), PerfProfile::Balanced);
    }

    #[test]
    fn primary_gpu_prefers_vram() {
        let s = SystemInfo {
            os: "w".into(),
            cpu_name: "c".into(),
            cpu_threads: 8,
            ram_mb: 16000,
            gpus: vec![
                GpuInfo {
                    name: "igpu".into(),
                    vendor: GpuVendor::Intel,
                    dedicated_vram_mb: Some(128),
                    driver_version: None,
                },
                GpuInfo {
                    name: "dgpu".into(),
                    vendor: GpuVendor::Nvidia,
                    dedicated_vram_mb: Some(8192),
                    driver_version: None,
                },
            ],
        };
        assert_eq!(s.primary_gpu().unwrap().name, "dgpu");
    }
}
