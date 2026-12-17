//! Nova Video — Tauri shell. Deliberately thin: every decision lives in `nova-core` / `nova-platform`, which are
//! unit- and integration-tested. This layer only wires windows, files, and IPC.

use nova_core::db::Database;
use nova_core::error::UiError;
use nova_core::history::HistoryEntry;
use nova_core::hwdec::SystemInfo;
use nova_core::mediainfo::{MediaInfo, Track};
use nova_core::settings::Settings;
use nova_core::{paths, thumbcache, NovaError};
use nova_platform::ffmpeg;
use nova_platform::mpv::MpvLib;
use nova_platform::player::{
    AudioDevice, Emit, OpenResult, Player, PlayerCmd, PlayerConfig, Shared, Snapshot, Tools,
};
use nova_platform::surface::VideoSurface;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use tauri::{Emitter, Manager, WindowEvent};

type R<T> = Result<T, UiError>;

fn ui<T>(r: nova_core::Result<T>) -> R<T> {
    r.map_err(|e| UiError::from(&e))
}

/// Appends a line to `%TEMP%\\NovaVideo-startup.log`. Local only, never uploaded; helps diagnose hangs and crashes.
fn startup_log(msg: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("NovaVideo-startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{msg}");
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Dirs {
    thumbs: PathBuf,
    shots: PathBuf,
    shaders: PathBuf,
}

struct AppState {
    db: Arc<Mutex<Database>>,
    player: Mutex<Option<Arc<Player>>>,
    surface: Mutex<Option<Arc<VideoSurface>>>,
    system: Arc<OnceLock<SystemInfo>>,
    tools: Tools,
    dirs: Dirs,
    pending: Mutex<Vec<String>>,
    lib_dirs: Vec<PathBuf>,
}

impl AppState {
    fn player(&self) -> R<Arc<Player>> {
        lock(&self.player).clone().ok_or(UiError {
            code: "player_not_ready",
            message: "The playback engine has not been started yet.".into(),
        })
    }
    fn db(&self) -> MutexGuard<'_, Database> {
        lock(&self.db)
    }
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    settings: Settings,
    has_ffmpeg: bool,
    has_ffprobe: bool,
    pending_files: Vec<String>,
    schema_version: i64,
}

#[derive(Serialize)]
struct FileEntry {
    path: String,
    name: String,
    size: u64,
}

#[derive(Serialize)]
struct SplitPaths {
    media: Vec<String>,
    subtitles: Vec<String>,
}

#[derive(Serialize)]
struct CacheStats {
    thumbs_bytes: u64,
}

// ------------------------------------------------------------------ startup / engine

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> R<AppInfo> {
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        settings: ui(state.db().settings_load())?,
        has_ffmpeg: state.tools.ffmpeg.is_some(),
        has_ffprobe: state.tools.ffprobe.is_some(),
        pending_files: std::mem::take(&mut *lock(&state.pending)),
        schema_version: ui(state.db().schema_version())?,
    })
}

/// Creates the native video surface and the libmpv engine. Idempotent. Failure is reported with a stable code
/// (`libmpv_missing`, `surface`, `engine`) so the UI can show actionable help instead of a blank window.
#[tauri::command]
async fn player_init(app: tauri::AppHandle, window: tauri::WebviewWindow) -> R<()> {
    let state = app.state::<AppState>();
    if lock(&state.player).is_some() {
        return Ok(());
    }
    let lib = MpvLib::load(&state.lib_dirs).map_err(|m| UiError {
        code: "libmpv_missing",
        message: m,
    })?;
    let libmpv_path = lib.loaded_from.clone();
    startup_log(&format!("player_init: libmpv loaded from {libmpv_path:?}"));

    #[cfg(windows)]
    let surface = {
        let hwnd = window.hwnd().map_err(|e| UiError {
            code: "surface",
            message: e.to_string(),
        })?;
        let parent = hwnd.0 as isize;
        startup_log("player_init: creating video surface on the UI thread");
        // A child window must be created on the thread that pumps the parent's messages. Async commands run on a
        // worker thread, so creating it here would freeze the whole window ("Not responding").
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let _ = tx.send(VideoSurface::create(parent));
        })
        .map_err(|e| UiError {
            code: "surface",
            message: e.to_string(),
        })?;
        let created = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .map_err(|_| UiError {
                code: "surface",
                message: "Timed out creating the video surface".into(),
            })?;
        startup_log("player_init: surface created");
        Some(Arc::new(created.map_err(|m| UiError {
            code: "surface",
            message: m,
        })?))
    };
    #[cfg(not(windows))]
    let surface: Option<Arc<VideoSurface>> = {
        let _ = &window;
        None
    };

    let h = app.clone();
    let emit: Emit = Arc::new(move |name, payload| {
        let _ = h.emit(name, payload);
    });
    let system = state
        .system
        .get_or_init(nova_platform::sysinfo::collect)
        .clone();
    let cfg = PlayerConfig {
        wid: surface.as_ref().map(|s| s.wid()),
        headless: false,
        thumbs_dir: state.dirs.thumbs.clone(),
        shots_dir: state.dirs.shots.clone(),
        shader_dir: state.dirs.shaders.clone(),
        libmpv_path,
    };
    let keep: Option<Box<dyn std::any::Any + Send>> = surface
        .clone()
        .map(|s| Box::new(s) as Box<dyn std::any::Any + Send>);
    let player = Player::start(
        Arc::new(lib),
        cfg,
        Shared {
            db: state.db.clone(),
            emit,
            tools: state.tools.clone(),
            system,
        },
        keep,
    )
    .map_err(|e| UiError {
        code: "engine",
        message: e.to_string(),
    })?;
    startup_log("player_init: engine started");

    if let (Some(s), Ok(size)) = (&surface, window.inner_size()) {
        s.resize(size.width as i32, size.height as i32);
    }
    *lock(&state.surface) = surface;
    *lock(&state.player) = Some(player);
    Ok(())
}

#[tauri::command]
fn system_info(state: tauri::State<'_, AppState>) -> SystemInfo {
    state
        .system
        .get_or_init(nova_platform::sysinfo::collect)
        .clone()
}

// ------------------------------------------------------------------ playback

#[tauri::command]
async fn open_file(
    state: tauri::State<'_, AppState>,
    path: String,
    start_s: Option<f64>,
    paused: Option<bool>,
) -> R<OpenResult> {
    let player = state.player()?;
    ui(player.open(&path, start_s, paused.unwrap_or(false)))
}

#[tauri::command]
async fn player_cmd(state: tauri::State<'_, AppState>, cmd: PlayerCmd) -> R<()> {
    ui(state.player()?.handle(cmd))
}

#[tauri::command]
fn get_tracks(state: tauri::State<'_, AppState>) -> R<Vec<Track>> {
    Ok(state.player()?.tracks())
}

#[tauri::command]
fn media_info(state: tauri::State<'_, AppState>) -> R<Option<MediaInfo>> {
    Ok(state.player()?.media_info())
}

#[tauri::command]
fn audio_devices(state: tauri::State<'_, AppState>) -> R<Vec<AudioDevice>> {
    Ok(state.player()?.audio_devices())
}

#[tauri::command]
fn diagnostics(state: tauri::State<'_, AppState>) -> R<Snapshot> {
    Ok(state.player()?.snapshot())
}

#[tauri::command]
async fn screenshot(state: tauri::State<'_, AppState>) -> R<String> {
    ui(state.player()?.screenshot())
}

#[tauri::command]
fn reveal(app: tauri::AppHandle, path: String) -> R<()> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| UiError {
        code: "io",
        message: e.to_string(),
    })?;
    let _ = app;
    Ok(())
}

// ------------------------------------------------------------------ files

fn expand_dropped(inputs: Vec<String>) -> SplitPaths {
    let (mut media, mut subtitles) = (vec![], vec![]);
    for p in inputs {
        let pb = PathBuf::from(&p);
        if pb.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&pb)
                .map(|rd| {
                    rd.filter_map(|e| e.ok())
                        .map(|e| e.path())
                        .filter(|x| x.is_file() && paths::is_media_ext(x))
                        .collect()
                })
                .unwrap_or_default();
            inside.sort_by(|a, b| {
                paths::natural_cmp(
                    &a.file_name().unwrap_or_default().to_string_lossy(),
                    &b.file_name().unwrap_or_default().to_string_lossy(),
                )
            });
            media.extend(
                inside
                    .into_iter()
                    .map(|x| paths::strip_verbatim(&x.to_string_lossy())),
            );
        } else if pb.is_file() {
            let s = paths::strip_verbatim(&pb.to_string_lossy());
            if paths::is_subtitle_ext(&pb) {
                subtitles.push(s);
            } else {
                media.push(s);
            }
        }
    }
    SplitPaths { media, subtitles }
}

/// Sorts dropped / dialog-chosen paths into media and subtitle files; folders expand to the media inside.
#[tauri::command]
fn split_paths(inputs: Vec<String>) -> SplitPaths {
    expand_dropped(inputs)
}

#[tauri::command]
fn sibling_playlist(path: String) -> Vec<String> {
    paths::sibling_playlist(Path::new(&path))
        .into_iter()
        .map(|p| paths::strip_verbatim(&p.to_string_lossy()))
        .collect()
}

#[tauri::command]
fn list_folder(path: String) -> R<Vec<FileEntry>> {
    let rd = std::fs::read_dir(&path).map_err(|e| UiError::from(&NovaError::Io(e)))?;
    let mut v: Vec<FileEntry> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file() && paths::is_media_ext(&e.path()))
        .map(|e| FileEntry {
            name: paths::display_name(&e.path().to_string_lossy()),
            size: e.metadata().map(|m| m.len()).unwrap_or(0),
            path: paths::strip_verbatim(&e.path().to_string_lossy()),
        })
        .collect();
    v.sort_by(|a, b| paths::natural_cmp(&a.name, &b.name));
    v.truncate(500);
    Ok(v)
}

#[tauri::command]
fn path_exists(path: String) -> bool {
    Path::new(&path).is_file()
}

// ------------------------------------------------------------------ history / settings / pins

#[tauri::command]
fn history_recent(state: tauri::State<'_, AppState>, limit: Option<usize>) -> R<Vec<HistoryEntry>> {
    ui(state.db().history_recent(limit.unwrap_or(50)))
}

#[tauri::command]
async fn history_refresh_missing(state: tauri::State<'_, AppState>) -> R<Vec<HistoryEntry>> {
    // Existence checks can hit sleeping drives / network shares: run them without holding the DB lock.
    let entries = ui(state.db().history_recent(50))?;
    let flags: Vec<(String, bool)> = entries
        .iter()
        .map(|e| (e.path.clone(), Path::new(&e.path).exists()))
        .collect();
    let db = state.db();
    ui(db.history_refresh_missing(50, |p| {
        flags
            .iter()
            .find(|(x, _)| x == p)
            .map(|(_, ok)| *ok)
            .unwrap_or(true)
    }))?;
    ui(db.history_recent(50))
}

#[tauri::command]
fn history_remove(state: tauri::State<'_, AppState>, path: String) -> R<bool> {
    ui(state.db().history_remove(&path))
}

#[tauri::command]
fn history_clear(state: tauri::State<'_, AppState>) -> R<usize> {
    ui(state.db().history_clear())
}

#[tauri::command]
fn settings_get(state: tauri::State<'_, AppState>) -> R<Settings> {
    ui(state.db().settings_load())
}

#[tauri::command]
fn settings_set(state: tauri::State<'_, AppState>, settings: Settings) -> R<Settings> {
    let saved = ui(state.db().settings_save(&settings))?;
    if let Ok(p) = state.player() {
        p.apply_settings(&saved);
    }
    Ok(saved)
}

#[tauri::command]
fn pinned_list(state: tauri::State<'_, AppState>) -> R<Vec<String>> {
    ui(state.db().pinned_list())
}

#[tauri::command]
fn pinned_add(state: tauri::State<'_, AppState>, path: String) -> R<Vec<String>> {
    if !Path::new(&path).is_dir() {
        return Err(UiError {
            code: "invalid",
            message: format!("{path} is not a folder"),
        });
    }
    let db = state.db();
    ui(db.pinned_add(&path))?;
    ui(db.pinned_list())
}

#[tauri::command]
fn pinned_remove(state: tauri::State<'_, AppState>, path: String) -> R<Vec<String>> {
    let db = state.db();
    ui(db.pinned_remove(&path))?;
    ui(db.pinned_list())
}

#[tauri::command]
fn cache_stats(state: tauri::State<'_, AppState>) -> CacheStats {
    CacheStats {
        thumbs_bytes: thumbcache::dir_size(&state.dirs.thumbs),
    }
}

#[tauri::command]
fn cache_clear(state: tauri::State<'_, AppState>) -> R<u64> {
    ui(thumbcache::clear(&state.dirs.thumbs))
}

// ------------------------------------------------------------------ window state

fn restore_window(app: &tauri::AppHandle, db: &Database) {
    let Some(w) = app.get_webview_window("main") else {
        return;
    };
    if let Ok(Some(raw)) = db.kv_get("window") {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            let g = |k: &str| v.get(k).and_then(|x| x.as_i64());
            if let (Some(width), Some(height)) = (g("w"), g("h")) {
                if (400..=16000).contains(&width) && (300..=16000).contains(&height) {
                    let _ = w.set_size(tauri::PhysicalSize::new(width as u32, height as u32));
                }
            }
            // Only restore a position that is still on a connected monitor.
            if let (Some(x), Some(y)) = (g("x"), g("y")) {
                let on_screen = w.available_monitors().map(|ms| {
                    ms.iter().any(|m| {
                        let (p, s) = (m.position(), m.size());
                        x >= p.x as i64 - 50
                            && x < p.x as i64 + s.width as i64 - 100
                            && y >= p.y as i64 - 50
                            && y < p.y as i64 + s.height as i64 - 100
                    })
                });
                if on_screen.unwrap_or(false) {
                    let _ = w.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
                }
            }
            if v.get("max").and_then(|x| x.as_bool()) == Some(true) {
                let _ = w.maximize();
            }
        }
    }
    let _ = w.show();
}

fn save_window(w: &tauri::Window, db: &Database) {
    if w.is_fullscreen().unwrap_or(false) || w.is_minimized().unwrap_or(false) {
        return;
    }
    let maximized = w.is_maximized().unwrap_or(false);
    let (Ok(size), Ok(pos)) = (w.outer_size(), w.outer_position()) else {
        return;
    };
    // Keep the previous restored size when closing while maximized.
    let v = if maximized {
        let prev = db
            .kv_get("window")
            .ok()
            .flatten()
            .and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok())
            .unwrap_or_default();
        let mut p = prev;
        p["max"] = true.into();
        p
    } else {
        serde_json::json!({ "w": size.width, "h": size.height, "x": pos.x, "y": pos.y, "max": false })
    };
    let _ = db.kv_set("window", &v.to_string());
}

// ------------------------------------------------------------------ bootstrap

/// Opens the database; a corrupt file is moved aside (never deleted) and a fresh one is created.
fn open_database(path: &Path) -> Database {
    match Database::open(path).and_then(|d| d.integrity_check().map(|_| d)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("nova: database problem ({e}); moving it aside");
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = std::fs::rename(path, path.with_extension(format!("corrupt-{stamp}")));
            Database::open(path)
                .or_else(|_| Database::open_in_memory())
                .expect("in-memory SQLite must open")
        }
    }
}

fn dirs_with(base: &[PathBuf], subs: &[&str]) -> Vec<PathBuf> {
    let mut v = vec![];
    for b in base {
        v.push(b.clone());
        for s in subs {
            v.push(b.join(s));
        }
    }
    v
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let files: Vec<String> = paths::media_args(argv.into_iter().skip(1))
                .iter()
                .map(|p| paths::strip_verbatim(&p.to_string_lossy()))
                .collect();
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if !files.is_empty() {
                let _ = app.emit("app:open-files", files);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            std::panic::set_hook(Box::new(|info| startup_log(&format!("PANIC: {info}"))));
            startup_log("setup: begin");
            let data = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("NovaVideo"));
            let local = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| data.clone());
            std::fs::create_dir_all(&data).ok();
            std::fs::create_dir_all(&local).ok();
            let db = open_database(&data.join("nova.db"));
            restore_window(app.handle(), &db);

            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|x| x.to_path_buf()))
                .unwrap_or_default();
            let res_dir = app
                .path()
                .resource_dir()
                .unwrap_or_else(|_| exe_dir.clone());
            let bases = vec![exe_dir, res_dir];
            let lib_dirs = dirs_with(&bases, &["lib"]);
            let tool_dirs = dirs_with(&bases, &["bin"]);
            let tools = Tools {
                ffmpeg: ffmpeg::find_tool("ffmpeg", &tool_dirs),
                ffprobe: ffmpeg::find_tool("ffprobe", &tool_dirs),
            };
            let shots = app
                .path()
                .picture_dir()
                .map(|p| p.join("Nova Video"))
                .unwrap_or_else(|_| data.join("screenshots"));

            let system = Arc::new(OnceLock::new());
            // Hardware detection runs off the main thread; player_init waits on it only if it isn't done yet.
            let sys2 = system.clone();
            std::thread::spawn(move || {
                let _ = sys2.get_or_init(nova_platform::sysinfo::collect);
            });

            let pending: Vec<String> = paths::media_args(std::env::args().skip(1))
                .iter()
                .map(|p| paths::strip_verbatim(&p.to_string_lossy()))
                .collect();
            app.manage(AppState {
                db: Arc::new(Mutex::new(db)),
                player: Mutex::new(None),
                surface: Mutex::new(None),
                system,
                tools,
                dirs: Dirs {
                    thumbs: local.join("thumbs"),
                    shots,
                    shaders: local.join("shaders"),
                },
                pending: Mutex::new(pending),
                lib_dirs,
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Resized(size) => {
                if let Some(s) = lock(&window.state::<AppState>().surface).as_ref() {
                    s.resize(size.width as i32, size.height as i32);
                }
            }
            WindowEvent::CloseRequested { .. } => {
                let state = window.state::<AppState>();
                if let Some(p) = lock(&state.player).take() {
                    p.shutdown();
                }
                let db = state.db();
                if db
                    .settings_load()
                    .map(|s| s.remember_window)
                    .unwrap_or(true)
                {
                    save_window(window, &db);
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            player_init,
            system_info,
            open_file,
            player_cmd,
            get_tracks,
            media_info,
            audio_devices,
            diagnostics,
            screenshot,
            reveal,
            split_paths,
            sibling_playlist,
            list_folder,
            path_exists,
            history_recent,
            history_refresh_missing,
            history_remove,
            history_clear,
            settings_get,
            settings_set,
            pinned_list,
            pinned_add,
            pinned_remove,
            cache_stats,
            cache_clear,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Nova Video");
}
