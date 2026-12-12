# Licensing position and release checklist

**Nova Video source: MIT.** This position holds only while the conditions below are met.

| Component | License | How Nova uses it | Obligation |
|---|---|---|---|
| libmpv (mpv) | LGPL-2.1-or-later when built with `-Dgpl=false`; **GPL-2.0-or-later in the default build** | Loaded dynamically (`LoadLibrary`), never linked | Bundle **only** the `mpv-dev-lgpl` build; keep `libmpv-2.dll` a separate replaceable file; ship LGPL text + source offer link |
| FFmpeg (ffmpeg.exe / ffprobe.exe) | LGPL-2.1+ for builds without `--enable-gpl`/`--enable-nonfree` | Separate executables run as child processes | Bundle only the `win64-lgpl` build; ship licence text + source link |
| Tauri, wry, tao | MIT / Apache-2.0 | Linked | Include notices |
| React, ReactDOM, Vite | MIT | Bundled JS | Include notices |
| rusqlite / SQLite | MIT / public domain | Linked (bundled SQLite) | Include notice |
| libloading, serde, serde_json, thiserror | MIT / Apache-2.0 | Linked | Include notices |
| windows-sys | MIT / Apache-2.0 | Linked (Windows) | Include notice |
| Fonts / icons | none bundled; UI uses the system font stack and Nova's own SVG icons | — | — |
| Dolby Vision / HEVC / AAC | patent-encumbered formats | Decoded by libmpv/FFmpeg software or by the user's GPU driver | Nova ships no licensed Dolby components and makes no Dolby Vision claim beyond what libmpv does with the HDR10-compatible base layer. Patent licensing for codecs in some jurisdictions is the distributor's responsibility; hardware decoding uses the codecs already licensed by the GPU/OS vendor. |

## Pre-release checklist (Phase 7)
- [ ] `src-tauri/lib/libmpv.version.txt` shows an `mpv-dev-lgpl` asset; `ffmpeg -version` output has no `--enable-gpl` / `--enable-nonfree`.
- [ ] Regenerate third-party notices: `cargo install cargo-about && cargo about generate` and `npx license-checker --production` (both free), merge into `THIRD_PARTY_NOTICES.md`.
- [ ] Add LGPL-2.1 full text and exact source URLs for the bundled mpv and FFmpeg versions to the installer (`resources`).
- [ ] Confirm no GPL libmpv/FFmpeg DLL is anywhere in `src-tauri/lib` or `src-tauri/bin`.
- [ ] Windows code signing (optional, paid for a certificate) — unsigned builds trigger SmartScreen warnings; document this in the release notes.
- [ ] Review that no network call exists (`grep -R "http" src src-tauri/src crates` should show only comments/CSP).
