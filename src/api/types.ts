// Mirrors the Rust types in nova-core / nova-platform (snake_case on the wire).

export interface SubtitleStyle {
  font: string; size: number; color: string; outline_color: string; outline_size: number;
  shadow: number; position: number; bold: boolean; override_ass: boolean;
}

export interface Settings {
  theme: "dark" | "light"; accent: string; volume: number; muted: boolean;
  hwdec_mode: string; perf_profile: PerfProfile;
  seek_small_s: number; seek_large_s: number;
  resume_enabled: boolean; history_enabled: boolean; history_limit: number; autoplay_next: boolean;
  always_on_top: boolean; remember_window: boolean; controls_hide_ms: number;
  audio_device: string; preferred_audio_langs: string[]; preferred_sub_langs: string[]; subtitles_by_default: boolean;
  thumb_cache_mb: number; keymap: Record<string, string>; subtitle_style: SubtitleStyle;
}

export type PerfProfile = "quality" | "balanced" | "performance" | "software-safe";

export interface HistoryEntry {
  path: string; name: string; position_s: number; duration_s: number | null;
  last_played: number; play_count: number; thumb_path: string | null; missing: boolean;
}

export interface Track {
  id: number; kind: "video" | "audio" | "sub"; lang: string | null; title: string | null; codec: string | null;
  default: boolean; forced: boolean; external: boolean; selected: boolean; detail: string | null;
}

export interface VideoStream {
  index: number; codec: string; profile: string | null; width: number; height: number; fps: number | null;
  bit_depth: number; pix_fmt: string | null; chroma: string | null; hdr: string | null;
  color_primaries: string | null; color_transfer: string | null; bitrate: number | null; interlaced: boolean;
}
export interface AudioStream {
  index: number; codec: string; channels: number | null; channel_layout: string | null; sample_rate: number | null;
  bitrate: number | null; lang: string | null; title: string | null; default: boolean;
}
export interface SubStream { index: number; codec: string; lang: string | null; title: string | null; default: boolean; forced: boolean }
export interface MediaInfo {
  container: string; container_long: string | null; duration_s: number | null; size_bytes: number | null; bitrate: number | null;
  video: VideoStream[]; audio: AudioStream[]; subtitles: SubStream[]; chapters: number;
}

export interface HwdecPlan { candidates: string[]; mpv_value: string; expect_software: boolean; rationale: string[]; warnings: string[] }

export interface OpenResult { path: string; name: string; resume_s: number | null; media_info: MediaInfo | null; plan: HwdecPlan }

export interface Explanation { code: string; title: string; detail: string; suggestions: string[] }
export interface PlayerErrorPayload { path: string | null; error: string; explanation: Explanation; logs: string[] }

export type Action =
  | { kind: "switch_hwdec"; mode: string; label: string }
  | { kind: "use_profile"; profile: PerfProfile; label: string }
  | { kind: "disable_filters"; label: string }
  | { kind: "retry_hardware"; label: string };
export interface Finding { code: string; message: string; action: Action | null }
export interface Verdict { level: "ok" | "warn" | "struggling"; drop_rate: number; window_s: number; findings: Finding[] }

export interface GpuInfo { name: string; vendor: string; dedicated_vram_mb: number | null; driver_version: string | null }
export interface SystemInfo { os: string; cpu_name: string; cpu_threads: number; ram_mb: number; gpus: GpuInfo[] }

export interface Snapshot {
  system: SystemInfo; plan: HwdecPlan | null; profile: PerfProfile; props: Record<string, string>;
  verdict: Verdict | null; logs: string[]; libmpv_path: string; mpv_version: string | null;
  api_version: [number, number]; has_ffmpeg: boolean; has_ffprobe: boolean;
}

export interface Sprite { path: string; cols: number; rows: number; thumb_w: number; thumb_h: number; interval_s: number; count: number }
export interface Chapter { time: number; title?: string }
export interface AppInfo { version: string; settings: Settings; has_ffmpeg: boolean; has_ffprobe: boolean; pending_files: string[]; schema_version: number }
export interface AudioDevice { name: string; description: string }
export interface FileEntry { path: string; name: string; size: number }
export interface SplitPaths { media: string[]; subtitles: string[] }

export interface UiError { code: string; message: string }

export type PlayerCmd =
  | { cmd: "toggle_pause" } | { cmd: "set_pause"; value: boolean } | { cmd: "stop" }
  | { cmd: "seek_abs"; seconds: number; exact: boolean } | { cmd: "seek_rel"; seconds: number } | { cmd: "seek_chapter"; delta: number }
  | { cmd: "set_volume"; value: number } | { cmd: "set_mute"; value: boolean } | { cmd: "set_speed"; value: number }
  | { cmd: "set_audio_track"; id: number } | { cmd: "set_sub_track"; id: number }
  | { cmd: "set_sub_delay"; seconds: number } | { cmd: "set_audio_delay"; seconds: number }
  | { cmd: "add_subtitle"; path: string } | { cmd: "apply_subtitle_style" }
  | { cmd: "frame_step" } | { cmd: "frame_back" } | { cmd: "ab_cycle" } | { cmd: "ab_set"; a: number | null; b: number | null }
  | { cmd: "set_video_adjust"; name: string; value: number } | { cmd: "reset_video_adjust" }
  | { cmd: "set_aspect"; value: string } | { cmd: "set_rotate"; degrees: number } | { cmd: "set_crop"; preset: string }
  | { cmd: "set_zoom"; percent: number } | { cmd: "set_deinterlace"; value: "auto" | "on" | "off" } | { cmd: "set_sharpen"; level: number }
  | { cmd: "set_audio_device"; name: string } | { cmd: "set_equalizer"; gains: number[] } | { cmd: "set_normalize"; value: boolean }
  | { cmd: "set_audio_channels"; mode: string } | { cmd: "set_hwdec"; mode: string } | { cmd: "set_profile"; profile: PerfProfile }
  | { cmd: "set_loop_file"; value: boolean };
