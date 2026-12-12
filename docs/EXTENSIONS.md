# Extension architecture (design only — not implemented in v0.1)

Status: **design**. No extension code exists yet; it is intentionally deferred until the core is validated on Windows.

Principles: no native code from extensions; declared permissions; versioned API; removable; cannot touch core playback.

- **Format**: a folder with `manifest.json` (`id`, `version`, `apiVersion`, `permissions[]`) and a sandboxed JS module run in a Web Worker (no DOM, no Tauri IPC).
- **API (v1)**: `nova.player.on(event, cb)` (read-only events: `loaded`, `ended`, `tracks`), `nova.ui.addPanel({title, render})`, `nova.storage` (per-extension key/value), `nova.command(name)` limited to an allow-list.
- **Permissions**: `player.read`, `ui.panel`, `storage`, `network:<host>` (requires explicit user approval per host). Default: none.
- **Isolation**: a crashing/slow extension is terminated by the host; the player controller never awaits extension code.
- **Install**: user-chosen folder only; no marketplace in v1.
