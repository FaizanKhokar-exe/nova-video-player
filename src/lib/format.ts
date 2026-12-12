export function formatTime(s: number | null | undefined): string {
  if (s == null || !Number.isFinite(s) || s < 0) return "0:00";
  const t = Math.floor(s);
  const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), sec = t % 60;
  const mm = h > 0 ? String(m).padStart(2, "0") : String(m);
  return (h > 0 ? `${h}:` : "") + `${mm}:${String(sec).padStart(2, "0")}`;
}

export function formatBytes(n: number | null | undefined): string {
  if (n == null || !Number.isFinite(n)) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0, v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)} ${u[i]}`;
}

export function formatBitrate(bps: number | null | undefined): string {
  if (bps == null || !Number.isFinite(bps) || bps <= 0) return "—";
  return bps >= 1e6 ? `${(bps / 1e6).toFixed(1)} Mb/s` : `${Math.round(bps / 1e3)} kb/s`;
}

export function resolutionLabel(w: number, h: number): string {
  const m = Math.max(w, h);
  const tag = m >= 7680 ? "8K" : m >= 3840 ? "4K" : m >= 2560 ? "1440p" : m >= 1920 ? "1080p" : m >= 1280 ? "720p" : m > 0 ? "SD" : "";
  return tag ? `${w}×${h} (${tag})` : `${w}×${h}`;
}

export function relativeDay(unixSeconds: number, now = Date.now() / 1000): string {
  const d = Math.floor((now - unixSeconds) / 86400);
  if (d <= 0) return "Today";
  if (d === 1) return "Yesterday";
  if (d < 7) return `${d} days ago`;
  if (d < 30) return `${Math.floor(d / 7)} wk ago`;
  return `${Math.floor(d / 30)} mo ago`;
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

/** Remove user-identifying paths before a diagnostics report is copied or shared. */
export function redact(text: string): string {
  return text
    .replace(/[A-Za-z]:\\[^\r\n"'<>|]*/g, "<path>")
    .replace(/\\\\[^\s\\]+\\[^\r\n"'<>|]*/g, "<path>")
    .replace(/(^|[\s'"(])\/(?:home|Users|mnt|media|tmp)\/[^\s'")]*/g, "$1<path>");
}

export function basename(p: string): string {
  const f = p.split(/[\\/]/).pop() ?? p;
  const i = f.lastIndexOf(".");
  return i > 0 ? f.slice(0, i) : f;
}

export function parentDir(p: string): string {
  const i = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
  return i > 0 ? p.slice(0, i) : p;
}
