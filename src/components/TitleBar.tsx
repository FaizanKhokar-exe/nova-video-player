import { win } from "../api/ipc";
import { useStore } from "../state/store";
import { Icon, NovaMark } from "./Icon";

export function TitleBar({ hidden }: { hidden: boolean }) {
  const view = useStore((s) => s.view);
  const name = useStore((s) => s.name);
  const fullscreen = useStore((s) => s.fullscreen);
  const mini = useStore((s) => s.mini);
  if (fullscreen) return null;
  return (
    <div className={`titlebar ${hidden ? "chrome-hidden" : ""}`} data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region><NovaMark size={20} />{view === "dashboard" && !mini ? "Nova Video" : ""}</div>
      <div className="name" data-tauri-drag-region>{view === "player" ? name : ""}</div>
      <div className="winbtns">
        <button aria-label="Minimize" onClick={() => void win.minimize()}><Icon name="min" size={16} /></button>
        <button aria-label="Maximize" onClick={() => void win.toggleMaximize()}><Icon name="max" size={14} /></button>
        <button className="close" aria-label="Close" onClick={() => void win.close()}><Icon name="x" size={16} /></button>
      </div>
    </div>
  );
}
