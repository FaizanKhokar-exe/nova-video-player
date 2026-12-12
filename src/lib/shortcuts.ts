export type ActionId =
  | "play_pause" | "seek_back" | "seek_fwd" | "seek_back_large" | "seek_fwd_large"
  | "vol_up" | "vol_down" | "mute" | "fullscreen" | "escape"
  | "frame_step" | "frame_back" | "speed_up" | "speed_down" | "speed_reset"
  | "ab_loop" | "screenshot" | "next" | "prev" | "cycle_subs" | "cycle_audio"
  | "sub_delay_minus" | "sub_delay_plus" | "open" | "mini" | "on_top"
  | "panel_info" | "panel_diag" | "panel_subs" | "panel_audio" | "panel_video" | "prev_chapter" | "next_chapter";

export interface ActionDef { id: ActionId; label: string; group: "Playback" | "Seeking" | "Audio & subtitles" | "Window" | "Panels"; defaults: string[] }

export const ACTIONS: ActionDef[] = [
  { id: "play_pause", label: "Play / pause", group: "Playback", defaults: ["Space", "k"] },
  { id: "frame_step", label: "Next frame", group: "Playback", defaults: ["."] },
  { id: "frame_back", label: "Previous frame", group: "Playback", defaults: [","] },
  { id: "speed_up", label: "Faster", group: "Playback", defaults: ["]"] },
  { id: "speed_down", label: "Slower", group: "Playback", defaults: ["["] },
  { id: "speed_reset", label: "Normal speed", group: "Playback", defaults: ["Backspace"] },
  { id: "ab_loop", label: "A–B repeat (A, then B, then off)", group: "Playback", defaults: ["l"] },
  { id: "screenshot", label: "Screenshot", group: "Playback", defaults: ["s"] },
  { id: "next", label: "Next in playlist", group: "Playback", defaults: ["n"] },
  { id: "prev", label: "Previous in playlist", group: "Playback", defaults: ["p"] },
  { id: "seek_back", label: "Seek back (short)", group: "Seeking", defaults: ["ArrowLeft", "j"] },
  { id: "seek_fwd", label: "Seek forward (short)", group: "Seeking", defaults: ["ArrowRight"] },
  { id: "seek_back_large", label: "Seek back (long)", group: "Seeking", defaults: ["Shift+ArrowLeft"] },
  { id: "seek_fwd_large", label: "Seek forward (long)", group: "Seeking", defaults: ["Shift+ArrowRight"] },
  { id: "prev_chapter", label: "Previous chapter", group: "Seeking", defaults: ["PageDown"] },
  { id: "next_chapter", label: "Next chapter", group: "Seeking", defaults: ["PageUp"] },
  { id: "vol_up", label: "Volume up", group: "Audio & subtitles", defaults: ["ArrowUp"] },
  { id: "vol_down", label: "Volume down", group: "Audio & subtitles", defaults: ["ArrowDown"] },
  { id: "mute", label: "Mute", group: "Audio & subtitles", defaults: ["m"] },
  { id: "cycle_subs", label: "Cycle subtitles", group: "Audio & subtitles", defaults: ["v"] },
  { id: "cycle_audio", label: "Cycle audio track", group: "Audio & subtitles", defaults: ["a"] },
  { id: "sub_delay_minus", label: "Subtitles earlier (−0.1 s)", group: "Audio & subtitles", defaults: ["z"] },
  { id: "sub_delay_plus", label: "Subtitles later (+0.1 s)", group: "Audio & subtitles", defaults: ["x"] },
  { id: "fullscreen", label: "Fullscreen", group: "Window", defaults: ["f", "Enter"] },
  { id: "escape", label: "Leave fullscreen / close panel", group: "Window", defaults: ["Escape"] },
  { id: "open", label: "Open file", group: "Window", defaults: ["Ctrl+o"] },
  { id: "mini", label: "Mini player", group: "Window", defaults: ["Ctrl+m"] },
  { id: "on_top", label: "Always on top", group: "Window", defaults: ["t"] },
  { id: "panel_info", label: "Media information", group: "Panels", defaults: ["i"] },
  { id: "panel_diag", label: "Diagnostics", group: "Panels", defaults: ["Ctrl+d"] },
  { id: "panel_subs", label: "Subtitle Studio", group: "Panels", defaults: ["Ctrl+s"] },
  { id: "panel_audio", label: "Audio", group: "Panels", defaults: ["Ctrl+a"] },
  { id: "panel_video", label: "Video", group: "Panels", defaults: ["Ctrl+e"] },
];

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock"]);

export interface KeyLike { key: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean }

/** Canonical string for a key press, or null for a bare modifier. Examples: "Space", "Ctrl+o", "Shift+ArrowLeft", "]". */
export function comboFromEvent(e: KeyLike): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  let key = e.key === " " ? "Space" : e.key;
  const isLetter = key.length === 1 && key.toLowerCase() !== key.toUpperCase();
  const printable = key.length === 1;
  if (isLetter) key = key.toLowerCase();
  const mods: string[] = [];
  if (e.ctrlKey || e.metaKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  // Shift on a printable non-letter already changed the character itself ("]" -> "}"), so it is not a modifier.
  if (e.shiftKey && (!printable || isLetter)) mods.push("Shift");
  return [...mods, key].join("+");
}

export function combosFor(id: ActionId, overrides: Record<string, string>): string[] {
  const o = overrides[id];
  if (o) return [o];
  return ACTIONS.find((a) => a.id === id)?.defaults ?? [];
}

export function buildKeymap(overrides: Record<string, string>): Map<string, ActionId> {
  const m = new Map<string, ActionId>();
  for (const a of ACTIONS) for (const c of combosFor(a.id, overrides)) if (!m.has(c)) m.set(c, a.id);
  return m;
}

/** Another action already using `combo` (ignoring `except`), if any. */
export function findConflict(overrides: Record<string, string>, except: ActionId, combo: string): ActionId | null {
  for (const a of ACTIONS) if (a.id !== except && combosFor(a.id, overrides).includes(combo)) return a.id;
  return null;
}

export function prettyCombo(c: string): string {
  return c.replace("ArrowLeft", "←").replace("ArrowRight", "→").replace("ArrowUp", "↑").replace("ArrowDown", "↓").replace("Backspace", "⌫").replace(/\+([a-z])$/, (_m, l: string) => `+${l.toUpperCase()}`).replace(/^([a-z])$/, (l) => l.toUpperCase());
}

export function labelFor(id: ActionId): string {
  return ACTIONS.find((a) => a.id === id)?.label ?? id;
}
