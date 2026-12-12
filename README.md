# Nova Video

A free, open-source, performance-first video player for Windows (macOS/Linux planned), built with Tauri 2, React/TypeScript and Rust on top of **libmpv**.

> **Status: v0.1 — feature-complete first build, awaiting real-world Windows testing.**
> The Rust core and the libmpv control layer are tested automatically against the real libmpv and real media files.
> The Windows-only parts (embedded video surface, GPU rendering, hardware decoding, installer, file association)
> are written but have **not been run on Windows yet**. See [docs/TEST_REPORT.md](docs/TEST_REPORT.md) for the exact status of every feature.

## Highlights
- Opens anything libmpv can play (MP4, MKV, AVI, MOV, WebM, FLV, TS, … H.264, HEVC, AV1, VP9, …). No resolution limit: 4K/8K is *attempted* and honestly reported.
- **Smart playback optimisation**: per-file hardware-decoder plan (D3D11VA / NVDEC / DXVA2 / software), live read-back of the decoder actually in use, dropped-frame monitoring, plain-language explanations and one-click (never silent) remedies.
- Dashboard with recently played, resume, pinned folders (no automatic scanning), drag-and-drop, Explorer "Open with", single-instance forwarding.
- **Subtitle Studio**: embedded + external tracks (SRT/ASS/VTT/…), delay, style presets, font/size/colour/outline/shadow/position, per-file memory.
- Audio: tracks, delay, volume to 130 %, night mode, 10-band equalizer, output device, channel layout.
- Video: aspect, crop, zoom, rotation, brightness/contrast/saturation/gamma/hue, deinterlace, GPU sharpen shader.
- Frame stepping, A–B repeat, screenshots, timeline thumbnail previews, chapters, speed 0.25–4×, mini player, always-on-top, playlist (folder siblings), customizable shortcuts, dark/light themes with accent colours.
- Offline-first and private: no network requests, no telemetry, no accounts.

## Build
See [docs/WINDOWS_DEV.md](docs/WINDOWS_DEV.md). In short (Windows, PowerShell):
```powershell
npm ci
.\scripts\fetch-windows-deps.ps1   # LGPL libmpv + FFmpeg
npm run tauri dev                  # or: npx tauri build  -> installer in src-tauri\target\release\bundle\nsis
```
GitHub Actions (`.github/workflows/ci.yml`) builds the installer on `windows-latest` and runs the engine tests there.

## Layout
```
crates/nova-core       pure Rust: SQLite, history/resume, settings, hwdec planner, diagnostics, media info, explainer (tested)
crates/nova-platform   libmpv dynamic binding, player controller, ffmpeg runner, sysinfo, Win32 surface (tested vs real libmpv)
src-tauri              thin Tauri shell: IPC commands, window state, single instance, file associations
src                    React UI + typed IPC + simulated browser backend (UI development only)
docs                   architecture, licensing, test report, Windows guide, extension design
```

## Tests
```bash
cargo test -p nova-core -p nova-platform -- --test-threads=1   # needs libmpv + ffmpeg installed for the engine tests
npm test && npm run typecheck && npm run build
```
License: MIT (see LICENSE). Third-party: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md), [docs/LICENSING.md](docs/LICENSING.md).
