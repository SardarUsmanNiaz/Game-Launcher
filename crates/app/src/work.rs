//! Longer work: scanning, fetching, playing, moving, backing up.

use crate::app::{job, post, App, LongJob};
use crate::sheets::open_db;
use crate::*;
use arcglow_core::db::{Game, Presence};
use arcglow_core::knowledge::Knowledge;
use arcglow_core::storage::Progress;
use arcglow_core::sys::{now, paths};
use arcglow_core::{deals, detect, disk, launch, library, meta, net, saves, scan, storage, watch};
use slint::{ComponentHandle, Model};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

type Filters<'a> = &'a [(&'a str, &'a [&'a str])];

impl App {
    // Asking Windows for files

    fn picker(&self, title: &str, dir: Option<PathBuf>) -> rfd::AsyncFileDialog {
        let mut d = rfd::AsyncFileDialog::new().set_title(title).set_parent(&self.ui.window().window_handle());
        if let Some(p) = dir.filter(|p| p.is_dir()) {
            d = d.set_directory(p);
        }
        d
    }
    pub fn pick_file(&self, title: &str, dir: Option<PathBuf>, filters: Filters, then: impl FnOnce(&mut App, PathBuf) + 'static) {
        let mut d = self.picker(title, dir);
        for (n, e) in filters {
            d = d.add_filter(*n, e);
        }
        let _ = slint::spawn_local(async move {
            if let Some(f) = d.pick_file().await {
                let p = f.path().to_path_buf();
                app::with(move |a| then(a, p));
            }
        });
    }
    pub fn pick_folder(&self, title: &str, then: impl FnOnce(&mut App, PathBuf) + 'static) {
        let d = self.picker(title, None);
        let _ = slint::spawn_local(async move {
            if let Some(f) = d.pick_folder().await {
                let p = f.path().to_path_buf();
                app::with(move |a| then(a, p));
            }
        });
    }
    pub fn pick_save(&self, title: &str, name: &str, then: impl FnOnce(&mut App, PathBuf) + 'static) {
        let d = self.picker(title, None).set_file_name(name).add_filter("PNG picture", &["png"]);
        let _ = slint::spawn_local(async move {
            if let Some(f) = d.save_file().await {
                let p = f.path().to_path_buf();
                app::with(move |a| then(a, p));
            }
        });
    }

    // Finding games

    /// Look at the stores and folders again. Quiet unless something changed or the player asked.
    pub fn rescan(&mut self, asked: bool) {
        if self.scanning {
            self.rescan_again = true;
            return;
        }
        self.scanning = true;
        if asked {
            self.busy("Looking for games", -1.0);
        }
        let began = std::time::Instant::now();
        job(
            move || {
                let mut db = open_db()?;
                let kb = Knowledge::open_default();
                let folders: Vec<PathBuf> = db.folders().ok()?.into_iter().filter(|f| f.enabled).map(|f| f.path).collect();
                let seen = library::look(&folders, &db.ignored().ok()?, &kb, &mut |_| {});
                let ch = library::merge(&mut db, &seen, &kb).ok()?;
                let _ = library::adopt_windows_history(&db, &detect::windows::last_opened());
                Some(ch)
            },
            move |a, r| {
                a.scanning = false;
                a.busy("", -1.0);
                if crate::timing::on() {
                    crate::timing::took("looking through every folder again", began.elapsed().as_secs_f64() * 1000.0);
                    a.time_search();
                }
                let Some(ch) = r else { return a.oops("The library couldn't be read. Is another copy of Arcglow using it?") };
                if !ch.is_empty() {
                    a.reload();
                    a.tell_agent();
                    let name = |id: &i64| a.game(*id).map(|g| g.name.clone()).unwrap_or_default();
                    match (ch.added.as_slice(), ch.moved.as_slice()) {
                        ([one], _) => { let n = name(one); a.offer(format!("{n} is in your library"), "Show", "open", one) }
                        ([], [one]) => { let n = name(one); a.toast(format!("{n} moved, and kept its history")) }
                        ([], _) if asked => a.toast("Your library is up to date"),
                        ([], _) => {}
                        (many, _) => a.toast(format!("{} new games in your library", many.len())),
                    }
                } else if asked {
                    a.toast("No new games found");
                }
                a.fetch_missing();
                a.measure();
                if std::mem::take(&mut a.rescan_again) {
                    a.rescan(false);
                }
            },
        );
    }

    pub fn start_watching(&mut self) {
        let f: Vec<PathBuf> = self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).filter(|p| p.is_dir()).collect();
        self.watch = None;
        job(move || watch::start(&f, || post(|a| a.rescan(false))), |a, w| a.watch = w);
    }

    pub fn add_folder(&mut self, p: PathBuf) {
        if detect::windows::is_unsafe(&p) && p.parent().is_some() {
            return self.oops(format!("{} is a system or personal folder. Choose the folder your games are in.", p.display()));
        }
        if p.parent().is_none() {
            return self.oops("Choose a folder on that drive, not the whole drive.");
        }
        let _ = self.db.add_folder(&p);
        self.fill_settings();
        self.start_watching();
        self.rescan(true);
    }

    pub fn add_program(&mut self, p: PathBuf) {
        job(
            move || {
                let mut db = open_db().ok_or("The library couldn't be opened.")?;
                library::add_program(&mut db, &p, &Knowledge::open_default())
            },
            |a, r| match r {
                Ok(id) => {
                    a.reload();
                    a.tell_agent();
                    a.go("library");
                    a.light(id);
                    let n = a.game(id).map(|g| g.name.clone()).unwrap_or_default();
                    a.offer(format!("{n} is in your library"), "Wrong game?", "match", id);
                    a.fetch_missing();
                    a.measure();
                }
                Err(e) => a.oops(e),
            },
        );
    }

    pub fn import_shortcuts(&mut self) {
        job(
            || {
                let mut db = open_db()?;
                let kb = Knowledge::open_default();
                let known: Vec<PathBuf> = db.games().ok()?.into_iter().filter(|g| g.presence == Presence::Installed).map(|g| g.dir).collect();
                let all = detect::steam::root().map(|r| detect::steam::shortcuts(&r)).unwrap_or_default();
                let fresh: Vec<_> = all.iter().filter(|s| !known.iter().any(|k| arcglow_core::sys::proc::is_inside(&s.exe, k))).collect();
                let mut n = 0;
                for s in &fresh {
                    if let Ok(id) = library::add_program(&mut db, &s.exe, &kb) {
                        let _ = db.rename(id, &s.name);
                        let _ = db.set(id, "args", &s.args);
                        n += 1;
                    }
                }
                Some((all.len(), n))
            },
            |a, r| match r {
                Some((0, _)) => a.toast("Steam has no shortcuts of your own to bring over"),
                Some((_, 0)) => a.toast("Those are all in your library already"),
                Some((_, n)) => {
                    a.reload();
                    a.tell_agent();
                    a.toast(if n == 1 { "Added 1 game from Steam".into() } else { format!("Added {n} games from Steam") });
                    a.fetch_missing();
                }
                None => a.oops("Steam's shortcuts couldn't be read"),
            },
        );
    }

    /// Something was dropped on the window.
    pub fn dropped(&mut self, p: PathBuf) {
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            _ if p.is_dir() => {
                // One game, or a folder full of them?
                let one = scan::inspect(&p, &Knowledge::open_default()).filter(|f| f.looks_like_game);
                match one {
                    Some(f) => self.add_program(f.dir.join(&f.exe().path)),
                    None => self.add_folder(p),
                }
            }
            "exe" => self.add_program(p),
            "jpg" | "jpeg" | "png" | "webp" => match self.lit {
                Some(id) => self.set_cover(id, p),
                None => self.oops("Select a game first, then drop its cover"),
            },
            "lnk" | "url" => self.oops("Drop the game's program or folder rather than a shortcut"),
            _ => self.oops("Drop a game's folder or program, or a picture to use as a cover"),
        }
    }

    pub fn set_cover(&mut self, id: i64, p: PathBuf) {
        let Some(g) = self.game(id).cloned() else { return };
        job(
            move || {
                let b = std::fs::read(&p).map_err(|e| e.to_string())?;
                meta::set_cover(&open_db().ok_or("The library couldn't be opened.")?, &g, &b)
            },
            move |a, r| match r {
                Ok(()) => { a.reload_one(id); a.offer("New cover in place", "Undo", "cover-reset", id) }
                Err(e) => a.oops(e),
            },
        );
    }

    // Descriptions and covers

    pub fn fetch_missing(&mut self) {
        if !self.db.flag("online", true) {
            return;
        }
        let t = now();
        // A game that isn't listed is asked about again after a month, not at every start.
        let ids = self.games.iter().filter(|g| t - g.meta_at > if g.steam_appid.is_some() { 90 } else { 30 } * 86400).map(|g| g.id).collect();
        self.fetch(ids);
    }

    pub fn fetch(&mut self, ids: Vec<i64>) {
        if self.fetching > 0 || ids.is_empty() {
            return;
        }
        if !self.db.flag("online", true) {
            return self.oops("Looking up games online is turned off in Settings");
        }
        let games: Vec<Game> = ids.iter().filter_map(|i| self.game(*i).cloned()).collect();
        self.fetching = games.len();
        let total = games.len();
        self.busy("Getting covers and descriptions", 0.0);
        std::thread::spawn(move || {
            let (done, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
            meta::refresh_many(games, &|id, r| {
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if r.is_err() {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
                let e = r.err();
                post(move |a| {
                    a.busy("Getting covers and descriptions", n as f32 / total as f32);
                    a.reload_one(id);
                    if a.page() == "welcome" {
                        a.hang(id);
                    }
                    if let Some(e) = e.filter(|_| total == 1) {
                        a.oops(format!("Couldn't look it up: {e}"));
                    }
                });
            });
            let failed = failed.into_inner();
            post(move |a| {
                a.fetching = 0;
                a.busy("", -1.0);
                if a.page() == "welcome" {
                    // The last posters are still being made.
                    slint::Timer::single_shot(Duration::from_millis(400), || app::with(|a| a.fill_wall()));
                }
                if failed == total && total > 1 {
                    a.toast("No connection, so covers and descriptions will come later");
                }
                a.tell_agent();
            });
        });
    }

    /// Fill in sizes, one game at a time and without hurry.
    pub fn measure(&mut self) {
        let t = now();
        std::thread::spawn(move || {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
            static ONE: AtomicBool = AtomicBool::new(false);
            if ONE.swap(true, Ordering::SeqCst) {
                return;
            }
            // Windows gives such a thread only the disk time nobody else wants.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            if let Some(db) = open_db() {
                let old: Vec<(i64, String)> = db.c.prepare("SELECT id, dir FROM game WHERE presence=1 AND dir<>'' AND size_at<?").and_then(|mut s| {
                    s.query_map([t - 7 * 86400], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
                }).unwrap_or_default();
                let mut any = false;
                for (id, dir) in old {
                    if let Ok(s) = storage::real_size(Path::new(&dir)) {
                        let _ = db.c.execute("UPDATE game SET size=?, saved=?, size_at=? WHERE id=?", rusqlite::params![s.1 as i64, (s.0 - s.1) as i64, t, id]);
                        any = true;
                    }
                }
                if any {
                    post(|a| {
                        a.reload();
                        if a.page() == "storage" {
                            a.fill_storage();
                        }
                    });
                }
            }
            ONE.store(false, Ordering::SeqCst);
        });
    }

    // Playing

    pub fn play(&mut self, id: i64) {
        let Some(g) = self.game(id).cloned() else { return };
        if self.running.contains(&g.key) {
            return self.toast(format!("{} is already running", g.name));
        }
        if self.shell().get_leaving() {
            return;
        }
        if let Err(e) = launch::target(&g) {
            return self.offer(e, "Fix", "edit", id);
        }
        self.light(id);
        let after = self.db.setting("after").unwrap_or_else(|| "close".into());
        let close = after == "close";
        self.shell().set_leaving_name(g.name.as_str().into());
        self.shell().set_leaving(true);
        self.remember();
        let t = std::time::Instant::now();
        job(
            move || {
                let db = open_db().ok_or("The library couldn't be opened.")?;
                launch::play(&db, &g, close)
            },
            move |a, r| {
                if let Err(e) = r {
                    a.shell().set_leaving(false);
                    return a.oops(e);
                }
                // Let the lights finish going down.
                let wait = Duration::from_millis(900).saturating_sub(t.elapsed());
                slint::Timer::single_shot(wait, move || app::with(move |a| match after.as_str() {
                    "close" => a.quit(),
                    m => {
                        a.shell().set_leaving(false);
                        // The helper says so too, as soon as it sees the game.
                        a.reload();
                        if m == "minimize" {
                            a.ui.window().set_minimized(true);
                        }
                    }
                }));
            },
        );
    }

    /// Read what the helper recorded, and copy the saves of whatever was played.
    pub fn collect_sessions(&mut self) -> Vec<i64> {
        let new = library::read_journal(&self.db).unwrap_or_default();
        if new.is_empty() {
            return new;
        }
        let mut games: Vec<i64> = new.iter().filter_map(|s| self.db.c.query_row("SELECT game FROM session WHERE id=?", [s], |r| r.get(0)).ok()).collect();
        games.sort_unstable();
        games.dedup();
        if self.db.flag("auto-saves", true) {
            for g in games {
                self.copy_saves(g, false);
            }
        }
        new
    }

    /// The app came back, or was told something changed.
    pub fn refresh_after_play(&mut self) {
        self.collect_sessions();
        self.reload();
        self.tell_agent();
    }

    // Saves

    pub fn copy_saves(&mut self, id: i64, asked: bool) {
        let Some(g) = self.db.game(id).ok().flatten() else { return };
        job(
            move || {
                let db = open_db().ok_or("The library couldn't be opened.")?;
                let kb = Knowledge::open_default();
                if saves::locations(&g, &kb).is_empty() {
                    return Ok(None);
                }
                saves::snapshot(&db, &g, &kb, if asked { "Copied by you" } else { "" }, asked).map(|s| Some(s.map(|s| s.files)))
            },
            move |a, r| {
                let text = match &r {
                    Ok(None) => "Arcglow doesn't know where this game keeps its saves".to_string(),
                    Ok(Some(None)) => "Nothing changed since the last copy".into(),
                    Ok(Some(Some(1))) => "Copied 1 file".into(),
                    Ok(Some(Some(n))) => format!("Copied {n} files"),
                    Err(e) => e.clone(),
                };
                if let (Some(sheets::Sheet { kind: sheets::Kind::Receipt { game, .. }, .. }), Ok(Some(_))) = (&a.sheet, &r) {
                    if *game == id {
                        a.show_save_result(&text);
                    }
                }
                if asked {
                    match &r {
                        Ok(None) => a.offer(text, "Choose folder", "saves-place", id),
                        Err(_) => a.oops(text),
                        _ => a.toast(text),
                    }
                }
                match a.page().as_str() {
                    "saves" => a.fill_saves(),
                    "game" => a.lit_words(),
                    _ => {}
                }
            },
        );
    }

    pub fn restore_copy(&mut self, copy: i64) {
        job(
            move || {
                let db = open_db().ok_or("The library couldn't be opened.")?;
                let s = saves::get(&db, copy).ok().flatten().ok_or("That copy is gone.")?;
                let g = db.game(s.game).ok().flatten().ok_or("That game is gone.")?;
                saves::restore(&db, &g, &Knowledge::open_default(), &s).map(|_| s)
            },
            |a, r| {
                match r {
                    Ok(s) => a.toast(format!("Your saves are back to {}", sheets::when(s.taken))),
                    Err(e) => a.oops(e),
                }
                if a.page() == "saves" {
                    a.fill_saves();
                }
            },
        );
    }

    pub fn receive_saves(&mut self) {
        if saves::shared_folder(&self.db).is_none() {
            return;
        }
        job(|| open_db().map(|d| saves::receive(&d)).unwrap_or_default(), |a, v| {
            if let Some((g, s)) = v.first() {
                if a.sheet.is_none() {
                    a.ask_newer(*g, s.id);
                }
            }
        });
    }

    // Storage

    pub fn begin(&mut self, label: String) -> Option<Arc<Progress>> {
        if let Some(j) = &self.long {
            let l = j.label.clone();
            self.oops(format!("{l} is still running. Wait for it or stop it first."));
            return None;
        }
        let progress = Arc::new(Progress::default());
        let clock = slint::Timer::default();
        clock.start(slint::TimerMode::Repeated, Duration::from_millis(250), || app::with(|a| a.show_progress()));
        self.long = Some(LongJob { label, progress: progress.clone(), _clock: clock });
        self.show_progress();
        Some(progress)
    }
    fn show_progress(&self) {
        let (label, share) = self.long.as_ref().map_or((String::new(), -1.0), |j| (j.label.clone(), j.progress.fraction()));
        let s = self.ui.global::<Store>();
        s.set_job(label.as_str().into());
        s.set_job_share(share);
        self.busy(if self.page() == "storage" { "" } else { &label }, share);
    }
    fn finish(&mut self, id: i64) {
        self.long = None;
        self.show_progress();
        let _ = self.db.set(id, "size_at", 0);
        self.reload();
        self.tell_agent();
        self.measure();
        if self.page() == "storage" {
            self.fill_storage();
        }
    }

    pub fn pack_game(&mut self, id: i64, pack: bool) {
        let Some(g) = self.game(id).cloned() else { return };
        let Some(p) = self.begin(format!("{} {}", if pack { "Compressing" } else { "Unpacking" }, g.name)) else { return };
        let name = g.name.clone();
        job(
            move || {
                let r = if pack { storage::compress(&g, &p) } else { storage::expand(&g, &p).map(|_| 0) };
                (r, p.stop.load(Ordering::Relaxed))
            },
            move |a, (r, stopped)| {
                a.finish(id);
                match r {
                    Ok(n) if pack => a.toast(if stopped { format!("Stopped. {} saved so far.", disk::human(n)) } else { format!("{name} takes {} less room", disk::human(n)) }),
                    Ok(_) => a.toast(format!("{name} is back to its full size")),
                    Err(e) => a.oops(e),
                }
            },
        );
    }

    pub fn move_game(&mut self, id: i64, to: PathBuf) {
        let Some(g) = self.game(id).cloned() else { return };
        let folders: Vec<PathBuf> = self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).collect();
        let all = self.games.clone();
        let Some(p) = self.begin(format!("Moving {}", g.name)) else { return };
        // Watching would see half a game appear and try to add it.
        self.watch = None;
        let name = g.name.clone();
        job(
            move || {
                let db = open_db().ok_or("The library couldn't be opened.")?;
                let r = storage::move_to(&db, &g, &all, &folders, &to, &p);
                if r.is_ok() && !folders.iter().any(|f| detect::same_dir(f, &to) || arcglow_core::sys::proc::is_inside(&to, f)) {
                    let _ = db.add_folder(&to);
                }
                r
            },
            move |a, r| {
                a.finish(id);
                a.start_watching();
                match r {
                    Ok(t) => a.toast(format!("{name} now lives in {}", t.display())),
                    Err(e) => a.oops(e),
                }
            },
        );
    }

    pub fn remove_game(&mut self, g: Game, forever: bool) {
        let folders: Vec<PathBuf> = self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).collect();
        let all = self.games.clone();
        self.busy(&format!("Removing {}", g.name), -1.0);
        let (id, name) = (g.id, g.name.clone());
        job(
            move || {
                // Checked again: things may have changed while the question was on screen.
                let dir = disk::check_removable(&g, &all, &folders)?;
                if let Some(db) = open_db() {
                    // Some games keep their saves inside their own folder.
                    let _ = saves::snapshot(&db, &g, &Knowledge::open_default(), "Before removing", true);
                }
                if forever { disk::delete_forever(&dir) } else { disk::recycle(&dir) }
            },
            move |a, r| {
                a.busy("", -1.0);
                match r {
                    Ok(()) => {
                        let _ = a.db.set(id, "presence", 0);
                        if a.page() == "game" {
                            a.go("library");
                        }
                        a.reload();
                        if a.shown.is_empty() && !a.view.query.is_empty() {
                            a.search("");
                        }
                        a.tell_agent();
                        a.toast(if forever { format!("{name} is deleted") } else { format!("{name} is in the Recycle Bin") });
                        if a.page() == "storage" {
                            a.fill_storage();
                        }
                    }
                    Err(e) => a.oops(e),
                }
            },
        );
    }

    // Free games and prices

    pub fn check_free(&mut self, force: bool) {
        if !self.db.flag("online", true) || (!force && now() - deals::cached().1 < 6 * 3600) {
            return;
        }
        self.ui.global::<Free>().set_loading(true);
        job(deals::fetch_free, |a, r| {
            a.ui.global::<Free>().set_loading(false);
            if a.page() == "free" {
                if let (Err(e), true) = (&r, deals::cached().0.is_empty()) {
                    a.ui.global::<Free>().set_note(format!("The list couldn't be loaded: {e}.").into());
                    return;
                }
                a.fill_free();
            }
        });
    }

    pub fn check_wishes(&mut self) {
        if !self.db.flag("online", true) {
            return;
        }
        job(|| open_db().map(|d| deals::check_wishes(&d)), |a, r| {
            if a.page() == "free" {
                a.fill_free();
            }
            if let Some(Ok(c)) = r {
                match c.as_slice() {
                    [] => {}
                    [one] => a.offer(format!("{one} from your wishlist is on sale"), "Show", "go", "free"),
                    m => a.offer(format!("{} games from your wishlist are on sale", m.len()), "Show", "go", "free"),
                }
            }
        });
    }

    pub fn update_knowledge(&mut self) {
        self.busy("Updating game knowledge", -1.0);
        job(
            || {
                let b = net::bytes(arcglow_core::knowledge::MANIFEST_URL, 80 << 20)?;
                let tmp = paths::knowledge_db().with_extension("new");
                let n = arcglow_core::knowledge::build(std::io::Cursor::new(b), &tmp).map_err(|e| e.to_string())?;
                if n < 10_000 {
                    let _ = std::fs::remove_file(&tmp);
                    return Err("the download was incomplete".to_string());
                }
                std::fs::rename(&tmp, paths::knowledge_db()).map_err(|e| e.to_string())?;
                Ok(n)
            },
            |a, r| {
                a.busy("", -1.0);
                match r {
                    Ok(n) => {
                        let _ = a.db.put("knowledge-at", &now().to_string());
                        a.fill_settings();
                        a.toast(format!("Arcglow now knows {n} games"));
                        a.rescan(false);
                    }
                    Err(e) => a.oops(format!("Couldn't update: {e}")),
                }
            },
        );
    }

    // First run

    pub fn welcome(&mut self) {
        self.shell().set_page("welcome".into());
        let w = self.ui.global::<Welcome>();
        w.set_stage("look".into());
        w.set_note("Looking through your stores and drives".into());
        std::thread::spawn(|| {
            let kb = Knowledge::open_default();
            let stores = detect::all_stores();
            let n = stores.len();
            post(move |a| a.ui.global::<Welcome>().set_found(n as i32));
            let dirs: Vec<PathBuf> = stores.iter().map(|s| s.dir.clone()).collect();
            let claimed = |p: &Path| dirs.iter().any(|d| detect::same_dir(d, p) || arcglow_core::sys::proc::is_inside(p, d));
            let folders = detect::windows::suggest_folders(&claimed, &kb);
            let mut found: Vec<(PathBuf, usize)> = Vec::new();
            let mut total = n;
            let Some(mut db) = open_db() else { return };
            for f in folders {
                let text = format!("Looking in {}", f.display());
                post(move |a| a.ui.global::<Welcome>().set_note(text.into()));
                let seen = scan::scan(&f, &kb, &|p| claimed(p), &mut |_| {});
                if !seen.is_empty() {
                    total += seen.len();
                    let _ = db.add_folder(&f);
                    found.push((f, seen.len()));
                    post(move |a| a.ui.global::<Welcome>().set_found(total as i32));
                }
            }
            let folders: Vec<PathBuf> = found.iter().map(|f| f.0.clone()).collect();
            let seen = library::look(&folders, &[], &kb, &mut |_| {});
            let _ = library::merge(&mut db, &seen, &kb);
            let _ = library::adopt_windows_history(&db, &detect::windows::last_opened());
            post(move |a| {
                a.reload();
                let n = a.games.len();
                let w = a.ui.global::<Welcome>();
                w.set_found(n as i32);
                w.set_note(if n == 0 { "Nothing turned up by itself. Add the folder your games are in, or install something from a store and Arcglow will notice." }
                    else if found.is_empty() { "New games from your stores appear by themselves. Do you keep games in a folder of their own too? Add it." }
                    else { "Arcglow will keep an eye on these folders. Turn off any that aren't for games." }.into());
                w.set_folders(app::model(found.into_iter().map(|(p, n)| Choice {
                    id: p.to_string_lossy().as_ref().into(), label: p.to_string_lossy().as_ref().into(), note: if n == 1 { "1 game".into() } else { format!("{n} games").into() }, on: true, ..Default::default()
                }).collect()));
                // Covers go up as they arrive, so the pause is worth watching.
                a.fetch_missing();
                // Those already here from an earlier start go up straight away.
                for id in a.games.iter().filter(|g| g.art > 0).map(|g| g.id).collect::<Vec<_>>() {
                    a.hang(id);
                }
                if a.fetching == 0 {
                    slint::Timer::single_shot(Duration::from_millis(700), || app::with(|a| a.fill_wall()));
                }
                slint::Timer::single_shot(Duration::from_millis(1200), || app::with(|a| a.ui.global::<Welcome>().set_stage("choose".into())));
            });
        });
    }

    pub fn welcome_folder(&mut self, id: &str) {
        let w = self.ui.global::<Welcome>();
        let c: Vec<Choice> = w.get_folders().iter().map(|c| Choice { on: if c.id == id { !c.on } else { c.on }, ..c }).collect();
        w.set_folders(app::model(c));
    }

    pub fn welcome_done(&mut self) {
        let off: Vec<PathBuf> = self.ui.global::<Welcome>().get_folders().iter().filter(|c| !c.on).map(|c| PathBuf::from(c.id.as_str())).collect();
        for f in self.db.folders().unwrap_or_default().into_iter().filter(|f| off.iter().any(|o| detect::same_dir(o, &f.path))) {
            let _ = self.db.remove_folder(f.id);
            for g in self.games.iter().filter(|g| g.is_local() && arcglow_core::sys::proc::is_inside(&g.dir, &f.path)) {
                let _ = self.db.forget(g.id, false);
            }
        }
        let _ = self.db.put_flag("welcomed", true);
        self.reload();
        self.shell().set_page("library".into());
        if let Some(id) = self.best_to_light() {
            self.light(id);
        }
        self.want_hero();
        self.refresh();
        self.clear_wall();
        self.start_watching();
        self.tell_agent();
        self.measure();
        self.ui.invoke_unfocus();
    }
}
