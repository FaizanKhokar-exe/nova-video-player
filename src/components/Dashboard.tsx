import { useState } from "react";
import { api, pickFolder } from "../api/ipc";
import type { FileEntry, HistoryEntry } from "../api/types";
import { basename, formatBytes, formatTime, relativeDay } from "../lib/format";
import { openDialog, openPaths, refreshRecent, toast } from "../state/controller";
import { setState, useStore } from "../state/store";
import { Icon, NovaMark } from "./Icon";
import { useAssetUrl } from "./ui";

function RecentCard({ e }: { e: HistoryEntry }) {
  const thumb = useAssetUrl(e.thumb_path);
  const resume = e.duration_s && e.position_s > 5 && e.position_s < e.duration_s * 0.95 ? e.position_s : null;
  const pct = e.duration_s ? Math.min(100, (e.position_s / e.duration_s) * 100) : 0;
  return (
    <div className="card">
      <button className="cardbtn" onClick={() => (e.missing ? toast("That file isn't there any more. It may have been moved or its drive is disconnected.", "error") : void openPaths([e.path]))}
        aria-label={`Play ${e.name}`}>
        <div className="thumb">{thumb ? <img src={thumb} alt="" loading="lazy" /> : <Icon name="video" size={34} />}</div>
        <div className="progress"><i style={{ width: `${resume ? pct : 0}%` }} /></div>
        <div className="meta">
          <div className="title" title={e.path}>{e.name}</div>
          <div className="sub">
            <span>{relativeDay(e.last_played)}</span>
            {e.missing ? <span className="badge warn">Missing</span> : resume ? <span>Resume {formatTime(resume)}</span> : e.duration_s ? <span>{formatTime(e.duration_s)}</span> : null}
          </div>
        </div>
      </button>
      <button className="rm" aria-label={`Remove ${e.name} from history`} title="Remove from history"
        onClick={() => void api.historyRemove(e.path).then(() => refreshRecent())}><Icon name="x" size={14} /></button>
    </div>
  );
}

export function Dashboard() {
  const recent = useStore((s) => s.recent);
  const pinned = useStore((s) => s.pinned);
  const engineError = useStore((s) => s.engineError);
  const hasFfmpeg = useStore((s) => s.hasFfmpeg);
  const simulated = useStore((s) => s.simulated);
  const [open, setOpen] = useState<{ dir: string; files: FileEntry[] } | null>(null);
  const last = recent.find((r) => !r.missing && r.duration_s && r.position_s > 5 && r.position_s < r.duration_s * 0.95);

  async function toggleFolder(dir: string) {
    if (open?.dir === dir) { setOpen(null); return; }
    try { setOpen({ dir, files: await api.listFolder(dir) }); } catch { toast("That folder can't be read right now.", "error"); }
  }
  async function addFolder() {
    const f = await pickFolder();
    if (f) { try { setState({ pinned: await api.pinnedAdd(f) }); } catch { toast("Couldn't pin that folder.", "error"); } }
  }

  return (
    <main className="dashboard">
      {engineError && (
        <div className="banner" role="alert">
          <strong>{engineError.code === "libmpv_missing" ? "The playback engine (libmpv) was not found." : "The playback engine could not start."}</strong><br />
          {engineError.code === "libmpv_missing" ? (
            <>Nova needs <code>libmpv-2.dll</code> next to <code>Nova Video.exe</code> (or in its <code>lib</code> folder). The installer from the official releases includes it; for a development build see <code>docs/WINDOWS_DEV.md</code>.</>
          ) : engineError.message}
          <details style={{ marginTop: 8 }}><summary>Technical details</summary><pre className="logs">{engineError.message}</pre></details>
        </div>
      )}
      {!engineError && !hasFfmpeg && !simulated && (
        <div className="banner info">Optional: <code>ffmpeg.exe</code> / <code>ffprobe.exe</code> weren't found, so thumbnails, timeline previews and the extra pre-play analysis are disabled. Playback is unaffected.</div>
      )}

      <section className="hero">
        <div>
          <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}><NovaMark size={34} /><span style={{ color: "var(--muted)", fontWeight: 600 }}>Nova Video</span></div>
          <h1>Drop a video to start watching.</h1>
          <p>Drag files or a folder anywhere into this window, double-click a video in Explorer, or open one below. Everything works offline.</p>
        </div>
        <div className="actions">
          <button className="btn primary" onClick={() => void openDialog()}><Icon name="folder" size={18} />Open video</button>
          {last && <button className="btn" onClick={() => void openPaths([last.path])}><Icon name="play" size={16} />Resume “{last.name.length > 22 ? last.name.slice(0, 21) + "…" : last.name}”</button>}
          <button className="btn ghost" onClick={() => setState({ settingsOpen: true })}><Icon name="settings" size={18} />Settings</button>
        </div>
      </section>

      <section className="section">
        <div className="section-head">
          <h2>Pinned folders</h2>
          <button className="btn sm ghost" onClick={() => void addFolder()}><Icon name="plus" size={14} />Pin a folder</button>
        </div>
        {pinned.length === 0 ? <p className="note">Pin the folders you watch from for one-click access. Nova never scans your computer on its own.</p> : (
          <>
            <div className="pinned">
              {pinned.map((p) => (
                <span className="chip" key={p}>
                  <button onClick={() => void toggleFolder(p)} title={p} aria-expanded={open?.dir === p}><Icon name="folder" size={14} /> {basename(p)}</button>
                  <button aria-label={`Unpin ${basename(p)}`} onClick={() => void api.pinnedRemove(p).then((v) => { setState({ pinned: v }); if (open?.dir === p) setOpen(null); })}><Icon name="x" size={12} /></button>
                </span>
              ))}
            </div>
            {open && (
              <div className="folder-list">
                {open.files.length === 0 && <p className="note">No video or audio files in this folder.</p>}
                {open.files.map((f) => <button key={f.path} className="row-btn" onClick={() => void openPaths([f.path])}><span>{f.name}</span><span style={{ color: "var(--muted)" }}>{formatBytes(f.size)}</span></button>)}
              </div>
            )}
          </>
        )}
      </section>

      <section className="section">
        <div className="section-head">
          <h2>Recently played</h2>
          {recent.length > 0 && <button className="btn sm ghost danger" onClick={() => void api.historyClear().then(() => refreshRecent())}><Icon name="trash" size={14} />Clear history</button>}
        </div>
        {recent.length === 0 ? (
          <div className="empty"><h3>Nothing played yet</h3><p>Videos you watch show up here with a resume position, so you can pick up where you left off.</p></div>
        ) : (
          <div className="grid">{recent.map((e) => <RecentCard key={e.path} e={e} />)}</div>
        )}
      </section>
    </main>
  );
}
