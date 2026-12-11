# Nova Video — Phase 0 Technical Decision Report

Status legend used across all Nova docs:
- **IMPLEMENTED+TESTED** — runs and is covered by automated tests in the dev sandbox (Linux).
- **COMPILE-CHECKED** — type-checks/compiles in the sandbox, never executed on Windows.
- **SIMULATED** — works only against the browser mock backend (used for UI screenshots).
- **AWAITING WINDOWS TEST** — written, cannot be validated without a real Windows PC/GPU.

## 1. Decisions

| Area | Decision | Why |
|---|---|---|
| Shell | Tauri **2.x** (stable). Tauri 3 is still alpha. | Small installer, WebView2 on Win10/11, capability-based permissions, bundler produces NSIS/MSI with file associations. |
| Frontend | React 19 + TypeScript (strict) + Vite + plain CSS tokens | No UI framework dependency; tokens give themes/accent colours cheaply. |
| Playback engine | **libmpv**, loaded **dynamically** (`libloading`) from `libmpv-2.dll` | One mature engine (decoding, A/V sync, subtitles, hwdec, shaders). Dynamic loading means: LGPL-friendly (user can swap the DLL), no link-time dependency, and a clear "libmpv missing" error instead of a crash. |
| Video surface | Own Win32 child window (`WS_CHILD`, bottom of z-order) passed to mpv as `wid`; WebView made transparent above it | Deterministic z-order we control; no dependency on a young third-party plugin. Fallback documented below. |
| Media probing | mpv's own `track-list`/`video-params` properties for live info; **ffprobe** sidecar (optional) for pre-play probing | Avoids a hard FFmpeg dependency; ffprobe/ffmpeg are optional sidecars, features degrade gracefully. |
| Thumbnails | `ffmpeg` sidecar, bounded disk cache with LRU cleanup | Offline, no extra decoder library linked into the app. |
| Persistence | SQLite via `rusqlite` (bundled), WAL, versioned migrations (`PRAGMA user_version`) | Single file, no server, integrity checks. |
| Why not direct FFmpeg playback | Would mean re-implementing A/V sync, subtitle rendering, hwdec selection, scaling. Rejected (also in the brief). |
| Why not VLC/libvlc | Heavier, weaker shader/render control, and a second engine buys nothing. |
| Why not WebView `<video>` | Codec coverage depends on Windows codecs; no HEVC/AV1 guarantee, no ASS, no hwdec control. Rejected. |

## 2. Layering (why `nova-core` exists)

```
React UI  ──invoke/events──►  src-tauri (thin shell, Windows-only code)
                                │  mpv dynamic binding, Win32 surface, commands
                                ▼
                          crates/nova-core  (pure Rust, fully unit-tested)
                            db · history · settings · media-info parsing
                            hwdec decision engine · diagnostics analyser
                            path validation · file-kind detection · thumb cache
```

`nova-core` has zero Tauri/Windows dependencies, so every decision that matters
(which decoder to try, whether a drop rate means the machine is struggling, how
history is stored) is tested in CI on Linux. The shell only forwards.

## 3. Windows integration

- **File association / "Open with"**: `bundle.fileAssociations` in `tauri.conf.json` (written to the NSIS/MSI installer). Paths arrive as argv.
- **Single instance**: `tauri-plugin-single-instance` forwards argv of a second launch to the running window (so double-clicking a 2nd file opens it in the same player/playlist).
- **Drag-and-drop**: Tauri window drag-drop event supplies absolute paths.
- **Long paths / Unicode**: all paths are `PathBuf`/`OsString`; mpv receives UTF-8. `\\?\` prefix handled in `paths.rs`.
- **Installer**: NSIS (per-user install, no admin) built by `tauri build`; WebView2 bootstrapper embedded.
- **Updates**: not included in v1 (would need network + signing keys). Documented as future optional module.

## 4. Hardware decoding strategy (Phase 4 core)

mpv `hwdec` is set to a **ranked list chosen by `nova-core::hwdec`**, never "force GPU X":
`d3d11va-copy`/`d3d11va` first on Windows (works across NVIDIA/AMD/Intel), `nvdec`
(NVIDIA, if the codec/profile is supported), `dxva2-copy` as legacy fallback, `no`
(software) last. The decision considers codec, profile, bit depth, chroma, resolution
and vendor. After playback starts the **actual** decoder is read back from mpv
(`hwdec-current`) and shown honestly in Diagnostics. If hwdec silently fell back
(mpv reports `no`) while frames are dropping, the analyser says so and offers
actions (switch hwdec mode, disable shaders, lower scaler quality).

8K: no artificial limit is imposed. We attempt playback and report. We never
claim 8K works on a machine; we only measure dropped frames.

## 5. Licensing position (to be finalised in `docs/LICENSING.md`)

- Nova Video source: **GPL-3.0-or-later**? Not required: we load libmpv dynamically, so Nova may be **MIT/Apache-2.0** *if* distributed with an **LGPL** libmpv build. If a GPL libmpv build is bundled, the combined distribution must satisfy GPL. **Decision: bundle only LGPL builds (`mpv-dev-lgpl`) and ship Nova under MPL-2.0 or MIT; LGPL DLL is replaceable.**
- FFmpeg sidecar: use an **LGPL** build (no `--enable-gpl`, no `--enable-nonfree`). Mind patents: HEVC/AAC decoders in LGPL FFmpeg are software decoders; hardware decode uses the OS/GPU driver's codecs.
- Dolby Vision: libplacebo/mpv can tone-map the HDR10-compatible base layer of profile 8.1; full RPU processing is limited. No licensed Dolby components are bundled. Marked as "partial".
- Tauri: MIT/Apache-2.0. React, Vite: MIT. rusqlite: MIT. SQLite: public domain.
- Fonts/icons: none bundled; UI uses inline SVG icons authored for Nova and system font stack.

## 6. Risks (ranked)

1. **WebView over native child window compositing (HIGH, awaiting Windows test).** WebView2 transparency over a sibling HWND is the least certain part. Mitigation order: (a) transparent WebView + bottom z-order video child [implemented]; (b) if WebView2 paints opaque, switch controls to a second borderless, click-through-aware overlay window [documented fallback]; (c) last resort: render mpv into its own top-level window and keep controls in a docked panel.
2. **libmpv DLL availability.** CI downloads the official-ish LGPL dev build; app shows an actionable error if missing.
3. **8K / HEVC 10-bit on weak GPUs.** Handled by diagnostics + fallbacks, not promises.
4. **No Windows target in the dev sandbox.** `src-tauri` cannot be compiled here (no WebKit/Windows toolchain). Mitigation: everything non-shell is in `nova-core`; shell is small; GitHub Actions `windows-latest` workflow compiles it and produces the installer artifact.
5. **Dolby Vision** partial at best.

## 7. Phase plan

Phase 1 playback foundation → 2 dashboard/history/DnD/associations/shortcuts → 3 subtitles, audio, video, A-B, frame-step, screenshots, thumbnails, media info → 4 hwdec/diagnostics → 5 themes/shortcut editor → 6 (optional) playlists/folders → 7 release prep (licences, CI, docs). Phase 8 (cross-platform) is out of scope until Windows is stable.
