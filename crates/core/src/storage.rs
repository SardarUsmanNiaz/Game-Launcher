//! Making room: compressing games in place, moving them between drives, and
//! pointing out which ones are on the wrong drive.

use crate::db::{Db, Game};
use crate::disk::{self, Drive};
use crate::sys::{now, wide};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Ioctl::FSCTL_DELETE_EXTERNAL_BACKING;
use windows_sys::Win32::System::IO::DeviceIoControl;

/// Shared between the worker and the window showing its progress.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        let t = self.total.load(Ordering::Relaxed);
        if t == 0 { 0.0 } else { self.done.load(Ordering::Relaxed) as f32 / t as f32 }
    }
    fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

// Compression

/// Already compressed, so trying again only costs time.
const DENSE: &[&str] = &[
    "bik", "bk2", "mp4", "webm", "ogv", "wmv", "usm", "mp3", "ogg", "opus", "wem", "zip", "7z", "rar", "gz", "jpg", "png", "webp", "xnb", "zst", "oodle",
];

fn worth_trying(p: &Path, bytes: u64) -> bool {
    bytes > 8192 && !p.extension().is_some_and(|e| DENSE.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// Games that stream straight from disk to the graphics card lose that advantage when compressed.
pub fn uses_direct_storage(dir: &Path) -> bool {
    let mut found = false;
    let _ = disk::walk(dir, &AtomicBool::new(false), &mut |p, _| {
        found |= p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("dstorage.dll") || n.eq_ignore_ascii_case("dstoragecore.dll"));
    });
    found
}

pub fn on_disk(p: &Path) -> u64 {
    let mut high = 0;
    let low = unsafe { GetCompressedFileSizeW(wide(p).as_ptr(), &mut high) };
    if low == u32::MAX && unsafe { GetLastError() } != 0 { p.metadata().map(|m| m.len()).unwrap_or(0) } else { (high as u64) << 32 | low as u64 }
}

/// Space the folder really takes, which is less than its size once compressed.
pub fn real_size(dir: &Path) -> std::io::Result<(u64, u64)> {
    let (mut size, mut real) = (0, 0);
    disk::walk(dir, &AtomicBool::new(false), &mut |p, n| {
        size += n;
        real += on_disk(&p).min(n);
    })?;
    Ok((size, real))
}

/// How much compressing would save, judged by squeezing small samples from across the game.
pub fn estimate(dir: &Path, stop: &AtomicBool) -> std::io::Result<u64> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut files = Vec::new();
    disk::walk(dir, stop, &mut |p, n| {
        if worth_trying(&p, n) {
            files.push((p, n));
        }
    })?;
    let total: u64 = files.iter().map(|f| f.1).sum();
    if total == 0 {
        return Ok(0);
    }
    const PIECE: u64 = 32 << 10; // The block size Windows compresses in.
    let samples = 256.min(total / PIECE + 1);
    let (mut raw, mut packed) = (0u64, 0u64);
    let mut buf = vec![0; PIECE as usize];
    let (mut i, mut before) = (0, 0u64);
    for k in 0..samples {
        let at = total * k / samples;
        while i + 1 < files.len() && before + files[i].1 <= at {
            before += files[i].1;
            i += 1;
        }
        let Ok(mut f) = std::fs::File::open(&files[i].0) else { continue };
        let from = (at - before) / PIECE * PIECE;
        if f.seek(SeekFrom::Start(from.min(files[i].1.saturating_sub(PIECE)))).is_err() {
            continue;
        }
        let n = f.read(&mut buf)?;
        let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(6));
        e.write_all(&buf[..n])?;
        raw += n as u64;
        packed += (e.finish()?.len() as u64).min(n as u64);
        if stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
    }
    Ok(if raw == 0 { 0 } else { (total as f64 * (1.0 - packed as f64 / raw as f64)) as u64 })
}

#[repr(C)]
struct WofFile {
    algorithm: u32,
    flags: u32,
}

unsafe fn open(p: &Path) -> Option<HANDLE> {
    let h = CreateFileW(
        wide(p).as_ptr(), FILE_GENERIC_READ | FILE_WRITE_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_DELETE, std::ptr::null(), OPEN_EXISTING, FILE_FLAG_SEQUENTIAL_SCAN, std::ptr::null_mut(),
    );
    (h != INVALID_HANDLE_VALUE).then_some(h)
}

fn compress_file(p: &Path) -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    type SetLocation = unsafe extern "system" fn(HANDLE, u32, *const core::ffi::c_void, u32) -> i32;
    static F: std::sync::OnceLock<Option<SetLocation>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| unsafe {
        let m = LoadLibraryExW(wide("wofutil.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if m.is_null() {
            return None;
        }
        GetProcAddress(m, c"WofSetFileDataLocation".as_ptr() as _).map(|f| std::mem::transmute::<_, SetLocation>(f))
    });
    let Some(set) = f else { return false };
    unsafe {
        let Some(h) = open(p) else { return false };
        // Provider 2 is "file", algorithm 1 is LZX: the smallest result, still quick to read.
        let i = WofFile { algorithm: 1, flags: 0 };
        let r = set(h, 2, &i as *const _ as _, std::mem::size_of::<WofFile>() as u32);
        CloseHandle(h);
        r == 0
    }
}

fn expand_file(p: &Path) -> bool {
    unsafe {
        let Some(h) = open(p) else { return false };
        let mut n = 0;
        let r = DeviceIoControl(h, FSCTL_DELETE_EXTERNAL_BACKING, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut n, std::ptr::null_mut());
        // 342 means the file wasn't compressed in the first place.
        let ok = r != 0 || GetLastError() == 342;
        CloseHandle(h);
        ok
    }
}

fn each_file(dir: &Path, p: &Progress, pick: &(dyn Fn(&Path, u64) -> bool + Sync), act: &(dyn Fn(&Path) -> bool + Sync)) -> Result<usize, String> {
    let mut files = Vec::new();
    disk::walk(dir, &p.stop, &mut |f, n| {
        if pick(&f, n) {
            files.push((f, n));
        }
    })
    .map_err(|e| e.to_string())?;
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    p.total.store(files.iter().map(|f| f.1).sum(), Ordering::Relaxed);
    let (next, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
                while let Some((f, n)) = files.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !p.stopped()) {
                    if !act(f) {
                        failed.fetch_add(1, Ordering::Relaxed);
                    }
                    p.add(*n);
                }
            });
        }
    });
    Ok(failed.into_inner())
}

fn can_change(g: &Game) -> Result<(), String> {
    if !g.dir.is_dir() {
        return Err(format!("{} doesn't exist any more.", g.dir.display()));
    }
    if crate::detect::windows::is_unsafe(&g.dir) {
        return Err("That folder isn't a single game's folder.".into());
    }
    if crate::launch::is_running(&g.dir) {
        return Err(format!("{} is still running. Close it first.", g.name));
    }
    Ok(())
}

/// Compress a game the way Windows compresses its own files. The game reads them as if nothing changed.
/// Stopping halfway is safe: every file is either compressed or it isn't. Returns bytes saved.
pub fn compress(g: &Game, p: &Progress) -> Result<u64, String> {
    can_change(g)?;
    let root = disk::root_of(&g.dir).and_then(|r| disk::drive(&r)).ok_or("Arcglow can't read this drive.")?;
    if !root.ntfs {
        return Err("Compression needs a drive formatted as NTFS.".into());
    }
    let before = real_size(&g.dir).map_err(|e| e.to_string())?.1;
    // A refusal means the file wouldn't get smaller, or it's in use. Neither is a problem.
    each_file(&g.dir, p, &|f, n| worth_trying(f, n) && on_disk(f) >= n, &compress_file)?;
    let after = real_size(&g.dir).map_err(|e| e.to_string())?.1;
    Ok(before.saturating_sub(after))
}

pub fn expand(g: &Game, p: &Progress) -> Result<(), String> {
    can_change(g)?;
    let (size, real) = real_size(&g.dir).map_err(|e| e.to_string())?;
    let d = disk::root_of(&g.dir).and_then(|r| disk::drive(&r)).ok_or("Arcglow can't read this drive.")?;
    if size - real + (1 << 30) > d.free {
        return Err(format!("This needs {} of free space on {}.", disk::human(size - real), d.root.display()));
    }
    match each_file(&g.dir, p, &|f, n| on_disk(f) < n, &expand_file)? {
        0 => Ok(()),
        n => Err(format!("{n} files are in use and stay compressed. That's harmless; try again later.")),
    }
}

// Moving

/// Move a folder game to another drive: copy, compare every byte, and only then remove the original.
pub fn move_to(db: &Db, g: &Game, all: &[Game], folders: &[PathBuf], to: &Path, p: &Progress) -> Result<PathBuf, String> {
    if !g.is_local() {
        return Err(format!("{} belongs to {}. Move it from there, so the store doesn't lose track of it.", g.name, g.source.label()));
    }
    let from = disk::check_removable(g, all, folders)?;
    let target = to.join(from.file_name().ok_or("That folder has no name.")?);
    if target.exists() {
        return Err(format!("{} already exists.", target.display()));
    }
    if crate::sys::proc::is_inside(&target, &from) {
        return Err("A game can't be moved into itself.".into());
    }
    let size = disk::size_of(&from, &p.stop).map_err(|e| e.to_string())?;
    let same_drive = disk::root_of(&from) == disk::root_of(&target);
    std::fs::create_dir_all(to).map_err(|e| format!("{} can't be created: {e}", to.display()))?;
    if same_drive && std::fs::rename(&from, &target).is_ok() {
        p.total.store(1, Ordering::Relaxed);
        p.done.store(1, Ordering::Relaxed);
    } else {
        let d = disk::root_of(&target).and_then(|r| disk::drive(&r)).ok_or("Arcglow can't read that drive.")?;
        if d.free < size.bytes + (2 << 30) {
            return Err(format!("{} has {} free and this game needs {}.", d.root.display(), disk::human(d.free), disk::human(size.bytes)));
        }
        p.total.store(size.bytes * 2, Ordering::Relaxed);
        let part = to.join(format!("{}.arcglow-moving", target.file_name().unwrap().to_string_lossy()));
        let r = copy_checked(&from, &part, p).and_then(|_| std::fs::rename(&part, &target));
        if let Err(e) = r {
            // `part` only ever holds our own unfinished copy.
            let _ = std::fs::remove_dir_all(&part);
            return Err(if p.stopped() { "Stopped. The game is still where it was.".into() } else { format!("The game is still where it was: {e}") });
        }
    }
    let text = target.to_string_lossy().to_string();
    if let Err(e) = db.set(g.id, "dir", &text) {
        return Err(format!("The game was copied to {} but the library couldn't be updated: {e}", target.display()));
    }
    if from.exists() {
        disk::delete_forever(&from).map_err(|e| format!("The game now runs from {}, but part of the old folder is left: {e}", target.display()))?;
    }
    Ok(target)
}

fn copy_checked(from: &Path, to: &Path, p: &Progress) -> std::io::Result<()> {
    use std::io::{Read, Write};
    let (mut files, mut dirs) = (Vec::new(), vec![from.to_path_buf()]);
    while let Some(d) = dirs.pop() {
        std::fs::create_dir_all(to.join(d.strip_prefix(from).unwrap()))?;
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            if e.file_type()?.is_symlink() || disk::is_link(&e.path()) {
                return Err(std::io::Error::other(format!("{} is a link, which can't be moved safely", e.path().display())));
            }
            if e.file_type()?.is_dir() { dirs.push(e.path()) } else { files.push(e.path()) }
        }
    }
    let stopped = || std::io::Error::other("stopped");
    let sum = |h: u64, b: &[u8]| b.chunks(8).fold(h, |h, c| { let mut x = [0; 8]; x[..c.len()].copy_from_slice(c); (h ^ u64::from_le_bytes(x)).wrapping_mul(0x9fb2_1c65_1e98_df25).rotate_left(27) });
    let mut buf = vec![0u8; 1 << 20];
    let full = |r: &mut std::fs::File, buf: &mut [u8]| -> std::io::Result<usize> {
        let mut n = 0;
        while n < buf.len() {
            match r.read(&mut buf[n..])? { 0 => break, k => n += k }
        }
        Ok(n)
    };
    for f in files {
        let t = to.join(f.strip_prefix(from).unwrap());
        let mut sums = [0u64; 2];
        {
            let (mut r, mut w) = (std::fs::File::open(&f)?, std::fs::File::create(&t)?);
            loop {
                let n = full(&mut r, &mut buf)?;
                if n == 0 { break; }
                w.write_all(&buf[..n])?;
                sums[0] = sum(sums[0], &buf[..n]);
                p.add(n as u64);
                if p.stopped() { return Err(stopped()); }
            }
            w.sync_data()?;
            let m = f.metadata()?;
            if let Ok(time) = m.modified() {
                let _ = w.set_modified(time);
            }
        }
        let mut r = std::fs::File::open(&t)?;
        loop {
            let n = full(&mut r, &mut buf)?;
            if n == 0 { break; }
            sums[1] = sum(sums[1], &buf[..n]);
            p.add(n as u64);
            if p.stopped() { return Err(stopped()); }
        }
        if sums[0] != sums[1] {
            return Err(std::io::Error::other(format!("{} didn't copy correctly", f.display())));
        }
    }
    Ok(())
}

// Advice

#[derive(Clone, Debug, PartialEq)]
pub enum Advice {
    /// Played a lot, but stored on a hard disk.
    Faster { game: i64, to: PathBuf },
    /// Hasn't been touched in months and takes space on the fast drive.
    Slower { game: i64, to: PathBuf },
    /// Big and unplayed.
    Unused { game: i64, months: i64 },
}

pub const HALF_YEAR: i64 = 182 * 86400;

pub fn advise(games: &[Game], drives: &[Drive], recent: &dyn Fn(i64) -> i64) -> Vec<Advice> {
    let t = now();
    let of = |g: &Game| disk::root_of(&g.dir).and_then(|r| drives.iter().find(|d| d.root == r));
    let best = |fast: bool, need: u64| {
        drives.iter().filter(|d| d.solid_state == Some(fast) && d.free > need + (20 << 30)).max_by_key(|d| d.free).map(|d| d.root.clone())
    };
    let mut out = Vec::new();
    let mut by_size: Vec<&Game> = games.iter().filter(|g| g.installed() && g.size > 0).collect();
    by_size.sort_by_key(|g| std::cmp::Reverse(g.size));
    for g in by_size {
        let Some(d) = of(g) else { continue };
        let last = g.last_played.max(g.added);
        let idle = t - last;
        if d.solid_state == Some(false) && recent(g.id) > 5 * 3600 {
            if let Some(to) = best(true, g.size as u64) {
                out.push(Advice::Faster { game: g.id, to });
            }
        } else if idle > HALF_YEAR && g.size > 5 << 30 {
            // Moving only helps when the fast drive is actually getting full.
            let tight = d.solid_state == Some(true) && d.free < d.total / 5;
            match best(false, g.size as u64).filter(|_| tight && g.is_local()) {
                Some(to) => out.push(Advice::Slower { game: g.id, to }),
                None => out.push(Advice::Unused { game: g.id, months: idle / (30 * 86400) }),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(db: &Db, dir: &Path) -> Game {
        db.c.execute("INSERT INTO game(key,source,source_id,name,dir,added) VALUES('local:'||?1,'local','','Demo',?1,1)", [dir.to_string_lossy()]).unwrap();
        db.game(db.c.last_insert_rowid()).unwrap().unwrap()
    }

    #[test]
    fn compressing_saves_space_and_changes_no_byte() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("Demo");
        std::fs::create_dir_all(&d).unwrap();
        let text: Vec<u8> = b"the same words over and over ".iter().copied().cycle().take(3 << 20).collect();
        std::fs::write(d.join("data.pak"), &text).unwrap();
        let mut noise = vec![0u8; 1 << 20];
        noise.iter_mut().fold(1u64, |s, b| { let s = s.wrapping_mul(6364136223846793005).wrapping_add(1); *b = (s >> 56) as u8; s });
        std::fs::write(d.join("noise.pak"), &noise).unwrap();
        let db = Db::memory().unwrap();
        let g = local(&db, &d);
        let guess = estimate(&d, &AtomicBool::new(false)).unwrap();
        assert!((2 << 20..=3 << 20).contains(&guess), "{guess}");
        let saved = compress(&g, &Progress::default()).unwrap();
        assert!(saved > 2 << 20, "saved {saved}");
        assert!(std::fs::read(d.join("data.pak")).unwrap() == text && std::fs::read(d.join("noise.pak")).unwrap() == noise);
        let p = Progress::default();
        expand(&g, &p).unwrap();
        assert_eq!(p.fraction(), 1.0);
        assert_eq!(on_disk(&d.join("data.pak")), text.len() as u64);
        assert!(std::fs::read(d.join("data.pak")).unwrap() == text);
    }

    #[test]
    fn copies_are_complete_and_a_stop_leaves_the_original() {
        let t = tempfile::tempdir().unwrap();
        let from = t.path().join("a/Demo");
        std::fs::create_dir_all(from.join("empty")).unwrap();
        std::fs::create_dir_all(from.join("x/y")).unwrap();
        std::fs::write(from.join("x/y/z.bin"), vec![7u8; 3_000_001]).unwrap();
        std::fs::write(from.join("zero"), b"").unwrap();
        let p = Progress::default();
        copy_checked(&from, &t.path().join("b"), &p).unwrap();
        assert!(t.path().join("b/empty").is_dir() && t.path().join("b/zero").exists());
        assert_eq!(std::fs::read(t.path().join("b/x/y/z.bin")).unwrap(), vec![7u8; 3_000_001]);
        let p = Progress::default();
        p.stop.store(true, Ordering::Relaxed);
        assert!(copy_checked(&from, &t.path().join("c"), &p).is_err());
        assert!(from.join("x/y/z.bin").exists());

        let db = Db::memory().unwrap();
        let g = local(&db, &from);
        let to = move_to(&db, &g, std::slice::from_ref(&g), &[], &t.path().join("new"), &Progress::default()).unwrap();
        assert!(!from.exists() && to.join("x/y/z.bin").exists());
        assert_eq!(db.game(g.id).unwrap().unwrap().dir, to);
        let again = db.game(g.id).unwrap().unwrap();
        std::fs::create_dir_all(t.path().join("other/Demo")).unwrap();
        assert!(move_to(&db, &again, &[], &[], &t.path().join("other"), &Progress::default()).unwrap_err().contains("already exists"));
    }

    #[test]
    fn advice_fits_the_drives() {
        let db = Db::memory().unwrap();
        let mut g = local(&db, Path::new(r"D:\Games\Demo"));
        g.size = 40 << 30;
        let ssd = Drive { root: r"C:\".into(), label: String::new(), free: 500 << 30, total: 1000 << 30, solid_state: Some(true), ntfs: true };
        let hdd = Drive { root: r"D:\".into(), solid_state: Some(false), ..ssd.clone() };
        let both = [ssd.clone(), hdd.clone()];
        assert_eq!(advise(std::slice::from_ref(&g), &both, &|_| 9 * 3600), [Advice::Faster { game: g.id, to: r"C:\".into() }]);
        assert!(matches!(advise(std::slice::from_ref(&g), &both, &|_| 0)[..], [Advice::Unused { .. }]));
        g.dir = r"C:\Games\Demo".into();
        let tight = [Drive { free: 50 << 30, ..ssd }, hdd];
        assert_eq!(advise(std::slice::from_ref(&g), &tight, &|_| 0), [Advice::Slower { game: g.id, to: r"D:\".into() }]);
        g.last_played = now();
        assert!(advise(&[g], &tight, &|_| 0).is_empty());
    }
}
