//! Dialogs. Each one is a description of what to show plus what its buttons mean.

use crate::app::{job, model, App};
use crate::*;
use marquee_core::db::Db;
use marquee_core::detect::windows as win;
use marquee_core::launch::{self, BoostChoice};
use marquee_core::sys::{boost, now};
use marquee_core::{disk, knowledge::Knowledge, meta, scan, storage, time};
use slint::{ComponentHandle, Image, SharedString};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum Kind {
    Add,
    Edit(i64),
    Match(i64),
    Wish,
    Remove { game: i64, forever: bool, uninstaller: bool },
    Forget(i64),
    Boost(Option<i64>, BoostChoice, bool),
    Collections(i64),
    DropCollection(i64),
    Receipt { game: i64, session: i64, stars: i64 },
    Move { game: i64, root: PathBuf },
    Compress(i64),
    Expand(i64),
    Restore(i64),
    DropCopy(i64),
    NewerSaves(i64),
    Keys,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub kind: Kind,
    /// What the player picked in the list, where only one can be picked.
    pub choice: String,
    pub flag: bool,
}

/// Everything a dialog can show. Whatever is left empty isn't there.
#[derive(Default)]
pub struct Look {
    pub title: String,
    pub text: String,
    pub facts: Vec<(String, String, bool)>,
    pub choices: Vec<Choice>,
    pub choices_label: &'static str,
    pub fields: Vec<(&'static str, &'static str, String)>,
    pub flag: Option<(&'static str, bool)>,
    pub yes: &'static str,
    pub no: Option<&'static str>,
    pub other: &'static str,
    pub danger: bool,
    pub art: Option<Image>,
    pub big: String,
    pub big_note: String,
    pub stars: Option<i64>,
}

fn choice(id: impl Into<SharedString>, label: impl Into<SharedString>, note: impl Into<SharedString>, icon: &str, on: bool) -> Choice {
    Choice { id: id.into(), label: label.into(), note: note.into(), icon: icon.into(), on, ..Default::default() }
}
fn heading(label: &str) -> Choice {
    Choice { label: label.into(), heading: true, ..Default::default() }
}
fn fact(a: &str, b: impl Into<String>) -> (String, String, bool) {
    (a.into(), b.into(), false)
}

impl App {
    pub fn open_sheet(&mut self, kind: Kind, l: Look) {
        self.close_menu();
        let a = self.ui.global::<Ask>();
        a.set_title(l.title.into());
        a.set_text(l.text.into());
        a.set_facts(model(l.facts.into_iter().map(|(n, v, w)| Row { name: n.into(), value: v.into(), warn: w, ..Default::default() }).collect()));
        a.set_choices_label(l.choices_label.into());
        let mut f = l.fields.into_iter();
        let mut next = || f.next().unwrap_or(("", "", String::new()));
        let (x, y, z) = (next(), next(), next());
        a.set_label(x.0.into()); a.set_hint(x.1.into()); a.set_field(x.2.into());
        a.set_label2(y.0.into()); a.set_hint2(y.1.into()); a.set_field2(y.2.into());
        a.set_label3(z.0.into()); a.set_hint3(z.1.into()); a.set_field3(z.2.into());
        a.set_flag_label(l.flag.map_or("", |f| f.0).into());
        a.set_flag(l.flag.is_some_and(|f| f.1));
        a.set_yes(l.yes.into());
        a.set_no(l.no.unwrap_or("Cancel").into());
        a.set_other(l.other.into());
        a.set_danger(l.danger);
        a.set_busy(false);
        a.set_art(l.art.unwrap_or_default());
        a.set_big(l.big.into());
        a.set_big_note(l.big_note.into());
        a.set_rate(l.stars.is_some());
        a.set_stars(l.stars.unwrap_or(0) as i32);
        let picked = l.choices.iter().find(|c| c.on).map(|c| c.id.to_string()).unwrap_or_default();
        self.sheet = Some(Sheet { kind, choice: picked, flag: l.flag.is_some_and(|f| f.1) });
        self.set_choices(l.choices);
        // The question takes the keyboard. If it has a field, that asks for it as soon as it appears.
        self.ui.invoke_unfocus();
        self.ui.global::<crate::Look>().set_modal(true);
        a.set_kind("open".into());
    }

    pub fn set_choices(&self, c: Vec<Choice>) {
        let h: i32 = c.iter().map(|c| if c.heading { 34 } else { 54 }).sum();
        self.ui.set_list_full(h as f32);
        self.ui.global::<Ask>().set_choices(model(c));
    }

    pub fn close_sheet(&mut self) {
        self.sheet = None;
        self.ui.global::<crate::Look>().set_modal(false);
        let a = self.ui.global::<Ask>();
        a.set_kind("".into());
        a.set_art(Image::default());
        self.ui.invoke_unfocus();
    }

    // Opening them

    pub fn ask_add(&mut self) {
        self.open_sheet(Kind::Add, Look {
            title: "Add games".into(),
            text: "Store games show up by themselves. For everything else, point Marquee at it once.".into(),
            choices: vec![
                choice("folder", "A folder with games in it", "Everything inside is found now, and new games later", "folder-plus", false),
                choice("program", "One game", "Choose the program that starts it", "plus", false),
                choice("shortcuts", "Games I added to Steam myself", "Brings over your non-Steam shortcuts", "store", false),
            ],
            no: Some("Close"), ..Default::default()
        });
    }

    pub fn ask_edit(&mut self, id: i64) {
        let Some(g) = self.game(id).cloned() else { return };
        let mut choices = vec![];
        if g.is_local() {
            let found = scan::inspect(&g.dir, &Knowledge::open_default()).map(|f| f.candidates).unwrap_or_default();
            let mut paths: Vec<PathBuf> = found.into_iter().map(|c| c.path).take(8).collect();
            if !g.exe.as_os_str().is_empty() && !paths.contains(&g.exe) {
                paths.insert(0, g.exe.clone());
            }
            for p in paths {
                let s = p.to_string_lossy().to_string();
                choices.push(choice(s.as_str(), p.file_name().unwrap_or_default().to_string_lossy().as_ref(), if p.components().count() > 1 { s.as_str() } else { "" }, "", p == g.exe));
            }
            choices.push(choice("browse", "Another program", "", "folder", false));
        }
        let mut fields = vec![("Name", "", g.name.clone())];
        if g.is_local() || g.launch.starts_with("steam:") {
            fields.push(("Launch options", "Such as -windowed", g.args.clone()));
        }
        if g.is_local() {
            fields.push(("Start in", "The program's own folder", g.cwd.clone()));
        }
        self.open_sheet(Kind::Edit(id), Look {
            title: "How it starts".into(), choices_label: if choices.is_empty() { "" } else { "Program" }, choices, fields,
            text: if g.is_local() { String::new() } else { format!("{} starts this game, so its updates and online features keep working.", g.source.label()) },
            flag: g.is_local().then_some(("Run as administrator", g.admin)), yes: "Save", ..Default::default()
        });
    }

    pub fn ask_match(&mut self, id: i64) {
        let Some(g) = self.game(id) else { return };
        let name = g.name.clone();
        self.open_sheet(Kind::Match(id), Look {
            title: "Which game is this?".into(), text: "The right match brings the description, covers and save locations with it.".into(),
            fields: vec![("Search", "Name of the game", name.clone())], choices_label: "Results", ..Default::default()
        });
        self.search_store(name);
    }

    pub fn ask_wish(&mut self) {
        self.open_sheet(Kind::Wish, Look {
            title: "Add to your wishlist".into(), fields: vec![("Search", "Name of the game", String::new())], choices_label: "Results", no: Some("Done"), ..Default::default()
        });
    }

    /// Look a name up as it's typed, once the typing pauses.
    pub fn search_store(&mut self, q: String) {
        let kind = |a: &App| matches!(a.sheet.as_ref().map(|s| &s.kind), Some(Kind::Match(_) | Kind::Wish));
        if !self.db.flag("online", true) {
            self.set_choices(vec![heading("Looking up games online is turned off in Settings")]);
            return;
        }
        if q.trim().len() < 2 {
            self.set_choices(vec![]);
            return;
        }
        self.type_clock.start(slint::TimerMode::SingleShot, Duration::from_millis(300), move || {
            let (q, q2) = (q.clone(), q.clone());
            job(move || meta::search(&q), move |a, r| {
                // The answer to an earlier question is no use now.
                if !kind(a) || a.ui.global::<Ask>().get_field() != q2.as_str() {
                    return;
                }
                a.set_choices(match r {
                    Ok(h) if h.is_empty() => vec![heading("Nothing on Steam has that name")],
                    Ok(h) => h.into_iter().filter(|h| !noise(&h.name, &q2)).take(8).map(|h| choice(h.appid.to_string(), h.name, "", "", false)).collect(),
                    Err(e) => vec![heading(&format!("Couldn't search: {e}"))],
                });
            });
        });
    }

    pub fn ask_remove(&mut self, id: i64) {
        let Some(g) = self.game(id).cloned() else { return };
        if !g.is_local() {
            let s = g.source.label();
            self.open_sheet(Kind::Remove { game: id, forever: false, uninstaller: true }, Look {
                title: format!("Uninstall {}?", g.name), text: format!("{s} looks after this game, so {s} removes it. Your play time and save copies stay in Marquee."),
                facts: vec![fact("Folder", g.dir.to_string_lossy())], yes: "Continue", ..Default::default()
            });
            return;
        }
        let folders: Vec<PathBuf> = self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).collect();
        let dir = match disk::check_removable(&g, &self.games, &folders) {
            Ok(d) => d,
            Err(e) => return self.oops(e),
        };
        self.busy("Measuring the folder", -1.0);
        job(
            move || {
                let size = disk::size_of(&dir, &AtomicBool::new(false));
                let fits = size.as_ref().is_ok_and(|s| disk::bin_can_hold(&dir, s.bytes));
                (size, fits, win::uninstaller(&dir).is_some())
            },
            move |a, (size, fits, uninstaller)| {
                a.busy("", -1.0);
                let size = match size {
                    Ok(s) => s,
                    Err(e) => return a.oops(format!("The folder couldn't be read, so nothing was removed: {e}")),
                };
                a.open_sheet(Kind::Remove { game: id, forever: !fits, uninstaller: false }, Look {
                    title: format!("Remove {}?", g.name),
                    text: if fits { "The whole folder goes to the Recycle Bin, where you can get it back. Your play time and save copies stay.".into() }
                        else { "This is more than the Recycle Bin on that drive can hold, so it will be deleted for good. Your play time and save copies stay.".into() },
                    facts: vec![fact("Folder", g.dir.to_string_lossy()), fact("Size", format!("{} in {}", disk::human(size.bytes), time::of(size.files as usize, "file", "files")))],
                    yes: if fits { "Move to Recycle Bin" } else { "Delete for good" }, danger: true, other: if uninstaller { "Use its uninstaller" } else { "" }, ..Default::default()
                });
            },
        );
    }

    pub fn ask_forget(&mut self, id: i64) {
        let Some(g) = self.game(id) else { return };
        let l = Look {
            title: format!("Leave {} out?", g.name),
            text: "It disappears from Marquee with its play time and notes, and won't be found again. Nothing on your disk changes. You can bring it back under Settings, Games.".into(),
            facts: if g.playtime > 0 { vec![fact("Play time", time::length(g.playtime))] } else { vec![] }, yes: "Leave it out", danger: true, ..Default::default()
        };
        self.open_sheet(Kind::Forget(id), l);
    }

    pub fn ask_boost(&mut self, id: Option<i64>) {
        let g = id.and_then(|i| self.game(i)).cloned();
        let own = g.as_ref().is_some_and(|g| !g.boost.is_empty());
        let b = g.as_ref().map_or_else(|| BoostChoice::default_choice(&self.db), |g| BoostChoice::of(&self.db, g));
        self.open_sheet(Kind::Boost(id, b, own), Look {
            title: g.as_ref().map_or("Boost for every game".into(), |g| format!("Boost {}", g.name)),
            text: "Changes only how the rest of your PC behaves while you play. Everything goes back when the game ends, even after a crash.".into(),
            flag: id.is_some().then_some(("Use my usual settings", !own)), yes: "Save", ..Default::default()
        });
        self.draw_boost();
    }

    pub fn draw_boost(&self) {
        let Some(Sheet { kind: Kind::Boost(_, b, _), .. }) = &self.sheet else { return };
        let mut c = vec![
            choice("power", "Full power", if marquee_core::sys::power::high_performance_hurts(&marquee_core::sys::power::cpu_name()) { "Your processor is faster without it, so it's skipped" } else { "Uses Windows' high performance plan" }, "lightning", b.power),
            choice("slow", "Slow down background apps", "Voice chat, recording and audio apps keep full speed", "broom", b.slow),
            heading("Close while playing, then open again"),
        ];
        let mut names: Vec<(String, String)> = boost::windowed_apps().into_iter().filter(|a| !boost::should_leave_alone(&a.exe_name())).map(|a| (a.exe_name(), a.title_or_name())).collect();
        for x in &b.close {
            names.push((x.clone(), x.trim_end_matches(".exe").to_string()));
        }
        names.sort_by_key(|n| n.0.to_lowercase());
        names.dedup_by_key(|n| n.0.to_lowercase());
        if names.is_empty() {
            c.push(heading("No other apps are open"));
        }
        for (exe, name) in names {
            let mut n = name;
            if let Some(f) = n.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            let on = b.close.iter().any(|x| x.eq_ignore_ascii_case(&exe));
            c.push(choice(format!("close:{exe}"), n, "", "", on));
        }
        self.set_choices(c);
    }

    pub fn ask_collections(&mut self, id: i64) {
        let Some(g) = self.game(id) else { return };
        let title = format!("Collections for {}", g.name);
        self.open_sheet(Kind::Collections(id), Look { title, fields: vec![("New collection", "Such as Couch co-op", String::new())], choices: self.collection_choices(id), yes: "Done", no: Some(""), ..Default::default() });
    }
    fn collection_choices(&self, id: i64) -> Vec<Choice> {
        self.db.collections().unwrap_or_default().into_iter().map(|c| choice(c.id.to_string(), c.name.as_str(), time::of(c.count as usize, "game", "games"), "", self.members.contains(&(c.id, id)))).collect()
    }

    pub fn ask_move(&mut self, id: i64, to: Option<PathBuf>) {
        let Some(g) = self.game(id).cloned() else { return };
        if !g.is_local() {
            return self.oops(format!("{} belongs to {}. Move it from there, so the store doesn't lose track of it.", g.name, g.source.label()));
        }
        let here = disk::root_of(&g.dir);
        let drives: Vec<disk::Drive> = disk::drives().into_iter().filter(|d| Some(&d.root) != here.as_ref()).collect();
        if drives.is_empty() {
            return self.oops("There's no other drive to move it to.");
        }
        // A fast drive with room for it is the best guess.
        let best = drives.iter().max_by_key(|d| (d.free > g.size.max(0) as u64 * 11 / 10, d.solid_state == Some(true), d.free));
        let pick = to.unwrap_or_else(|| best.unwrap_or(&drives[0]).root.clone());
        // Next to the games already on that drive, if there are any.
        let home = |r: &Path| self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).find(|p| disk::root_of(p).as_deref() == Some(r) && p.is_dir()).unwrap_or_else(|| r.join("Games"));
        let choices = drives.iter().map(|d| {
            let kind = match d.solid_state { Some(true) => "Fast drive, ", Some(false) => "Hard disk, ", None => "" };
            choice(d.root.to_string_lossy().as_ref(), drive_name(d), format!("{kind}{} free", disk::human(d.free)), "drives", d.root == pick)
        }).collect();
        let field = home(&pick).to_string_lossy().to_string();
        self.open_sheet(Kind::Move { game: id, root: pick }, Look {
            title: format!("Move {}", g.name), text: "Every file is copied and checked before the original is removed. Shortcuts outside Marquee will need updating.".into(),
            facts: if g.size > 0 { vec![fact("Size", disk::human(g.size as u64))] } else { vec![] }, choices, choices_label: "Drive", fields: vec![("Folder", "", field)], yes: "Move", ..Default::default()
        });
    }

    pub fn ask_compress(&mut self, id: i64) {
        let Some(g) = self.game(id).cloned() else { return };
        self.busy("Checking what compressing would save", -1.0);
        job(
            {
                let d = g.dir.clone();
                move || (storage::estimate(&d, &AtomicBool::new(false)), storage::real_size(&d), storage::uses_direct_storage(&d))
            },
            move |a, (save, size, direct)| {
                a.busy("", -1.0);
                let (Ok(save), Ok((full, real))) = (save, size) else { return a.oops("The folder couldn't be read.") };
                let left = save.saturating_sub(full - real);
                if left < full / 50 {
                    return a.toast(format!("{} is already about as small as it gets.", g.name));
                }
                let mut facts = vec![fact("Size now", disk::human(real)), fact("Would save about", disk::human(left))];
                if direct {
                    facts.push(("Loading".into(), "This game streams straight from disk, so it may load slower".into(), true));
                }
                a.open_sheet(Kind::Compress(id), Look {
                    title: format!("Compress {}?", g.name), text: "Windows keeps the files smaller on disk and unpacks them as the game reads them. The game plays as before, and you can undo it here. A big update may undo it by itself.".into(),
                    facts, yes: "Compress", ..Default::default()
                });
            },
        );
    }

    pub fn ask_expand(&mut self, id: i64) {
        let Some(g) = self.game(id) else { return };
        let l = Look { title: format!("Undo compression for {}?", g.name), text: "The files go back to their full size.".into(), yes: "Undo compression", ..Default::default() };
        self.open_sheet(Kind::Expand(id), l);
    }

    pub fn ask_restore(&mut self, copy: i64) {
        let Ok(Some(s)) = marquee_core::saves::get(&self.db, copy) else { return };
        let Some(g) = self.game(s.game) else { return };
        let l = Look {
            title: format!("Go back to {}?", when(s.taken)), text: format!("The saves {} uses now are copied first, so you can change your mind.", g.name),
            facts: vec![fact("Saved on", if s.machine == marquee_core::saves::machine() { "This PC".into() } else { s.machine.clone() }), fact("Files", format!("{}, {}", s.files, disk::human(s.bytes as u64)))],
            yes: "Go back", ..Default::default()
        };
        self.open_sheet(Kind::Restore(copy), l);
    }

    pub fn ask_drop_copy(&mut self, copy: i64) {
        let Ok(Some(s)) = marquee_core::saves::get(&self.db, copy) else { return };
        self.open_sheet(Kind::DropCopy(copy), Look { title: "Delete this copy?".into(), text: format!("The copy from {} is gone for good after this. The game's current saves aren't touched.", when(s.taken)), yes: "Delete copy", danger: true, ..Default::default() });
    }

    pub fn ask_newer(&mut self, game: i64, copy: i64) {
        let (Some(g), Ok(Some(s))) = (self.game(game), marquee_core::saves::get(&self.db, copy)) else { return };
        let l = Look {
            title: format!("Newer saves for {}", g.name), text: format!("{} has saves from {}. Use them on this PC? The ones here are copied first.", s.machine, when(s.taken)),
            yes: "Use the newer saves", no: Some("Not now"), ..Default::default()
        };
        self.open_sheet(Kind::NewerSaves(copy), l);
    }

    pub fn ask_keys(&mut self) {
        let k = [("Move between games", "Arrow keys"), ("Play", "Enter"), ("Details", "Space"), ("Search", "Just type"), ("Favorite", "Ctrl + D"), ("Menu", "Ctrl + M"), ("Surprise me", "Ctrl + R"), ("Couch mode", "F11"), ("Settings", "Ctrl + ,"), ("Back", "Escape")];
        self.open_sheet(Kind::Keys, Look { title: "Keyboard".into(), facts: k.iter().map(|(a, b)| fact(a, *b)).collect(), yes: "Done", no: Some(""), ..Default::default() });
    }

    /// The card that greets the player after a game.
    pub fn ask_receipt(&mut self, game: i64, session: i64) {
        let Some(g) = self.game(game).cloned() else { return };
        let all = self.db.sessions(Some(game), 0, i64::MAX).unwrap_or_default();
        let Some(s) = all.iter().find(|s| s.id == session) else { return };
        let mut facts = vec![];
        let days: std::collections::BTreeSet<i64> = all.iter().map(|s| time::local(s.started).days).collect();
        let today = time::local(s.started).days;
        let run = (0..).take_while(|i| days.contains(&(today - i))).count();
        if run > 1 {
            facts.push(fact("In a row", format!("{run} days")));
        }
        if s.active > 0 && s.total - s.active > 300 {
            facts.push(fact("In other windows", time::exact(s.total - s.active)));
        }
        if all.len() > 3 && all.iter().all(|o| o.total <= s.total) {
            facts.push(fact("Longest yet", "This was your longest session with it"));
        }
        let art = marquee_core::art::load(&marquee_core::art::hero(game)).and_then(|h| marquee_core::art::fill(&h, 1080, 380, 0.3)).map(|h| Image::from_rgba8_premultiplied(covers::from_rgb(&h)));
        self.open_sheet(Kind::Receipt { game, session, stars: g.rating }, Look {
            big: time::exact(s.total), big_note: format!("{}, now {} in total", g.name, time::length(g.playtime)), facts, art, stars: Some(g.rating),
            fields: vec![("Note for next time", "Where you left off", s.note.clone())], yes: "Done", no: Some(""), other: "Play again", ..Default::default()
        });
    }

    // Their buttons

    pub fn sheet_choice(&mut self, id: &str) {
        let Some(s) = self.sheet.clone() else { return };
        match s.kind {
            Kind::Add => {
                self.close_sheet();
                self.act(match id { "folder" => "add-folder", "program" => "add-program", _ => "shortcuts" }, "");
            }
            Kind::Edit(g) if id == "browse" => {
                let dir = self.game(g).map(|g| g.dir.clone()).unwrap_or_default();
                self.pick_file("Choose the program that starts the game", Some(dir), &[("Programs", &["exe"])], move |a, p| {
                    let Some(g) = a.game(g).cloned() else { return };
                    match p.strip_prefix(&g.dir) {
                        Ok(rel) => {
                            let _ = a.db.choose_exe(g.id, rel);
                            a.reload_one(g.id);
                            a.close_sheet();
                            a.toast("Saved");
                        }
                        Err(_) => a.oops(format!("Choose a program inside {}", g.dir.display())),
                    }
                });
            }
            Kind::Edit(_) => self.choose_one(id),
            Kind::Move { game, .. } => {
                let root = PathBuf::from(id);
                self.choose_one(id);
                let home = self.db.folders().unwrap_or_default().into_iter().map(|f| f.path).find(|p| disk::root_of(p).as_ref() == Some(&root) && p.is_dir()).unwrap_or_else(|| root.join("Games"));
                self.ui.global::<Ask>().set_field(home.to_string_lossy().as_ref().into());
                if let Some(s) = &mut self.sheet {
                    s.kind = Kind::Move { game, root };
                }
            }
            Kind::Match(g) => {
                let (Ok(app), Some(name)) = (id.parse::<u32>(), self.choice_label(id)) else { return };
                let _ = self.db.choose_match(g, app, &name.replace(['™', '®'], ""));
                self.close_sheet();
                self.reload_one(g);
                self.toast(format!("Getting everything for {name}"));
                self.fetch(vec![g]);
            }
            Kind::Wish => {
                let (Ok(app), Some(name)) = (id.parse::<u32>(), self.choice_label(id)) else { return };
                let _ = marquee_core::deals::add_wish(&self.db, app, &name);
                self.close_sheet();
                self.toast(format!("{name} is on your wishlist"));
                self.check_wishes();
            }
            Kind::Boost(g, mut b, _) => {
                match id {
                    "power" => b.power = !b.power,
                    "slow" => b.slow = !b.slow,
                    c => {
                        let Some(exe) = c.strip_prefix("close:") else { return };
                        match b.close.iter().position(|x| x.eq_ignore_ascii_case(exe)) {
                            Some(i) => { b.close.remove(i); }
                            None => b.close.push(exe.into()),
                        }
                    }
                }
                self.ui.global::<Ask>().set_flag(false);
                self.sheet = Some(Sheet { kind: Kind::Boost(g, b, true), flag: false, ..s });
                self.draw_boost();
            }
            Kind::Collections(g) => {
                let Ok(c) = id.parse::<i64>() else { return };
                let on = !self.members.contains(&(c, g));
                let _ = self.db.put_in_collection(c, g, on);
                self.reload();
                self.set_choices(self.collection_choices(g));
            }
            _ => {}
        }
    }

    fn choice_label(&self, id: &str) -> Option<String> {
        use slint::Model;
        self.ui.global::<Ask>().get_choices().iter().find(|c| c.id == id).map(|c| c.label.to_string())
    }

    fn choose_one(&mut self, id: &str) {
        use slint::Model;
        let c: Vec<Choice> = self.ui.global::<Ask>().get_choices().iter().map(|c| Choice { on: c.id == id, ..c }).collect();
        self.set_choices(c);
        if let Some(s) = &mut self.sheet {
            s.choice = id.into();
        }
    }

    pub fn sheet_field(&mut self, text: &str) {
        if matches!(self.sheet.as_ref().map(|s| &s.kind), Some(Kind::Match(_) | Kind::Wish)) {
            self.search_store(text.to_string());
        }
    }

    pub fn sheet_flag(&mut self, on: bool) {
        self.ui.global::<Ask>().set_flag(on);
        let Some(s) = &mut self.sheet else { return };
        s.flag = on;
        if let Kind::Boost(g, b, own) = &mut s.kind {
            *own = !on;
            if on {
                *b = BoostChoice::default_choice(&self.db);
            }
            let _ = g;
            self.draw_boost();
        }
    }

    pub fn sheet_star(&mut self, n: i64) {
        if let Some(Sheet { kind: Kind::Receipt { stars, .. }, .. }) = &mut self.sheet {
            *stars = if *stars == n { 0 } else { n };
            let v = *stars as i32;
            self.ui.global::<Ask>().set_stars(v);
        }
    }

    pub fn sheet_no(&mut self) {
        // The receipt keeps what was typed even when it's waved away.
        if matches!(self.sheet.as_ref().map(|s| &s.kind), Some(Kind::Receipt { .. })) {
            return self.sheet_yes();
        }
        self.close_sheet();
    }

    pub fn sheet_yes(&mut self) {
        let Some(s) = self.sheet.clone() else { return };
        let a = self.ui.global::<Ask>();
        let (f1, f2, f3) = (a.get_field().trim().to_string(), a.get_field2().trim().to_string(), a.get_field3().trim().to_string());
        match s.kind {
            Kind::Edit(id) => {
                let Some(g) = self.game(id).cloned() else { return };
                if !f1.is_empty() && f1 != g.name {
                    let _ = self.db.rename(id, &f1);
                }
                let _ = self.db.set(id, "args", &f2);
                if g.is_local() {
                    if !f3.is_empty() && !g.dir.join(&f3).is_dir() {
                        return self.oops(format!("{f3} isn't a folder inside the game."));
                    }
                    let _ = self.db.set(id, "cwd", &f3);
                    let _ = self.db.set(id, "admin", s.flag);
                    if !s.choice.is_empty() && Path::new(&s.choice) != g.exe {
                        let _ = self.db.choose_exe(id, Path::new(&s.choice));
                    }
                }
                self.close_sheet();
                self.reload_one(id);
                self.tell_agent();
                self.toast("Saved");
            }
            // The first result is the best one.
            Kind::Match(_) | Kind::Wish => {
                use slint::Model;
                if let Some(c) = self.ui.global::<Ask>().get_choices().iter().find(|c| !c.heading) {
                    self.sheet_choice(&c.id);
                }
            }
            Kind::Remove { game, forever, uninstaller } => {
                self.close_sheet();
                let Some(g) = self.game(game).cloned() else { return };
                if uninstaller {
                    return match launch::uninstall_with_store(&g) { Ok(m) => self.toast(m), Err(e) => self.oops(e) };
                }
                self.remove_game(g, forever);
            }
            Kind::Forget(id) => {
                self.close_sheet();
                let _ = self.db.forget(id, true);
                marquee_core::art::remove(id);
                self.go("library");
                self.reload();
                self.tell_agent();
                self.toast("Left out. Settings, Games brings it back.");
            }
            Kind::Boost(id, b, own) => {
                self.close_sheet();
                match id {
                    Some(id) => {
                        let _ = self.db.set(id, "boost", if own { b.to_text() } else { String::new() });
                        self.reload_one(id);
                    }
                    None => {
                        let _ = self.db.put("boost", &b.to_text());
                        self.fill_settings();
                    }
                }
                self.toast("Saved");
            }
            Kind::Collections(id) => {
                if !f1.is_empty() {
                    if let Ok(c) = self.db.add_collection(&f1) {
                        let _ = self.db.put_in_collection(c, id, true);
                    }
                }
                self.close_sheet();
                self.reload();
            }
            Kind::DropCollection(c) => {
                let _ = self.db.remove_collection(c);
                self.close_sheet();
                self.reload();
                self.toast("Collection deleted. Its games are still in your library.");
            }
            Kind::Receipt { game, session, stars } => {
                let _ = self.db.c.execute("UPDATE session SET note=? WHERE id=?", rusqlite::params![f1, session]);
                let _ = self.db.set(game, "rating", stars);
                self.close_sheet();
                self.reload_one(game);
            }
            Kind::Move { game, root } => {
                let to = PathBuf::from(&f1);
                if !to.is_absolute() || disk::root_of(&to) != Some(root.clone()) {
                    return self.oops(format!("Type a folder on {}", root.display()));
                }
                self.close_sheet();
                self.move_game(game, to);
            }
            Kind::Compress(id) => {
                self.close_sheet();
                self.pack_game(id, true);
            }
            Kind::Expand(id) => {
                self.close_sheet();
                self.pack_game(id, false);
            }
            Kind::Restore(copy) | Kind::NewerSaves(copy) => {
                self.close_sheet();
                self.restore_copy(copy);
            }
            Kind::DropCopy(copy) => {
                if let Ok(Some(c)) = marquee_core::saves::get(&self.db, copy) {
                    let _ = marquee_core::saves::delete(&self.db, &c);
                }
                self.close_sheet();
                self.fill_saves();
            }
            Kind::Add | Kind::Keys => self.close_sheet(),
        }
    }

    pub fn sheet_other(&mut self) {
        let Some(s) = self.sheet.clone() else { return };
        match s.kind {
            Kind::Receipt { game, .. } => {
                self.sheet_yes();
                self.play(game);
            }
            Kind::Remove { game, .. } => {
                self.close_sheet();
                if let Some(g) = self.game(game).cloned() {
                    match launch::uninstall_with_store(&g) { Ok(m) => self.toast(m), Err(e) => self.oops(e) }
                }
            }
            _ => {}
        }
    }

    pub fn show_save_result(&self, text: &str) {
        use slint::Model;
        let a = self.ui.global::<Ask>();
        let mut f: Vec<Row> = a.get_facts().iter().collect();
        f.push(Row { name: "Saves".into(), value: text.into(), ..Default::default() });
        a.set_facts(model(f));
    }
}

pub fn drive_name(d: &disk::Drive) -> String {
    let l = d.root.to_string_lossy().trim_end_matches('\\').to_string();
    if d.label.is_empty() { format!("Drive {l}") } else { format!("{} ({l})", d.label) }
}

/// `today at 18:20`, `3 days ago at 09:15`, `14 March 2026 at 21:40`
pub fn when(t: i64) -> String {
    let day = if now() - t < 7 * 86400 { time::ago_within(t, now()) } else { time::date(t) };
    format!("{day} at {}", time::clock(t))
}

/// Results nobody means when they look for a game, unless they typed the word themselves.
fn noise(name: &str, query: &str) -> bool {
    let (n, q) = (name.to_lowercase(), query.to_lowercase());
    ["soundtrack", "music pack", "song pack", "artbook", "art book", "wallpaper", "hentai", "18+"].iter().any(|w| n.contains(w) && !q.contains(w))
}

pub fn open_db() -> Option<Db> {
    Db::open_default().ok()
}
