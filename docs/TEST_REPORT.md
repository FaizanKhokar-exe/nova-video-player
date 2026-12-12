# Nova Video — test & verification report (v0.1.0)

Environment used for automated verification: Linux container, real **libmpv 0.37** (headless `vo=null/ao=null`), real **ffmpeg/ffprobe**, Chromium. **No Windows machine, no GPU.**

Legend: ✅ **TESTED** (automated, ran for real here) · 🧩 **COMPILE-CHECKED** (builds, never executed on Windows) · 🎭 **SIMULATED** (verified only against the browser mock) · ⏳ **AWAITING WINDOWS TEST** · ⛔ **NOT IMPLEMENTED**

## Automated results (this session)
| Suite | Result |
|---|---|
| `nova-core` unit tests | 60 passed |
| `nova-platform` unit tests (sysinfo parser, cmd builders) | 8 passed |
| `nova-platform/tests/engine.rs` — real libmpv + generated media | 5 passed |
| `nova-platform/tests/player.rs` — full controller E2E | 4 passed |
| Frontend `vitest` (format, redaction, shortcuts) | 12 passed |
| `tsc --noEmit` (strict) / `vite build` | clean / OK (299 kB JS, 94 kB gzip) |
| `cargo check -p nova-video` (Tauri shell, Linux paths) | OK |
| `cargo clippy` (core, platform) | 0 warnings |
CI (`.github/workflows/ci.yml`) repeats all of this on Linux and runs the Rust engine tests again on **Windows** with the real Windows libmpv, then builds the installer.

## Feature matrix
| Feature | Status | Evidence / note |
|---|---|---|
| Open file, play, pause, seek (exact/keyframe), speed, volume (to 130 %), mute | ✅ | engine + player tests against real libmpv |
| Unicode/space paths, missing/empty/folder/unfinished-download handling | ✅ | `paths` tests; player open errors |
| Tracks (audio/sub), per-file remembered audio/subtitle/delays, preferred-language selection, forced subs | ✅ | `open_play_remember_resume` |
| External subtitles auto-discovery + manual add; non-subtitle rejected | ✅ | player tests |
| SQLite history, resume rules, position throttling, trim/clear, missing-file flag, migrations, corruption fallback | ✅ | core tests (corruption fallback: 🧩 shell code) |
| Settings persistence, sanitising, corrupt-JSON fallback | ✅ | core tests |
| ffprobe media info (HDR10/HLG/Dolby Vision flag detection, bit depth, chroma, tracks) | ✅ | parser tests + real ffprobe test |
| Thumbnails + timeline sprite generation, bounded cache | ✅ | real ffmpeg; LRU eviction test |
| Frame step/back, A–B loop, aspect, rotate, zoom, deinterlace, video adjust, equalizer/night-mode filter chain, channel layout | ✅ | property round-trips in real libmpv (headless: effects not visually checked) |
| Error explanations (format/missing/permission/codec/truncated/GPU/audio) | ✅ | real libmpv "unrecognized format" → explained |
| Hardware-decode planner (codec/profile/bit-depth/size/vendor aware, warnings, user modes) | ✅ logic | 14 tests. ⏳ real decoders unverified |
| Diagnostics analyser (drop-rate window, decoder- vs render-bound, silent HW fallback, 8K honesty) | ✅ logic | 10 tests. ⏳ real counters on GPU |
| Diagnostics "report" with path redaction | ✅ | vitest |
| UI: dashboard, player, Subtitle Studio, audio/video/info/diagnostics/playlist panels, settings, shortcut editor, themes, toasts | 🎭 | Playwright screenshots, no console errors, against mock backend |
| Keyboard shortcut engine, conflict detection | ✅ | vitest |
| Embedded video surface (child HWND, z-order under WebView, resize) | 🧩⏳ | `surface.rs` Windows code **not compiled here** (CI compiles it) |
| Transparent WebView over video (the biggest risk) | ⏳ | see ARCHITECTURE §6 fallbacks |
| GPU rendering, D3D11VA / NVDEC / DXVA2, 4K/8K playback, HDR tone-mapping | ⏳ | needs real hardware |
| Sharpen shader, crop (`video-crop`, mpv ≥ 0.38), screenshots | ⏳ | need a real GPU VO; crop reports a clear error on old libmpv |
| Fullscreen, always-on-top, mini player, custom title bar, window-state restore | 🧩⏳ | |
| Drag-and-drop, Explorer double-click / "Open with", single-instance forwarding | 🧩⏳ | config + code present |
| NSIS installer, per-user install, file associations, uninstall | ⏳ | built by CI |
| Customizable player-control layout, dashboard layout options | ⛔ | not built (themes, accent, shortcuts are) |
| Extension system | ⛔ | design only: `docs/EXTENSIONS.md` |
| Persistent named playlists, folder library scanning, online subtitles/metadata, streaming, cloud sync, auto-update | ⛔ | deliberately deferred (offline-first v1); pinned folders + folder-sibling playlist exist |
| Picture-in-picture (OS-level) | ⛔ | a floating always-on-top **mini player** is implemented instead |
| macOS / Linux / ARM64 | ⛔ | code isolated for it; untested |

## Windows test checklist (please run and send results)
1. App starts; dashboard shows; no "engine not found" banner. (⏳)
2. Open a 1080p H.264 MP4 (button, drag-drop, double-click in Explorer, right-click → Open with). **Picture visible with controls floating over it?** (⏳ most important)
3. Resize, maximize, fullscreen (F), mini player (Ctrl+M): video follows. (⏳)
4. Ctrl+D while playing: decoder in use, renderer, dropped frames. Try H.264 1080p, HEVC 10-bit 4K, AV1, VP9. Send screenshot + "Copy report". (⏳)
5. Seek by clicking/dragging the timeline; hover preview thumbnails appear after a few seconds. (⏳)
6. Subtitles: embedded track, external `.srt`, delay ±, style changes visible. (⏳)
7. Audio: switch track, delay, EQ audible, device switch. (⏳)
8. Quit during playback, reopen the file → "Resuming from …". (⏳)
9. Screenshot (S) lands in Pictures\Nova Video. (⏳)
10. 8K sample: does it play, drop frames, and does Nova explain honestly? (⏳)
11. Install with the NSIS setup, associate a file, uninstall: nothing left behind except user data. (⏳)
12. Disconnect network: everything still works. (⏳)

Performance numbers (startup time, RAM, CPU/GPU) have **not** been measured; please record them from Task Manager during tests 2 and 4.
