import { useEffect, useState, type ReactNode } from "react";
import { assetUrl } from "../api/ipc";

export function Switch({ on, onChange, label, hint }: { on: boolean; onChange: (v: boolean) => void; label: string; hint?: string }) {
  return (
    <div className="toggle">
      <span>{label}{hint && <small>{hint}</small>}</span>
      <button className={`switch ${on ? "on" : ""}`} role="switch" aria-checked={on} aria-label={label} onClick={() => onChange(!on)} />
    </div>
  );
}

export function Slider({ label, value, min, max, step = 1, onChange, onCommit, fmt }: {
  label: string; value: number; min: number; max: number; step?: number; onChange?: (v: number) => void; onCommit: (v: number) => void; fmt?: (v: number) => string;
}) {
  const [local, setLocal] = useState(value);
  useEffect(() => setLocal(value), [value]);
  return (
    <div className="field">
      <label>{label}</label>
      <input type="range" min={min} max={max} step={step} value={local} aria-label={label}
        onChange={(e) => { const v = Number(e.target.value); setLocal(v); onChange?.(v); }}
        onPointerUp={() => onCommit(local)} onKeyUp={() => onCommit(local)} />
      <span className="val">{fmt ? fmt(local) : local}</span>
    </div>
  );
}

export function Seg<T extends string | number>({ value, options, onChange }: { value: T; options: { v: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div className="seg" role="group">
      {options.map((o) => (
        <button key={String(o.v)} className={o.v === value ? "sel" : ""} aria-pressed={o.v === value} onClick={() => onChange(o.v)}>{o.label}</button>
      ))}
    </div>
  );
}

export function Group({ title, children }: { title: string; children: ReactNode }) {
  return <section className="group"><h3>{title}</h3>{children}</section>;
}

export function useAssetUrl(path: string | null | undefined): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    if (!path) { setUrl(null); return; }
    void assetUrl(path).then((u) => { if (live) setUrl(u); });
    return () => { live = false; };
  }, [path]);
  return url;
}

export function debounce<A extends unknown[]>(fn: (...a: A) => void, ms: number): (...a: A) => void {
  let t: ReturnType<typeof setTimeout> | null = null;
  return (...a: A) => { if (t) clearTimeout(t); t = setTimeout(() => fn(...a), ms); };
}
