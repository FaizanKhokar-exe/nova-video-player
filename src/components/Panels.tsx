import { useEffect, useMemo, useState } from "react";
import { api } from "../api/ipc";
import type { AudioDevice, SubtitleStyle } from "../api/types";
import { basename } from "../lib/format";
import { addSubtitleDialog, playIndex, saveSettings, send, togglePanel } from "../state/controller";
import { getState, setState, useStore } from "../state/store";
import { Icon } from "./Icon";
import { DiagnosticsPanel, InfoPanel } from "./InfoPanels";
import { debounce, Group, Seg, Slider, Switch } from "./ui";

const TITLES = { subs: "Subtitle Studio", audio: "Audio", video: "Video", info: "Media information", diag: "Diagnostics", playlist: "Playlist" } as const;

export function Panels() {
  const panel = useStore((s) => s.panel);
  if (!panel) return null;
  return (
    <aside className="panel" role="complementary" aria-label={TITLES[panel]} onClick={(e) => e.stopPropagation()}>
      <header><h2>{TITLES[panel]}</h2><button className="cbtn" aria-label="Close panel" onClick={() => togglePanel(panel)} style={{ color: "var(--text)" }}><Icon name="x" size={18} /></button></header>
      <div className="body">
        {panel === "subs" && <SubtitleStudio />}
        {panel === "audio" && <AudioPanel />}
        {panel === "video" && <VideoPanel />}
        {panel === "playlist" && <PlaylistPanel />}
        {panel === "info" && <InfoPanel />}
        {panel === "diag" && <DiagnosticsPanel />}
      </div>
    </aside>
  );
}

const FONTS = ["Segoe UI", "Arial", "Verdana", "Tahoma", "Calibri", "Trebuchet MS", "Georgia", "Times New Roman", "Consolas", "Comic Sans MS"];
const STYLE_PRESETS: { name: string; style: Partial<SubtitleStyle> }[] = [
  { name: "Classic", style: { color: "#FFFFFF", outline_color: "#000000", outline_size: 2, shadow: 1, bold: false } },
  { name: "Cinema yellow", style: { color: "#FFE066", outline_color: "#000000", outline_size: 2.5, shadow: 1.5, bold: false } },
  { name: "Bold & clear", style: { color: "#FFFFFF", outline_color: "#000000", outline_size: 3.5, shadow: 2, bold: true } },
  { name: "Soft", style: { color: "#F2F2F2", outline_color: "#222222", outline_size: 1, shadow: 0, bold: false } },
];

function SubtitleStudio() {
  const tracks = useStore((s) => s.tracks).filter((t) => t.kind === "sub");
  const settings = useStore((s) => s.settings)!;
  const delay = useStore((s) => s.subDelay);
  const st = settings.subtitle_style;
  const anySelected = tracks.some((t) => t.selected);
  const [adv, setAdv] = useState(false);
  const commit = useMemo(() => debounce((patch: Partial<SubtitleStyle>) => {
    const cur = useSettingsNow();
    void saveSettings({ subtitle_style: { ...cur, ...patch } });
  }, 220), []);
  const [local, setLocal] = useState(st);
  useEffect(() => setLocal(st), [st]);
  const set = (patch: Partial<SubtitleStyle>) => { setLocal((l) => ({ ...l, ...patch })); commit(patch); };

  return (
    <>
      <Group title="Track">
        <button className={`opt ${!anySelected ? "sel" : ""}`} onClick={() => void send({ cmd: "set_sub_track", id: 0 })}><span className="dot" /><span className="lbl">Off</span></button>
        {tracks.map((t) => (
          <button key={t.id} className={`opt ${t.selected ? "sel" : ""}`} onClick={() => void send({ cmd: "set_sub_track", id: t.id })}>
            <span className="dot" /><span className="lbl">{t.lang ?? "Unknown language"}{t.title ? ` · ${t.title}` : ""}<small>{(t.codec ?? "").toUpperCase()}{t.forced ? " · Forced" : ""}{t.external ? " · External file" : " · Embedded"}</small></span>
          </button>
        ))}
        {tracks.length === 0 && <p className="note">This file has no subtitle tracks. Add a subtitle file, or drop one onto the player.</p>}
        <button className="btn sm" style={{ marginTop: 8 }} onClick={() => void addSubtitleDialog()}><Icon name="plus" size={14} />Add subtitle file…</button>
        <p className="note">Supports SRT, ASS/SSA, WebVTT, SUB, SUP and more. Nova remembers your choice for each video.</p>
      </Group>

      <Group title="Timing">
        <div className="seg" style={{ alignItems: "center" }}>
          {[-1, -0.5, -0.1].map((d) => <button key={d} onClick={() => void send({ cmd: "set_sub_delay", seconds: Math.round((delay + d) * 100) / 100 })}>{d}s</button>)}
          <strong style={{ minWidth: 70, textAlign: "center", fontVariantNumeric: "tabular-nums" }}>{delay > 0 ? "+" : ""}{delay.toFixed(2)} s</strong>
          {[0.1, 0.5, 1].map((d) => <button key={d} onClick={() => void send({ cmd: "set_sub_delay", seconds: Math.round((delay + d) * 100) / 100 })}>+{d}s</button>)}
          <button onClick={() => void send({ cmd: "set_sub_delay", seconds: 0 })}>Reset</button>
        </div>
        <p className="note">Subtitles too early? Use +. Too late? Use −. Shortcuts: <b>Z</b> / <b>X</b> (±0.1 s).</p>
      </Group>

      <Group title="Appearance">
        <div className="seg">{STYLE_PRESETS.map((p) => <button key={p.name} onClick={() => { setLocal({ ...local, ...p.style }); void saveSettings({ subtitle_style: { ...st, ...p.style } }); }}>{p.name}</button>)}</div>
        <div className="sub-preview"><span style={{ fontFamily: local.font, fontSize: Math.max(14, local.size * 0.42), color: local.color, fontWeight: local.bold ? 700 : 400, textShadow: `0 0 ${local.outline_size}px ${local.outline_color}, ${local.shadow}px ${local.shadow}px ${local.shadow}px ${local.outline_color}`, WebkitTextStroke: `${local.outline_size * 0.35}px ${local.outline_color}` }}>The quick brown fox</span></div>
        <Slider label="Size" value={local.size} min={20} max={120} onChange={(v) => setLocal({ ...local, size: v })} onCommit={(v) => set({ size: v })} />
        <Slider label="Position" value={local.position} min={0} max={100} onChange={(v) => setLocal({ ...local, position: v })} onCommit={(v) => set({ position: v })} fmt={(v) => (v >= 95 ? "Bottom" : v <= 5 ? "Top" : `${v}%`)} />
        <div className="field"><label>Text colour</label><span /><input type="color" value={local.color} aria-label="Text colour" onChange={(e) => set({ color: e.target.value.toUpperCase() })} /></div>
        <Switch on={local.bold} onChange={(v) => set({ bold: v })} label="Bold" />
        <button className="btn sm ghost" onClick={() => setAdv(!adv)}>{adv ? "Hide" : "Show"} advanced options</button>
        {adv && (
          <>
            <div className="field"><label>Font</label><select value={FONTS.includes(local.font) ? local.font : "__custom"} onChange={(e) => e.target.value !== "__custom" && set({ font: e.target.value })} style={{ gridColumn: "2 / 4" }}>{FONTS.map((f) => <option key={f}>{f}</option>)}{!FONTS.includes(local.font) && <option value="__custom">{local.font}</option>}</select></div>
            <div className="field"><label>Custom font</label><input type="text" defaultValue="" placeholder="Installed font name" onBlur={(e) => e.target.value.trim() && set({ font: e.target.value.trim() })} style={{ gridColumn: "2 / 4" }} /></div>
            <Slider label="Outline" value={local.outline_size} min={0} max={8} step={0.5} onChange={(v) => setLocal({ ...local, outline_size: v })} onCommit={(v) => set({ outline_size: v })} />
            <Slider label="Shadow" value={local.shadow} min={0} max={8} step={0.5} onChange={(v) => setLocal({ ...local, shadow: v })} onCommit={(v) => set({ shadow: v })} />
            <div className="field"><label>Outline colour</label><span /><input type="color" value={local.outline_color} aria-label="Outline colour" onChange={(e) => set({ outline_color: e.target.value.toUpperCase() })} /></div>
            <Switch on={local.override_ass} onChange={(v) => set({ override_ass: v })} label="Override styled (ASS/SSA) subtitles" hint="Force these settings onto anime-style subtitles that bring their own fonts and colours." />
          </>
        )}
      </Group>
    </>
  );
}

// Latest style without re-subscribing inside the debounced closure.
function useSettingsNow(): SubtitleStyle { return getState().settings!.subtitle_style; }

const EQ_LABELS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0], "Bass boost": [6, 5, 4, 2, 0, 0, 0, 0, 0, 0], "Treble boost": [0, 0, 0, 0, 0, 1, 2, 4, 5, 6],
  Vocal: [-2, -1, 0, 2, 4, 4, 3, 1, 0, -1], Cinema: [4, 3, 1, 0, 0, 0, 1, 2, 3, 3],
};

function AudioPanel() {
  const tracks = useStore((s) => s.tracks).filter((t) => t.kind === "audio");
  const volume = useStore((s) => s.volume);
  const delay = useStore((s) => s.audioDelay);
  const eq = useStore((s) => s.eq);
  const normalize = useStore((s) => s.normalize);
  const settings = useStore((s) => s.settings)!;
  const [devices, setDevices] = useState<AudioDevice[]>([]);
  const [channels, setChannels] = useState("auto");
  useEffect(() => { void api.audioDevices().then(setDevices).catch(() => setDevices([])); }, []);
  const applyEq = (g: number[]) => { setState({ eq: g }); void send({ cmd: "set_equalizer", gains: g }); };

  return (
    <>
      <Group title="Track">
        {tracks.map((t) => (
          <button key={t.id} className={`opt ${t.selected ? "sel" : ""}`} onClick={() => void send({ cmd: "set_audio_track", id: t.id })}>
            <span className="dot" /><span className="lbl">{t.lang ?? "Unknown language"}{t.title ? ` · ${t.title}` : ""}<small>{t.detail ?? (t.codec ?? "").toUpperCase()}</small></span>
          </button>
        ))}
        {tracks.length === 0 && <p className="note">No audio tracks in this file.</p>}
      </Group>
      <Group title="Volume">
        <Slider label="Level" value={volume} min={0} max={130} onCommit={(v) => void send({ cmd: "set_volume", value: v })} fmt={(v) => `${v}%`} />
        {volume > 100 && <p className="note">Above 100% amplifies the signal and may distort on loud scenes.</p>}
        <Switch on={normalize} onChange={(v) => { setState({ normalize: v }); void send({ cmd: "set_normalize", value: v }); }} label="Night mode (normalise loudness)" hint="Evens out loud and quiet parts." />
      </Group>
      <Group title="Sync">
        <Slider label="Audio delay" value={delay} min={-5} max={5} step={0.05} onCommit={(v) => void send({ cmd: "set_audio_delay", seconds: v })} fmt={(v) => `${v > 0 ? "+" : ""}${v.toFixed(2)} s`} />
        <p className="note">If the voices lag behind the lips, use a negative value; if they come early, positive.</p>
      </Group>
      <Group title="Output">
        <div className="field" style={{ gridTemplateColumns: "110px 1fr" }}><label>Device</label>
          <select value={settings.audio_device} onChange={(e) => void send({ cmd: "set_audio_device", name: e.target.value })}>
            {devices.length === 0 && <option value="auto">Automatic</option>}
            {devices.map((d) => <option key={d.name} value={d.name}>{d.description || d.name}</option>)}
          </select></div>
        <div className="field" style={{ gridTemplateColumns: "110px 1fr" }}><label>Channels</label>
          <Seg value={channels} options={[{ v: "auto", label: "Auto" }, { v: "stereo", label: "Stereo" }, { v: "5.1", label: "5.1" }, { v: "7.1", label: "7.1" }]} onChange={(v) => { setChannels(v); void send({ cmd: "set_audio_channels", mode: v }); }} /></div>
        <p className="note">“Stereo” downmixes surround tracks for headphones and laptop speakers. Surround output needs a surround-capable device.</p>
      </Group>
      <Group title="Equalizer">
        <div className="seg">{Object.keys(EQ_PRESETS).map((n) => <button key={n} onClick={() => applyEq(EQ_PRESETS[n]!)}>{n}</button>)}</div>
        <div className="eq">
          {eq.map((g, i) => (
            <div className="band" key={i}>
              <span>{g > 0 ? "+" : ""}{g}</span>
              <input type="range" min={-12} max={12} step={1} value={g} aria-label={`${EQ_LABELS[i]} Hz`} onChange={(e) => { const n = [...eq]; n[i] = Number(e.target.value); setState({ eq: n }); }} onPointerUp={() => void send({ cmd: "set_equalizer", gains: getState().eq })} onKeyUp={() => void send({ cmd: "set_equalizer", gains: getState().eq })} />
              <span>{EQ_LABELS[i]}</span>
            </div>
          ))}
        </div>
      </Group>
    </>
  );
}

function VideoPanel() {
  const v = useStore((s) => s.vadj);
  const aspect = useStore((s) => s.aspect);
  const crop = useStore((s) => s.crop);
  const rotate = useStore((s) => s.rotate);
  const zoom = useStore((s) => s.zoom);
  const deint = useStore((s) => s.deint);
  const sharpen = useStore((s) => s.sharpen);
  const adj = (name: string, label: string) => <Slider key={name} label={label} value={v[name] ?? 0} min={-100} max={100} onCommit={(x) => { setState((s) => ({ vadj: { ...s.vadj, [name]: x } })); void send({ cmd: "set_video_adjust", name, value: x }); }} />;
  return (
    <>
      <Group title="Picture">
        {adj("brightness", "Brightness")}{adj("contrast", "Contrast")}{adj("saturation", "Saturation")}{adj("gamma", "Gamma")}{adj("hue", "Hue")}
        <button className="btn sm" onClick={() => { setState({ vadj: {} }); void send({ cmd: "reset_video_adjust" }); }}>Reset picture</button>
      </Group>
      <Group title="Aspect ratio">
        <Seg value={aspect} options={["auto", "16:9", "4:3", "21:9", "1:1", "16:10"].map((x) => ({ v: x, label: x === "auto" ? "Original" : x }))} onChange={(x) => { setState({ aspect: x }); void send({ cmd: "set_aspect", value: x }); }} />
      </Group>
      <Group title="Crop & zoom">
        <Seg value={crop} options={[{ v: "none", label: "None" }, { v: "16:9", label: "16:9" }, { v: "2.35:1", label: "2.35:1" }, { v: "4:3", label: "4:3" }, { v: "1:1", label: "1:1" }]} onChange={(x) => { setState({ crop: x }); void send({ cmd: "set_crop", preset: x }); }} />
        <p className="note">Crop removes black bars by centre-cropping to the chosen shape.</p>
        <Slider label="Zoom" value={zoom} min={50} max={300} step={5} onCommit={(x) => { setState({ zoom: x }); void send({ cmd: "set_zoom", percent: x }); }} fmt={(x) => `${x}%`} />
      </Group>
      <Group title="Rotation">
        <Seg value={rotate} options={[0, 90, 180, 270].map((d) => ({ v: d, label: `${d}°` }))} onChange={(d) => void send({ cmd: "set_rotate", degrees: d })} />
      </Group>
      <Group title="Enhancement">
        <Seg value={deint} options={[{ v: "auto", label: "Deinterlace: auto" }, { v: "on", label: "On" }, { v: "off", label: "Off" }]} onChange={(x) => { setState({ deint: x }); void send({ cmd: "set_deinterlace", value: x as "auto" | "on" | "off" }); }} />
        <p className="note" style={{ marginTop: 12 }}>Sharpening (GPU shader)</p>
        <Seg value={sharpen} options={[{ v: 0, label: "Off" }, { v: 1, label: "Light" }, { v: 2, label: "Medium" }, { v: 3, label: "Strong" }]} onChange={(x) => { setState({ sharpen: x }); void send({ cmd: "set_sharpen", level: x }); }} />
        <p className="note">Shaders add GPU work. If playback starts dropping frames Nova will tell you and offer to turn them off.</p>
      </Group>
    </>
  );
}

function PlaylistPanel() {
  const list = useStore((s) => s.playlist);
  const idx = useStore((s) => s.playlistIndex);
  return (
    <Group title={`${list.length} item${list.length === 1 ? "" : "s"}`}>
      {list.map((p, i) => <button key={p + i} className={`opt ${i === idx ? "sel" : ""}`} onClick={() => void playIndex(i)}><span className="dot" /><span className="lbl">{basename(p)}</span></button>)}
    </Group>
  );
}
