//! The save time machine: a dated copy of a game's saves after every session,
//! a safe way back to any of them, and an optional folder to share them between PCs.

use crate::db::{Db, Game};
use crate::disk;
use crate::knowledge::Knowledge;
use crate::names;
use crate::sys::{now, paths, proc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Saves bigger than this are almost always something else, such as a whole install folder.
const TOO_BIG: u64 = 2 << 30;
pub const KEEP: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub id: i64,
    pub game: i64,
    pub file: PathBuf,
    pub taken: i64,
    pub machine: String,
    pub bytes: i64,
    pub files: i64,
    pub hash: String,
    pub note: String,
    pub pinned: bool,
}

#[derive(Serialize, Deserialize, Debug, Default)]
struct Header {
    version: u32,
    game: String,
    steam: Option<u32>,
    taken: i64,
    machine: String,
    note: String,
    hash: String,
    /// Portable names of the folders and files that were saved, such as `<winDocuments>/My Games/X`.
    roots: Vec<String>,
}

pub fn machine() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this PC".into())
}

// Where saves live

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    unsafe {
        let mut p = std::ptr::null_mut();
        let r = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p);
        let mut out = None;
        if r == 0 && !p.is_null() {
            let n = (0..).take_while(|i| *p.add(*i) != 0).count();
            out = Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
        }
        CoTaskMemFree(p as _);
        out
    }
}

/// Placeholders and what they mean on this PC. Documents may live in OneDrive, so Windows is asked rather than guessed.
fn places(g: &Game) -> Vec<(&'static str, PathBuf)> {
    use windows_sys::Win32::UI::Shell::*;
    let mut v: Vec<(&'static str, PathBuf)> = Vec::new();
    if !g.dir.as_os_str().is_empty() {
        v.push(("<base>", g.dir.clone()));
    }
    if let Some(s) = crate::detect::steam::root() {
        v.push(("<root>", s));
    }
    for (n, id) in [
        ("<winDocuments>", &FOLDERID_Documents), ("<winLocalAppDataLow>", &FOLDERID_LocalAppDataLow), ("<winLocalAppData>", &FOLDERID_LocalAppData),
        ("<winAppData>", &FOLDERID_RoamingAppData), ("<winSavedGames>", &FOLDERID_SavedGames), ("<winProgramData>", &FOLDERID_ProgramData),
        ("<winPublic>", &FOLDERID_Public), ("<home>", &FOLDERID_Profile),
    ] {
        if let Some(p) = known_folder(id) {
            v.push((n, p));
        }
    }
    v
}

/// `C:\Users\Sam\Documents\X` becomes `<winDocuments>/X`, so it can be found on another PC.
fn portable(p: &Path, places: &[(&'static str, PathBuf)]) -> Option<String> {
    // The most specific place wins: Documents before the home folder that contains it.
    let (n, base) = places.iter().filter(|(_, b)| proc::is_inside(p, b)).max_by_key(|(_, b)| b.as_os_str().len())?;
    let rest = &p.to_string_lossy()[base.to_string_lossy().trim_end_matches('\\').len() + 1..];
    Some(format!("{n}/{}", rest.replace('\\', "/")))
}

fn resolve(portable: &str, places: &[(&'static str, PathBuf)]) -> Option<PathBuf> {
    let (n, rest) = portable.split_once('/')?;
    let base = &places.iter().find(|(k, _)| *k == n)?.1;
    let mut p = base.clone();
    for c in rest.split('/').filter(|c| !c.is_empty()) {
        // Names from a shared file must never climb out of their folder.
        if c == ".." || c == "." || c.contains([':', '\\', '\0', '<', '>', '|', '?', '*', '"']) {
            return None;
        }
        p.push(c);
    }
    (p != *base).then_some(p)
}

/// The game's save locations as patterns, from the knowledge base and from the player.
fn patterns(g: &Game, kb: &Knowledge, places: &[(&'static str, PathBuf)]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for s in g.knowledge.map(|k| kb.saves(k)).unwrap_or_default() {
        let user = std::env::var("USERNAME").unwrap_or_default();
        let id = g.steam_appid.map(|a| a.to_string()).unwrap_or_else(|| g.source_id.clone());
        let p = s.path.replace('\\', "/").replace("<storeUserId>", "*").replace("<osUserName>", &user).replace("<storeGameId>", &id)
            .replace("<game>", &g.dir.file_name().unwrap_or_default().to_string_lossy());
        // The home folder spelled out: use the same name as everything else.
        let p = p.replace("<home>/AppData/LocalLow", "<winLocalAppDataLow>").replace("<home>/Saved Games", "<winSavedGames>").replace("<home>/Documents", "<winDocuments>");
        let p = p.trim_end_matches('/').to_string();
        // Never treat a whole place, or a whole drive, as one game's saves.
        let depth = p.split('/').filter(|c| !c.is_empty() && *c != "*" && *c != "**").count();
        if p.starts_with('<') && depth >= 2 && !p.contains("..") {
            v.push(p);
        }
    }
    for own in &g.save_paths {
        if let Some(p) = portable(Path::new(own), places) {
            v.push(p);
        }
    }
    v.sort();
    v.dedup();
    v
}

/// Does one path component fit a pattern with `*` and `?`?
fn fits(pat: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pat.to_lowercase().chars().collect(), name.to_lowercase().chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < n.len() {
        if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == n[j]) {
            i += 1;
            j += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, sj + 1));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Does a concrete portable path fit one of the game's own patterns?
fn allowed(path: &str, patterns: &[String]) -> bool {
    fn go(p: &[&str], n: &[&str]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some(&"**"), _) => go(&p[1..], n) || (!n.is_empty() && go(p, &n[1..])),
            (Some(a), Some(b)) => fits(a, b) && go(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let n: Vec<&str> = path.split('/').collect();
    patterns.iter().any(|p| go(&p.split('/').collect::<Vec<_>>(), &n))
}

fn expand(pattern: &str, places: &[(&'static str, PathBuf)]) -> Vec<PathBuf> {
    let Some((n, rest)) = pattern.split_once('/') else { return vec![] };
    let Some((_, base)) = places.iter().find(|(k, _)| *k == n) else { return vec![] };
    let mut at = vec![base.clone()];
    for c in rest.split('/').filter(|c| !c.is_empty()) {
        let mut next = Vec::new();
        for d in &at {
            if c == "**" {
                // Any depth, within reason.
                let mut todo = vec![(d.clone(), 0)];
                while let Some((x, depth)) = todo.pop() {
                    if depth < 5 {
                        todo.extend(std::fs::read_dir(&x).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !disk::is_link(&e.path())).map(|e| (e.path(), depth + 1)));
                    }
                    next.push(x);
                }
            } else if c.contains(['*', '?']) {
                next.extend(std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| fits(c, &e.file_name().to_string_lossy())).map(|e| e.path()));
            } else if d.join(c).exists() {
                next.push(d.join(c));
            }
        }
        at = next;
        if at.is_empty() || at.len() > 2000 {
            return vec![];
        }
    }
    at
}

/// Folders and files holding this game's saves right now.
pub fn locations(g: &Game, kb: &Knowledge) -> Vec<PathBuf> {
    let pl = places(g);
    let mut v: Vec<PathBuf> = patterns(g, kb, &pl).iter().flat_map(|p| expand(p, &pl)).collect();
    v.sort();
    v.dedup();
    // A place inside another one would be saved twice.
    let all = v.clone();
    v.retain(|p| !all.iter().any(|o| proc::is_inside(p, o)));
    // A pattern that turned out to be the whole install folder isn't a save.
    v.retain(|p| !crate::detect::same_dir(p, &g.dir) && !proc::is_inside(&g.dir, p) && !crate::detect::windows::is_unsafe(p));
    v
}

struct File {
    /// Portable name, which is also its name in the archive.
    name: String,
    path: PathBuf,
}

fn gather(g: &Game, kb: &Knowledge) -> Result<(Vec<String>, Vec<File>), String> {
    let pl = places(g);
    let stop = AtomicBool::new(false);
    let (mut roots, mut files, mut total) = (Vec::new(), Vec::new(), 0);
    for l in locations(g, kb) {
        let Some(root) = portable(&l, &pl) else { continue };
        let mut found = Vec::new();
        if l.is_dir() {
            disk::walk(&l, &stop, &mut |p, n| {
                total += n;
                found.push(p);
            })
            .map_err(|e| format!("{} couldn't be read: {e}", l.display()))?;
        } else {
            total += l.metadata().map(|m| m.len()).unwrap_or(0);
            found.push(l.clone());
        }
        if total > TOO_BIG {
            return Err("These saves are over 2 GB, so they weren't backed up automatically.".into());
        }
        for p in found {
            if let Some(name) = portable(&p, &pl) {
                files.push(File { name, path: p });
            }
        }
        roots.push(root);
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((roots, files))
}

struct Hash(u64, u64);

impl Hash {
    fn new() -> Self {
        Self(0x9e37_79b9_7f4a_7c15, 0xc2b2_ae3d_27d4_eb4f)
    }
    fn add(&mut self, b: &[u8]) {
        for c in b.chunks(8) {
            let mut x = [0u8; 8];
            x[..c.len()].copy_from_slice(c);
            let v = u64::from_le_bytes(x) ^ (c.len() as u64) << 56;
            self.0 = (self.0 ^ v).wrapping_mul(0xff51_afd7_ed55_8ccd).rotate_left(29);
            self.1 = (self.1.rotate_left(31) ^ v).wrapping_mul(0x9fb2_1c65_1e98_df25);
        }
    }
    fn text(&self) -> String {
        format!("{:016x}{:016x}", self.0 ^ self.0 >> 32, self.1 ^ self.1 >> 29)
    }
}

fn hash(files: &[File]) -> std::io::Result<(String, u64)> {
    let (mut h, mut total) = (Hash::new(), 0);
    let mut buf = vec![0; 1 << 16];
    for f in files {
        h.add(f.name.as_bytes());
        let mut r = std::fs::File::open(&f.path)?;
        loop {
            // Fill the buffer completely so the result doesn't depend on how the disk hands it over.
            let mut n = 0;
            while n < buf.len() {
                match r.read(&mut buf[n..])? {
                    0 => break,
                    k => n += k,
                }
            }
            if n == 0 {
                break;
            }
            total += n as u64;
            h.add(&buf[..n]);
        }
    }
    Ok((h.text(), total))
}

/// The folder for one game's snapshots, named so a person can find it.
fn folder(g: &Game) -> String {
    let n: String = g.name.chars().map(|c| if c.is_alphanumeric() || " -_'".contains(c) { c } else { ' ' }).collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let n: String = n.chars().take(60).collect();
    if n.trim().is_empty() { format!("game {}", g.id) } else { n.trim().to_string() }
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<Snapshot> {
    Ok(Snapshot {
        id: r.get(0)?, game: r.get(1)?, file: r.get::<_, String>(2)?.into(), taken: r.get(3)?, machine: r.get(4)?, bytes: r.get(5)?,
        files: r.get(6)?, hash: r.get(7)?, note: r.get(8)?, pinned: r.get(9)?,
    })
}
const COLS: &str = "id,game,file,taken,machine,bytes,files,hash,note,pinned";

pub fn list(db: &Db, game: i64) -> rusqlite::Result<Vec<Snapshot>> {
    db.c.prepare_cached(&format!("SELECT {COLS} FROM snapshot WHERE game=? ORDER BY taken DESC, id DESC"))?.query_map([game], row)?.collect()
}

pub fn get(db: &Db, id: i64) -> rusqlite::Result<Option<Snapshot>> {
    db.c.query_row(&format!("SELECT {COLS} FROM snapshot WHERE id=?"), [id], row).optional()
}

/// Copy the saves as they are now. `None` when there is nothing to save or nothing changed.
pub fn snapshot(db: &Db, g: &Game, kb: &Knowledge, note: &str, pinned: bool) -> Result<Option<Snapshot>, String> {
    let (roots, files) = gather(g, kb)?;
    if files.is_empty() {
        return Ok(None);
    }
    let io = |e: std::io::Error| format!("The saves couldn't be copied: {e}");
    let (h, bytes) = hash(&files).map_err(io)?;
    let known: Option<i64> = db.c.query_row("SELECT id FROM snapshot WHERE game=? AND hash=? ORDER BY taken DESC LIMIT 1", params![g.id, h], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
    if let Some(id) = known {
        let latest = list(db, g.id).map_err(|e| e.to_string())?.first().map(|s| s.id);
        if pinned {
            db.c.execute("UPDATE snapshot SET pinned=1, note=CASE WHEN ?='' THEN note ELSE ? END WHERE id=?", params![note, note, id]).map_err(|e| e.to_string())?;
        }
        if latest == Some(id) || pinned {
            return Ok(None);
        }
    }
    let mut taken = now();
    let dir = paths::saves().join(folder(g));
    std::fs::create_dir_all(&dir).map_err(io)?;
    // Two copies in the same second still get names of their own.
    while dir.join(format!("{taken}.zip")).exists() {
        taken += 1;
    }
    let file = dir.join(format!("{taken}.zip"));
    let head = Header { version: 1, game: g.name.clone(), steam: g.steam_appid, taken, machine: machine(), note: note.into(), hash: h.clone(), roots };
    let tmp = file.with_extension("part");
    let done = write_zip(&tmp, &head, &files).and_then(|_| std::fs::rename(&tmp, &file));
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(e));
    }
    let s = add_row(db, g.id, &file, &head, bytes as i64, files.len() as i64, pinned).map_err(|e| e.to_string())?;
    prune(db, g.id, KEEP).map_err(|e| e.to_string())?;
    let _ = send_to_shared(db, g, &s);
    Ok(Some(s))
}

fn add_row(db: &Db, game: i64, file: &Path, h: &Header, bytes: i64, files: i64, pinned: bool) -> rusqlite::Result<Snapshot> {
    db.c.execute(
        "INSERT INTO snapshot(game,file,taken,machine,bytes,files,hash,note,pinned) VALUES(?,?,?,?,?,?,?,?,?)",
        params![game, file.to_string_lossy(), h.taken, h.machine, bytes, files, h.hash, h.note, pinned],
    )?;
    get(db, db.c.last_insert_rowid()).map(|s| s.unwrap())
}

fn write_zip(to: &Path, head: &Header, files: &[File]) -> std::io::Result<()> {
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(to)?));
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(5));
    z.start_file("arcglow.json", o)?;
    z.write_all(&serde_json::to_vec_pretty(head)?)?;
    for f in files {
        z.start_file(format!("files/{}", f.name), o)?;
        std::io::copy(&mut std::fs::File::open(&f.path)?, &mut z)?;
    }
    z.finish()?.into_inner().map_err(|e| e.into_error())?.sync_all()
}

/// Drop the oldest copies beyond the limit. Pinned ones stay for good.
fn prune(db: &Db, game: i64, keep: usize) -> rusqlite::Result<()> {
    for s in list(db, game)?.into_iter().filter(|s| !s.pinned).skip(keep) {
        delete(db, &s)?;
    }
    Ok(())
}

pub fn delete(db: &Db, s: &Snapshot) -> rusqlite::Result<()> {
    if proc::is_inside(&s.file, &paths::saves()) {
        let _ = std::fs::remove_file(&s.file);
    }
    db.c.execute("DELETE FROM snapshot WHERE id=?", [s.id]).map(|_| ())
}

/// Put an earlier copy back. The current saves are copied first, so this can itself be undone.
pub fn restore(db: &Db, g: &Game, kb: &Knowledge, s: &Snapshot) -> Result<usize, String> {
    if crate::launch::is_running(&g.dir) {
        return Err(format!("{} is running. Close it first, or it will overwrite the restored saves.", g.name));
    }
    let pl = places(g);
    let pats = patterns(g, kb, &pl);
    let bad = |e: &dyn std::fmt::Display| format!("This copy can't be read, so nothing was changed: {e}");
    let mut z = zip::ZipArchive::new(std::fs::File::open(&s.file).map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
    let head: Header = {
        let mut f = z.by_name(header_in(&z)).map_err(|e| bad(&e))?;
        let mut t = String::new();
        f.read_to_string(&mut t).map_err(|e| bad(&e))?;
        serde_json::from_str(&t).map_err(|e| bad(&e))?
    };
    // Only ever write where this game is known to keep its saves.
    let roots: Vec<(String, PathBuf)> = head.roots.iter().filter(|r| allowed(r, &pats)).filter_map(|r| Some((r.clone(), resolve(r, &pl)?))).collect();
    if roots.is_empty() {
        return Err("This copy belongs to a save folder this game doesn't use on this PC. Nothing was changed.".into());
    }
    let mut plan: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| bad(&e))?;
        let name = f.name().map_err(|e| bad(&e))?.into_owned();
        let Some(n) = name.strip_prefix("files/").map(str::to_string) else { continue };
        if f.is_dir() {
            continue;
        }
        let inside = roots.iter().any(|(r, _)| n == *r || n.strip_prefix(r.as_str()).is_some_and(|x| x.starts_with('/')));
        match resolve(&n, &pl).filter(|_| inside) {
            Some(p) => { plan.insert(p, i); }
            None => return Err("This copy contains files that don't belong to this game's saves. Nothing was changed.".into()),
        }
    }
    snapshot(db, g, kb, "Before going back", false)?;
    // Unpack everything next to its destination first. Only once that worked is anything replaced.
    let new = |p: &Path| PathBuf::from(format!("{}.arcglow-new", p.display()));
    let unpack = |z: &mut zip::ZipArchive<std::fs::File>| -> std::io::Result<()> {
        for (p, i) in &plan {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)?;
            }
            let mut f = z.by_index(*i)?;
            let mut o = std::fs::File::create(new(p))?;
            std::io::copy(&mut f, &mut o)?;
            o.sync_data()?;
        }
        Ok(())
    };
    if let Err(e) = unpack(&mut z) {
        for p in plan.keys() {
            let _ = std::fs::remove_file(new(p));
        }
        return Err(format!("The copy couldn't be unpacked, so your current saves are unchanged: {e}"));
    }
    let mut failed = Vec::new();
    for p in plan.keys() {
        if std::fs::rename(new(p), p).is_err() {
            let _ = std::fs::remove_file(new(p));
            failed.push(p.display().to_string());
        }
    }
    // Saves made after that copy would confuse the game. They are in the safety copy.
    let stop = AtomicBool::new(false);
    for (_, r) in roots.iter().filter(|(_, r)| r.is_dir()) {
        let mut extra = Vec::new();
        let _ = disk::walk(r, &stop, &mut |p, _| {
            if !plan.contains_key(&p) {
                extra.push(p);
            }
        });
        for p in extra {
            let _ = std::fs::remove_file(p);
        }
    }
    if failed.is_empty() { Ok(plan.len()) } else { Err(format!("Some files were in use and weren't replaced: {}", failed.join(", "))) }
}

// Sharing between PCs through any synced folder

pub fn shared_folder(db: &Db) -> Option<PathBuf> {
    db.setting("saves-folder").filter(|s| !s.is_empty()).map(|s| PathBuf::from(s).join("Arcglow saves"))
}

fn send_to_shared(db: &Db, g: &Game, s: &Snapshot) -> std::io::Result<()> {
    let Some(root) = shared_folder(db) else { return Ok(()) };
    let d = root.join(folder(g));
    std::fs::create_dir_all(&d)?;
    let safe: String = s.machine.chars().filter(|c| c.is_alphanumeric() || *c == '-').collect();
    let to = d.join(format!("{} {safe}.zip", s.taken));
    if !to.exists() {
        // A cloud client must never pick up half a file.
        let part = to.with_extension("part");
        std::fs::copy(&s.file, &part)?;
        std::fs::rename(&part, &to)?;
    }
    let mut mine: Vec<PathBuf> = std::fs::read_dir(&d)?.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(&format!(" {safe}.zip"))).collect();
    mine.sort();
    for old in mine.iter().rev().skip(5) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// Send every game's newest copy to a folder that was just chosen.
pub fn share_all(db: &Db) -> rusqlite::Result<usize> {
    let mut n = 0;
    for g in db.games()? {
        if let Some(s) = list(db, g.id)?.first() {
            n += send_to_shared(db, &g, s).is_ok() as usize;
        }
    }
    Ok(n)
}

/// Bring in copies made on other PCs. Returns the games that now have something newer from elsewhere.
pub fn receive(db: &Db) -> Vec<(i64, Snapshot)> {
    let Some(root) = shared_folder(db) else { return vec![] };
    let Ok(games) = db.games() else { return vec![] };
    let me = machine();
    let mut newer: BTreeMap<i64, Snapshot> = BTreeMap::new();
    for d in std::fs::read_dir(root).into_iter().flatten().flatten().filter(|d| d.path().is_dir()) {
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "zip")) {
            let Some((head, bytes, files)) = peek(&f.path()) else { continue };
            if head.machine == me {
                continue;
            }
            let Some(g) = games.iter().find(|g| (head.steam.is_some() && g.steam_appid == head.steam) || names::key(&g.name) == names::key(&head.game)) else { continue };
            let have: bool = db.c.query_row("SELECT count(*) FROM snapshot WHERE game=? AND (hash=? OR (taken=? AND machine=?))", params![g.id, head.hash, head.taken, head.machine], |r| r.get::<_, i64>(0)).is_ok_and(|n| n > 0);
            if have {
                continue;
            }
            let dir = paths::saves().join(folder(g));
            let safe: String = head.machine.chars().filter(|c| c.is_alphanumeric() || *c == '-').collect();
            let to = dir.join(format!("{} {safe}.zip", head.taken));
            if std::fs::create_dir_all(&dir).is_err() || std::fs::copy(f.path(), &to).is_err() {
                continue;
            }
            let latest = list(db, g.id).ok().and_then(|l| l.first().map(|s| s.taken)).unwrap_or(0);
            let Ok(s) = add_row(db, g.id, &to, &head, bytes, files, false) else { continue };
            if s.taken > latest && newer.get(&g.id).is_none_or(|n| n.taken < s.taken) {
                newer.insert(g.id, s);
            }
        }
    }
    newer.into_iter().collect()
}

/// Copies made while Arcglow was still called Marquee open too.
fn header_in<R: Read + std::io::Seek>(z: &zip::ZipArchive<R>) -> &'static str {
    if z.index_for_name("arcglow.json").is_some() { "arcglow.json" } else { "marquee.json" }
}

fn peek(p: &Path) -> Option<(Header, i64, i64)> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).ok()?).ok()?;
    let mut t = String::new();
    z.by_name(header_in(&z)).ok()?.take(1 << 20).read_to_string(&mut t).ok()?;
    let h: Header = serde_json::from_str(&t).ok()?;
    let mut bytes = 0;
    for i in 0..z.len() {
        bytes += z.by_index_raw(i).ok()?.size() as i64;
    }
    Some((h, bytes, z.len() as i64 - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sys;

    /// Tests share one data folder of their own, never the real one.
    fn home() {
        static H: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        H.get_or_init(|| {
            let t = tempfile::tempdir().unwrap();
            std::env::set_var("ARCGLOW_HOME", t.path());
            t
        });
    }

    fn game(db: &Db, dir: &Path, name: &str) -> Game {
        db.c.execute("INSERT INTO game(key,source,source_id,name,dir,added,save_paths) VALUES('local:'||?1,'local','',?1,?2,1,?3)", params![name, dir.to_string_lossy(), dir.join("saves").to_string_lossy()]).unwrap();
        db.game(db.c.last_insert_rowid()).unwrap().unwrap()
    }
    fn put(p: PathBuf, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }
    fn read(p: PathBuf) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn going_back_restores_exactly_and_can_be_undone() {
        home();
        let t = tempfile::tempdir().unwrap();
        let db = Db::memory().unwrap();
        let g = game(&db, t.path(), "Rewind");
        let kb = Knowledge::none();
        let at = |n: &str| t.path().join("saves").join(n);
        put(at("slot1.sav"), "level 1");
        put(at("deep/profile.bin"), "me");
        let first = snapshot(&db, &g, &kb, "", false).unwrap().unwrap();
        assert_eq!(first.files, 2);
        assert!(snapshot(&db, &g, &kb, "", false).unwrap().is_none(), "nothing changed");
        put(at("slot1.sav"), "level 9");
        put(at("slot2.sav"), "extra");
        std::fs::remove_file(at("deep/profile.bin")).unwrap();
        put(t.path().join("game.exe"), "not a save");
        assert_eq!(restore(&db, &g, &kb, &first).unwrap(), 2);
        assert_eq!((read(at("slot1.sav")), read(at("deep/profile.bin")), at("slot2.sav").exists()), ("level 1".into(), "me".into(), false));
        assert!(t.path().join("game.exe").exists());
        let undo = list(&db, g.id).unwrap().into_iter().find(|s| s.note == "Before going back").unwrap();
        restore(&db, &g, &kb, &undo).unwrap();
        assert_eq!((read(at("slot1.sav")), read(at("slot2.sav"))), ("level 9".into(), "extra".into()));
    }

    #[test]
    fn a_damaged_or_hostile_copy_changes_nothing() {
        home();
        let t = tempfile::tempdir().unwrap();
        let db = Db::memory().unwrap();
        let g = game(&db, &t.path().join("g"), "Careful");
        let kb = Knowledge::none();
        put(t.path().join("g/saves/a.sav"), "good");
        put(t.path().join("victim.txt"), "untouched");
        let write = |name: &str, root: &str, entry: &str| {
            let p = t.path().join(name);
            let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("arcglow.json", o).unwrap();
            z.write_all(serde_json::to_string(&Header { version: 1, roots: vec![root.into()], ..Default::default() }).unwrap().as_bytes()).unwrap();
            z.start_file(format!("files/{entry}"), o).unwrap();
            z.write_all(b"evil").unwrap();
            z.finish().unwrap();
            Snapshot { id: 0, game: g.id, file: p, taken: 1, machine: "x".into(), bytes: 0, files: 1, hash: "x".into(), note: String::new(), pinned: false }
        };
        for s in [
            write("a.zip", "<base>/saves", "<base>/saves/../../victim.txt"),
            write("b.zip", "<base>/..", "<base>/../victim.txt"),
            write("c.zip", "<winAppData>/Other", "<winAppData>/Other/x"),
            write("d.zip", "<base>/saves", "<base>/game.exe"),
        ] {
            assert!(restore(&db, &g, &kb, &s).is_err(), "{:?}", s.file);
        }
        put(t.path().join("broken.zip"), "PK nonsense");
        assert!(restore(&db, &g, &kb, &Snapshot { file: t.path().join("broken.zip"), ..write("e.zip", "", "") }).is_err());
        assert_eq!((read(t.path().join("g/saves/a.sav")), read(t.path().join("victim.txt"))), ("good".into(), "untouched".into()));
        assert!(!t.path().join("g/game.exe").exists());
    }

    #[test]
    fn old_copies_go_but_pinned_ones_stay() {
        home();
        let t = tempfile::tempdir().unwrap();
        let db = Db::memory().unwrap();
        let g = game(&db, t.path(), "Many");
        let kb = Knowledge::none();
        for i in 0..6 {
            put(t.path().join("saves/s"), &format!("{i}"));
            snapshot(&db, &g, &kb, "", i == 0).unwrap().unwrap();
        }
        prune(&db, g.id, 2).unwrap();
        let l = list(&db, g.id).unwrap();
        assert_eq!(l.len(), 3);
        assert!(l.last().unwrap().pinned && l.iter().all(|s| s.file.exists()));
    }

    #[test]
    fn saves_travel_between_pcs_through_a_folder() {
        home();
        let (t, share) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let db = Db::memory().unwrap();
        let g = game(&db, t.path(), "Traveller");
        db.put("saves-folder", &share.path().to_string_lossy()).unwrap();
        put(t.path().join("saves/s"), "from here");
        let s = snapshot(&db, &g, &Knowledge::none(), "", false).unwrap().unwrap();
        let shared = share.path().join("Arcglow saves/Traveller");
        assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 1);
        assert!(receive(&db).is_empty(), "our own copies aren't news");
        // Pretend another PC wrote a later one.
        let files = [File { name: "<base>/saves/s".into(), path: { put(t.path().join("elsewhere"), "from there"); t.path().join("elsewhere") } }];
        let h = Header { version: 1, game: "traveller".into(), steam: None, taken: s.taken + 50, machine: "OTHER".into(), note: String::new(), hash: "abc".into(), roots: vec!["<base>/saves".into()] };
        write_zip(&shared.join("x OTHER.zip"), &h, &files).unwrap();
        let got = receive(&db);
        assert_eq!((got.len(), got[0].0, got[0].1.machine.as_str()), (1, g.id, "OTHER"));
        restore(&db, &g, &Knowledge::none(), &got[0].1).unwrap();
        assert_eq!(read(t.path().join("saves/s")), "from there");
        assert!(receive(&db).is_empty());
    }

    #[test]
    fn patterns_match_whole_folders() {
        assert!(allowed("<winAppData>/G/7656/save", &["<winAppData>/G/*/save".into()]));
        assert!(allowed("<base>/a/b/c.sav", &["<base>/**/*.sav".into()]));
        assert!(!allowed("<winAppData>/Other", &["<winAppData>/G".into()]));
        assert!(fits("save*.dat", "Save01.DAT") && !fits("save*.dat", "x.dat"));
        let pl = vec![("<home>", PathBuf::from(r"C:\Users\A")), ("<winDocuments>", PathBuf::from(r"C:\Users\A\Documents"))];
        assert_eq!(portable(Path::new(r"C:\Users\A\Documents\X\y"), &pl).unwrap(), "<winDocuments>/X/y");
        assert!(resolve("<home>/../B", &pl).is_none() && resolve("<home>/", &pl).is_none() && resolve("<home>/a:b", &pl).is_none());
        assert!(sys::now() > 0);
    }
}
