//! Shared low-level pieces.
//!
//! The background agent links only this crate, so nothing in here may pull in
//! a database, an async runtime or a serializer. Files shared between the app
//! and the agent use tab-separated lines for the same reason.

pub mod boost;
pub mod files;
pub mod ipc;
pub mod paths;
pub mod power;
pub mod proc;
pub mod tsv;

use std::time::{SystemTime, UNIX_EPOCH};

/// Display name of the product. Change it here and nowhere else.
pub const APP_NAME: &str = "Marquee";

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// UTF-16, null-terminated, for Windows calls.
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}
