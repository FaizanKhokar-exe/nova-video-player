//! Minimal dynamic binding to libmpv's client API (client.h). Only the functions Nova uses.
//! Struct layouts mirror client.h for libmpv 0.3x (client API version 2.x).

use libloading::Library;
use std::ffi::{c_char, c_double, c_int, c_void};
use std::path::PathBuf;

pub type Handle = *mut c_void;

#[repr(C)]
pub struct MpvEvent {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct MpvEventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}
#[repr(C)]
pub struct MpvEventEndFile {
    pub reason: c_int,
    pub error: c_int,
}
#[repr(C)]
pub struct MpvEventLogMessage {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
    pub log_level: c_int,
}

pub const EV_NONE: c_int = 0;
pub const EV_SHUTDOWN: c_int = 1;
pub const EV_LOG_MESSAGE: c_int = 2;
pub const EV_START_FILE: c_int = 6;
pub const EV_END_FILE: c_int = 7;
pub const EV_FILE_LOADED: c_int = 8;
pub const EV_VIDEO_RECONFIG: c_int = 17;
pub const EV_AUDIO_RECONFIG: c_int = 18;
pub const EV_SEEK: c_int = 20;
pub const EV_PLAYBACK_RESTART: c_int = 21;
pub const EV_PROPERTY_CHANGE: c_int = 22;
pub const FORMAT_STRING: c_int = 1;

pub struct MpvLib {
    _lib: Library,
    pub create: unsafe extern "C" fn() -> Handle,
    pub initialize: unsafe extern "C" fn(Handle) -> c_int,
    pub terminate_destroy: unsafe extern "C" fn(Handle),
    pub set_option_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    pub set_property_string: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> c_int,
    pub get_property_string: unsafe extern "C" fn(Handle, *const c_char) -> *mut c_char,
    pub free: unsafe extern "C" fn(*mut c_void),
    pub command: unsafe extern "C" fn(Handle, *mut *const c_char) -> c_int,
    pub observe_property: unsafe extern "C" fn(Handle, u64, *const c_char, c_int) -> c_int,
    pub wait_event: unsafe extern "C" fn(Handle, c_double) -> *mut MpvEvent,
    pub error_string: unsafe extern "C" fn(c_int) -> *const c_char,
    pub wakeup: unsafe extern "C" fn(Handle),
    pub request_log_messages: unsafe extern "C" fn(Handle, *const c_char) -> c_int,
    pub client_api_version: unsafe extern "C" fn() -> std::ffi::c_ulong,
    pub loaded_from: String,
}

/// Names tried when no explicit path is given.
pub fn candidate_library_names() -> &'static [&'static str] {
    if cfg!(windows) {
        &["libmpv-2.dll", "mpv-2.dll", "mpv-1.dll", "libmpv.dll"]
    } else if cfg!(target_os = "macos") {
        &["libmpv.2.dylib", "libmpv.dylib"]
    } else {
        &["libmpv.so.2", "libmpv.so.1", "libmpv.so"]
    }
}

macro_rules! sym {
    ($lib:expr, $name:literal) => {
        *$lib
            .get($name)
            .map_err(|e| format!("missing symbol {}: {e}", String::from_utf8_lossy($name)))?
    };
}

impl MpvLib {
    /// Try each directory (application folder, `lib/`, resource dir) and then the system loader search path.
    pub fn load(search_dirs: &[PathBuf]) -> Result<MpvLib, String> {
        let mut tried: Vec<String> = vec![];
        for dir in search_dirs {
            for n in candidate_library_names() {
                let p = dir.join(n);
                if p.is_file() {
                    match Self::load_path(&p.to_string_lossy()) {
                        Ok(l) => return Ok(l),
                        Err(e) => tried.push(format!("{}: {e}", p.display())),
                    }
                }
            }
        }
        for n in candidate_library_names() {
            match Self::load_path(n) {
                Ok(l) => return Ok(l),
                Err(e) => tried.push(format!("{n}: {e}")),
            }
        }
        Err(format!(
            "libmpv could not be loaded. Tried:\n{}",
            tried.join("\n")
        ))
    }

    pub fn load_path(path: &str) -> Result<MpvLib, String> {
        unsafe {
            let lib = Library::new(path).map_err(|e| e.to_string())?;
            let l = MpvLib {
                create: sym!(lib, b"mpv_create\0"),
                initialize: sym!(lib, b"mpv_initialize\0"),
                terminate_destroy: sym!(lib, b"mpv_terminate_destroy\0"),
                set_option_string: sym!(lib, b"mpv_set_option_string\0"),
                set_property_string: sym!(lib, b"mpv_set_property_string\0"),
                get_property_string: sym!(lib, b"mpv_get_property_string\0"),
                free: sym!(lib, b"mpv_free\0"),
                command: sym!(lib, b"mpv_command\0"),
                observe_property: sym!(lib, b"mpv_observe_property\0"),
                wait_event: sym!(lib, b"mpv_wait_event\0"),
                error_string: sym!(lib, b"mpv_error_string\0"),
                wakeup: sym!(lib, b"mpv_wakeup\0"),
                request_log_messages: sym!(lib, b"mpv_request_log_messages\0"),
                client_api_version: sym!(lib, b"mpv_client_api_version\0"),
                loaded_from: path.to_string(),
                _lib: lib,
            };
            Ok(l)
        }
    }

    /// (major, minor) of the client API.
    pub fn api_version(&self) -> (u32, u32) {
        let v = unsafe { (self.client_api_version)() } as u32;
        (v >> 16, v & 0xffff)
    }
}
