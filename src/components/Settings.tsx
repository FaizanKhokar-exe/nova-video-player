import { useEffect, useState } from "react";
import { api } from "../api/ipc";
import type { PerfProfile } from "../api/types";
import { formatBytes } from "../lib/format";
import { ACTIONS, combosFor, comboFromEvent, findConflict, prettyCombo, type ActionId } from "../lib/shortcuts";
import { refreshRecent, saveSettings, toast } from "../state/controller";
import { setState, useStore } from "../state/store";
import { Icon } from "./Icon";
import { Group, Seg, Slider, Switch } from "./ui";

const ACCENTS = ["#7C8CFF", "#4CC9F0", "#4CD08A", "#F5B942", "#FF7A90", "#B388FF", "#FF8A4C"];
const TABS = ["Appearance", "Playback", "Performance", "Languages", "Shortcuts", "Storage & privacy", "About"] as const;
type Tab = (typeof TABS)[number];

function Shortcuts() {
  const settings = useStore((s) => s.settings)!;
  const [rec, setRec] = useState<ActionId | null>(null);
  useEffect(() => {
    if (!rec) return;
    const h = (e: KeyboardEvent) => {
      e.preventDefault(); e.stopPropagation();
      if (e.key === "Escape") { setRec(null); return; }
      const c = comboFromEvent(e);
      if (!c) return;
      const clash = findConflict(settings.keymap, rec, c);
      if (clash) { toast(`“${prettyCombo(c)}” is already used by “${ACTIONS.find((a) => a.id === clash)?.label}”.`, "error"); return; }
      void saveSettings({ keymap: { ...settings.keymap, [rec]: c } });
      setRec(null);
    };
    window.addEventListener("keydown", h, true);
    return () => window.removeEventListener("keydown", h, true);
  }, [rec, settings.keymap]);
  const groups = [...new Set(ACTIONS.map((a) => a.group))];
  return (
    <>
      <p className="note">Click a shortcut, then press the new key combination. Press Esc to cancel.</p>
      {groups.map((g) => (
        <Group key={g} title={g}>
          {ACTIONS.filter((a) => a.group === g).map((a) => (
            <div className="keyrow" key={a.id}>
              <span>{a.label}</span>
              <span style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <button className={`kbd ${rec === a.id ? "rec" : ""}`} onClick={() => setRec(rec === a.id ? null : a.id)} aria-label={`Change shortcut for ${a.label}`}>
                  {rec === a.id ? "Press a key…" : combosFor(a.id, settings.keymap).map(prettyCombo).join(" / ")}
                </button>
                {settings.keymap[a.id] && <button className="btn sm ghost" onClick={() => { const k = { ...settings.keymap }; delete k[a.id]; void saveSettings({ keymap: k }); }}>Reset</button>}
              </span>
            </div>
          ))}
        </Group>
      ))}
      <button className="btn" style={{ marginTop: 16 }} onClick={() => void saveSettings({ keymap: {} })}>Reset all shortcuts</button>
    </>
  );
}

export function SettingsModal() {
  const s = useStore((x) => x.settings)!;
  const version = useStore((x) => x.version);
  const [tab, setTab] = useState<Tab>("Appearance");
  const [cache, setCache] = useState<number | null>(null);
  useEffect(() => { void api.cacheStats().then((c) => setCache(c.thumbs_bytes)).catch(() => setCache(null)); }, []);
  useEffect(() => {
    const h = (e: KeyboardEvent) => { if (e.key === "Escape" && !(e.target as HTMLElement)?.closest?.(".kbd")) setState({ settingsOpen: false }); };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);
  const langs = (v: string[]) => v.join(", ");
  const parseLangs = (t: string) => t.split(",").map((x) => x.trim().toLowerCase()).filter(Boolean);

  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) setState({ settingsOpen: false }); }}>
      <div className="modal" role="dialog" aria-modal="true" aria-label="Settings">
        <header><h2>Settings</h2><button className="cbtn" style={{ color: "var(--text)" }} aria-label="Close settings" onClick={() => setState({ settingsOpen: false })}><Icon name="x" size={18} /></button></header>
        <div className="cols">
          <nav>{TABS.map((t) => <button key={t} className={t === tab ? "sel" : ""} onClick={() => setTab(t)}>{t}</button>)}</nav>
          <div className="content">
            {tab === "Appearance" && (
              <>
                <Group title="Theme"><Seg value={s.theme} options={[{ v: "dark", label: "Dark" }, { v: "light", label: "Light" }]} onChange={(v) => void saveSettings({ theme: v })} /></Group>
                <Group title="Accent colour">
                  <div className="swatches">
                    {ACCENTS.map((c) => <button key={c} className={`swatch ${s.accent.toLowerCase() === c.toLowerCase() ? "sel" : ""}`} style={{ background: c }} aria-label={`Accent ${c}`} onClick={() => void saveSettings({ accent: c })} />)}
                    <input type="color" value={s.accent} aria-label="Custom accent colour" onChange={(e) => void saveSettings({ accent: e.target.value.toUpperCase() })} />
                  </div>
                </Group>
                <Group title="Player controls"><Slider label="Hide after" value={s.controls_hide_ms} min={1000} max={8000} step={250} onCommit={(v) => void saveSettings({ controls_hide_ms: v })} fmt={(v) => `${(v / 1000).toFixed(1)} s`} /></Group>
                <Group title="Window"><Switch on={s.remember_window} onChange={(v) => void saveSettings({ remember_window: v })} label="Remember window size and position" /><Switch on={s.always_on_top} onChange={(v) => { void saveSettings({ always_on_top: v }); }} label="Always on top by default" /></Group>
              </>
            )}
            {tab === "Playback" && (
              <>
                <Group title="Resume & history">
                  <Switch on={s.resume_enabled} onChange={(v) => void saveSettings({ resume_enabled: v })} label="Resume where you left off" />
                  <Switch on={s.history_enabled} onChange={(v) => void saveSettings({ history_enabled: v })} label="Remember recently played" hint="Turn off to keep nothing about what you watch." />
                  <Switch on={s.autoplay_next} onChange={(v) => void saveSettings({ autoplay_next: v })} label="Play the next file in the folder automatically" />
                </Group>
                <Group title="Seeking">
                  <Slider label="Short seek" value={s.seek_small_s} min={1} max={30} onCommit={(v) => void saveSettings({ seek_small_s: v })} fmt={(v) => `${v} s`} />
                  <Slider label="Long seek" value={s.seek_large_s} min={10} max={180} step={5} onCommit={(v) => void saveSettings({ seek_large_s: v })} fmt={(v) => `${v} s`} />
                </Group>
              </>
            )}
            {tab === "Performance" && (
              <>
                <Group title="Profile">
                  <Seg<PerfProfile> value={s.perf_profile} options={[{ v: "quality", label: "Quality" }, { v: "balanced", label: "Balanced" }, { v: "performance", label: "Performance" }, { v: "software-safe", label: "Software-safe" }]} onChange={(v) => void saveSettings({ perf_profile: v })} />
                  <p className="note"><b>Quality</b>: best scaling, for strong GPUs. <b>Balanced</b>: good default. <b>Performance</b>: cheaper scaling for integrated graphics. <b>Software-safe</b>: lightest settings and CPU shortcuts for weak machines. Takes effect on the next video.</p>
                </Group>
                <Group title="Hardware decoding">
                  <Seg value={s.hwdec_mode} options={[{ v: "auto", label: "Auto (recommended)" }, { v: "off", label: "Off" }, { v: "d3d11va", label: "D3D11VA" }, { v: "d3d11va-copy", label: "D3D11VA (copy)" }, { v: "nvdec", label: "NVDEC" }, { v: "dxva2-copy", label: "DXVA2 (copy)" }]} onChange={(v) => void saveSettings({ hwdec_mode: v })} />
                  <p className="note">Auto checks each file's codec, profile and resolution and only tries decoders that can work. Open Diagnostics while playing to see what is really in use.</p>
                </Group>
              </>
            )}
            {tab === "Languages" && (
              <Group title="Defaults">
                <div className="field" style={{ gridTemplateColumns: "160px 1fr" }}><label>Preferred audio</label><input type="text" defaultValue={langs(s.preferred_audio_langs)} onBlur={(e) => void saveSettings({ preferred_audio_langs: parseLangs(e.target.value) })} placeholder="eng, jpn" /></div>
                <div className="field" style={{ gridTemplateColumns: "160px 1fr" }}><label>Preferred subtitles</label><input type="text" defaultValue={langs(s.preferred_sub_langs)} onBlur={(e) => void saveSettings({ preferred_sub_langs: parseLangs(e.target.value) })} placeholder="eng" /></div>
                <p className="note">Use language codes or names, in priority order (en, eng, english, ur, ara…).</p>
                <Switch on={s.subtitles_by_default} onChange={(v) => void saveSettings({ subtitles_by_default: v })} label="Show subtitles by default" hint="Forced subtitles in your language always appear." />
              </Group>
            )}
            {tab === "Shortcuts" && <Shortcuts />}
            {tab === "Storage & privacy" && (
              <>
                <Group title="Privacy"><p className="note">Nova works entirely offline. It makes no network requests, has no accounts, no telemetry, and never uploads file names, subtitles or watch history. History, settings and thumbnails are stored only on this computer.</p></Group>
                <Group title="Thumbnails cache">
                  <Slider label="Limit" value={s.thumb_cache_mb} min={16} max={2048} step={16} onCommit={(v) => void saveSettings({ thumb_cache_mb: v })} fmt={(v) => `${v} MB`} />
                  <p className="note">Currently using {cache == null ? "…" : formatBytes(cache)}. Oldest previews are removed automatically when the limit is reached.</p>
                  <button className="btn" onClick={() => void api.cacheClear().then(() => { setCache(0); toast("Thumbnails cleared", "ok"); })}>Clear thumbnails</button>
                </Group>
                <Group title="History">
                  <Slider label="Keep up to" value={s.history_limit} min={10} max={1000} step={10} onCommit={(v) => void saveSettings({ history_limit: v })} fmt={(v) => `${v} videos`} />
                  <button className="btn danger" onClick={() => void api.historyClear().then(() => { void refreshRecent(); toast("History cleared", "ok"); })}><Icon name="trash" size={16} />Clear watch history</button>
                </Group>
              </>
            )}
            {tab === "About" && (
              <Group title={`Nova Video ${version}`}>
                <p className="note">Free and open-source (MIT). Playback is powered by libmpv (LGPL) and optional FFmpeg tools (LGPL builds). See THIRD_PARTY_NOTICES.md in the install folder for the full list and licences.</p>
                <p className="note">Hardware decoding results depend on your GPU and driver; use Diagnostics to see what your machine actually does.</p>
              </Group>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
