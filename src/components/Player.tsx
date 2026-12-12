import { useCallback, useEffect, useRef, useState } from "react";
import { api, isTauri } from "../api/ipc";
import { formatTime } from "../lib/format";
import {
  applyAction, goHome, next, prev, replay, runAction, screenshot, seekAbs, send, setSpeed, setVolume, toast, toggleFullscreen, toggleMini, toggleMute, toggleOnTop,
  togglePanel, togglePause,
} from "../state/controller";
import { getState, setState, useStore } from "../state/store";
import { Icon, type IconName } from "./Icon";
import { Panels } from "./Panels";
import { useAssetUrl } from "./ui";

const SPEEDS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 3, 4];

function Timeline() {
  const time = useStore((s) => s.time);
  const duration = useStore((s) => s.duration);
  const chapters = useStore((s) => s.chapters);
  const abA = useStore((s) => s.abA);
  const abB = useStore((s) => s.abB);
  const sprite = useStore((s) => s.sprite);
  const spriteUrl = useAssetUrl(sprite?.path);
  const ref = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState<{ x: number; t: number } | null>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const lastSeek = useRef(0);

  const at = useCallback((clientX: number) => {
    const r = ref.current!.getBoundingClientRect();
    const f = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
    return { x: f * r.width, t: f * duration };
  }, [duration]);

  const shown = drag ?? time;
  const pct = duration > 0 ? Math.min(100, (shown / duration) * 100) : 0;
  const frac = (t: number) => (duration > 0 ? `${Math.min(100, (t / duration) * 100)}%` : "0%");
  let preview: React.ReactNode = null;
  if (hover && duration > 0) {
    const idx = sprite ? Math.min(sprite.count - 1, Math.max(0, Math.floor(hover.t / sprite.interval_s))) : 0;
    preview = (
      <div className="preview" style={{ left: hover.x + (ref.current?.getBoundingClientRect().left ?? 0) - (ref.current?.parentElement?.getBoundingClientRect().left ?? 0) }}>
        {sprite && spriteUrl && (
          <div className="frame" style={{
            width: sprite.thumb_w, height: sprite.thumb_h, backgroundImage: `url("${spriteUrl}")`,
            backgroundSize: `${sprite.cols * sprite.thumb_w}px ${sprite.rows * sprite.thumb_h}px`,
            backgroundPosition: `-${(idx % sprite.cols) * sprite.thumb_w}px -${Math.floor(idx / sprite.cols) * sprite.thumb_h}px`,
          }} />
        )}
        <div className="t">{formatTime(hover.t)}</div>
      </div>
    );
  }
  return (
    <div style={{ position: "relative" }}>
      {preview}
      <div ref={ref} className={`timeline ${drag != null ? "drag" : ""}`} role="slider" aria-label="Seek" aria-valuemin={0} aria-valuemax={Math.round(duration)} aria-valuenow={Math.round(shown)} aria-valuetext={formatTime(shown)} tabIndex={0}
        onPointerDown={(e) => { if (!duration) return; e.currentTarget.setPointerCapture(e.pointerId); const p = at(e.clientX); setDrag(p.t); void seekAbs(p.t, false); }}
        onPointerMove={(e) => {
          if (!duration) return;
          const p = at(e.clientX); setHover(p);
          if (drag != null) { setDrag(p.t); const n = performance.now(); if (n - lastSeek.current > 70) { lastSeek.current = n; void seekAbs(p.t, false); } }
        }}
        onPointerUp={(e) => { if (drag == null) return; const p = at(e.clientX); void seekAbs(p.t, true); setDrag(null); }}
        onPointerLeave={() => setHover(null)}>
        <div className="rail">
          {abA != null && abB != null && <div className="abrange" style={{ left: frac(abA), width: `calc(${frac(abB)} - ${frac(abA)})` }} />}
          <div className="fill" style={{ width: `${pct}%` }} />
          {chapters.map((c, i) => c.time > 0 && <div key={i} className="chap" style={{ left: frac(c.time) }} title={c.title} />)}
          {abA != null && <div className="ab" style={{ left: frac(abA) }} title="A" />}
          {abB != null && <div className="ab" style={{ left: frac(abB) }} title="B" />}
          <div className="knob" style={{ left: `${pct}%` }} />
        </div>
      </div>
    </div>
  );
}

function CBtn({ icon, label, onClick, on, disabled, big }: { icon: IconName; label: string; onClick: () => void; on?: boolean; disabled?: boolean; big?: boolean }) {
  return <button className={`cbtn ${on ? "on" : ""} ${big ? "big" : ""}`} aria-label={label} title={label} onClick={onClick} disabled={disabled}><Icon name={icon} size={big ? 24 : 20} /></button>;
}

function TimeLabel() {
  const time = useStore((s) => s.time);
  const duration = useStore((s) => s.duration);
  return <span className="time">{formatTime(time)} / {formatTime(duration)}</span>;
}

function Menu({ children, onClose }: { children: React.ReactNode; onClose: () => void }) {
  useEffect(() => {
    const h = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest(".menu, .menu-anchor")) onClose(); };
    window.addEventListener("pointerdown", h);
    return () => window.removeEventListener("pointerdown", h);
  }, [onClose]);
  return <div className="menu" role="menu">{children}</div>;
}

export function Player({ chromeVisible }: { chromeVisible: boolean }) {
  const s = useStore((x) => x);
  const [menu, setMenu] = useState<null | "speed" | "more">(null);
  const clickTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const hasNext = s.playlistIndex + 1 < s.playlist.length;
  const hasPrev = s.playlistIndex > 0;
  const volIcon: IconName = s.muted || s.volume === 0 ? "mute" : "vol";
  const hwBad = s.verdict && s.verdict.level !== "ok";
  const firstAction = s.verdict?.findings.find((f) => f.action)?.action ?? null;
  const showChrome = chromeVisible || s.paused || !!s.panel || !!menu || !!s.error || s.ended || s.loading;

  function onStageClick() {
    if (menu) { setMenu(null); return; }
    if (s.panel) { setState({ panel: null }); return; }
    if (clickTimer.current) { clearTimeout(clickTimer.current); clickTimer.current = null; void toggleFullscreen(); return; }
    clickTimer.current = setTimeout(() => { clickTimer.current = null; void togglePause(); }, 230);
  }

  return (
    <div className={`stage ${!showChrome ? "nocursor" : ""} ${s.mini ? "mini" : ""}`} onWheel={(e) => { void setVolume(s.volume + (e.deltaY < 0 ? 5 : -5)); }}>
      {!isTauri && <div className="sim-video">Simulated video surface (browser preview).<br />Real playback happens in the desktop app.</div>}
      <div style={{ position: "absolute", inset: 0 }} onClick={onStageClick} />

      <div className="center-state">
        {(s.loading || s.buffering) && !s.error && <div className="spinner" aria-label="Loading" />}
        {s.error && (
          <div className="errcard" role="alert">
            <h3>{s.error.explanation.title}</h3>
            <p>{s.error.explanation.detail}</p>
            <ul>{s.error.explanation.suggestions.map((x) => <li key={x}>{x}</li>)}</ul>
            <div className="btns">
              {["codec", "vo_init"].includes(s.error.explanation.code) && <button className="btn primary" onClick={() => { setState({ error: null }); void send({ cmd: "set_hwdec", mode: "off" }); }}>Try software decoding</button>}
              <button className="btn" onClick={() => void goHome()}>Back to library</button>
              <details><summary className="btn ghost">Technical details</summary><pre className="logs" style={{ maxWidth: 440 }}>{s.error.error}{"\n"}{s.error.logs.slice(-8).join("\n")}</pre></details>
            </div>
          </div>
        )}
        {s.ended && !s.error && (
          <div className="ended-card">
            <div style={{ fontWeight: 650, fontSize: 16 }}>Finished</div>
            <div style={{ display: "flex", gap: 8 }}>
              <button className="btn primary" onClick={() => void replay()}><Icon name="replay" size={16} />Replay</button>
              {hasNext && <button className="btn" onClick={() => next()}><Icon name="next" size={16} />Next</button>}
              <button className="btn" onClick={() => void goHome()}>Library</button>
            </div>
          </div>
        )}
      </div>

      {hwBad && s.verdict && (
        <div className={`perf-pill ${showChrome ? "" : ""}`} role="status">
          <Icon name="warn" size={15} />
          <span>{s.verdict.level === "struggling" ? "Playback is struggling" : "Some frames are dropping"} ({(s.verdict.drop_rate * 100).toFixed(0)}%)</span>
          {firstAction && <button onClick={() => void applyAction(firstAction)}>{firstAction.label}</button>}
          <button onClick={() => togglePanel("diag")}>Why?</button>
        </div>
      )}

      <div className={`overlay-bottom ${showChrome ? "" : "chrome-hidden"} ${s.panel && !s.mini ? "with-panel" : ""}`} onPointerDown={(e) => e.stopPropagation()}>
        <Timeline />
        <div className="controls">
          {!s.mini && <CBtn icon="prev" label="Previous (P)" onClick={prev} disabled={!hasPrev && s.time <= 5} />}
          <CBtn icon={s.paused ? "play" : "pause"} label={s.paused ? "Play (Space)" : "Pause (Space)"} onClick={() => void togglePause()} big />
          {!s.mini && <CBtn icon="next" label="Next (N)" onClick={next} disabled={!hasNext} />}
          {!s.mini && (
            <div className="volume">
              <CBtn icon={volIcon} label="Mute (M)" onClick={() => void toggleMute()} />
              <input type="range" min={0} max={130} value={s.muted ? 0 : s.volume} aria-label={`Volume ${s.volume}%`} onChange={(e) => void setVolume(Number(e.target.value))} />
            </div>
          )}
          <TimeLabel />
          <div className="spacer" />
          {!s.mini && (
            <>
              <div className="menu-anchor" style={{ position: "relative" }}>
                <button className="chipbtn" onClick={() => setMenu(menu === "speed" ? null : "speed")} aria-haspopup="menu" aria-label="Playback speed">{s.speed}×</button>
                {menu === "speed" && (
                  <Menu onClose={() => setMenu(null)}>
                    {SPEEDS.map((v) => <button key={v} role="menuitem" className={v === s.speed ? "sel" : ""} onClick={() => { void setSpeed(v); setMenu(null); }}>{v}×{v === 1 && <span style={{ color: "var(--muted)" }}>Normal</span>}</button>)}
                  </Menu>
                )}
              </div>
              <CBtn icon="subs" label="Subtitles (Ctrl+S)" onClick={() => togglePanel("subs")} on={s.panel === "subs"} />
              <CBtn icon="audio" label="Audio (Ctrl+A)" onClick={() => togglePanel("audio")} on={s.panel === "audio"} />
              <CBtn icon="video" label="Video (Ctrl+E)" onClick={() => togglePanel("video")} on={s.panel === "video"} />
              <CBtn icon="ab" label="A–B repeat (L)" onClick={() => void send({ cmd: "ab_cycle" })} on={s.abA != null} />
              <CBtn icon="camera" label="Screenshot (S)" onClick={() => void screenshot()} />
              <div className="menu-anchor" style={{ position: "relative" }}>
                <CBtn icon="list" label="More" onClick={() => setMenu(menu === "more" ? null : "more")} />
                {menu === "more" && (
                  <Menu onClose={() => setMenu(null)}>
                    <button role="menuitem" onClick={() => { togglePanel("playlist"); setMenu(null); }}>Playlist</button>
                    <button role="menuitem" onClick={() => { togglePanel("info"); setMenu(null); }}>Media information<span>I</span></button>
                    <button role="menuitem" onClick={() => { togglePanel("diag"); setMenu(null); }}>Diagnostics<span>Ctrl+D</span></button>
                    <button role="menuitem" onClick={() => { runAction("frame_back"); }}>Previous frame<span>,</span></button>
                    <button role="menuitem" onClick={() => { runAction("frame_step"); }}>Next frame<span>.</span></button>
                    <button role="menuitem" className={s.loopFile ? "sel" : ""} onClick={() => { setState({ loopFile: !s.loopFile }); void send({ cmd: "set_loop_file", value: !getState().loopFile }); setMenu(null); }}>Repeat this file</button>
                    <button role="menuitem" className={s.onTop ? "sel" : ""} onClick={() => { void toggleOnTop(); setMenu(null); }}>Always on top<span>T</span></button>
                    <button role="menuitem" onClick={() => { if (s.path) void api.reveal(s.path).catch(() => toast("Couldn't open Explorer.", "error")); setMenu(null); }}>Show in Explorer</button>
                    <button role="menuitem" onClick={() => { setState({ settingsOpen: true }); setMenu(null); }}>Settings</button>
                    <button role="menuitem" onClick={() => void goHome()}>Back to library</button>
                  </Menu>
                )}
              </div>
            </>
          )}
          <CBtn icon="pip" label="Mini player (Ctrl+M)" onClick={() => void toggleMini()} on={s.mini} />
          {!s.mini && <CBtn icon={s.fullscreen ? "fullExit" : "full"} label="Fullscreen (F)" onClick={() => void toggleFullscreen()} />}
        </div>
      </div>

      {s.panel && !s.mini && <Panels />}
    </div>
  );
}
