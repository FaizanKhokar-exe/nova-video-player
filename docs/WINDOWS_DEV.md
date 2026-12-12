# Building and testing Nova Video on Windows

## 1. Prerequisites (all free)
| Tool | Why | Install |
|---|---|---|
| Git | clone / commits | https://git-scm.com |
| Node.js 22 LTS | frontend | https://nodejs.org |
| Rust (stable, MSVC) | backend | https://rustup.rs  (choose the MSVC toolchain) |
| Visual Studio Build Tools 2022 → "Desktop development with C++" | linker for Rust on Windows | https://visualstudio.microsoft.com/downloads/ |
| WebView2 Runtime | already on Windows 11 / current Windows 10 | https://developer.microsoft.com/microsoft-edge/webview2/ |
| 7-Zip (`7z` on PATH) | used by the dependency script | https://7-zip.org |

## 2. Get and build
```powershell
git clone <your repo or unzip the source> nova-video
cd nova-video
git checkout feat/phase-1-playback        # or main after merging
npm ci
.\scripts\fetch-windows-deps.ps1          # libmpv-2.dll -> src-tauri\lib, ffmpeg/ffprobe -> src-tauri\bin
npm run tauri dev                         # live development window
npx tauri build                           # installer: src-tauri\target\release\bundle\nsis\Nova Video_0.1.0_x64-setup.exe
```
No Windows PC at hand? Push the repo to GitHub: the **CI** workflow builds the installer and uploads it as an artifact.

## 3. Run the automated engine tests on Windows (real libmpv, no window)
```powershell
$env:PATH = "$PWD\src-tauri\lib;$PWD\src-tauri\bin;$env:PATH"
cargo test -p nova-core -p nova-platform -- --test-threads=1
```

## 4. What to test first (and what to send back)
Follow `docs/TEST_REPORT.md` → "Windows test checklist". The first three checks decide everything else:
1. **Does video appear?** Open any MP4. If you see UI but a black/transparent area where the video should be, the WebView-over-native-surface compositing needs the fallback in `docs/ARCHITECTURE.md` §6 risk 1. Send a screenshot.
2. **Does the window resize correctly with video playing?**
3. **Diagnostics panel (Ctrl+D) while playing a 1080p H.264 and a 4K HEVC file**: send a screenshot and the "Copy report" text (file names are removed automatically).

If the app opens but shows "The playback engine (libmpv) was not found", `src-tauri\lib\libmpv-2.dll` is missing.
Logs: run `npm run tauri dev` in a terminal; Rust and engine messages print there.
