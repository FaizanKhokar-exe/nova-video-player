//! Platform integration. Everything here is cross-platform except `surface` (Win32) and the Windows branch of
//! `sysinfo`. The libmpv binding is dynamic, so the same code is tested against the real libmpv on Linux.

pub mod ffmpeg;
pub mod mpv;
pub mod player;
pub mod surface;
pub mod sysinfo;
