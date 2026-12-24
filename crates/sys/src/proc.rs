//! Processes, seen from the outside.
//!
//! Games are only ever opened with the two weakest rights Windows has: "tell me
//! your file name" and "tell me when you exit". No memory access, no injection,
//! nothing an anti-cheat has a reason to object to.

use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[derive(Clone, Debug)]
pub struct Entry {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

pub fn list() -> Vec<Entry> {
    let mut out = Vec::with_capacity(256);
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            out.push(Entry { pid: e.th32ProcessID, parent: e.th32ParentProcessID, name: crate::from_wide(&e.szExeFile) });
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    out
}

/// A process we can wait on and name, and nothing more.
pub struct Watched {
    pub pid: u32,
    pub handle: HANDLE,
}

impl Watched {
    pub fn open(pid: u32) -> Option<Self> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        (!h.is_null()).then_some(Self { pid, handle: h })
    }
    pub fn path(&self) -> Option<PathBuf> {
        unsafe {
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            (QueryFullProcessImageNameW(self.handle, 0, buf.as_mut_ptr(), &mut n) != 0)
                .then(|| PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
        }
    }
    /// Start time, used with the pid so a recycled pid is never mistaken for the same process.
    pub fn started(&self) -> u64 {
        unsafe {
            let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut c, mut e, mut k, mut u) = (z, z, z, z);
            if GetProcessTimes(self.handle, &mut c, &mut e, &mut k, &mut u) == 0 {
                return 0;
            }
            ((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

pub fn path_of(pid: u32) -> Option<PathBuf> {
    Watched::open(pid)?.path()
}

/// Is `path` inside `dir`? Compares whole components, ignoring case and slash style.
pub fn is_inside(path: &Path, dir: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (p, d) = (norm(path), norm(dir));
    !d.is_empty() && p.len() > d.len() && p.starts_with(&d) && p.as_bytes()[d.len()] == b'\\'
}

/// Where a folder really is. Windows reports running programs by their real path, so a game behind
/// a folder link or a `subst` drive is only recognised by this one.
pub fn real(dir: &Path) -> PathBuf {
    let Ok(p) = dir.canonicalize() else { return dir.to_path_buf() };
    let t = p.to_string_lossy();
    match (t.strip_prefix(r"\\?\UNC\"), t.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}").into(),
        (_, Some(plain)) => plain.into(),
        _ => p.clone(),
    }
}

/// Tells whether a program belongs to this folder, whichever way the folder is reached.
pub fn belongs_to(dir: &Path) -> impl Fn(&Path) -> bool {
    let (dir, real) = (dir.to_path_buf(), real(dir));
    move |p| is_inside(p, &dir) || is_inside(p, &real)
}

/// Open a link, document or program the way double-clicking it would.
pub fn open(target: &str, args: Option<&str>, cwd: Option<&Path>, admin: bool) -> Result<(), String> {
    let (t, a) = (crate::wide(target), args.map(crate::wide));
    let c = cwd.map(crate::wide);
    let verb = crate::wide(if admin { "runas" } else { "open" });
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            t.as_ptr(),
            a.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            c.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            SW_SHOWNORMAL,
        )
    } as isize;
    match r {
        r if r > 32 => Ok(()),
        2 | 3 => Err(format!("Windows can't find {target}")),
        5 => Err("Windows blocked it, or the admin prompt was declined".into()),
        31 => Err(format!("No app on this PC opens {target}")),
        r => Err(format!("Windows couldn't open {target} (code {r})")),
    }
}

/// Start one of our own programs without a console and without waiting for it.
pub fn spawn(exe: &Path, args: &[&str]) -> std::io::Result<u32> {
    use std::os::windows::process::CommandExt;
    const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;
    std::process::Command::new(exe).args(args).creation_flags(DETACHED).spawn().map(|c| c.id())
}

pub fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (k, v) = (crate::wide(key), crate::wide(value));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut size)
    };
    (r == 0).then(|| crate::from_wide(&buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_means_whole_folder_names() {
        let d = Path::new(r"D:\Games\Portal");
        assert!(is_inside(Path::new(r"d:\games\portal\bin\p.exe"), d));
        assert!(is_inside(Path::new("D:/Games/Portal/p.exe"), d));
        assert!(!is_inside(Path::new(r"D:\Games\Portal 2\p.exe"), d));
        assert!(!is_inside(d, d));
        assert!(!is_inside(d, Path::new("")));
    }

    #[test]
    fn can_name_our_own_process() {
        let me = std::process::id();
        assert!(list().iter().any(|e| e.pid == me));
        let w = Watched::open(me).unwrap();
        assert_eq!(w.path().unwrap().file_name(), std::env::current_exe().unwrap().file_name());
        assert!(w.started() > 0);
    }
}
