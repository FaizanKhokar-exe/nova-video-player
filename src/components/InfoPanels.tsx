import { Fragment, useEffect, useState } from "react";
import { api } from "../api/ipc";
import type { PerfProfile, Snapshot } from "../api/types";
import { formatBitrate, formatBytes, formatTime, redact, resolutionLabel } from "../lib/format";
import { applyAction, saveSettings, send, toast } from "../state/controller";
import { useStore } from "../state/store";
import { Group, Seg } from "./ui";

function KV({ rows }: { rows: [string, string | null | undefined][] }) {
  return <dl className="kv">{rows.filter(([, v]) => v != null && v !== "").map(([k, v]) => <Fragment key={k}><dt>{k}</dt><dd>{v}</dd></Fragment>)}</dl>;
}

export function InfoPanel() {
  const info = useStore((s) => s.mediaInfo);
  const path = useStore((s) => s.path);
  const hasProbe = useStore((s) => s.hasFfprobe);
  const tracks = useStore((s) => s.tracks);
  const [snap, setSnap] = useState<Snapshot | null>(null);
  useEffect(() => { if (!info) void api.diagnostics().then(setSnap).catch(() => undefined); }, [info]);

  return (
    <>
      <Group title="File">
        <KV rows={[["Name", path ? path.split(/[\\/]/).pop() : null], ["Container", info ? `${info.container_long ?? info.container}` : snap?.props["file-format"] ?? null],
          ["Duration", info?.duration_s ? formatTime(info.duration_s) : null], ["Size", info?.size_bytes ? formatBytes(info.size_bytes) : snap?.props["file-size"] ? formatBytes(Number(snap.props["file-size"])) : null],
          ["Overall bitrate", info?.bitrate ? formatBitrate(info.bitrate) : null], ["Chapters", info?.chapters ? String(info.chapters) : null]]} />
      </Group>
      {info?.video.map((v, i) => (
        <Group key={i} title={`Video ${info.video.length > 1 ? i + 1 : ""}`}>
          <KV rows={[["Codec", `${v.codec.toUpperCase()}${v.profile ? ` · ${v.profile}` : ""}`], ["Resolution", resolutionLabel(v.width, v.height)], ["Frame rate", v.fps ? `${v.fps.toFixed(3).replace(/\.?0+$/, "")} fps` : null],
            ["Bit depth", `${v.bit_depth}-bit`], ["Chroma", v.chroma], ["Pixel format", v.pix_fmt], ["HDR", v.hdr ?? "SDR"], ["Colour", [v.color_primaries, v.color_transfer].filter(Boolean).join(" / ")],
            ["Bitrate", v.bitrate ? formatBitrate(v.bitrate) : null], ["Scan", v.interlaced ? "Interlaced" : "Progressive"]]} />
        </Group>
      ))}
      {info?.audio.map((a, i) => (
        <Group key={i} title={`Audio ${i + 1}${a.lang ? ` · ${a.lang}` : ""}`}>
          <KV rows={[["Codec", a.codec.toUpperCase()], ["Channels", a.channel_layout ?? (a.channels ? `${a.channels}` : null)], ["Sample rate", a.sample_rate ? `${a.sample_rate / 1000} kHz` : null], ["Bitrate", a.bitrate ? formatBitrate(a.bitrate) : null], ["Title", a.title]]} />
        </Group>
      ))}
      {info && info.subtitles.length > 0 && (
        <Group title="Subtitles"><KV rows={info.subtitles.map((s, i) => [`Track ${i + 1}`, `${s.lang ?? "?"} · ${s.codec}${s.forced ? " · forced" : ""}`] as [string, string])} /></Group>
      )}
      {!info && (
        <Group title="Streams (from the playback engine)">
          {tracks.map((t) => <KV key={t.kind + t.id} rows={[[`${t.kind} ${t.id}`, [t.lang, t.codec?.toUpperCase(), t.detail].filter(Boolean).join(" · ")]]} />)}
          <p className="note">{hasProbe ? "Detailed stream analysis isn't available for this file." : "Install ffprobe next to Nova for bit depth, HDR and bitrate details."}</p>
        </Group>
      )}
    </>
  );
}

function reportText(s: Snapshot, version: string): string {
  const p = s.props;
  const lines = [
    `Nova Video ${version}`, `OS: ${s.system.os}`, `CPU: ${s.system.cpu_name} (${s.system.cpu_threads} threads)`, `RAM: ${s.system.ram_mb} MB`,
    ...s.system.gpus.map((g) => `GPU: ${g.name} · ${g.vendor}${g.driver_version ? ` · driver ${g.driver_version}` : ""}`),
    `Engine: ${s.mpv_version ?? "?"} (client API ${s.api_version.join(".")})`, `Profile: ${s.profile}`,
    `Decoder requested: ${p["hwdec"] ?? "?"}`, `Decoder active: ${p["hwdec-current"] ?? "software"}`, `Renderer: ${p["current-vo"] ?? "?"} (${p["gpu-api"] ?? "?"})`,
    `Video: ${p["video-codec"] ?? "?"} ${p["video-params/w"] ?? "?"}x${p["video-params/h"] ?? "?"} ${p["video-params/pixelformat"] ?? ""}`,
    `Dropped: vo=${p["frame-drop-count"] ?? 0} decoder=${p["decoder-frame-drop-count"] ?? 0}`,
    `Verdict: ${s.verdict?.level ?? "n/a"} (${((s.verdict?.drop_rate ?? 0) * 100).toFixed(1)}% dropped)`,
    ...(s.plan ? [`Plan: ${s.plan.mpv_value}`, ...s.plan.rationale.map((r) => `  - ${r}`), ...s.plan.warnings.map((w) => `  ! ${w}`)] : []),
    "Recent engine messages:", ...s.logs.slice(-15),
  ];
  return redact(lines.join("\n"));
}

const HWDEC_OPTIONS = [{ v: "auto", label: "Auto (recommended)" }, { v: "off", label: "Software only" }, { v: "d3d11va", label: "D3D11VA" }, { v: "d3d11va-copy", label: "D3D11VA (copy)" }, { v: "nvdec", label: "NVDEC" }, { v: "dxva2-copy", label: "DXVA2 (copy)" }];

export function DiagnosticsPanel() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const version = useStore((s) => s.version);
  const settings = useStore((s) => s.settings)!;
  const verdict = useStore((s) => s.verdict);
  useEffect(() => {
    let live = true;
    const tick = () => api.diagnostics().then((x) => { if (live) { setSnap(x); setErr(null); } }).catch((e: { message?: string }) => live && setErr(e.message ?? "unavailable"));
    void tick();
    const id = setInterval(tick, 1000);
    return () => { live = false; clearInterval(id); };
  }, []);
  if (err && !snap) return <p className="note">Diagnostics unavailable: {err}</p>;
  if (!snap) return <p className="note">Loading…</p>;
  const p = snap.props;
  const hw = p["hwdec-current"];
  const v = verdict ?? snap.verdict;
  return (
    <>
      <Group title="Playback health">
        <span className={`lvl ${v?.level ?? "ok"}`}>{v?.level === "struggling" ? "Struggling" : v?.level === "warn" ? "Some dropped frames" : "Smooth"}</span>
        <span className="note" style={{ marginLeft: 10 }}>{v ? `${(v.drop_rate * 100).toFixed(1)}% dropped (last ${Math.round(v.window_s)} s)` : "Waiting for playback…"}</span>
        {v?.findings.map((f) => (
          <div className="finding" key={f.code}>{f.message}{f.action && <div style={{ marginTop: 8 }}><button className="btn sm primary" onClick={() => void applyAction(f.action!)}>{f.action.label}</button></div>}</div>
        ))}
      </Group>
      <Group title="Decoder & renderer">
        <KV rows={[["Decoder in use", hw && hw !== "no" ? `Hardware · ${hw}` : "Software (CPU)"], ["Decoder requested", p["hwdec"]], ["Renderer", [p["current-vo"], p["gpu-api"]].filter(Boolean).join(" · ")],
          ["Video codec", p["video-codec"]], ["Frame size", p["video-params/w"] ? `${p["video-params/w"]}×${p["video-params/h"]}` : null], ["Pixel format", [p["video-params/pixelformat"], p["video-params/hw-pixelformat"]].filter(Boolean).join(" → ")],
          ["Frame rate", p["estimated-vf-fps"] ? `${Number(p["estimated-vf-fps"]).toFixed(2)} actual / ${p["container-fps"] ? Number(p["container-fps"]).toFixed(2) : "?"} file` : null],
          ["Dropped (renderer)", p["frame-drop-count"]], ["Dropped (decoder)", p["decoder-frame-drop-count"]], ["A/V sync", p["avsync"] ? `${(Number(p["avsync"]) * 1000).toFixed(0)} ms` : null]]} />
      </Group>
      {snap.plan && (
        <Group title="Why Nova chose this">
          <ul className="note" style={{ paddingLeft: 18 }}>{snap.plan.rationale.map((r) => <li key={r}>{r}</li>)}{snap.plan.warnings.map((w) => <li key={w} style={{ color: "var(--warn)" }}>{w}</li>)}</ul>
          <p className="note">Ranked attempts: <code>{snap.plan.mpv_value}</code></p>
        </Group>
      )}
      <Group title="Decoder mode">
        <Seg value={settings.hwdec_mode} options={HWDEC_OPTIONS} onChange={(m) => { void send({ cmd: "set_hwdec", mode: m }); void saveSettings({ hwdec_mode: m }); }} />
        <p className="note">Changing this reloads the current video at the same position. “Auto” picks per file and falls back safely.</p>
      </Group>
      <Group title="Performance profile">
        <Seg<PerfProfile> value={settings.perf_profile} options={[{ v: "quality", label: "Quality" }, { v: "balanced", label: "Balanced" }, { v: "performance", label: "Performance" }, { v: "software-safe", label: "Software-safe" }]}
          onChange={(x) => { void send({ cmd: "set_profile", profile: x }); void saveSettings({ perf_profile: x }); }} />
        <p className="note">Performance and Software-safe use cheaper scaling and skip costly processing. Nova never changes this without asking.</p>
      </Group>
      <Group title="Your system">
        <KV rows={[["OS", snap.system.os], ["CPU", `${snap.system.cpu_name} · ${snap.system.cpu_threads} threads`], ["Memory", snap.system.ram_mb ? `${(snap.system.ram_mb / 1024).toFixed(1)} GB` : null],
          ...snap.system.gpus.map((g, i) => [`GPU ${i + 1}`, `${g.name}${g.driver_version ? ` · ${g.driver_version}` : ""}`] as [string, string]),
          ["Engine", `${snap.mpv_version ?? "?"} · API ${snap.api_version.join(".")}`], ["ffmpeg / ffprobe", `${snap.has_ffmpeg ? "found" : "missing"} / ${snap.has_ffprobe ? "found" : "missing"}`]]} />
      </Group>
      <Group title="Engine messages"><pre className="logs">{redact(snap.logs.slice(-20).join("\n")) || "None"}</pre></Group>
      <button className="btn" onClick={() => void navigator.clipboard.writeText(reportText(snap, version)).then(() => toast("Report copied (file paths removed)", "ok")).catch(() => toast("Couldn't access the clipboard.", "error"))}>Copy report</button>
      <p className="note">The report contains hardware and decoder details only. File names and folders are removed.</p>
    </>
  );
}
