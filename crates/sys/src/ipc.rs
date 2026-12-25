//! How the app talks to the agent: one hidden window, one kind of message.

use crate::{paths, proc, tsv};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Threading::{CreateEventW, OpenEventW, SetEvent, EVENT_MODIFY_STATE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, SendMessageTimeoutW, HWND_MESSAGE, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

pub const AGENT_EXE: &str = "arcglow-agent.exe";
pub const APP_EXE: &str = "arcglow.exe";

/// Names are tied to the data folder, so a test run never talks to the real one.
pub fn scoped(name: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in paths::home().to_string_lossy().to_lowercase().bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("Arcglow.{name}.{h:016x}")
}

pub fn agent_window() -> Option<HWND> {
    let class = crate::wide(scoped("Agent"));
    let h = unsafe { FindWindowExW(HWND_MESSAGE, std::ptr::null_mut(), class.as_ptr(), std::ptr::null()) };
    (!h.is_null()).then_some(h)
}

pub fn send(fields: &[&str]) -> bool {
    let Some(hwnd) = agent_window() else { return false };
    let text = tsv::line(fields);
    let data = COPYDATASTRUCT { dwData: 1, cbData: text.len() as u32, lpData: text.as_ptr() as _ };
    let mut result = 0usize;
    unsafe {
        SendMessageTimeoutW(hwnd, WM_COPYDATA, 0, &data as *const _ as isize, SMTO_ABORTIFHUNG, 2000, &mut result) != 0
            && result == 1
    }
}

/// Start the agent if it isn't running and wait until it can take messages.
pub fn ensure_agent() -> bool {
    if agent_window().is_some() {
        return true;
    }
    if proc::spawn(&paths::sibling(AGENT_EXE), &[]).is_err() {
        return false;
    }
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if agent_window().is_some() {
            return true;
        }
    }
    false
}

/// Raise a named signal another copy of the app is waiting on.
pub fn signal(name: &str) -> bool {
    let n = crate::wide(scoped(name));
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        !h.is_null() && SetEvent(h) != 0
    }
}

/// Create the signal. `None` means another copy already owns it.
pub fn own_signal(name: &str) -> Option<isize> {
    let n = crate::wide(scoped(name));
    unsafe {
        let h = CreateEventW(std::ptr::null(), 0, 0, n.as_ptr());
        let taken = windows_sys::Win32::Foundation::GetLastError() == windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS;
        (!h.is_null() && !taken).then_some(h as isize)
    }
}

pub fn wait_signal(handle: isize) {
    unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(handle as _, u32::MAX) };
}
