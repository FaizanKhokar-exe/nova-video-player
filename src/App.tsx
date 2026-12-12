import { useEffect, useRef, useState } from "react";
import { Dashboard } from "./components/Dashboard";
import { Player } from "./components/Player";
import { SettingsModal } from "./components/Settings";
import { TitleBar } from "./components/TitleBar";
import { handleKey, init } from "./state/controller";
import { useStore } from "./state/store";

function useIdle(ms: number, active: boolean): boolean {
  const [visible, setVisible] = useState(true);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (!active) { setVisible(true); return; }
    const poke = () => {
      setVisible(true);
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(() => setVisible(false), ms);
    };
    poke();
    window.addEventListener("pointermove", poke);
    window.addEventListener("pointerdown", poke);
    window.addEventListener("keydown", poke);
    return () => {
      window.removeEventListener("pointermove", poke);
      window.removeEventListener("pointerdown", poke);
      window.removeEventListener("keydown", poke);
      if (timer.current) clearTimeout(timer.current);
    };
  }, [ms, active]);
  return visible;
}

export default function App() {
  const ready = useStore((s) => s.ready);
  const view = useStore((s) => s.view);
  const dropping = useStore((s) => s.dropping);
  const toasts = useStore((s) => s.toasts);
  const settingsOpen = useStore((s) => s.settingsOpen);
  const simulated = useStore((s) => s.simulated);
  const hideMs = useStore((s) => s.settings?.controls_hide_ms ?? 2500);
  const chromeVisible = useIdle(hideMs, view === "player");

  useEffect(() => {
    void init();
    window.addEventListener("keydown", handleKey);
    const noMenu = (e: MouseEvent) => e.preventDefault();
    window.addEventListener("contextmenu", noMenu);
    return () => { window.removeEventListener("keydown", handleKey); window.removeEventListener("contextmenu", noMenu); };
  }, []);

  if (!ready) return <div className="app dash" aria-busy="true" />;
  return (
    <>
      <div className={`app ${view === "player" ? "play" : "dash"}`}>
        <TitleBar hidden={view === "player" && !chromeVisible} />
        {view === "dashboard" ? <Dashboard /> : <Player chromeVisible={chromeVisible} />}
      </div>
      {settingsOpen && <SettingsModal />}
      {dropping && <div className="dropzone" aria-hidden="true">Drop to play</div>}
      <div className={`toasts ${view === "dashboard" ? "low" : ""}`} role="status" aria-live="polite">{toasts.map((t) => <div key={t.id} className={`toast ${t.kind}`}>{t.text}</div>)}</div>
      {simulated && <div className="simbanner">Browser preview · simulated backend</div>}
    </>
  );
}
