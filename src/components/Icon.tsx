const P: Record<string, string> = {
  play: "M8 5v14l11-7z",
  pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
  prev: "M7 6h2v12H7zM20 6v12L10 12z",
  next: "M15 6h2v12h-2zM4 6l10 6L4 18z",
  vol: "M4 9v6h4l5 4V5L8 9zM16.5 8.5a5 5 0 010 7M19 6a8.5 8.5 0 010 12",
  mute: "M4 9v6h4l5 4V5L8 9zM17 9.5l5 5M22 9.5l-5 5",
  full: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
  fullExit: "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5",
  subs: "M4 5h16v14H4zM7 14h4M13 14h4M7 10h2M12 10h5",
  audio: "M9 18V6l10-2v12M9 18a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0zM19 16a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
  video: "M3 6h13v12H3zM16 10l5-3v10l-5-3",
  info: "M12 8h.01M11 12h1v5h1M12 21a9 9 0 100-18 9 9 0 000 18z",
  diag: "M3 12h4l2-6 4 12 2-6h6",
  list: "M8 6h13M8 12h13M8 18h13M3 6h.01M3 12h.01M3 18h.01",
  settings: "M12 15a3 3 0 100-6 3 3 0 000 6zM19.4 15a1.7 1.7 0 00.3 1.8l.1.1a2 2 0 11-2.8 2.8l-.1-.1a1.7 1.7 0 00-1.8-.3 1.7 1.7 0 00-1 1.5V21a2 2 0 11-4 0v-.1a1.7 1.7 0 00-1.1-1.5 1.7 1.7 0 00-1.8.3l-.1.1a2 2 0 11-2.8-2.8l.1-.1a1.7 1.7 0 00.3-1.8 1.7 1.7 0 00-1.5-1H3a2 2 0 110-4h.1a1.7 1.7 0 001.5-1.1 1.7 1.7 0 00-.3-1.8l-.1-.1a2 2 0 112.8-2.8l.1.1a1.7 1.7 0 001.8.3H9a1.7 1.7 0 001-1.5V3a2 2 0 114 0v.1a1.7 1.7 0 001 1.5 1.7 1.7 0 001.8-.3l.1-.1a2 2 0 112.8 2.8l-.1.1a1.7 1.7 0 00-.3 1.8V9a1.7 1.7 0 001.5 1H21a2 2 0 110 4h-.1a1.7 1.7 0 00-1.5 1z",
  folder: "M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z",
  x: "M6 6l12 12M18 6L6 18",
  min: "M5 12h14",
  max: "M5 5h14v14H5z",
  back: "M15 5l-7 7 7 7",
  camera: "M4 8h3l2-3h6l2 3h3v11H4zM12 17a3.5 3.5 0 100-7 3.5 3.5 0 000 7z",
  pip: "M3 5h18v14H3zM12 11h8v6h-8z",
  pin: "M12 17v5M8 3h8l-1 7 3 3H6l3-3z",
  plus: "M12 5v14M5 12h14",
  frame: "M5 4v16M9 8l7 4-7 4z",
  ab: "M4 6v12M20 6v12M8 12h8M13 9l3 3-3 3",
  loop: "M17 2l4 4-4 4M3 11V9a3 3 0 013-3h15M7 22l-4-4 4-4M21 13v2a3 3 0 01-3 3H3",
  trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",
  reveal: "M14 4h6v6M20 4l-9 9M18 14v5H5V6h5",
  check: "M5 12l5 5 9-10",
  warn: "M12 3l10 18H2zM12 10v4M12 17h.01",
  replay: "M3 12a9 9 0 109-9M3 4v5h5",
  top: "M12 3v12M7 8l5-5 5 5M5 21h14",
  speed: "M12 14l4-4M4.5 18a9 9 0 1115 0",
};

export type IconName = keyof typeof P;

export function Icon({ name, size = 20, fill = false }: { name: IconName; size?: number; fill?: boolean }) {
  const filled = fill || name === "play" || name === "pause" || name === "prev" || name === "next";
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" focusable="false"
      fill={filled ? "currentColor" : "none"} stroke={filled ? "none" : "currentColor"} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
      <path d={P[name]} />
    </svg>
  );
}

export function NovaMark({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <rect x="4" y="4" width="56" height="56" rx="16" fill="var(--surface-2)" />
      <path d="M19 46V18h5l17 20V18h5v28h-5L24 26v20z" fill="var(--accent)" />
    </svg>
  );
}
