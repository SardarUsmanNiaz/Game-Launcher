//! Sizes, drives, and removing games without ever removing anything else.

use crate::db::Game;
use crate::detect::{self, windows};
use crate::launch;
use crate::sys::{proc, wide};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Ioctl::*;
use windows_sys::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub bytes: u64,
    pub files: u64,
}

pub fn is_link(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 && (m.is_symlink() || m.is_dir()))
}

/// Every file under a folder. Links are never followed: what they point at belongs to something else.
pub fn walk(dir: &Path, stop: &AtomicBool, each: &mut dyn FnMut(PathBuf, u64)) -> std::io::Result<()> {
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_symlink() {
                continue;
            }
            if t.is_dir() {
                if !is_link(&e.path()) {
                    todo.push(e.path());
                }
            } else {
                each(e.path(), e.metadata()?.len());
            }
        }
    }
    Ok(())
}

pub fn size_of(dir: &Path, stop: &AtomicBool) -> std::io::Result<Size> {
    let mut s = Size::default();
    walk(dir, stop, &mut |_, n| {
        s.bytes += n;
        s.files += 1;
    })?;
    Ok(s)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub root: PathBuf,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// `None` when Windows doesn't know.
    pub solid_state: Option<bool>,
    pub ntfs: bool,
}

pub fn root_of(p: &Path) -> Option<PathBuf> {
    let s = p.to_string_lossy();
    (s.as_bytes().get(1) == Some(&b':')).then(|| PathBuf::from(format!("{}:\\", s[..1].to_uppercase())))
}

pub fn drive(root: &Path) -> Option<Drive> {
    let w = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    let (mut label, mut fs) = ([0u16; 64], [0u16; 32]);
    unsafe {
        if GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) == 0 {
            return None;
        }
        GetVolumeInformationW(w.as_ptr(), label.as_mut_ptr(), 64, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), 32);
    }
    Some(Drive {
        root: root.to_path_buf(), label: crate::sys::from_wide(&label), free, total,
        solid_state: solid_state(root), ntfs: crate::sys::from_wide(&fs) == "NTFS",
    })
}

/// Drives with room for games. Tiny system partitions don't count.
pub fn drives() -> Vec<Drive> {
    windows::drives().iter().filter_map(|d| drive(d)).filter(|d| d.total > 8 << 30).collect()
}

/// A disk with no seek penalty is solid state. Asking needs no special rights.
fn solid_state(root: &Path) -> Option<bool> {
    let name = wide(format!("\\\\.\\{}", root.to_string_lossy().trim_end_matches('\\')));
    unsafe {
        let h = CreateFileW(name.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut q: STORAGE_PROPERTY_QUERY = std::mem::zeroed();
        q.PropertyId = StorageDeviceSeekPenaltyProperty;
        q.QueryType = PropertyStandardQuery;
        let mut d: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut n = 0;
        let ok = DeviceIoControl(
            h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as _, std::mem::size_of_val(&q) as u32,
            &mut d as *mut _ as _, std::mem::size_of_val(&d) as u32, &mut n, std::ptr::null_mut(),
        );
        CloseHandle(h);
        (ok != 0 && n > 0).then_some(!d.IncursSeekPenalty)
    }
}

// Removal

/// The one gate every deletion goes through. Says no unless the folder is clearly this game's and nothing else's.
pub fn check_removable(g: &Game, all: &[Game], scan_folders: &[PathBuf]) -> Result<PathBuf, String> {
    let d = &g.dir;
    if d.as_os_str().is_empty() || !d.is_absolute() {
        return Err("Marquee doesn't know where this game is stored.".into());
    }
    if d.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir)) {
        return Err("The game's folder path isn't a plain path, so nothing was removed.".into());
    }
    if !d.is_dir() {
        return Err(format!("{} doesn't exist any more.", d.display()));
    }
    if is_link(d) {
        return Err(format!("{} is a link to another folder, so nothing was removed. Remove it in Explorer.", d.display()));
    }
    // What the disk says the folder is, in case the path hides something.
    d.canonicalize().map_err(|e| e.to_string())?;
    let real = proc::real(d);
    // Is this other folder the same as the game's, or inside it, by either name?
    let covers = |other: &Path| {
        let at = |o: &Path| [d, &real].into_iter().any(|d| detect::same_dir(o, d) || proc::is_inside(o, d));
        at(other) || at(&proc::real(other))
    };
    if windows::is_unsafe(d) || windows::is_unsafe(&real) {
        return Err(format!("{} is a system or personal folder. Marquee never removes those.", d.display()));
    }
    let home = crate::sys::paths::home();
    let ours = [crate::sys::paths::exe_dir(), home];
    if ours.iter().any(|o| covers(o)) {
        return Err("That folder holds Marquee itself.".into());
    }
    if scan_folders.iter().any(|f| covers(f)) {
        return Err(format!("{} is one of your games folders, not a single game.", d.display()));
    }
    if let Some(o) = all.iter().find(|o| o.id != g.id && o.presence != crate::db::Presence::Gone && covers(&o.dir)) {
        return Err(format!("{} is stored in the same folder, so removing this one would remove both.", o.name));
    }
    if launch::is_running(d) {
        return Err(format!("{} is still running. Close it first.", g.name));
    }
    Ok(d.clone())
}

/// Can the Recycle Bin on this drive hold that much? Windows deletes for good when it can't.
pub fn bin_can_hold(dir: &Path, bytes: u64) -> bool {
    let Some(root) = root_of(dir) else { return false };
    let mut buf = [0u16; 64];
    if unsafe { GetVolumeNameForVolumeMountPointW(wide(&root).as_ptr(), buf.as_mut_ptr(), 64) } == 0 {
        return false;
    }
    let name = crate::sys::from_wide(&buf);
    let Some(id) = name.find('{').and_then(|a| name.find('}').map(|b| &name[a..=b])) else { return false };
    let bin = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{id}"));
    let (off, mb) = match bin {
        Ok(k) => (k.get_value::<u32, _>("NukeOnDelete").unwrap_or(0) != 0, k.get_value::<u32, _>("MaxCapacity").ok()),
        Err(_) => (false, None),
    };
    // Windows' own default: a tenth of the first 40 GB and a twentieth of the rest.
    let cap = mb.map(|m| m as u64 * (1 << 20)).unwrap_or_else(|| drive(&root).map_or(0, |d| d.total.min(40 << 30) / 10 + d.total.saturating_sub(40 << 30) / 20));
    !off && bytes < cap
}

/// Move a folder to the Recycle Bin.
pub fn recycle(dir: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::*;
    let mut from = wide(dir);
    from.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT) as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted != 0 {
        return Err("Windows stopped before everything was moved to the Recycle Bin.".into());
    }
    match r {
        0 if !dir.exists() => Ok(()),
        0 => Err("Some files are still in use, so the folder couldn't be removed completely.".into()),
        0x20 | 0x78 | 5 => Err("Windows didn't allow it. The game may be open, or its files belong to an administrator.".into()),
        r => Err(format!("Windows couldn't move it to the Recycle Bin (code {r:#x}). Nothing else was touched.")),
    }
}

pub fn delete_forever(dir: &Path) -> Result<(), String> {
    std::fs::remove_dir_all(dir).map_err(|e| format!("Some files couldn't be deleted: {e}"))
}

pub fn human(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1048575 => format!("{:.0} KB", b / 1024.0),
        1048576..=1073741823 => format!("{:.0} MB", b / 1048576.0),
        _ if bytes < 100 << 30 => format!("{:.1} GB", b / 1073741824.0),
        _ if bytes < 1000 << 30 => format!("{:.0} GB", b / 1073741824.0),
        _ => format!("{:.2} TB", b / 1099511627776.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, Presence};

    pub fn local(id: i64, dir: &Path) -> Game {
        let d = Db::memory().unwrap();
        d.c.execute("INSERT INTO game(id,key,source,source_id,name,dir,added) VALUES(?1,'local:'||?1,'local','','Game '||?1,?2,1)", rusqlite::params![id, dir.to_string_lossy()]).unwrap();
        d.game(id).unwrap().unwrap()
    }

    #[test]
    fn sizes_add_up_and_links_are_not_followed() {
        let t = tempfile::tempdir().unwrap();
        let (g, other) = (t.path().join("g"), t.path().join("other"));
        std::fs::create_dir_all(g.join("a/b")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(g.join("a/b/x"), [0; 1000]).unwrap();
        std::fs::write(g.join("y"), [0; 24]).unwrap();
        std::fs::write(other.join("big"), [0; 9999]).unwrap();
        // A junction, which needs no special rights.
        let ok = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(g.join("link")).arg(&other).output().unwrap();
        assert!(ok.status.success());
        assert!(is_link(&g.join("link")));
        assert_eq!(size_of(&g, &AtomicBool::new(false)).unwrap(), Size { bytes: 1024, files: 2 });
        assert!(size_of(&g, &AtomicBool::new(true)).is_err());
        // Deleting the game must leave what the link points at alone.
        delete_forever(&g).unwrap();
        assert!(other.join("big").exists());
    }

    #[test]
    fn dangerous_folders_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("Game");
        std::fs::create_dir_all(d.join("Inner")).unwrap();
        let no = |p: &str| check_removable(&local(1, Path::new(p)), &[], &[]).is_err();
        assert!(no(r"C:\") && no(r"C:\Windows") && no(r"C:\Program Files") && no("") && no("Games") && no(r"Q:\nope"));
        assert!(no(&std::env::var("USERPROFILE").unwrap()));
        assert!(no(&format!(r"{}\Game\..", t.path().display())));
        let g = local(1, &d);
        assert_eq!(check_removable(&g, std::slice::from_ref(&g), &[t.path().into()]).unwrap(), d);
        assert!(check_removable(&g, &[], std::slice::from_ref(&d)).unwrap_err().contains("games folders"));
        assert!(check_removable(&g, &[local(2, &d.join("Inner"))], &[]).unwrap_err().contains("both"));
        assert!(check_removable(&g, &[Game { presence: Presence::Gone, ..local(2, &d.join("Inner")) }], &[]).is_ok());
    }

    /// A program of its own running from that folder, for as long as the test needs it.
    fn busy(dir: &Path) -> std::process::Child {
        let exe = dir.join("busy.exe");
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
        std::process::Command::new(&exe).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap()
    }

    #[test]
    fn a_running_game_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let mut p = busy(t.path());
        let e = check_removable(&local(1, t.path()), &[], &[]);
        p.kill().unwrap();
        p.wait().unwrap();
        assert!(e.unwrap_err().contains("still running"));
        assert!(check_removable(&local(1, t.path()), &[], &[]).is_ok());
    }

    #[test]
    fn folder_links_dont_hide_anything() {
        let t = tempfile::tempdir().unwrap();
        let link = |at: &Path, to: &Path| assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
        // A game reached through a linked folder is still seen running.
        std::fs::create_dir_all(t.path().join("Disk/Game")).unwrap();
        link(&t.path().join("Linked"), &t.path().join("Disk"));
        let mut p = busy(&t.path().join("Disk/Game"));
        let e = check_removable(&local(1, &t.path().join("Linked/Game")), &[], &[]);
        p.kill().unwrap();
        p.wait().unwrap();
        assert!(e.unwrap_err().contains("still running"));
        // So is another game stored inside it, even when that one is known by its real path.
        std::fs::create_dir_all(t.path().join("Real/Game/Inner")).unwrap();
        link(&t.path().join("Short"), &t.path().join("Real"));
        let g = local(1, &t.path().join("Short/Game"));
        assert!(check_removable(&g, &[local(2, &t.path().join("Real/Game/Inner"))], &[]).unwrap_err().contains("both"));
        assert!(check_removable(&g, &[], &[t.path().join("Real/Game")]).unwrap_err().contains("games folders"));
        assert!(check_removable(&g, &[], &[]).is_ok());
    }

    #[test]
    fn knows_this_pcs_drives() {
        let c = drive(Path::new(r"C:\")).unwrap();
        assert!(c.total > c.free && c.ntfs);
        assert!(!bin_can_hold(Path::new(r"C:\x"), u64::MAX));
        assert_eq!(human(1536 << 20), "1.5 GB");
    }
}
