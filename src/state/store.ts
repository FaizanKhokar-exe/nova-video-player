import { useSyncExternalStore } from "react";
import type {
  Chapter, HistoryEntry, HwdecPlan, MediaInfo, PlayerErrorPayload, Settings, Sprite, Track, UiError, Verdict,
} from "../api/types";

export type PanelId = "subs" | "audio" | "video" | "info" | "diag" | "playlist" | null;

export interface Toast { id: number; text: string; kind: "info" | "error" | "ok" }

export interface AppState {
  ready: boolean;
  view: "dashboard" | "player";
  settings: Settings | null;
  version: string;
  hasFfmpeg: boolean;
  hasFfprobe: boolean;
  engineError: UiError | null;
  simulated: boolean;
  recent: HistoryEntry[];
  pinned: string[];
  dropping: boolean;
  settingsOpen: boolean;

  // current media
  path: string | null;
  name: string;
  loading: boolean;
  time: number;
  duration: number;
  paused: boolean;
  buffering: boolean;
  ended: boolean;
  volume: number;
  muted: boolean;
  speed: number;
  tracks: Track[];
  chapters: Chapter[];
  abA: number | null;
  abB: number | null;
  subDelay: number;
  audioDelay: number;
  plan: HwdecPlan | null;
  mediaInfo: MediaInfo | null;
  sprite: Sprite | null;
  error: PlayerErrorPayload | null;
  verdict: Verdict | null;
  hwdecCurrent: string | null;
  loopFile: boolean;
  vadj: Record<string, number>;
  eq: number[];
  normalize: boolean;
  sharpen: number;
  zoom: number;
  aspect: string;
  crop: string;
  deint: string;
  rotate: number;
  playlist: string[];
  playlistIndex: number;

  // chrome
  panel: PanelId;
  fullscreen: boolean;
  mini: boolean;
  onTop: boolean;
  toasts: Toast[];
}

const initial: AppState = {
  ready: false, view: "dashboard", settings: null, version: "", hasFfmpeg: false, hasFfprobe: false, engineError: null, simulated: false,
  recent: [], pinned: [], dropping: false, settingsOpen: false,
  path: null, name: "", loading: false, time: 0, duration: 0, paused: true, buffering: false, ended: false, volume: 80, muted: false, speed: 1,
  tracks: [], chapters: [], abA: null, abB: null, subDelay: 0, audioDelay: 0, plan: null, mediaInfo: null, sprite: null, error: null,
  verdict: null, hwdecCurrent: null, loopFile: false, vadj: {}, eq: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], normalize: false, sharpen: 0, zoom: 100, aspect: "auto", crop: "none", deint: "auto", rotate: 0, playlist: [], playlistIndex: -1,
  panel: null, fullscreen: false, mini: false, onTop: false, toasts: [],
};

let state: AppState = initial;
const subs = new Set<() => void>();

export const getState = () => state;
export function setState(p: Partial<AppState> | ((s: AppState) => Partial<AppState>)): void {
  const patch = typeof p === "function" ? p(state) : p;
  state = { ...state, ...patch };
  subs.forEach((f) => f());
}
export function subscribe(f: () => void): () => void {
  subs.add(f);
  return () => { subs.delete(f); };
}
/** Selector must return a primitive or a stable reference (state slice), never a fresh object. */
export function useStore<T>(sel: (s: AppState) => T): T {
  return useSyncExternalStore(subscribe, () => sel(state), () => sel(state));
}
export function resetMedia(): Partial<AppState> {
  return {
    path: null, name: "", time: 0, duration: 0, paused: true, buffering: false, ended: false, tracks: [], chapters: [], abA: null, abB: null,
    subDelay: 0, audioDelay: 0, plan: null, mediaInfo: null, sprite: null, error: null, verdict: null, hwdecCurrent: null, loopFile: false,
  };
}
export function settingsOf(s: AppState): Settings {
  if (!s.settings) throw new Error("settings not loaded");
  return s.settings;
}
