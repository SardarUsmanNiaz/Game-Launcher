//! Honest start-up numbers. With `ARCGLOW_TIMING` set to a file, notes when each step was done,
//! counted from the moment Windows created the process.

use std::cell::Cell;
use std::io::Write;

thread_local! {
    static FIRST: Cell<bool> = const { Cell::new(false) };
    static FULL: Cell<u8> = const { Cell::new(0) };
}

pub fn on() -> bool {
    std::env::var_os("ARCGLOW_TIMING").is_some()
}

pub fn mark(step: &str) {
    let Some(f) = std::env::var_os("ARCGLOW_TIMING") else { return };
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    let ms = unsafe {
        let mut t: [FILETIME; 5] = std::mem::zeroed();
        let [born, a, b, c, now] = &mut t;
        GetProcessTimes(GetCurrentProcess(), born, a, b, c);
        GetSystemTimePreciseAsFileTime(now);
        n(*now).saturating_sub(n(*born)) as f64 / 10_000.0
    };
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(f) {
        let _ = writeln!(f, "{ms:.0}\t{step}");
    }
}

/// How long something took, in milliseconds.
pub fn took(step: &str, ms: f64) {
    if let Some(mut f) = std::env::var_os("ARCGLOW_TIMING").and_then(|f| std::fs::OpenOptions::new().append(true).create(true).open(f).ok()) {
        let _ = writeln!(f, "{ms:.2}\ttook: {step}");
    }
}

/// Every cover on screen is ready; the next frame shows them all.
pub fn covers_ready() {
    if FULL.get() == 0 {
        FULL.set(1);
    }
}

/// A frame reached the screen.
pub fn frame() {
    if !FIRST.replace(true) {
        mark("first frame");
    }
    if FULL.get() == 1 {
        FULL.set(2);
        mark("all covers on screen");
    }
}
