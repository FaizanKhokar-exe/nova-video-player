// SIMULATED backend, used only when the UI runs in a plain browser (npm run dev / screenshots / UI tests).
// It never plays media. The real app talks to the Rust backend; nothing here ships in behaviour terms to Windows.
import type { AppInfo, HistoryEntry, MediaInfo, Settings, Snapshot, Track } from "./types";

const listeners = new Map<string, Set<(p: unknown) => void>>();
export function listen(event: string, cb: (p: unknown) => void): () => void {
  if (!listeners.has(event)) listeners.set(event, new Set());
  listeners.get(event)!.add(cb);
  return () => listeners.get(event)?.delete(cb);
}
function emit(event: string, payload: unknown) { listeners.get(event)?.forEach((cb) => cb(payload)); }

const now = Math.floor(Date.now() / 1000);
let settings: Settings = {
  theme: "dark", accent: "#7C8CFF", volume: 80, muted: false, hwdec_mode: "auto", perf_profile: "balanced",
  seek_small_s: 5, seek_large_s: 30, resume_enabled: true, history_enabled: true, history_limit: 200, autoplay_next: true,
  always_on_top: false, remember_window: true, controls_hide_ms: 2500, audio_device: "auto",
  preferred_audio_langs: ["eng"], preferred_sub_langs: ["eng"], subtitles_by_default: false, thumb_cache_mb: 256, keymap: {},
  subtitle_style: { font: "Segoe UI", size: 46, color: "#FFFFFF", outline_color: "#000000", outline_size: 2, shadow: 1, position: 95, bold: false, override_ass: false },
};
let history: HistoryEntry[] = [
  { path: "D:\\Movies\\Night Harbor (2023) 2160p HDR.mkv", name: "Night Harbor (2023) 2160p HDR", position_s: 3120, duration_s: 7260, last_played: now - 3600, play_count: 2, thumb_path: null, missing: false },
  { path: "D:\\Series\\Orbit S01E04.mp4", name: "Orbit S01E04", position_s: 410, duration_s: 2640, last_played: now - 86400 * 1.2, play_count: 1, thumb_path: null, missing: false },
  { path: "E:\\Clips\\Coastline 8K drone.mp4", name: "Coastline 8K drone", position_s: 0, duration_s: 312, last_played: now - 86400 * 4, play_count: 3, thumb_path: null, missing: false },
  { path: "F:\\Old\\Documentary.avi", name: "Documentary", position_s: 1800, duration_s: 5400, last_played: now - 86400 * 20, play_count: 1, thumb_path: null, missing: true },
];
let pinned = ["D:\\Movies", "D:\\Series"];
let timer: ReturnType<typeof setInterval> | null = null;
let time = 0, duration = 0, paused = false, current = "";

const tracks: Track[] = [
  { id: 1, kind: "video", lang: null, title: null, codec: "hevc", default: true, forced: false, external: false, selected: true, detail: "3840×2160 · 23.976 fps" },
  { id: 1, kind: "audio", lang: "eng", title: "Surround", codec: "eac3", default: true, forced: false, external: false, selected: true, detail: "EAC3 5.1 48 kHz" },
  { id: 2, kind: "audio", lang: "jpn", title: null, codec: "aac", default: false, forced: false, external: false, selected: false, detail: "AAC Stereo 48 kHz" },
  { id: 1, kind: "sub", lang: "eng", title: null, codec: "subrip", default: false, forced: false, external: false, selected: false, detail: null },
  { id: 2, kind: "sub", lang: "fra", title: null, codec: "ass", default: false, forced: false, external: true, selected: false, detail: null },
];
const info: MediaInfo = {
  container: "matroska,webm", container_long: "Matroska / WebM", duration_s: 7260, size_bytes: 52428800000, bitrate: 57760000, chapters: 3,
  video: [{ index: 0, codec: "hevc", profile: "Main 10", width: 3840, height: 2160, fps: 23.976, bit_depth: 10, pix_fmt: "yuv420p10le", chroma: "4:2:0", hdr: "HDR10", color_primaries: "bt2020", color_transfer: "smpte2084", bitrate: 54000000, interlaced: false }],
  audio: [{ index: 1, codec: "eac3", channels: 6, channel_layout: "5.1(side)", sample_rate: 48000, bitrate: 640000, lang: "eng", title: "Surround", default: true }, { index: 2, codec: "aac", channels: 2, channel_layout: "stereo", sample_rate: 48000, bitrate: 192000, lang: "jpn", title: null, default: false }],
  subtitles: [{ index: 3, codec: "subrip", lang: "eng", title: null, default: false, forced: false }],
};

function startTicker() {
  if (timer) clearInterval(timer);
  timer = setInterval(() => {
    if (paused) return;
    time += 0.25;
    if (time >= duration) { time = duration; paused = true; emit("player:prop", { name: "eof-reached", value: "yes" }); emit("player:ended", {}); return; }
    emit("player:prop", { name: "time-pos", value: String(time) });
  }, 250);
}

export async function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  await new Promise((r) => setTimeout(r, 15));
  const ok = (v: unknown) => v as T;
  switch (cmd) {
    case "app_info": return ok({ version: "0.1.0 (simulated)", settings, has_ffmpeg: true, has_ffprobe: true, pending_files: [], schema_version: 2 } satisfies AppInfo);
    case "player_init": return ok(undefined);
    case "system_info": return ok(snapshot().system);
    case "history_recent": return ok(history);
    case "history_refresh_missing": return ok(history);
    case "history_remove": history = history.filter((h) => h.path !== args.path); return ok(true);
    case "history_clear": history = []; return ok(0);
    case "settings_set": settings = args.settings as Settings; return ok(settings);
    case "pinned_list": return ok(pinned);
    case "pinned_add": if (!pinned.includes(args.path as string)) pinned.push(args.path as string); return ok(pinned);
    case "pinned_remove": pinned = pinned.filter((p) => p !== args.path); return ok(pinned);
    case "list_folder": return ok([{ path: "D:\\Movies\\Example A.mkv", name: "Example A", size: 2.1e9 }, { path: "D:\\Movies\\Example B.mp4", name: "Example B", size: 8e8 }]);
    case "split_paths": return ok({ media: args.inputs, subtitles: [] });
    case "sibling_playlist": return ok([args.path, "D:\\Series\\Orbit S01E05.mp4"]);
    case "cache_stats": return ok({ thumbs_bytes: 48_000_000 });
    case "cache_clear": return ok(48_000_000);
    case "audio_devices": return ok([{ name: "auto", description: "Autoselect device" }, { name: "wasapi/{1}", description: "Speakers (Realtek Audio)" }, { name: "wasapi/{2}", description: "Headphones (USB DAC)" }]);
    case "media_info": return ok(info);
    case "get_tracks": return ok(tracks);
    case "diagnostics": return ok(snapshot());
    case "screenshot": return ok("C:\\Users\\you\\Pictures\\Nova Video\\shot.png");
    case "open_file": {
      current = args.path as string;
      const h = history.find((x) => x.path === current);
      duration = h?.duration_s ?? 600;
      time = h && h.position_s > 5 ? h.position_s : 0;
      paused = !!args.paused;
      const name = current.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, "");
      setTimeout(() => {
        emit("player:loaded", { path: current, name, duration, tracks, plan: snapshot().plan, media_info: info, chapters: [{ time: 0, title: "Opening" }, { time: duration * 0.3, title: "Act II" }, { time: duration * 0.7, title: "Finale" }] });
        emit("player:prop", { name: "pause", value: paused ? "yes" : "no" });
        emit("player:prop", { name: "duration", value: String(duration) });
        emit("player:prop", { name: "time-pos", value: String(time) });
      }, 60);
      startTicker();
      return ok({ path: current, name, resume_s: time || null, media_info: info, plan: snapshot().plan });
    }
    case "player_cmd": {
      const c = args.cmd as { cmd: string; [k: string]: unknown };
      if (c.cmd === "toggle_pause") { paused = !paused; emit("player:prop", { name: "pause", value: paused ? "yes" : "no" }); }
      if (c.cmd === "set_pause") { paused = c.value as boolean; emit("player:prop", { name: "pause", value: paused ? "yes" : "no" }); }
      if (c.cmd === "seek_abs") { time = Math.max(0, Math.min(duration, c.seconds as number)); emit("player:prop", { name: "time-pos", value: String(time) }); }
      if (c.cmd === "seek_rel") { time = Math.max(0, Math.min(duration, time + (c.seconds as number))); emit("player:prop", { name: "time-pos", value: String(time) }); }
      if (c.cmd === "set_volume") emit("player:prop", { name: "volume", value: String(c.value) });
      if (c.cmd === "set_speed") emit("player:prop", { name: "speed", value: String(c.value) });
      if (c.cmd === "set_audio_track") tracks.forEach((t) => { if (t.kind === "audio") t.selected = t.id === c.id; });
      if (c.cmd === "set_sub_track") tracks.forEach((t) => { if (t.kind === "sub") t.selected = t.id === c.id; });
      if (c.cmd === "stop") { if (timer) clearInterval(timer); }
      if (c.cmd === "set_audio_track" || c.cmd === "set_sub_track") emit("player:tracks", { tracks });
      return ok(undefined);
    }
    default: return ok(undefined);
  }
}

function snapshot(): Snapshot {
  return {
    system: { os: "Microsoft Windows 11 (simulated)", cpu_name: "Simulated CPU", cpu_threads: 8, ram_mb: 16384, gpus: [{ name: "Simulated GPU", vendor: "nvidia", dedicated_vram_mb: 8192, driver_version: "0.0" }] },
    plan: { candidates: ["d3d11va", "nvdec", "d3d11va-copy", "dxva2-copy", "no"], mpv_value: "d3d11va,nvdec,d3d11va-copy,dxva2-copy,no", expect_software: false, rationale: ["NVIDIA GPU detected: trying D3D11VA, then NVDEC."], warnings: [] },
    profile: settings.perf_profile, props: { "hwdec-current": "d3d11va", "current-vo": "gpu", "video-codec": "hevc", "container-fps": "23.976", "frame-drop-count": "0", "decoder-frame-drop-count": "0" },
    verdict: { level: "ok", drop_rate: 0, window_s: 10, findings: [] }, logs: ["[warn] simulated: this is browser preview data"], libmpv_path: "(simulated)", mpv_version: "mpv 0.0 (simulated)", api_version: [2, 2], has_ffmpeg: true, has_ffprobe: true,
  };
}
