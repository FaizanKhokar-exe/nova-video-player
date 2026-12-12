//! Safe wrapper around one libmpv instance.
//!
//! Threading: libmpv's client API is thread-safe for commands and property access. `wait_event` must have a single
//! consumer, which `Engine` enforces with a mutex so a second caller blocks instead of causing undefined behaviour.

use super::sys::*;
use std::ffi::{c_char, CStr, CString};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, thiserror::Error)]
#[error("mpv error {code}: {message}")]
pub struct MpvError {
    pub code: i32,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    Eof,
    Stop,
    Quit,
    Error,
    Redirect,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    None,
    Shutdown,
    StartFile,
    FileLoaded,
    EndFile {
        reason: EndReason,
        error: Option<String>,
    },
    PropertyChange {
        name: String,
        value: Option<String>,
    },
    VideoReconfig,
    AudioReconfig,
    Seek,
    PlaybackRestart,
    Log {
        level: String,
        prefix: String,
        text: String,
    },
    Other(i32),
}

struct RawHandle(Handle);
// SAFETY: libmpv handles may be used from any thread; see the module docs for the wait_event rule.
unsafe impl Send for RawHandle {}
unsafe impl Sync for RawHandle {}

pub struct Engine {
    lib: Arc<MpvLib>,
    h: RawHandle,
    event_lock: Mutex<()>,
}

fn cstr(s: &str) -> Result<CString, MpvError> {
    CString::new(s).map_err(|_| MpvError {
        code: -1,
        message: format!("string contains NUL byte: {s:?}"),
    })
}

impl Engine {
    /// Creates and initialises an instance. `options` are applied before `mpv_initialize` (the only time some
    /// options, such as `wid`, can be set).
    pub fn new(lib: Arc<MpvLib>, options: &[(&str, String)]) -> Result<Arc<Engine>, MpvError> {
        let h = unsafe { (lib.create)() };
        if h.is_null() {
            return Err(MpvError {
                code: -1,
                message: "mpv_create returned NULL (is LC_NUMERIC set to a non-C locale?)".into(),
            });
        }
        let eng = Engine {
            lib,
            h: RawHandle(h),
            event_lock: Mutex::new(()),
        };
        for (k, v) in options {
            let (kc, vc) = (cstr(k)?, cstr(v)?);
            let rc = unsafe { (eng.lib.set_option_string)(eng.h.0, kc.as_ptr(), vc.as_ptr()) };
            // Unknown options are non-fatal (a newer/older libmpv build may not know one); other errors are.
            if rc < 0 && rc != -5 {
                return Err(eng.err(rc, &format!("option {k}={v}")));
            }
        }
        let rc = unsafe { (eng.lib.initialize)(eng.h.0) };
        if rc < 0 {
            return Err(eng.err(rc, "mpv_initialize"));
        }
        Ok(Arc::new(eng))
    }

    fn err(&self, code: i32, ctx: &str) -> MpvError {
        let msg = unsafe {
            let p = (self.lib.error_string)(code);
            if p.is_null() {
                "unknown".to_string()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        MpvError {
            code,
            message: if ctx.is_empty() {
                msg
            } else {
                format!("{ctx}: {msg}")
            },
        }
    }

    fn check(&self, rc: i32, ctx: &str) -> Result<(), MpvError> {
        if rc < 0 {
            Err(self.err(rc, ctx))
        } else {
            Ok(())
        }
    }

    pub fn api_version(&self) -> (u32, u32) {
        self.lib.api_version()
    }

    pub fn command(&self, args: &[&str]) -> Result<(), MpvError> {
        let owned: Vec<CString> = args.iter().map(|a| cstr(a)).collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        let rc = unsafe { (self.lib.command)(self.h.0, ptrs.as_mut_ptr()) };
        self.check(
            rc,
            &format!("command {}", args.first().copied().unwrap_or("")),
        )
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<(), MpvError> {
        let (n, v) = (cstr(name)?, cstr(value)?);
        let rc = unsafe { (self.lib.set_property_string)(self.h.0, n.as_ptr(), v.as_ptr()) };
        self.check(rc, &format!("set {name}={value}"))
    }

    /// None when the property is unavailable (e.g. no video loaded) — not an error.
    pub fn get_property(&self, name: &str) -> Option<String> {
        let n = cstr(name).ok()?;
        unsafe {
            let p = (self.lib.get_property_string)(self.h.0, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.lib.free)(p as *mut _);
            Some(s)
        }
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.get_property(name)?.parse().ok()
    }
    pub fn get_u64(&self, name: &str) -> Option<u64> {
        self.get_property(name)?.parse().ok()
    }
    pub fn get_bool(&self, name: &str) -> Option<bool> {
        match self.get_property(name)?.as_str() {
            "yes" | "true" => Some(true),
            "no" | "false" => Some(false),
            _ => None,
        }
    }

    pub fn observe(&self, id: u64, name: &str) -> Result<(), MpvError> {
        let n = cstr(name)?;
        let rc = unsafe { (self.lib.observe_property)(self.h.0, id, n.as_ptr(), FORMAT_STRING) };
        self.check(rc, &format!("observe {name}"))
    }

    pub fn request_log_messages(&self, min_level: &str) -> Result<(), MpvError> {
        let l = cstr(min_level)?;
        let rc = unsafe { (self.lib.request_log_messages)(self.h.0, l.as_ptr()) };
        self.check(rc, "request_log_messages")
    }

    pub fn wakeup(&self) {
        unsafe { (self.lib.wakeup)(self.h.0) }
    }

    /// Blocks up to `timeout_s`. Single consumer (enforced).
    pub fn wait_event(&self, timeout_s: f64) -> Event {
        let _g = self.event_lock.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let ev = (self.lib.wait_event)(self.h.0, timeout_s);
            if ev.is_null() {
                return Event::None;
            }
            let e = &*ev;
            match e.event_id {
                EV_NONE => Event::None,
                EV_SHUTDOWN => Event::Shutdown,
                EV_START_FILE => Event::StartFile,
                EV_FILE_LOADED => Event::FileLoaded,
                EV_VIDEO_RECONFIG => Event::VideoReconfig,
                EV_AUDIO_RECONFIG => Event::AudioReconfig,
                EV_SEEK => Event::Seek,
                EV_PLAYBACK_RESTART => Event::PlaybackRestart,
                EV_END_FILE => {
                    if e.data.is_null() {
                        return Event::EndFile {
                            reason: EndReason::Unknown,
                            error: None,
                        };
                    }
                    let d = &*(e.data as *const MpvEventEndFile);
                    let reason = match d.reason {
                        0 => EndReason::Eof,
                        2 => EndReason::Stop,
                        3 => EndReason::Quit,
                        4 => EndReason::Error,
                        5 => EndReason::Redirect,
                        _ => EndReason::Unknown,
                    };
                    let error = (d.error < 0).then(|| self.err(d.error, "").message);
                    Event::EndFile { reason, error }
                }
                EV_PROPERTY_CHANGE => {
                    if e.data.is_null() {
                        return Event::Other(e.event_id);
                    }
                    let p = &*(e.data as *const MpvEventProperty);
                    let name = CStr::from_ptr(p.name).to_string_lossy().into_owned();
                    let value = if p.format == FORMAT_STRING && !p.data.is_null() {
                        let sp = *(p.data as *const *const c_char);
                        (!sp.is_null()).then(|| CStr::from_ptr(sp).to_string_lossy().into_owned())
                    } else {
                        None
                    };
                    Event::PropertyChange { name, value }
                }
                EV_LOG_MESSAGE => {
                    if e.data.is_null() {
                        return Event::Other(e.event_id);
                    }
                    let m = &*(e.data as *const MpvEventLogMessage);
                    let s = |p: *const c_char| {
                        if p.is_null() {
                            String::new()
                        } else {
                            CStr::from_ptr(p).to_string_lossy().trim_end().to_string()
                        }
                    };
                    Event::Log {
                        level: s(m.level),
                        prefix: s(m.prefix),
                        text: s(m.text),
                    }
                }
                other => Event::Other(other),
            }
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.lib.terminate_destroy)(self.h.0) }
    }
}
