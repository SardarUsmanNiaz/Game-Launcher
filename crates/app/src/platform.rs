//! The parts of Windows the interface toolkit doesn't cover.

use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::WinitWindowAccessor;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn hwnd(w: &slint::Window) -> Option<HWND> {
    w.with_winit_window(|w| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    })?
}

/// Round corners, a dark frame and the usual shadow for a window that draws its own title bar.
pub fn dress(w: &slint::Window) {
    let Some(h) = hwnd(w) else { return };
    unsafe {
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
        let dark = 1i32;
        DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4);
        let m = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 0, cyBottomHeight: 1 };
        DwmExtendFrameIntoClientArea(h, &m);
    }
}

pub fn to_front(w: &slint::Window) {
    if let Some(h) = hwnd(w) {
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
    }
}

/// One screen: where its usable area is, in pixels, and how much Windows enlarges things on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
}

fn screen_of(m: HMONITOR) -> Screen {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut i);
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let RECT { left, top, right, bottom } = i.rcWork;
        Screen { x: left, y: top, w: right - left, h: bottom - top, scale: dx as f32 / 96.0 }
    }
}

/// The screen the mouse is on.
pub fn screen() -> Screen {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        screen_of(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST))
    }
}

/// Where the window goes: size in logical units, corner in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub w: f32,
    pub h: f32,
    pub x: i32,
    pub y: i32,
    pub scale: f32,
}

pub const SMALLEST: (f32, f32) = (980.0, 620.0);

/// Back where it was left (`width height x y`) if that screen is still there, else in the
/// middle of the screen in use. Always whole and never under the taskbar.
pub fn place(saved: Option<&str>) -> Place {
    let v: Vec<f32> = saved.unwrap_or_default().split(' ').filter_map(|p| p.parse().ok()).collect();
    let old = (v.len() >= 4).then(|| POINT { x: v[2] as i32 + 200, y: v[3] as i32 + 20 });
    let m = old.map(|p| unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONULL) }).filter(|m| !m.is_null());
    let at = m.map(|_| (v[2] as i32, v[3] as i32));
    fit(m.map_or_else(screen, screen_of), (v.len() >= 2).then(|| (v[0], v[1])), at)
}

fn fit(s: Screen, size: Option<(f32, f32)>, at: Option<(i32, i32)>) -> Place {
    let (room_w, room_h) = (s.w as f32 / s.scale, s.h as f32 / s.scale);
    let (w, h) = size.unwrap_or(((room_w * 0.78).min(1680.0), (room_h * 0.86).min(1050.0)));
    let (w, h) = (w.max(SMALLEST.0).min(room_w).floor(), h.max(SMALLEST.1).min(room_h).floor());
    let (pw, ph) = ((w * s.scale) as i32, (h * s.scale) as i32);
    let (x, y) = at.unwrap_or((s.x + (s.w - pw) / 2, s.y + (s.h - ph) / 2));
    Place { w, h, x: x.min(s.x + s.w - pw).max(s.x), y: y.min(s.y + s.h - ph).max(s.y), scale: s.scale }
}

/// Preparing pictures leaves freed memory behind that the allocator keeps for next time.
/// Once things are quiet, give it back to Windows.
pub fn give_back_memory() {
    use windows_sys::Win32::System::Memory::*;
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version 1, no flags. No heap named means all of them.
    let i = [1u32, 0];
    unsafe { HeapSetInformation(std::ptr::null_mut(), HeapOptimizeResources, i.as_ptr() as _, 8) };
}

pub fn message(text: &str) {
    let (t, c) = (arcglow_sys::wide(text), arcglow_sys::wide(arcglow_sys::APP_NAME));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONWARNING) };
}

/// Windows only lets the program in use hand over the front spot.
pub fn let_others_come_forward() {
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

pub fn wait_for_exit(pid: u32) {
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 8000);
            windows_sys::Win32::Foundation::CloseHandle(h);
        }
    }
}

/// Sleep until one of these is raised, and say which.
pub fn wait_any(h: &[isize]) -> Option<usize> {
    use windows_sys::Win32::System::Threading::{WaitForMultipleObjects, INFINITE};
    let r = unsafe { WaitForMultipleObjects(h.len() as u32, h.as_ptr() as *const _, 0, INFINITE) } as usize;
    (r < h.len()).then_some(r)
}

/// Did the player ask Windows for less animation?
pub fn wants_calm() -> bool {
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut _ as _, 0) };
    on == 0
}

/// Battery as text, or nothing on a desktop PC.
pub fn battery() -> String {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) == 0 || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
            return String::new();
        }
        format!("{}%{}", s.BatteryLifePercent, if s.ACLineStatus == 1 { " charging" } else { "" })
    }
}

/// This PC's address on the home network. Asking for a route sends nothing.
pub fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|a| !a.is_unspecified() && !a.is_loopback())
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Start the helper, not the whole app, when Windows starts.
pub fn set_startup(on: bool) -> std::io::Result<()> {
    let (k, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).create_subkey(RUN)?;
    if on {
        k.set_value(arcglow_sys::APP_NAME, &format!("\"{}\"", arcglow_sys::paths::sibling(arcglow_sys::ipc::AGENT_EXE).display()))
    } else {
        match k.delete_value(arcglow_sys::APP_NAME) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

pub fn starts_with_windows() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>(arcglow_sys::APP_NAME)).is_ok()
}

/// Put a picture on the clipboard, ready to paste into a chat.
pub fn copy_picture(im: &image::RgbImage) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    let (w, h) = im.dimensions();
    let stride = (w as usize * 3).div_ceil(4) * 4;
    let head = std::mem::size_of::<BITMAPINFOHEADER>();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, head + stride * h as usize);
        if mem.is_null() {
            return false;
        }
        let p = GlobalLock(mem) as *mut u8;
        let mut b: BITMAPINFOHEADER = std::mem::zeroed();
        (b.biSize, b.biWidth, b.biHeight, b.biPlanes, b.biBitCount, b.biCompression) = (head as u32, w as i32, h as i32, 1, 24, BI_RGB);
        std::ptr::copy_nonoverlapping(&b as *const _ as *const u8, p, head);
        let rows = std::slice::from_raw_parts_mut(p.add(head), stride * h as usize);
        // Clipboard pictures are stored bottom row first, blue before red.
        for (y, row) in im.rows().enumerate() {
            let at = (h as usize - 1 - y) * stride;
            for (x, c) in row.enumerate() {
                rows[at + x * 3..at + x * 3 + 3].copy_from_slice(&[c[2], c[1], c[0]]);
            }
        }
        GlobalUnlock(mem);
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(8, mem).is_null();
        CloseClipboard();
        ok
    }
}

/// A shortcut as text, such as `Ctrl + Alt + G`. Bits: 1 Alt, 2 Ctrl, 4 Shift, 8 Windows.
pub fn hotkey_text(mods: u32, key: u32) -> String {
    if key == 0 {
        return String::new();
    }
    let mut v: Vec<String> = [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")].iter().filter(|(b, _)| mods & b != 0).map(|(_, n)| n.to_string()).collect();
    v.push(match key {
        0x20 => "Space".into(),
        0x70..=0x87 => format!("F{}", key - 0x6f),
        0xC0 => "`".into(),
        k => char::from_u32(k).unwrap_or('?').to_string(),
    });
    v.join(" + ")
}

/// Windows' number for a typed key, for the few that make sense in a shortcut.
pub fn hotkey_code(text: &str) -> Option<u32> {
    let c = text.chars().next()?;
    match c {
        ' ' => Some(0x20),
        '`' | '~' => Some(0xC0),
        'a'..='z' | 'A'..='Z' => Some(c.to_ascii_uppercase() as u32),
        '0'..='9' => Some(c as u32),
        '\u{F704}'..='\u{F71B}' => Some(0x70 + (c as u32 - 0xF704)),
        _ => None,
    }
}

pub fn hotkey_free(mods: u32, key: u32) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    unsafe {
        let ok = RegisterHotKey(std::ptr::null_mut(), 0x4d51, mods, key) != 0;
        if ok {
            UnregisterHotKey(std::ptr::null_mut(), 0x4d51);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_always_fits_its_screen() {
        let s = Screen { x: 0, y: 0, w: 2560, h: 1380, scale: 1.25 };
        let first = fit(s, None, None);
        assert_eq!((first.w, first.h), (1597.0, 949.0));
        assert!(first.y > 0 && first.y + (first.h * 1.25) as i32 <= 1380);
        assert_eq!(first.x, (2560 - (1597.0 * 1.25) as i32) / 2);
        // Left half under the taskbar: moved up. Bigger than the screen: made smaller.
        assert_eq!(fit(s, Some((1200.0, 800.0)), Some((100, 900))).y, 380);
        let big = fit(s, Some((4000.0, 3000.0)), Some((-50, -50)));
        assert_eq!((big.w, big.h, big.x, big.y), (2048.0, 1104.0, 0, 0));
        // A second screen to the left has negative places.
        let left = Screen { x: -1920, y: 0, w: 1920, h: 1040, scale: 1.0 };
        assert_eq!(fit(left, Some((1000.0, 700.0)), Some((-1500, 60))).x, -1500);
    }

    #[test]
    fn shortcuts_read_like_shortcuts() {
        assert_eq!(hotkey_text(3, 'G' as u32), "Ctrl + Alt + G");
        assert_eq!(hotkey_text(1, 0x20), "Alt + Space");
        assert_eq!(hotkey_text(0, 0x78), "F9");
        assert_eq!(hotkey_text(3, 0), "");
        assert_eq!(hotkey_code("g"), Some('G' as u32));
        assert_eq!(hotkey_code("\u{F70C}"), Some(0x78));
        assert_eq!(hotkey_code("\u{1b}"), None);
        // Holding Ctrl, Alt or Shift alone isn't a shortcut yet.
        for held in ["\u{10}", "\u{11}", "\u{12}"] {
            assert_eq!(hotkey_code(held), None);
        }
    }
}
