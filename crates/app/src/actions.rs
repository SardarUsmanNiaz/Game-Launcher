//! Everything a click, key or controller button can mean.

use crate::app::{model, App};
use crate::pad::Button;
use crate::sheets::Kind;
use crate::view::{self, Sort, View};
use crate::*;
use arcglow_core::db::{Presence, Status};
use arcglow_core::detect::{windows as win, Source};
use arcglow_core::sys::{now, paths, proc};
use arcglow_core::{deals, disk, meta, saves};
use slint::platform::Key;
use slint::{ComponentHandle, Model};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

/// One line of a menu: how it looks, and what it does.
struct Line(Choice, &'static str, String);

fn item(label: &str, icon: &str, cmd: &'static str, arg: impl ToString) -> Line {
    Line(Choice { label: label.into(), icon: icon.into(), ..Default::default() }, cmd, arg.to_string())
}
fn check(label: &str, on: bool, cmd: &'static str, arg: impl ToString) -> Line {
    Line(Choice { label: label.into(), on, ..Default::default() }, cmd, arg.to_string())
}
fn head(label: &str) -> Line {
    Line(Choice { label: label.into(), heading: true, ..Default::default() }, "", String::new())
}
fn gap() -> Line {
    Line(Choice::default(), "", String::new())
}
impl Line {
    fn note(mut self, n: impl ToString) -> Self {
        self.0.note = n.to_string().into();
        self
    }
    fn danger(mut self) -> Self {
        self.0.danger = true;
        self
    }
}

/// `"12 340.5 80"` as a game and a place on screen.
fn at(arg: &str) -> (i64, f32, f32) {
    let v: Vec<f64> = arg.split(' ').filter_map(|p| p.parse().ok()).collect();
    match v[..] {
        [id, x, y] => (id as i64, x as f32, y as f32),
        [x, y] => (0, x as f32, y as f32),
        _ => (0, 0.0, 0.0),
    }
}

impl App {
    pub fn act(&mut self, name: &str, arg: &str) {
        let id: i64 = arg.split(' ').next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let on = arg == "1";
        match name {
            // Games
            "play" => self.play(id),
            "open" => {
                self.light(id);
                self.go("game");
            }
            "favorite" => {
                let Some(f) = self.game(id).map(|g| !g.favorite) else { return };
                let _ = self.db.set(id, "favorite", f);
                self.reload_one(id);
            }
            "pick" => self.pick(id.max(0) as usize),
            "rate" => {
                let n: i64 = arg.split(' ').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                let _ = self.db.set(id, "rating", n);
                self.reload_one(id);
            }
            "status" => {
                let n: i64 = arg.split(' ').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                let _ = self.db.set(id, "status", n);
                self.reload_one(id);
            }
            "notes" => {
                if let Some(l) = self.lit {
                    let _ = self.db.set(l, "notes", arg);
                    if let Some(g) = self.games.iter_mut().find(|g| g.id == l) {
                        g.notes = arg.into();
                    }
                }
            }
            "match" => self.ask_match(id),
            "edit" => self.ask_edit(id),
            "folder" => {
                if let Some(d) = self.game(id).map(|g| g.dir.clone()) {
                    self.show_folder(d);
                }
            }
            "collections" => self.ask_collections(id),
            "drop-collection" => {
                let name = self.db.collections().unwrap_or_default().into_iter().find(|c| c.id == id).map(|c| c.name).unwrap_or_default();
                self.open_sheet(Kind::DropCollection(id), sheets::Look { title: format!("Delete the collection {name}?"), text: "Its games stay in your library.".into(), yes: "Delete collection", danger: true, ..Default::default() });
            }
            "boost" => self.ask_boost((!arg.is_empty()).then_some(id)),
            "game-saves" => {
                self.saves_open = Some(id);
                self.go("saves");
            }
            "hide" => {
                let Some(h) = self.game(id).map(|g| !g.hidden) else { return };
                let _ = self.db.set(id, "hidden", h);
                if self.page() == "game" {
                    self.go("library");
                }
                self.reload();
                if h { self.offer("Hidden. Filters, Hidden games shows it.", "Undo", "hide", id) } else { self.toast("Back in your library") }
            }
            "cover" => self.pick_file("Choose a cover", None, &[("Pictures", &["jpg", "jpeg", "png", "webp"])], move |a, p| a.set_cover(id, p)),
            "cover-reset" => {
                meta::clear_custom_cover(id);
                let _ = self.db.set(id, "meta_at", 0);
                self.reload_one(id);
                self.fetch(vec![id]);
            }
            "refetch" => {
                let _ = self.db.set(id, "meta_at", 0);
                self.reload_one(id);
                self.fetch(vec![id]);
            }
            "remove" => self.ask_remove(id),
            "forget" => self.ask_forget(id),
            "compress" => self.ask_compress(id),
            "expand" => self.ask_expand(id),
            "move" => self.ask_move(id, None),
            "random" => self.surprise(),

            // Menus
            "menu-at" => { let (g, x, y) = at(arg); self.game_menu(g, x, y) }
            "status-menu" => { let (g, x, y) = at(arg); self.status_menu(g, x, y) }
            "storage-menu" => { let (g, x, y) = at(arg); self.storage_menu(g, x, y) }
            "filters" => { let (_, x, y) = at(arg); self.filter_menu(x, y) }
            "sorts" => {
                let (_, x, y) = at(arg);
                self.open_menu(Sort::ALL.iter().map(|(s, id, l)| check(l, self.view.sort == *s, "sort", id)).collect(), x, y);
            }
            "menu-close" => self.close_menu(),
            "menu-pick" => {
                let m = self.menu.get(id.max(0) as usize).cloned();
                self.close_menu();
                if let Some((cmd, a)) = m.filter(|m| !m.0.is_empty()) {
                    self.act(&cmd, &a);
                }
            }

            // Shelves and filters
            "chip" => {
                self.view.chip = arg.into();
                self.refresh();
            }
            "sort" => {
                self.view.sort = Sort::parse(arg);
                let _ = self.db.put("sort", arg);
                self.refresh();
            }
            "filter" => {
                let (what, x, y) = {
                    let mut p = arg.rsplitn(3, ' ');
                    let (y, x) = (p.next().unwrap_or("0"), p.next().unwrap_or("0"));
                    (p.next().unwrap_or("").to_string(), x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0))
                };
                match what.split_once(':') {
                    Some(("source", s)) => {
                        if let Some(s) = Source::parse(s) {
                            match self.view.sources.iter().position(|x| *x == s) {
                                Some(i) => { self.view.sources.remove(i); }
                                None => self.view.sources.push(s),
                            }
                        }
                    }
                    Some(("genre", g)) => self.view.genre = if self.view.genre == g { String::new() } else { g.into() },
                    _ => match what.as_str() {
                        "controller" => self.view.controller ^= true,
                        "hidden" => self.view.hidden ^= true,
                        "away" => self.view.away ^= true,
                        _ => self.view = View { chip: self.view.chip.clone(), sort: self.view.sort, ..Default::default() },
                    },
                }
                self.refresh();
                // Stays open, so several can be ticked in one go.
                self.filter_menu(x, y);
            }
            "clear" => {
                self.view = View { chip: "all".into(), sort: self.view.sort, ..Default::default() };
                self.ui.global::<Lib>().set_query("".into());
                self.refresh();
            }

            // Getting around
            "go" => self.go(arg),
            "back" => self.back(),
            "search" => self.search(arg),
            "search-enter" => {
                // The lit game if it's one of the results, else the first result.
                let lit = self.lit.filter(|l| self.shown.iter().any(|i| self.games[*i].id == *l));
                let id = lit.or_else(|| self.shown.first().map(|i| self.games[*i].id));
                match id.filter(|_| self.sheet.is_none() && !self.view.query.trim().is_empty()) {
                    Some(id) => self.play(id),
                    None => self.ui.invoke_unfocus(),
                }
            }
            "search-leave" => {
                self.search("");
                self.ui.invoke_unfocus();
            }
            "search-down" => {
                self.ui.invoke_unfocus();
                self.pick(0);
            }
            "minimize" => self.ui.window().set_minimized(true),
            "maximize" => {
                let w = self.ui.window();
                w.set_maximized(!w.is_maximized());
            }
            "close" => self.quit(),
            "toast" => {
                let t = self.toast_act.take();
                self.hush();
                if let Some((c, a)) = t {
                    self.act(&c, &a);
                }
            }
            "couch" => self.enter_couch(),
            "couch-pick" => self.couch_pick(id),
            "couch-play" => {
                if let Some(i) = self.shown.get(id.max(0) as usize) {
                    let id = self.games[*i].id;
                    self.play(id);
                }
            }

            // Dialogs
            "add" => self.ask_add(),
            "ask-yes" => self.sheet_yes(),
            "ask-no" => self.sheet_no(),
            "ask-other" => self.sheet_other(),
            "ask-field" => self.sheet_field(arg),
            "ask-choice" => self.sheet_choice(arg),
            "ask-flag" => self.sheet_flag(on),
            "ask-star" => self.sheet_star(id),

            // Storage
            "storage-view" => {
                self.storage_view = arg.into();
                self.fill_storage();
            }
            "stop-job" => {
                if let Some(j) = &self.long {
                    j.progress.stop.store(true, Ordering::Relaxed);
                }
            }
            "advise-move" => {
                let (g, to) = arg.split_once(' ').unwrap_or((arg, ""));
                self.ask_move(g.parse().unwrap_or(0), Some(PathBuf::from(to)));
            }

            // Saves
            "saves-open" => {
                self.saves_open = Some(id);
                self.fill_saves();
            }
            "save-now" => self.copy_saves(id, true),
            "saves-place" => self.pick_folder("Choose where this game keeps its saves", move |a, p| {
                if win::is_unsafe(&p) {
                    return a.oops("That folder holds more than saves. Choose the one that belongs to this game.");
                }
                let _ = a.db.set(id, "save_paths", p.to_string_lossy());
                a.reload_one(id);
                a.copy_saves(id, true);
            }),
            "pin-copy" => {
                let _ = self.db.c.execute("UPDATE snapshot SET pinned=1-pinned WHERE id=?", [id]);
                self.fill_saves();
            }
            "drop-copy" => self.ask_drop_copy(id),
            "restore-copy" => self.ask_restore(id),
            "saves-folder" => self.pick_folder("Choose a folder both PCs can see", |a, p| {
                let _ = a.db.put("saves-folder", &p.to_string_lossy());
                app::job(move || sheets::open_db().and_then(|d| saves::share_all(&d).ok()), |a, n| {
                    match n {
                        Some(n) if n > 0 => a.toast(format!("Sharing {n} copies through that folder")),
                        _ => a.toast("New copies will be shared through that folder"),
                    }
                    a.receive_saves();
                });
                a.fill_saves();
                a.fill_settings();
            }),
            "saves-folder-off" => {
                let _ = self.db.put("saves-folder", "");
                self.fill_settings();
                self.toast("Sharing is off. Copies already in the folder stay there.");
            }

            // Recap
            "recap-year" => {
                self.recap_year = id;
                self.fill_recap();
            }
            "card-shape" => {
                self.ui.global::<Recap>().set_tall(arg == "tall");
                self.fill_card();
            }
            "card-copy" => {
                let ok = self.recap_card.as_ref().is_some_and(platform::copy_picture);
                if ok { self.toast("Copied. Paste it anywhere.") } else { self.oops("The picture couldn't be copied") }
            }
            "card-save" => {
                let name = format!("My {} in games.png", self.recap_year);
                self.pick_save("Save your recap card", &name, |a, p| {
                    let r = a.recap_card.as_ref().map(|c| c.save_with_format(&p, image::ImageFormat::Png));
                    if matches!(r, Some(Ok(()))) { a.toast("Saved") } else { a.oops("The picture couldn't be saved there") }
                });
            }

            // Free games
            "offer" => self.browse(arg),
            "wish-open" => self.browse(&format!("https://store.steampowered.com/app/{id}")),
            "wish-add" => self.ask_wish(),
            "wish-remove" => {
                let _ = deals::remove_wish(&self.db, id as u32);
                self.fill_free();
            }

            // Settings
            "section" => {
                self.ui.global::<Setup>().set_section(arg.into());
                self.fill_settings();
            }
            "open-path" => self.show_folder(PathBuf::from(arg)),
            "add-folder" => self.pick_folder("Choose a folder that holds games", |a, p| a.add_folder(p)),
            "add-program" => self.pick_file("Choose the program that starts the game", None, &[("Programs", &["exe"])], |a, p| a.add_program(p)),
            "folder-remove" => {
                let _ = self.db.remove_folder(id);
                self.fill_settings();
                self.start_watching();
                self.toast("Arcglow stopped looking there. Games already found stay in your library.");
            }
            "rescan" => self.rescan(true),
            "shortcuts" => self.import_shortcuts(),
            "unignore" => {
                let _ = self.db.unignore(&PathBuf::from(arg));
                self.fill_settings();
                self.rescan(true);
            }
            "knowledge" => self.update_knowledge(),
            "set-theme" | "set-size" => {
                let _ = self.db.put(&name[4..], arg);
                self.redraw();
                self.fill_settings();
            }
            "set-captions" | "set-calm" => {
                let _ = self.db.put_flag(&name[4..], on);
                self.redraw();
                self.fill_settings();
            }
            "set-render" => {
                let _ = self.db.put("render", arg);
                self.fill_settings();
            }
            "restart" => {
                self.remember();
                let me = std::process::id().to_string();
                match proc::spawn(&std::env::current_exe().unwrap_or_default(), &["--after", &me, "--page", "settings"]) {
                    Ok(_) => self.quit(),
                    Err(e) => self.oops(format!("Couldn't restart: {e}")),
                }
            }
            "set-after" => {
                let _ = self.db.put("after", arg);
                self.fill_settings();
            }
            "catch-hotkey" => {
                self.ui.global::<Setup>().set_catching(true);
                self.ui.invoke_unfocus();
            }
            "clear-hotkey" => {
                let _ = self.db.put("hotkey-key", "0");
                self.fill_settings();
                self.tell_agent();
            }
            "set-tray" => {
                let _ = self.db.put_flag("tray", on);
                self.fill_settings();
                self.tell_agent();
            }
            "set-startup" => {
                if let Err(e) = platform::set_startup(on) {
                    self.oops(format!("Windows didn't allow that: {e}"));
                }
                self.fill_settings();
            }
            "set-auto-saves" | "set-online" => {
                let _ = self.db.put_flag(&name[4..], on);
                self.fill_settings();
                if name == "set-online" && on {
                    self.fetch_missing();
                    self.check_free(false);
                }
            }
            "set-remote" => {
                if on && self.db.setting("remote-key").is_none_or(|k| k.len() < 16) {
                    let _ = self.db.put("remote-key", &random_key());
                }
                let _ = self.db.put_flag("remote", on);
                self.tell_agent();
                self.fill_settings();
            }
            "remote-reset" => {
                let _ = self.db.put("remote-key", &random_key());
                self.tell_agent();
                self.fill_settings();
                self.toast("Every phone has to scan the new code");
            }
            "refresh-all" => {
                let _ = self.db.c.execute("UPDATE game SET meta_at=0", []);
                self.reload();
                self.fetch_missing();
            }

            // First run
            "welcome-folder" => self.welcome_folder(arg),
            "welcome-add" => self.pick_folder("Choose a folder that holds games", |a, p| {
                if win::is_unsafe(&p) {
                    return a.oops("That's a system or personal folder. Choose the folder your games are in.");
                }
                let _ = a.db.add_folder(&p);
                let w = a.ui.global::<Welcome>();
                let mut c: Vec<Choice> = w.get_folders().iter().collect();
                c.push(Choice { id: p.to_string_lossy().as_ref().into(), label: p.to_string_lossy().as_ref().into(), note: "Added by you".into(), on: true, ..Default::default() });
                w.set_folders(model(c));
                a.rescan(false);
            }),
            "welcome-done" => self.welcome_done(),
            _ => debug_assert!(false, "nothing answers {name}"),
        }
    }

    fn show_folder(&mut self, d: PathBuf) {
        if !d.is_dir() {
            return self.oops("That folder isn't there right now");
        }
        if let Err(e) = proc::open(&d.to_string_lossy(), None, None, false) {
            self.oops(e);
        }
    }

    fn browse(&mut self, url: &str) {
        // Offers come from the internet: only ever open a web page, never a program.
        if !url.starts_with("https://") {
            return self.oops("That link doesn't look right");
        }
        if let Err(e) = proc::open(url, None, None, false) {
            self.oops(e);
        }
    }

    // Menus

    fn open_menu(&mut self, lines: Vec<Line>, x: f32, y: f32) {
        let m = self.ui.global::<Menu>();
        self.menu = lines.iter().map(|l| (l.1.to_string(), l.2.clone())).collect();
        m.set_items(model(lines.into_iter().map(|l| l.0).collect()));
        m.set_x(x);
        m.set_y(y);
        m.set_at(-1);
        m.set_open(true);
    }
    pub fn close_menu(&mut self) {
        self.ui.global::<Menu>().set_open(false);
    }

    fn game_menu(&mut self, id: i64, x: f32, y: f32) {
        let Some(g) = self.game(id).cloned() else { return };
        let mut v = vec![];
        if g.presence == Presence::Installed && !self.running.contains(&g.key) {
            v.push(item("Play", "play", "play", id));
        }
        if self.page() != "game" {
            v.push(item("Details", "info", "open", id));
        }
        v.push(gap());
        v.push(item(if g.favorite { "Remove from favorites" } else { "Add to favorites" }, if g.favorite { "heart-fill" } else { "heart" }, "favorite", id));
        v.push(item("Mark as", "check", "status-menu", format!("{id} {x} {y}")).note(if g.status == Status::None { "" } else { g.status.label() }));
        v.push(item("Collections", "tag", "collections", id));
        v.push(gap());
        v.push(item("Boost", "lightning", "boost", id));
        v.push(item("Copy saves now", "disk", "save-now", id));
        v.push(item("How it starts", "pencil", "edit", id));
        v.push(item("Choose a cover", "image", "cover", id));
        v.push(item(if g.steam_appid.is_some() { "Wrong game?" } else { "Find this game" }, "search", "match", id));
        v.push(item("Open folder", "folder", "folder", id));
        v.push(gap());
        v.push(item(if g.hidden { "Show again" } else { "Hide" }, if g.hidden { "eye" } else { "eye-slash" }, "hide", id));
        if g.is_local() {
            v.push(item("Not a game, leave it out", "x", "forget", id));
        }
        if g.presence == Presence::Installed {
            v.push(item(if g.is_local() { "Remove from this PC" } else { "Uninstall" }, "trash", "remove", id).danger().note(if g.size > 0 { disk::human(g.size as u64) } else { String::new() }));
        }
        self.open_menu(v, x, y);
    }

    fn status_menu(&mut self, id: i64, x: f32, y: f32) {
        let Some(g) = self.game(id) else { return };
        let v = Status::ALL.into_iter().map(|s| check(s.label(), g.status == s, "status", format!("{id} {}", s as i64))).collect();
        self.open_menu(v, x, y);
    }

    fn storage_menu(&mut self, id: i64, x: f32, y: f32) {
        let Some(g) = self.game(id).cloned() else { return };
        let mut v = vec![];
        if g.is_local() || g.source == Source::Steam {
            v.push(if g.saved > 0 { item("Undo compression", "archive", "expand", id) } else { item("Compress", "archive", "compress", id) });
        }
        if g.is_local() {
            v.push(item("Move to another drive", "move", "move", id));
        }
        v.push(item("Open folder", "folder", "folder", id));
        v.push(gap());
        v.push(item(if g.is_local() { "Remove from this PC" } else { "Uninstall" }, "trash", "remove", id).danger());
        self.open_menu(v, x, y);
    }

    fn filter_menu(&mut self, x: f32, y: f32) {
        let a = |w: &str| format!("{w} {x} {y}");
        let mut v = vec![];
        if self.view.filters() > 0 {
            v.push(item("Clear filters", "x", "filter", a("none")));
            v.push(gap());
        }
        let s = view::sources(&self.games);
        if s.len() > 1 {
            v.push(head("Store"));
            for (s, n) in s {
                v.push(check(s.label(), self.view.sources.contains(&s), "filter", a(&format!("source:{}", s.id()))).note(n));
            }
        }
        v.push(head("Show only"));
        v.push(check("Plays well with a controller", self.view.controller, "filter", a("controller")));
        v.push(check("Hidden games", self.view.hidden, "filter", a("hidden")).note(self.games.iter().filter(|g| g.hidden).count()));
        if self.games.iter().any(|g| g.presence == Presence::DriveMissing) {
            v.push(check("On a drive that isn't connected", self.view.away, "filter", a("away")));
        }
        let g = view::genres(&self.games);
        if !g.is_empty() {
            v.push(head("Genre"));
            for (g, n) in g.into_iter().take(8) {
                v.push(check(&g, self.view.genre == g, "filter", a(&format!("genre:{g}"))).note(n));
            }
        }
        if let Some(c) = self.view.chip.strip_prefix("c:") {
            v.push(gap());
            v.push(item("Delete this collection", "trash", "drop-collection", c).danger());
        }
        self.open_menu(v, x, y);
    }

    /// Can't decide? Prefers games that haven't had their turn.
    pub fn surprise(&mut self) {
        let t = now();
        let pool: Vec<(usize, u64)> = self.shown.iter().enumerate().filter(|(_, i)| {
            let g = &self.games[**i];
            g.presence == Presence::Installed && self.lit != Some(g.id)
        }).map(|(p, i)| {
            let g = &self.games[*i];
            let rested = ((t - g.last_played.max(g.added)) / (14 * 86400)).clamp(0, 12) as u64;
            (p, 1 + rested + if g.playtime < 7200 { 6 } else { 0 } + if g.status == Status::Backlog { 8 } else { 0 })
        }).collect();
        let total: u64 = pool.iter().map(|p| p.1).sum();
        if total == 0 {
            return;
        }
        let mut n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64 / 100) % total;
        let Some((p, _)) = pool.into_iter().find(|(_, w)| { let hit = n < *w; n = n.saturating_sub(*w); hit }) else { return };
        if self.page() == "couch" { self.couch_pick(p as i64) } else { self.pick(p) }
    }

    // Keys

    pub fn key(&mut self, text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let is = |k: Key| text.chars().next() == Some(char::from(k));
        let letter = |c: char| text.eq_ignore_ascii_case(&c.to_string());
        let page = self.page();
        if self.ui.global::<Setup>().get_catching() {
            if is(Key::Escape) {
                self.ui.global::<Setup>().set_catching(false);
            } else if let Some(k) = platform::hotkey_code(text) {
                let mods = alt as u32 | (ctrl as u32) << 1 | (shift as u32) << 2;
                self.catch(mods, k);
            }
            return true;
        }
        if self.ui.global::<Menu>().get_open() {
            let m = self.ui.global::<Menu>();
            let real: Vec<i32> = (0..self.menu.len() as i32).filter(|i| !self.menu[*i as usize].0.is_empty()).collect();
            let here = real.iter().position(|i| *i == m.get_at());
            match () {
                _ if is(Key::Escape) => self.close_menu(),
                _ if real.is_empty() => {}
                _ if is(Key::DownArrow) => m.set_at(real[here.map_or(0, |h| (h + 1) % real.len())]),
                _ if is(Key::UpArrow) => m.set_at(real[here.map_or(real.len() - 1, |h| (h + real.len() - 1) % real.len())]),
                _ if (is(Key::Return) || text == " ") && m.get_at() >= 0 => { let i = m.get_at().to_string(); self.act("menu-pick", &i) }
                _ => {}
            }
            return true;
        }
        if self.sheet.is_some() {
            match () {
                _ if is(Key::Escape) => self.sheet_no(),
                // Enter never confirms something that destroys.
                _ if is(Key::Return) && !self.ui.global::<Ask>().get_danger() && !self.ui.global::<Ask>().get_yes().is_empty() => self.sheet_yes(),
                _ => return false,
            }
            return true;
        }
        if self.shell().get_leaving() || page == "welcome" {
            return false;
        }
        if page == "couch" {
            let p = self.ui.global::<Couch>().get_picked() as i64;
            match () {
                _ if is(Key::LeftArrow) => self.couch_pick(p - 1),
                _ if is(Key::RightArrow) => self.couch_pick(p + 1),
                _ if is(Key::Home) => self.couch_pick(0),
                _ if is(Key::End) => self.couch_pick(i64::MAX),
                _ if is(Key::DownArrow) || is(Key::Tab) => self.couch_shelf(1),
                _ if is(Key::UpArrow) || is(Key::Backtab) => self.couch_shelf(-1),
                _ if is(Key::Return) || text == " " => self.act("couch-play", &p.to_string()),
                _ if is(Key::Escape) || is(Key::F11) => self.leave_couch(),
                _ if letter('f') => self.favorite_lit(),
                _ if letter('r') => self.surprise(),
                _ => return false,
            }
            return true;
        }
        if ctrl && !alt {
            match () {
                _ if letter('f') => self.ui.invoke_find(),
                _ if text == "," => self.go("settings"),
                _ if letter('r') => { self.go("library"); self.surprise() }
                _ if letter('n') => self.ask_add(),
                _ if letter('d') => self.favorite_lit(),
                _ if letter('m') => self.lit_menu(),
                _ if letter('q') => self.quit(),
                _ if letter('/') || letter('k') => self.ask_keys(),
                _ if matches!(text, "1" | "2" | "3" | "4" | "5") => {
                    let i: usize = text.parse().unwrap_or(1);
                    self.go(["library", "saves", "storage", "recap", "free"][i - 1]);
                }
                _ => return false,
            }
            return true;
        }
        if alt {
            if is(Key::LeftArrow) {
                self.back();
                return true;
            }
            return false;
        }
        match () {
            _ if is(Key::F11) => { self.enter_couch(); return true }
            _ if is(Key::F5) => { self.rescan(true); return true }
            _ if is(Key::F1) => { self.ask_keys(); return true }
            _ if is(Key::Escape) => { self.back(); return true }
            _ => {}
        }
        if page == "game" {
            match () {
                _ if is(Key::Return) => { if let Some(l) = self.lit { self.play(l) } }
                _ if is(Key::Backspace) => self.back(),
                _ => return false,
            }
            return true;
        }
        if page != "library" {
            return false;
        }
        let at = self.lit.and_then(|l| self.shown.iter().position(|i| self.games[*i].id == l));
        let (n, cols) = (self.shown.len(), self.cols);
        let step = |a: &mut Self, f: &dyn Fn(usize) -> usize| {
            if n > 0 {
                a.pick(at.map_or(0, |p| f(p).min(n - 1)));
            }
        };
        match () {
            _ if is(Key::LeftArrow) => step(self, &|p| p.saturating_sub(1)),
            _ if is(Key::RightArrow) => step(self, &|p| p + 1),
            _ if is(Key::UpArrow) => {
                if at.is_some_and(|p| p < cols) { self.ui.invoke_to_top() } else { step(self, &|p| p.saturating_sub(cols)) }
            }
            // From a full row onto a shorter last one: land on its end.
            _ if is(Key::DownArrow) => step(self, &|p| if p + cols < n || p / cols < (n - 1) / cols { p + cols } else { p }),
            _ if is(Key::PageUp) => step(self, &|p| p.saturating_sub(cols * 3)),
            _ if is(Key::PageDown) => step(self, &|p| p + cols * 3),
            _ if is(Key::Home) => step(self, &|_| 0),
            _ if is(Key::End) => step(self, &|_| n - 1),
            _ if is(Key::Return) => { if let Some(l) = self.lit { self.play(l) } }
            _ if text == " " => { if self.lit.is_some() { self.go("game") } }
            _ if is(Key::Menu) || (shift && is(Key::F10)) => self.lit_menu(),
            // Any letter starts a search. The letter itself is typed again once the field is ready for it.
            _ if text.chars().next().is_some_and(|c| c.is_alphanumeric()) => {
                self.ui.invoke_find();
                let (ui, t) = (self.ui.as_weak(), slint::SharedString::from(text));
                slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                    if let Some(ui) = ui.upgrade() {
                        ui.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: t.clone() });
                        ui.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text: t });
                    }
                });
            }
            _ => return false,
        }
        true
    }

    fn favorite_lit(&mut self) {
        if let Some(l) = self.lit {
            self.act("favorite", &l.to_string());
        }
    }

    fn lit_menu(&mut self) {
        let Some(l) = self.lit else { return };
        // Beside the panel's buttons, where the lit game is described.
        let s = self.ui.window().size().to_logical(self.scale());
        self.game_menu(l, 380.0, s.height * 0.34);
        self.ui.global::<Menu>().set_at(0);
    }

    fn catch(&mut self, mods: u32, key: u32) {
        if mods & 3 == 0 && !(0x70..=0x87).contains(&key) {
            return self.toast("Hold Ctrl or Alt as well, so it doesn't get in the way of typing");
        }
        self.ui.global::<Setup>().set_catching(false);
        // The helper may hold the current one, which is fine to keep.
        let now = |k: &str, usual: u32| self.db.setting(k).and_then(|v| v.parse().ok()).unwrap_or(usual);
        let same = (now("hotkey-mods", 3), now("hotkey-key", 0x47)) == (mods, key);
        if !same && !platform::hotkey_free(mods, key) {
            return self.oops(format!("{} is taken by another program", platform::hotkey_text(mods, key)));
        }
        let _ = self.db.put("hotkey-mods", &mods.to_string());
        let _ = self.db.put("hotkey-key", &key.to_string());
        self.fill_settings();
        self.tell_agent();
    }

    pub fn pad(&mut self, b: Button) {
        use Button::*;
        self.shell().set_pad(true);
        let press = |a: &mut Self, k: Key| { a.key(&char::from(k).to_string(), false, false, false); };
        if self.sheet.is_some() || self.ui.global::<Menu>().get_open() {
            match b {
                A => press(self, Key::Return),
                B => press(self, Key::Escape),
                Up => press(self, Key::UpArrow),
                Down => press(self, Key::DownArrow),
                _ => {}
            }
            return;
        }
        let couch = self.page() == "couch";
        match b {
            Up => press(self, Key::UpArrow),
            Down => press(self, Key::DownArrow),
            Left => press(self, Key::LeftArrow),
            Right => press(self, Key::RightArrow),
            A => press(self, Key::Return),
            B => press(self, Key::Escape),
            Y => self.favorite_lit(),
            X => self.surprise(),
            R1 if couch => self.couch_shelf(1),
            L1 if couch => self.couch_shelf(-1),
            Start if !couch => self.enter_couch(),
            _ => {}
        }
    }

    pub fn data_folder(&self) -> String {
        paths::home().to_string_lossy().into_owned()
    }
}

/// 32 letters and digits from Windows' secure generator.
fn random_key() -> String {
    let mut b = [0u8; 32];
    unsafe { windows_sys::Win32::Security::Cryptography::BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), 32, 2) };
    const A: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz23456789x";
    b.iter().map(|b| A[(b & 31) as usize] as char).collect()
}
