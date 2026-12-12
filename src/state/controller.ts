import { api, isTauri, listen, pickFiles, toUiError, win } from "../api/ipc";
import type { Chapter, PlayerErrorPayload, Settings, Sprite, Track, Verdict, HwdecPlan, MediaInfo } from "../api/types";
import { clamp } from "../lib/format";
import { buildKeymap, comboFromEvent, type ActionId } from "../lib/shortcuts";
import { getState, resetMedia, setState } from "./store";

const SPEEDS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 3, 4];
let toastId = 0;
let keymap = buildKeymap({});
let started = false;
let prevSize: { w: number; h: number } | null = null;
let thumbRefresh: ReturnType<typeof setTimeout> | null = null;

export function toast(text: string, kind: "info" | "error" | "ok" = "info"): void {
  const id = ++toastId;
  setState((s) => ({ toasts: [...s.toasts.slice(-3), { id, text, kind }] }));
  setTimeout(() => setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), kind === "error" ? 6000 : 3000);
}

function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const f = (c: number) => { const v = c / 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
  return 0.2126 * f((n >> 16) & 255) + 0.7152 * f((n >> 8) & 255) + 0.0722 * f(n & 255);
}

export function applyTheme(s: Settings): void {
  const r = document.documentElement;
  r.dataset.theme = s.theme;
  r.style.setProperty("--accent", s.accent);
  r.style.setProperty("--accent-ink", luminance(s.accent) > 0.45 ? "#10121c" : "#ffffff");
}

export async function saveSettings(patch: Partial<Settings>): Promise<void> {
  const cur = getState().settings;
  if (!cur) return;
  try {
    const saved = await api.settingsSet({ ...cur, ...patch });
    keymap = buildKeymap(saved.keymap);
    setState({ settings: saved });
    applyTheme(saved);
  } catch (e) { toast(toUiError(e).message, "error"); }
}

async function cmd(c: Parameters<typeof api.cmd>[0], quiet = false): Promise<boolean> {
  try { await api.cmd(c); return true; } catch (e) { if (!quiet) toast(toUiError(e).message, "error"); return false; }
}
export const send = cmd;

export async function refreshRecent(checkMissing = false): Promise<void> {
  try {
    setState({ recent: await api.historyRecent(60) });
    if (checkMissing) setState({ recent: await api.historyRefreshMissing() });
  } catch { /* history is a convenience; never block the UI */ }
}

// ------------------------------------------------------------------ opening

export async function openPaths(inputs: string[]): Promise<void> {
  if (inputs.length === 0) return;
  let split;
  try { split = await api.splitPaths(inputs); } catch (e) { toast(toUiError(e).message, "error"); return; }
  const s = getState();
  if (split.subtitles.length && s.path) for (const p of split.subtitles) await cmd({ cmd: "add_subtitle", path: p });
  if (split.media.length === 0) {
    if (split.subtitles.length && !s.path) toast("Open a video first, then drop the subtitle file onto it.", "info");
    else if (!split.subtitles.length) toast("Nothing playable in that selection.", "error");
    return;
  }
  let list = split.media;
  let idx = 0;
  if (list.length === 1) {
    // One file: offer its folder as a playlist so Next/Previous work like in any desktop player.
    try {
      const sib = await api.siblingPlaylist(list[0]!);
      if (sib.length > 1) { list = sib; idx = Math.max(0, sib.indexOf(split.media[0]!)); }
    } catch { /* siblings are optional */ }
  }
  setState({ playlist: list, playlistIndex: idx });
  await playIndex(idx);
}

export async function playIndex(i: number, startS?: number | null): Promise<void> {
  const path = getState().playlist[i];
  if (!path) return;
  setState({ ...resetMedia(), view: "player", loading: true, playlistIndex: i, path, name: path.split(/[\\/]/).pop() ?? path, ended: false });
  try {
    const r = await api.openFile(path, startS ?? null, false);
    setState({ name: r.name, plan: r.plan, mediaInfo: r.media_info });
    if (r.resume_s) toast(`Resuming from ${Math.floor(r.resume_s / 60)}:${String(Math.floor(r.resume_s % 60)).padStart(2, "0")}`, "info");
  } catch (e) {
    const err = toUiError(e);
    toast(err.message, "error");
    setState({ loading: false });
    if (!getState().duration) goHome();
  }
}

export async function openDialog(): Promise<void> {
  try { await openPaths(await pickFiles("video")); } catch (e) { toast(toUiError(e).message, "error"); }
}

export async function addSubtitleDialog(): Promise<void> {
  const files = await pickFiles("subtitle");
  for (const f of files) await cmd({ cmd: "add_subtitle", path: f });
}

export async function goHome(): Promise<void> {
  if (getState().fullscreen) await toggleFullscreen();
  if (getState().mini) await toggleMini();
  await cmd({ cmd: "stop" }, true);
  setState({ ...resetMedia(), view: "dashboard", panel: null, loading: false });
  await refreshRecent(true);
}

export function next(): void { const s = getState(); if (s.playlistIndex + 1 < s.playlist.length) void playIndex(s.playlistIndex + 1); }
export function prev(): void {
  const s = getState();
  if (s.time > 5 || s.playlistIndex <= 0) void cmd({ cmd: "seek_abs", seconds: 0, exact: true });
  else void playIndex(s.playlistIndex - 1);
}

// ------------------------------------------------------------------ transport

export const togglePause = () => { if (getState().ended) return replay(); return cmd({ cmd: "toggle_pause" }); };
export function replay(): Promise<boolean> { setState({ ended: false }); return cmd({ cmd: "seek_abs", seconds: 0, exact: true }).then(() => cmd({ cmd: "set_pause", value: false })); }
export const seekRel = (sec: number) => cmd({ cmd: "seek_rel", seconds: sec });
export const seekAbs = (sec: number, exact: boolean) => cmd({ cmd: "seek_abs", seconds: Math.max(0, sec), exact }, true);
export async function setVolume(v: number): Promise<void> {
  const vol = Math.round(clamp(v, 0, 130));
  setState({ volume: vol, muted: false });
  await cmd({ cmd: "set_volume", value: vol }, true);
  if (getState().muted) await cmd({ cmd: "set_mute", value: false }, true);
}
export const toggleMute = () => cmd({ cmd: "set_mute", value: !getState().muted });
export function setSpeed(v: number): Promise<boolean> { return cmd({ cmd: "set_speed", value: v }); }
export function stepSpeed(dir: 1 | -1): void {
  const cur = getState().speed;
  const i = SPEEDS.findIndex((x) => x >= cur - 1e-6);
  const j = clamp((i < 0 ? SPEEDS.length - 1 : i) + dir, 0, SPEEDS.length - 1);
  void setSpeed(SPEEDS[j]!);
}
export function cycleTrack(kind: "sub" | "audio"): void {
  const list = getState().tracks.filter((t) => t.kind === kind);
  if (!list.length) { toast(kind === "sub" ? "No subtitles in this file" : "No audio tracks", "info"); return; }
  const idx = list.findIndex((t) => t.selected);
  if (kind === "sub") {
    const nextTrack: Track | undefined = list[idx + 1];
    void cmd({ cmd: "set_sub_track", id: nextTrack ? nextTrack.id : 0 });
    toast(nextTrack ? `Subtitles: ${nextTrack.lang ?? "track " + nextTrack.id}` : "Subtitles off", "info");
  } else {
    const t = list[(idx + 1) % list.length]!;
    void cmd({ cmd: "set_audio_track", id: t.id });
    toast(`Audio: ${t.lang ?? "track " + t.id}`, "info");
  }
}
export function nudgeSubDelay(d: number): void {
  const v = Math.round((getState().subDelay + d) * 100) / 100;
  void cmd({ cmd: "set_sub_delay", seconds: v });
  toast(`Subtitle delay ${v > 0 ? "+" : ""}${v.toFixed(2)} s`, "info");
}
export async function screenshot(): Promise<void> {
  try { const p = await api.screenshot(); toast("Screenshot saved", "ok"); void p; } catch (e) { toast(toUiError(e).message, "error"); }
}

// ------------------------------------------------------------------ window chrome

export async function toggleFullscreen(): Promise<void> {
  const v = !getState().fullscreen;
  setState({ fullscreen: v });
  await win.setFullscreen(v);
}
export async function toggleOnTop(): Promise<void> {
  const v = !getState().onTop;
  setState({ onTop: v });
  await win.setOnTop(v);
}
export async function toggleMini(): Promise<void> {
  const s = getState();
  if (!s.mini) {
    prevSize = await win.innerSize();
    setState({ mini: true, panel: null });
    await win.setSize(480, 270);
    await win.setOnTop(true);
  } else {
    setState({ mini: false });
    if (prevSize) await win.setSize(prevSize.w, prevSize.h);
    await win.setOnTop(s.onTop || !!s.settings?.always_on_top);
  }
}
export function togglePanel(p: NonNullable<ReturnType<typeof getState>["panel"]>): void {
  setState((s) => ({ panel: s.panel === p ? null : p }));
}

// ------------------------------------------------------------------ keyboard

export function handleKey(e: KeyboardEvent): void {
  const t = e.target as HTMLElement | null;
  if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable)) {
    if (e.key === "Escape") t.blur();
    return;
  }
  if (getState().settingsOpen) return;
  const combo = comboFromEvent(e);
  if (!combo) return;
  const action = keymap.get(combo);
  if (!action) return;
  const s = getState();
  if (action === "open") { e.preventDefault(); void openDialog(); return; }
  if (s.view !== "player") return;
  e.preventDefault();
  runAction(action);
}

export function runAction(a: ActionId): void {
  const s = getState();
  const set = s.settings;
  switch (a) {
    case "play_pause": void togglePause(); break;
    case "seek_back": void seekRel(-(set?.seek_small_s ?? 5)); break;
    case "seek_fwd": void seekRel(set?.seek_small_s ?? 5); break;
    case "seek_back_large": void seekRel(-(set?.seek_large_s ?? 30)); break;
    case "seek_fwd_large": void seekRel(set?.seek_large_s ?? 30); break;
    case "vol_up": void setVolume(s.volume + 5); break;
    case "vol_down": void setVolume(s.volume - 5); break;
    case "mute": void toggleMute(); break;
    case "fullscreen": void toggleFullscreen(); break;
    case "escape": if (s.panel) setState({ panel: null }); else if (s.fullscreen) void toggleFullscreen(); else if (s.mini) void toggleMini(); break;
    case "frame_step": void cmd({ cmd: "frame_step" }); break;
    case "frame_back": void cmd({ cmd: "frame_back" }); break;
    case "speed_up": stepSpeed(1); break;
    case "speed_down": stepSpeed(-1); break;
    case "speed_reset": void setSpeed(1); break;
    case "ab_loop": void cmd({ cmd: "ab_cycle" }); break;
    case "screenshot": void screenshot(); break;
    case "next": next(); break;
    case "prev": prev(); break;
    case "cycle_subs": cycleTrack("sub"); break;
    case "cycle_audio": cycleTrack("audio"); break;
    case "sub_delay_minus": nudgeSubDelay(-0.1); break;
    case "sub_delay_plus": nudgeSubDelay(0.1); break;
    case "open": void openDialog(); break;
    case "mini": void toggleMini(); break;
    case "on_top": void toggleOnTop(); break;
    case "panel_info": togglePanel("info"); break;
    case "panel_diag": togglePanel("diag"); break;
    case "panel_subs": togglePanel("subs"); break;
    case "panel_audio": togglePanel("audio"); break;
    case "panel_video": togglePanel("video"); break;
    case "prev_chapter": void cmd({ cmd: "seek_chapter", delta: -1 }); break;
    case "next_chapter": void cmd({ cmd: "seek_chapter", delta: 1 }); break;
  }
}

// ------------------------------------------------------------------ backend events

function onProp(p: { name: string; value: string | null }): void {
  const num = () => (p.value == null ? null : Number(p.value));
  switch (p.name) {
    case "time-pos": { const v = num(); if (v != null && Number.isFinite(v)) setState({ time: v }); break; }
    case "duration": { const v = num(); if (v != null && Number.isFinite(v)) setState({ duration: v }); break; }
    case "pause": setState({ paused: p.value === "yes", loading: false }); break;
    case "volume": { const v = num(); if (v != null) setState({ volume: Math.round(v) }); break; }
    case "mute": setState({ muted: p.value === "yes" }); break;
    case "speed": { const v = num(); if (v != null) setState({ speed: v }); break; }
    case "paused-for-cache": setState({ buffering: p.value === "yes" }); break;
    case "ab-loop-a": setState({ abA: p.value && p.value !== "no" ? Number(p.value) : null }); break;
    case "ab-loop-b": setState({ abB: p.value && p.value !== "no" ? Number(p.value) : null }); break;
    case "sub-delay": { const v = num(); if (v != null) setState({ subDelay: v }); break; }
    case "audio-delay": { const v = num(); if (v != null) setState({ audioDelay: v }); break; }
    case "hwdec-current": setState({ hwdecCurrent: p.value }); break;
    case "brightness": case "contrast": case "saturation": case "gamma": case "hue": {
      const v = num(); if (v != null && Number.isFinite(v)) setState((s) => ({ vadj: { ...s.vadj, [p.name]: Math.round(v) } }));
      break;
    }
    case "video-rotate": { const v = num(); if (v != null && Number.isFinite(v)) setState({ rotate: Math.round(v) }); break; }
    case "eof-reached": if (p.value !== "yes") setState({ ended: false }); break;
    case "chapter-list": {
      try { const raw = p.value ? (JSON.parse(p.value) as Chapter[]) : []; setState({ chapters: raw }); } catch { /* ignore */ }
      break;
    }
  }
}

function onEnded(): void {
  const s = getState();
  if (s.settings?.autoplay_next && s.playlistIndex + 1 < s.playlist.length) { next(); return; }
  setState({ ended: true, paused: true });
}

export async function init(): Promise<void> {
  if (started) return;
  started = true;
  let pending: string[] = [];
  try {
    const info = await api.appInfo();
    pending = info.pending_files;
    keymap = buildKeymap(info.settings.keymap);
    applyTheme(info.settings);
    setState({ settings: info.settings, version: info.version, hasFfmpeg: info.has_ffmpeg, hasFfprobe: info.has_ffprobe, simulated: !isTauri, volume: info.settings.volume, muted: info.settings.muted, onTop: info.settings.always_on_top, ready: true });
    if (info.settings.always_on_top) void win.setOnTop(true);

    await listen<{ name: string; value: string | null }>("player:prop", onProp);
    await listen<{ path: string; duration: number | null; tracks: Track[]; plan: HwdecPlan | null; media_info: MediaInfo | null; chapters: Chapter[] | null }>("player:loaded", (p) => {
      setState((s) => ({ loading: false, duration: p.duration ?? s.duration, tracks: p.tracks, plan: p.plan ?? s.plan, mediaInfo: p.media_info ?? s.mediaInfo, chapters: p.chapters ?? s.chapters, ended: false }));
    });
    await listen<{ tracks: Track[] }>("player:tracks", (p) => setState({ tracks: p.tracks }));
    await listen<PlayerErrorPayload>("player:error", (p) => setState({ error: p, loading: false }));
    await listen<{ verdict: Verdict; hwdec_current: string | null }>("player:stats", (p) => setState({ verdict: p.verdict, hwdecCurrent: p.hwdec_current }));
    await listen<{ path: string; sprite: Sprite }>("player:sprite", (p) => { if (p.path === getState().path) setState({ sprite: p.sprite }); });
    await listen("player:thumb", () => { if (thumbRefresh) clearTimeout(thumbRefresh); thumbRefresh = setTimeout(() => void refreshRecent(), 500); });
    await listen("player:ended", onEnded);
    await listen<string[]>("app:open-files", (files) => void openPaths(files));
    await win.onDrop((paths, over) => {
      setState({ dropping: over });
      if (paths.length) void openPaths(paths);
    });
  } catch (e) {
    toast(toUiError(e).message, "error");
  }

  try { setState({ pinned: await api.pinnedList() }); } catch { /* optional */ }
  await refreshRecent(true);
  try { await api.playerInit(); } catch (e) { setState({ engineError: toUiError(e) }); }

  if (pending.length) void openPaths(pending);
}

// ------------------------------------------------------------------ diagnostics actions (always user-initiated)

import type { Action } from "../api/types";
export async function applyAction(a: Action): Promise<void> {
  switch (a.kind) {
    case "switch_hwdec": await cmd({ cmd: "set_hwdec", mode: a.mode }); break;
    case "retry_hardware": await cmd({ cmd: "set_hwdec", mode: "d3d11va-copy" }); break;
    case "use_profile": await cmd({ cmd: "set_profile", profile: a.profile }); await saveSettings({ perf_profile: a.profile }); break;
    case "disable_filters": await cmd({ cmd: "set_sharpen", level: 0 }); break;
  }
  toast(`Applied: ${a.label}`, "ok");
}
