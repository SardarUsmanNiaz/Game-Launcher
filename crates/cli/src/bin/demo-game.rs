#![windows_subsystem = "windows"]
//! Stands in for a game: a small window that stays open for a while and writes a save.
//! `seconds.txt` beside the program sets how long (20 by default).

use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().unwrap_or(std::path::Path::new("."));
    let secs: u64 = std::fs::read_to_string(dir.join("seconds.txt")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(20);
    let save = dir.join("Saves");
    let _ = std::fs::create_dir_all(&save);
    let n = std::fs::read_to_string(save.join("slot1.sav")).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0) + 1;
    let _ = std::fs::write(save.join("slot1.sav"), n.to_string());
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let title = w(&format!("{} (demo game, run {n})", exe.file_stem().unwrap_or_default().to_string_lossy()));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    unsafe {
        let h = CreateWindowExW(0, w("STATIC").as_ptr(), title.as_ptr(), WS_OVERLAPPEDWINDOW | WS_VISIBLE, CW_USEDEFAULT, CW_USEDEFAULT, 640, 360, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
        let mut m: MSG = std::mem::zeroed();
        while std::time::Instant::now() < until && IsWindow(h) != 0 {
            while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
}
