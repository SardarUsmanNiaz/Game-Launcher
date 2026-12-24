//! Merging what was detected into what the user already has.
//!
//! The rules that matter: never lose playtime, never overrule a correction the
//! user made, and never show a game that isn't there.

use crate::db::{Db, Presence, Result};
use crate::detect::{self, windows, Detected};
use crate::knowledge::Knowledge;
use crate::scan::{self, Found};
use crate::sys::{now, paths, proc, tsv};
use rusqlite::{params, OptionalExtension};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub added: Vec<i64>,
    pub removed: Vec<i64>,
    pub moved: Vec<i64>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.moved.is_empty()
    }
}

/// What a scan saw. Gathered without the database so the slow part never locks it.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub store: Vec<Detected>,
    pub loose: Vec<Found>,
    /// Folders that were really searched. Games elsewhere aren't judged by this scan.
    pub searched: Vec<PathBuf>,
}

pub fn look(folders: &[PathBuf], ignored: &[PathBuf], kb: &Knowledge, progress: &mut dyn FnMut(&Path)) -> Seen {
    let store = detect::all_stores();
    let steam_libs = detect::steam::root().map(|r| detect::steam::libraries(&r)).unwrap_or_default();
    let skip = |p: &Path| {
        ignored.iter().any(|i| detect::same_dir(i, p))
            || store.iter().any(|s| detect::same_dir(&s.dir, p) || proc::is_inside(p, &s.dir))
            || steam_libs.iter().any(|l| detect::same_dir(l, p) || detect::same_dir(&l.join("steamapps"), p))
            || p.file_name().is_some_and(|n| ["XboxGames", "WindowsApps", "Riot Games", "Epic Games Launcher"].iter().any(|x| n.eq_ignore_ascii_case(x)))
    };
    let mut loose: Vec<Found> = Vec::new();
    let mut searched = Vec::new();
    for f in folders.iter().filter(|f| f.is_dir()) {
        searched.push(f.clone());
        for g in scan::scan(f, kb, &skip, progress) {
            if !loose.iter().any(|l| detect::same_dir(&l.dir, &g.dir)) {
                loose.push(g);
            }
        }
    }
    Seen { store, loose, searched }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('\\').to_string()
}

pub fn merge(db: &mut Db, seen: &Seen, kb: &Knowledge) -> Result<Changes> {
    let mut ch = Changes::default();
    let tx = db.c.transaction()?;
    let t = now();
    for d in &seen.store {
        let known = d.steam_appid.and_then(|a| kb.by_steam(a)).or_else(|| kb.by_name(&d.name));
        let appid = d.steam_appid.or(known.as_ref().and_then(|k| k.steam));
        // Stores that don't say which program to run get the same detective work as loose folders.
        let exe = d.exe.clone().unwrap_or_default();
        let old: Option<(i64, i64, String)> = tx
            .prepare_cached("SELECT id, presence, dir FROM game WHERE key=?")?
            .query_row([d.key()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        // Added by hand or by a folder scan before the store claimed it: keep that entry and its history.
        let old = match old {
            Some(o) => Some(o),
            None => tx
                .prepare_cached("SELECT id, presence, dir FROM game WHERE source='local' AND dir=? COLLATE NOCASE")?
                .query_row([text(&d.dir)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?,
        };
        let id = match old {
            Some((id, presence, dir)) => {
                if presence == Presence::Gone as i64 {
                    ch.added.push(id);
                } else if !detect::same_dir(Path::new(&dir), &d.dir) {
                    ch.moved.push(id);
                }
                id
            }
            None => {
                tx.execute("INSERT INTO game(key,source,source_id,name,added) VALUES(?,?,?,?,?)", params![d.key(), d.source.id(), d.source_id, d.name, t])?;
                let id = tx.last_insert_rowid();
                ch.added.push(id);
                id
            }
        };
        tx.prepare_cached(
            "UPDATE game SET key=?1, source=?2, source_id=?3, name=CASE WHEN name_locked THEN name ELSE ?4 END, dir=?5,
             exe=CASE WHEN exe_locked OR ?6='' THEN exe ELSE ?6 END, args=CASE WHEN args='' THEN ?7 ELSE args END, launch=?8, presence=1,
             steam_appid=CASE WHEN appid_locked THEN steam_appid ELSE coalesce(?9, steam_appid) END, knowledge=coalesce(?10, knowledge),
             size=CASE WHEN ?11>0 THEN ?11 ELSE size END, last_played=max(last_played,?12), store_playtime=max(store_playtime,?13-own_playtime,0) WHERE id=?14",
        )?
        .execute(params![
            d.key(), d.source.id(), d.source_id, d.name, text(&d.dir), exe.to_string_lossy(), d.args, d.launch.clone().unwrap_or_default(),
            appid, known.map(|k| k.id), d.size.unwrap_or(0) as i64, d.last_played.unwrap_or(0), d.playtime.unwrap_or(0), id
        ])?;
    }

    for f in &seen.loose {
        let exe_full = f.dir.join(&f.exe().path);
        let print = windows::fingerprint(&exe_full).unwrap_or_default();
        let old: Option<(i64, i64)> = tx
            .prepare_cached("SELECT id, presence FROM game WHERE dir=? COLLATE NOCASE")?
            .query_row([text(&f.dir)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let id = match old {
            Some((id, p)) => {
                if p == Presence::Gone as i64 {
                    ch.added.push(id);
                }
                id
            }
            None => match moved_from(&tx, f, &print)? {
                Some(id) => {
                    ch.moved.push(id);
                    id
                }
                None => {
                    tx.execute(
                        "INSERT INTO game(key,source,source_id,name,added) VALUES('local:'||lower(hex(randomblob(8))),'local','',?,?)",
                        params![f.name, t],
                    )?;
                    let id = tx.last_insert_rowid();
                    ch.added.push(id);
                    id
                }
            },
        };
        tx.prepare_cached(
            // Only folders no store claims get here, so a game its store has let go of becomes the player's own.
            "UPDATE game SET dir=?1, presence=1, launch=CASE WHEN source='local' THEN launch ELSE '' END, source='local', name=CASE WHEN name_locked THEN name ELSE ?2 END,
             exe=CASE WHEN exe_locked THEN exe ELSE ?3 END, fingerprint=?4, knowledge=coalesce(?5, knowledge),
             steam_appid=CASE WHEN appid_locked THEN steam_appid ELSE coalesce(?6, steam_appid) END WHERE id=?7",
        )?
        .execute(params![text(&f.dir), f.name, f.exe().path.to_string_lossy(), print, f.knowledge, f.steam, id])?;
    }

    // Anything the scan should have seen but didn't.
    let mut stale: Vec<(i64, String, String)> = Vec::new();
    {
        let mut s = tx.prepare("SELECT id, source, dir FROM game WHERE presence<>0")?;
        for row in s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.flatten() {
            stale.push(row);
        }
    }
    for (id, source, dir) in stale {
        let d = Path::new(&dir);
        let here = d.is_dir();
        let listed = if source == "local" {
            here && !seen.searched.iter().any(|s| proc::is_inside(d, s) && !seen.loose.iter().any(|l| detect::same_dir(&l.dir, d)))
        } else {
            seen.store.iter().any(|s| detect::same_dir(&s.dir, d))
        };
        if listed {
            continue;
        }
        // Still on disk but the scan no longer calls it a game: keep what the user can see and start.
        if source == "local" && here && has_program(&tx, id)? {
            continue;
        }
        let drive = d.components().next().map(|c| PathBuf::from(format!("{}\\", c.as_os_str().to_string_lossy())));
        if !here && drive.is_some_and(|x| !x.exists()) {
            tx.execute("UPDATE game SET presence=2 WHERE id=?", [id])?;
        } else {
            tx.execute("UPDATE game SET presence=0 WHERE id=?", [id])?;
            ch.removed.push(id);
        }
    }
    tx.commit()?;
    Ok(ch)
}

fn has_program(c: &rusqlite::Connection, id: i64) -> Result<bool> {
    c.query_row("SELECT dir, exe FROM game WHERE id=?", [id], |r| Ok(Path::new(&r.get::<_, String>(0)?).join(r.get::<_, String>(1)?).is_file()))
}

/// The same game in a new place: its old folder is gone and the program matches.
fn moved_from(c: &rusqlite::Connection, f: &Found, print: &str) -> Result<Option<i64>> {
    let mut s = c.prepare_cached(
        "SELECT id, dir FROM game WHERE source='local' AND ((?1<>'' AND fingerprint=?1) OR (?2 IS NOT NULL AND steam_appid=?2) OR name=?3) ORDER BY fingerprint=?1 DESC, last_played DESC",
    )?;
    let rows = s.query_map(params![print, f.steam, f.name], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let gone = rows.flatten().find(|(_, d)| !Path::new(d).is_dir()).map(|(id, _)| id);
    Ok(gone)
}

/// Fill in "last played" from what Windows remembers, for games we haven't tracked ourselves.
pub fn adopt_windows_history(db: &Db, opened: &[(PathBuf, i64)]) -> Result<usize> {
    let mut n = 0;
    for g in db.games()?.iter().filter(|g| g.last_played == 0 && !g.dir.as_os_str().is_empty()) {
        let last = opened.iter().filter(|(p, _)| proc::is_inside(p, &g.dir) && g.exe_path().is_none_or(|e| detect::same_dir(&e, p))).map(|(_, t)| *t).max();
        if let Some(t) = last {
            db.set(g.id, "last_played", t)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Add one program by hand.
pub fn add_program(db: &mut Db, exe: &Path, kb: &Knowledge) -> std::result::Result<i64, String> {
    if !exe.is_file() || crate::pe::is_windowed(exe).is_none() {
        return Err("That file isn't a Windows program.".into());
    }
    let dir = scan::game_root(exe).ok_or("That program isn't inside a folder.")?;
    if windows::is_unsafe(&dir) {
        return Err(format!("{} is a system or personal folder, so it can't be treated as one game. Move the game into a folder of its own first.", dir.display()));
    }
    let rel = exe.strip_prefix(&dir).map_err(|e| e.to_string())?.to_path_buf();
    let mut f = scan::inspect(&dir, kb).unwrap_or(Found {
        dir: dir.clone(), name: crate::names::tidy(&exe.file_stem().unwrap_or_default().to_string_lossy()), steam: None, knowledge: None, candidates: vec![], looks_like_game: true,
    });
    f.candidates = vec![scan::Candidate { path: rel.clone(), score: 0, size: 0 }];
    let seen = Seen { store: vec![], loose: vec![f], searched: vec![] };
    db.c.execute("DELETE FROM ignored WHERE path=?", [text(&dir)]).map_err(|e| e.to_string())?;
    // Only the new entry matters here, so stale ones are left for a real scan.
    merge_one(db, &seen, kb).map_err(|e| e.to_string()).and_then(|id| {
        db.choose_exe(id, &rel).map_err(|e| e.to_string())?;
        Ok(id)
    })
}

fn merge_one(db: &mut Db, seen: &Seen, kb: &Knowledge) -> Result<i64> {
    merge(db, seen, kb)?;
    db.c.query_row("SELECT id FROM game WHERE dir=? COLLATE NOCASE", [text(&seen.loose[0].dir)], |r| r.get(0))
}

// Files shared with the agent

/// Tell the agent which folders belong to which game.
pub fn write_watch_list(db: &Db) -> std::io::Result<()> {
    let games = db.games().map_err(std::io::Error::other)?;
    let mut out = String::new();
    for g in games.iter().filter(|g| g.installed() && !g.dir.as_os_str().is_empty()) {
        let real = crate::sys::proc::real(&g.dir);
        let real = if crate::detect::same_dir(&real, &g.dir) { String::new() } else { real.to_string_lossy().into_owned() };
        out += &tsv::line(&[&g.key, &g.dir.to_string_lossy(), &g.exe.to_string_lossy(), &g.name, &real]);
        out.push('\n');
    }
    crate::sys::files::write_atomic(&paths::watch_list(), out.as_bytes())
}

/// Read finished sessions the agent left behind. Returns the ones that were new.
pub fn read_journal(db: &Db) -> Result<Vec<i64>> {
    // Move it aside first, so a session the agent adds meanwhile lands in a fresh file.
    let (from, to) = (paths::journal(), paths::journal().with_extension("reading"));
    if !to.exists() && std::fs::rename(&from, &to).is_err() {
        return Ok(vec![]);
    }
    let Ok(t) = std::fs::read_to_string(&to) else { return Ok(vec![]) };
    let mut new = Vec::new();
    for l in t.lines() {
        let f = tsv::parse(l);
        let [key, started, total, active, rest @ ..] = f.as_slice() else { continue };
        let (Ok(started), Ok(total), Ok(active)) = (started.parse(), total.parse(), active.parse()) else { continue };
        let Some(g) = db.game_by_key(key)? else { continue };
        if db.add_session(g.id, started, total, active, rest.first().map(String::as_str).unwrap_or(""))? {
            new.push(db.c.query_row("SELECT id FROM session WHERE game=? AND started=?", [g.id, started], |r| r.get(0))?);
        }
    }
    let _ = std::fs::remove_file(&to);
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{Detected, Source};
    use crate::scan::tests::fake_exe;

    fn rescan(db: &mut Db, root: &Path) -> Changes {
        let kb = Knowledge::none();
        let ignored = db.ignored().unwrap();
        let loose = scan::scan(root, &kb, &|p| ignored.iter().any(|i| detect::same_dir(i, p)), &mut |_| {});
        merge(db, &Seen { store: vec![], loose, searched: vec![root.to_path_buf()] }, &kb).unwrap()
    }

    #[test]
    fn a_game_its_store_let_go_of_becomes_the_players_own() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("Tunic");
        fake_exe(&d.join("Tunic.exe"), 2000);
        std::fs::write(d.join("UnityPlayer.dll"), b"x").unwrap();
        let mut db = Db::memory().unwrap();
        let mut s = Detected::new(Source::Epic, "t1", "Tunic", &d);
        s.launch = Some("com.epicgames.launcher://apps/t1".into());
        merge(&mut db, &Seen { store: vec![s], loose: vec![], searched: vec![] }, &Knowledge::none()).unwrap();
        rescan(&mut db, t.path());
        let g = &db.games().unwrap()[0];
        assert_eq!((g.source, g.launch.as_str(), g.presence), (Source::Local, "", crate::db::Presence::Installed));
        assert!(rescan(&mut db, t.path()).is_empty());
    }

    #[test]
    fn a_game_that_moves_keeps_its_history() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut db = Db::memory().unwrap();
        fake_exe(&a.path().join("Days Lost/DaysLost.exe"), 400);
        let id = rescan(&mut db, a.path()).added[0];
        db.add_session(id, 100, 3600, 3600, "").unwrap();
        db.set(id, "favorite", true).unwrap();
        // Save folders inside the game come along; those elsewhere stay where they are.
        let own = [a.path().join("Days Lost/Saves"), "C:/Elsewhere/Saves".into()].map(|p: PathBuf| p.to_string_lossy().replace('/', "\\"));
        db.set(id, "save_paths", own.join("\n")).unwrap();
        std::fs::rename(a.path().join("Days Lost"), b.path().join("Days Lost (moved)")).unwrap();
        let ch = rescan(&mut db, b.path());
        assert_eq!((ch.moved.as_slice(), ch.added.len()), (&[id][..], 0));
        let g = db.game(id).unwrap().unwrap();
        assert!(g.favorite && g.playtime == 3600 && g.dir.starts_with(b.path()));
        assert_eq!(g.save_paths, [g.dir.join("Saves").to_string_lossy().into_owned(), own[1].clone()]);
        assert_eq!(db.games().unwrap().len(), 1);
    }

    #[test]
    fn deleted_games_leave_the_library_but_not_the_history() {
        let a = tempfile::tempdir().unwrap();
        let mut db = Db::memory().unwrap();
        fake_exe(&a.path().join("Tiny/Tiny.exe"), 40);
        let id = rescan(&mut db, a.path()).added[0];
        db.add_session(id, 1, 50, 50, "").unwrap();
        std::fs::remove_dir_all(a.path().join("Tiny")).unwrap();
        assert_eq!(rescan(&mut db, a.path()).removed, [id]);
        assert_eq!(db.game(id).unwrap().unwrap().presence, Presence::Gone);
        fake_exe(&a.path().join("Tiny/Tiny.exe"), 40);
        assert_eq!(rescan(&mut db, a.path()).added, [id]);
        assert_eq!(db.game(id).unwrap().unwrap().playtime, 50);
    }

    #[test]
    fn an_unplugged_drive_is_not_an_uninstall() {
        let mut db = Db::memory().unwrap();
        let free = ('H'..='Z').find(|l| !Path::new(&format!("{l}:\\")).exists()).unwrap();
        db.c.execute("INSERT INTO game(key,source,source_id,name,dir,added) VALUES('local:x','local','','Far Away',?,1)", [format!("{free}:\\Games\\Far Away")]).unwrap();
        let ch = merge(&mut db, &Seen::default(), &Knowledge::none()).unwrap();
        assert!(ch.removed.is_empty());
        assert_eq!(db.game(1).unwrap().unwrap().presence, Presence::DriveMissing);
    }

    #[test]
    fn corrections_survive_a_rescan() {
        let a = tempfile::tempdir().unwrap();
        let mut db = Db::memory().unwrap();
        fake_exe(&a.path().join("Odd Name/OddName.exe"), 400);
        fake_exe(&a.path().join("Odd Name/other.exe"), 4);
        let id = rescan(&mut db, a.path()).added[0];
        db.rename(id, "Proper Title").unwrap();
        db.choose_exe(id, Path::new("other.exe")).unwrap();
        db.choose_match(id, 77, "Proper Title").unwrap();
        assert!(rescan(&mut db, a.path()).is_empty());
        let g = db.game(id).unwrap().unwrap();
        assert_eq!((g.name.as_str(), g.exe.to_str(), g.steam_appid), ("Proper Title", Some("other.exe"), Some(77)));
        db.forget(id, true).unwrap();
        assert!(rescan(&mut db, a.path()).is_empty());
        assert!(db.games().unwrap().is_empty());
    }

    #[test]
    fn store_playtime_is_not_counted_twice() {
        let mut db = Db::memory().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut d = Detected::new(Source::Steam, "9", "Nine", dir.path());
        d.playtime = Some(1000);
        let seen = |d: &Detected| Seen { store: vec![d.clone()], ..Default::default() };
        let id = merge(&mut db, &seen(&d), &Knowledge::none()).unwrap().added[0];
        db.add_session(id, 5, 600, 600, "").unwrap();
        // Steam counted the same session.
        d.playtime = Some(1600);
        merge(&mut db, &seen(&d), &Knowledge::none()).unwrap();
        assert_eq!(db.game(id).unwrap().unwrap().playtime, 1600);
    }

    #[test]
    fn adding_a_program_by_hand_refuses_personal_folders() {
        let mut db = Db::memory().unwrap();
        let a = tempfile::tempdir().unwrap();
        let e = a.path().join("Solo/bin/solo.exe");
        fake_exe(&e, 20);
        let id = add_program(&mut db, &e, &Knowledge::none()).unwrap();
        assert_eq!(db.game(id).unwrap().unwrap().exe_path().unwrap(), e);
        assert!(add_program(&mut db, Path::new(r"C:\Windows\explorer.exe"), &Knowledge::none()).is_err());
        assert!(add_program(&mut db, Path::new(r"C:\nope.txt"), &Knowledge::none()).is_err());
    }
}
