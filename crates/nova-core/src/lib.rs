//! Nova Video core logic. No Tauri, no Windows APIs: everything here is unit-tested on any OS.

pub mod db;
pub mod diag;
pub mod error;
pub mod explain;
pub mod history;
pub mod hwdec;
pub mod mediainfo;
pub mod paths;
pub mod prefs;
pub mod settings;
pub mod thumbcache;

pub use error::{NovaError, Result};
