import type {
  AppInfo, AudioDevice, FileEntry, HistoryEntry, MediaInfo, OpenResult, PlayerCmd, Settings, Snapshot, SplitPaths, SystemInfo, Track, UiError,
} from "./types";
import * as mock from "./mock";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Normalise whatever invoke rejects with (UiError object, string, Error) into a UiError. */
export function toUiError(e: unknown): UiError {
  if (e && typeof e === "object" && "code" in e && "message" in e) return e as UiError;
  if (e instanceof Error) return { code: "unknown", message: e.message };
  return { code: "unknown", message: String(e) };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri) return mock.invoke<T>(cmd, args);
  const { invoke } = await import("@tauri-apps/api/core");
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toUiError(e);
  }
}

export async function listen<T>(event: string, cb: (payload: T) => void): Promise<() => void> {
  if (!isTauri) return mock.listen(event, cb as (p: unknown) => void);
  const { listen: l } = await import("@tauri-apps/api/event");
  return l<T>(event, (e) => cb(e.payload));
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  playerInit: () => call<void>("player_init"),
  systemInfo: () => call<SystemInfo>("system_info"),
  openFile: (path: string, startS?: number | null, paused?: boolean) => call<OpenResult>("open_file", { path, startS: startS ?? null, paused: paused ?? false }),
  cmd: (cmd: PlayerCmd) => call<void>("player_cmd", { cmd }),
  tracks: () => call<Track[]>("get_tracks"),
  mediaInfo: () => call<MediaInfo | null>("media_info"),
  audioDevices: () => call<AudioDevice[]>("audio_devices"),
  diagnostics: () => call<Snapshot>("diagnostics"),
  screenshot: () => call<string>("screenshot"),
  reveal: (path: string) => call<void>("reveal", { path }),
  splitPaths: (inputs: string[]) => call<SplitPaths>("split_paths", { inputs }),
  siblingPlaylist: (path: string) => call<string[]>("sibling_playlist", { path }),
  listFolder: (path: string) => call<FileEntry[]>("list_folder", { path }),
  historyRecent: (limit = 50) => call<HistoryEntry[]>("history_recent", { limit }),
  historyRefreshMissing: () => call<HistoryEntry[]>("history_refresh_missing"),
  historyRemove: (path: string) => call<boolean>("history_remove", { path }),
  historyClear: () => call<number>("history_clear"),
  settingsSet: (settings: Settings) => call<Settings>("settings_set", { settings }),
  pinnedList: () => call<string[]>("pinned_list"),
  pinnedAdd: (path: string) => call<string[]>("pinned_add", { path }),
  pinnedRemove: (path: string) => call<string[]>("pinned_remove", { path }),
  cacheStats: () => call<{ thumbs_bytes: number }>("cache_stats"),
  cacheClear: () => call<number>("cache_clear"),
};

/** Native file dialog (Tauri) — in the browser preview returns the simulated sample. */
export async function pickFiles(kind: "video" | "subtitle"): Promise<string[]> {
  if (!isTauri) return kind === "video" ? ["C:\\Videos\\Sample (simulated).mkv"] : [];
  const { open } = await import("@tauri-apps/plugin-dialog");
  const filters = kind === "video"
    ? [{ name: "Video & audio", extensions: ["mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "ogv", "3gp", "mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "mka"] }, { name: "All files", extensions: ["*"] }]
    : [{ name: "Subtitles", extensions: ["srt", "ass", "ssa", "vtt", "sub", "sup", "smi"] }];
  const r = await open({ multiple: kind === "video", filters });
  return r == null ? [] : Array.isArray(r) ? r : [r];
}

export async function pickFolder(): Promise<string | null> {
  if (!isTauri) return "C:\\Videos (simulated)";
  const { open } = await import("@tauri-apps/plugin-dialog");
  const r = await open({ directory: true, multiple: false });
  return typeof r === "string" ? r : null;
}

export async function assetUrl(path: string): Promise<string> {
  if (!isTauri) return path;
  const { convertFileSrc } = await import("@tauri-apps/api/core");
  return convertFileSrc(path);
}

export function assetUrlSync(path: string): string {
  if (!isTauri) return path;
  // Same scheme convertFileSrc produces on Windows/WebView2: http://asset.localhost/<encoded path>
  return `http://asset.localhost/${encodeURIComponent(path)}`;
}

export const win = {
  async minimize() { if (isTauri) (await import("@tauri-apps/api/window")).getCurrentWindow().minimize(); },
  async toggleMaximize() { if (isTauri) (await import("@tauri-apps/api/window")).getCurrentWindow().toggleMaximize(); },
  async close() { if (isTauri) (await import("@tauri-apps/api/window")).getCurrentWindow().close(); },
  async setFullscreen(v: boolean) { if (isTauri) await (await import("@tauri-apps/api/window")).getCurrentWindow().setFullscreen(v); },
  async setOnTop(v: boolean) { if (isTauri) await (await import("@tauri-apps/api/window")).getCurrentWindow().setAlwaysOnTop(v); },
  async startDragging() { if (isTauri) await (await import("@tauri-apps/api/window")).getCurrentWindow().startDragging(); },
  async setSize(w: number, h: number) {
    if (!isTauri) return;
    const m = await import("@tauri-apps/api/window");
    await m.getCurrentWindow().setSize(new m.LogicalSize(w, h));
  },
  async innerSize(): Promise<{ w: number; h: number } | null> {
    if (!isTauri) return null;
    const win = (await import("@tauri-apps/api/window")).getCurrentWindow();
    const s = await win.innerSize();
    const f = await win.scaleFactor();
    return { w: Math.round(s.width / f), h: Math.round(s.height / f) };
  },
  async onDrop(cb: (paths: string[], over: boolean) => void): Promise<() => void> {
    if (!isTauri) return () => {};
    const { getCurrentWebview } = await import("@tauri-apps/api/webview");
    return getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "drop") cb(p.paths, false);
      else if (p.type === "enter" || p.type === "over") cb([], true);
      else cb([], false);
    });
  },
};
