//! Fills each page with words, numbers and pictures.

use crate::app::{job, model, App};
use crate::covers;
use crate::sheets::{drive_name, when};
use crate::*;
use marquee_core::db::{Game, Presence, Status};
use marquee_core::knowledge::Knowledge;
use marquee_core::launch::{self, BoostChoice};
use marquee_core::storage::{Advice, HALF_YEAR};
use marquee_core::sys::now;
use marquee_core::time::count;
use marquee_core::{art, deals, disk, launch::Target, names, recap, saves, storage, time};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;

thread_local! {
    /// Little covers for lists. A few dozen kilobytes each, kept while the app is open.
    static THUMBS: RefCell<HashMap<(i64, i64), Image>> = RefCell::default();
}

impl App {
    pub fn thumb(&self, g: &Game) -> Image {
        THUMBS.with(|t| {
            let mut t = t.borrow_mut();
            if t.len() > 200 {
                t.clear();
            }
            let w = (42.0 * self.scale()).ceil() as u32;
            t.entry((g.id, g.art)).or_insert_with(|| Image::from_rgba8(covers::thumb(g, w))).clone()
        })
    }

    pub fn fill_game(&mut self, g: &Game) {
        let p = self.ui.global::<Page>();
        p.set_about(g.description.as_str().into());
        p.set_genres(g.genres.join(", ").into());
        let mut facts = String::new();
        if !g.developer.is_empty() {
            facts += &format!("Made by {}", g.developer.trim_end_matches('.'));
            if !g.publisher.is_empty() && g.publisher != g.developer {
                facts += &format!(", published by {}", g.publisher.trim_end_matches('.'));
            }
            facts += ". ";
        }
        if g.released > 0 {
            facts += &format!("Released {}.", time::date(g.released));
        }
        if g.controller {
            facts += " Plays well with a controller.";
        }
        p.set_facts(facts.trim().into());
        p.set_review(if g.review_count > 0 { format!("{}% of {} Steam reviews are positive", g.review, count(g.review_count)) } else { String::new() }.into());
        p.set_review_share(g.review as f32 / 100.0);
        if p.get_notes() != g.notes.as_str() {
            p.set_notes(g.notes.as_str().into());
        }
        p.set_status(if g.status == Status::None { "Mark as".into() } else { g.status.label().into() });
        p.set_rating(g.rating as i32);

        let all = self.db.sessions(Some(g.id), 0, i64::MAX).unwrap_or_default();
        p.set_played(if g.playtime > 0 { time::length(g.playtime) } else { "Not yet".into() }.into());
        let own: i64 = all.iter().map(|s| s.total).sum();
        p.set_played_note(match (g.playtime > own + 60, all.len()) {
            (true, 0) => format!("Counted by {} before Marquee.", g.source.label()),
            (true, n) => format!("{} of it counted by Marquee, in {}.", time::length(own), sessions(n)),
            (false, 0) => "Marquee counts from the first time you press Play, however you start the game.".into(),
            (false, n) => format!("In {}. The longest was {}.", sessions(n), time::length(all.iter().map(|s| s.total).max().unwrap_or(0))),
        }.into());
        p.set_weeks(if all.is_empty() { model(vec![]) } else { model(weeks(&all.iter().map(|s| (s.started, s.total)).collect::<Vec<_>>(), now())) });
        let mut recent: Vec<_> = all.iter().collect();
        recent.sort_by_key(|s| std::cmp::Reverse(s.started));
        p.set_sessions(model(recent.into_iter().take(8).map(|s| Row { name: sentence(&when(s.started)).into(), value: time::length(s.total).into(), note: s.note.as_str().into(), ..Default::default() }).collect()));

        let copies = saves::list(&self.db, g.id).unwrap_or_default();
        p.set_has_saves(!copies.is_empty());
        let known = !g.save_paths.is_empty() || g.knowledge.is_some();
        p.set_saves(match copies.iter().max_by_key(|c| c.taken) {
            Some(l) => format!("{}, the last one from {}.", if copies.len() == 1 { "1 copy".into() } else { format!("{} copies", copies.len()) }, when(l.taken)),
            None if known => "Marquee copies them each time you finish playing.".into(),
            None => "Marquee doesn't know where this game saves yet. Choose Copy saves now in the menu to point at the folder.".into(),
        }.into());
        let b = BoostChoice::of(&self.db, g);
        p.set_boost(format!("{}{}", boost_words(&b), if g.boost.is_empty() { " These are your usual settings." } else { "" }).trim().into());
        p.set_place(g.dir.to_string_lossy().as_ref().into());
        p.set_size(if g.size > 0 { disk::human(g.size as u64) } else { "Not measured yet".into() }.into());
        p.set_size_note(if g.saved > 0 { format!("Compressing keeps {} free.", disk::human(g.saved as u64)) } else { String::new() }.into());
        let (starts, note) = match launch::target(g) {
            Ok(Target::Link(_)) => (format!("Through {}", g.source.label()), if g.args.is_empty() { String::new() } else { format!("With {}", g.args) }),
            Ok(Target::Program { exe, args, admin, .. }) => (
                exe.strip_prefix(&g.dir).unwrap_or(&exe).to_string_lossy().into_owned(),
                [(!args.is_empty()).then(|| format!("With {args}")), admin.then(|| "As administrator".into())].into_iter().flatten().collect::<Vec<_>>().join(". "),
            ),
            Err(e) => ("Can't start right now".into(), e),
        };
        p.set_starts(starts.into());
        p.set_starts_note(note.into());
        let c: Vec<String> = self.db.collections().unwrap_or_default().into_iter().filter(|c| self.members.contains(&(c.id, g.id))).map(|c| c.name).collect();
        p.set_collections(if c.is_empty() { "In no collection yet.".into() } else { c.join(", ") }.into());
        p.set_source(g.source.label().into());
        p.set_local(g.is_local());
    }

    pub fn fill_storage(&mut self) {
        let s = self.ui.global::<Store>();
        let drives = disk::drives();
        let on = |g: &&Game, d: &disk::Drive| g.presence == Presence::Installed && disk::root_of(&g.dir).as_ref() == Some(&d.root);
        let mut infos: Vec<(u64, DriveInfo)> = vec![];
        for d in &drives {
            let here: Vec<&Game> = self.games.iter().filter(|g| on(g, d)).collect();
            if here.is_empty() && self.games.iter().any(|g| g.size > 0) && drives.len() > 3 {
                continue;
            }
            let games = here.iter().map(|g| g.size.max(0) as u64).sum::<u64>().min(d.total - d.free);
            let share = |b: u64| if d.total == 0 { 0.0 } else { b as f32 / d.total as f32 };
            infos.push((games, DriveInfo {
                name: drive_name(d).into(),
                note: match d.solid_state { Some(true) => "Fast drive", Some(false) => "Hard disk", None => "" }.into(),
                games: share(games), other: share((d.total - d.free).saturating_sub(games)), free_text: format!("{} free of {}", disk::human(d.free), disk::human(d.total)).into(),
                games_text: format!("{}, {}", if here.len() == 1 { "1 game".into() } else { format!("{} games", here.len()) }, disk::human(games)).into(),
                tight: d.free < d.total / 10,
            }));
        }
        // Drives that hold games come first.
        infos.sort_by_key(|i| i.0 == 0);
        s.set_drives(model(infos.into_iter().map(|i| i.1).collect()));
        let total: i64 = self.games.iter().map(|g| g.size).sum();
        let saved: i64 = self.games.iter().map(|g| g.saved).sum();
        s.set_note(match (total, saved) {
            (0, _) => "Measuring your games. This takes a minute the first time.".into(),
            (t, 0) => format!("Your games take {}.", disk::human(t as u64)),
            (t, v) => format!("Your games take {}. Compressing keeps another {} free.", disk::human(t as u64), disk::human(v as u64)),
        }.into());

        let t = now();
        let recent: HashMap<i64, i64> = self.db.sessions(None, t - 60 * 86400, i64::MAX).unwrap_or_default().into_iter().fold(HashMap::new(), |mut m, s| { *m.entry(s.game).or_default() += s.total; m });
        let tips = storage::advise(&self.games, &drives, &|id| recent.get(&id).copied().unwrap_or(0));
        let row = |id: i64, note: String, a: &str, b: &str, arg: String| {
            let g = self.game(id)?;
            Some(Row { id: arg.into(), name: g.name.as_str().into(), note: note.into(), a: a.into(), b: b.into(), thumb: self.thumb(g), ..Default::default() })
        };
        let to_name = |r: &std::path::Path| drives.iter().find(|d| d.root == r).map(drive_name).unwrap_or_default();
        s.set_advice(model(tips.into_iter().take(4).filter_map(|t| {
            let size = |id: i64| disk::human(self.game(id).map_or(0, |g| g.size) as u64);
            match t {
                Advice::Faster { game, to } => row(game, format!("You play this a lot, but it sits on a hard disk. {} is faster.", to_name(&to)), "Move", "advise-move", format!("{game} {}", to.display())),
                Advice::Slower { game, to } => row(game, format!("Not played for months, and it takes {} of your fast drive.", size(game)), "Move", "advise-move", format!("{game} {}", to.display())),
                Advice::Unused { game, months } => {
                    let g = self.game(game)?;
                    row(game, format!("{} and not played for {months} months.", size(game)), if g.is_local() { "Remove" } else { "Uninstall" }, "remove", game.to_string())
                }
            }
        }).collect()));

        let mut g: Vec<&Game> = self.games.iter().filter(|g| g.presence == Presence::Installed && g.size > 0).filter(|g| match self.storage_view.as_str() {
            "idle" => t - g.last_played.max(g.added) > HALF_YEAR,
            "packed" => g.saved > 0,
            _ => true,
        }).collect();
        g.sort_by_key(|g| std::cmp::Reverse(g.size));
        let top = g.first().map_or(1, |g| g.size).max(1) as f32;
        s.set_view(self.storage_view.as_str().into());
        s.set_games(model(g.into_iter().take(150).map(|g| Row {
            id: g.id.to_string().into(), name: g.name.as_str().into(), value: disk::human(g.size as u64).into(), share: g.size as f32 / top, thumb: self.thumb(g),
            note: if g.saved > 0 { format!("Compressed, {} saved", disk::human(g.saved as u64)) } else if g.last_played > 0 { format!("Last played {}", time::ago(g.last_played, t).to_lowercase()) } else { "Not played yet".into() }.into(),
            ..Default::default()
        }).collect()));
    }

    pub fn fill_saves(&mut self) {
        let s = self.ui.global::<Saves>();
        let mut have: Vec<(&Game, Vec<saves::Snapshot>)> = self.games.iter().filter_map(|g| {
            let l = saves::list(&self.db, g.id).ok()?;
            (!l.is_empty() || self.saves_open == Some(g.id)).then_some((g, l))
        }).collect();
        have.sort_by_key(|h| std::cmp::Reverse(h.1.iter().map(|c| c.taken).max().unwrap_or(i64::MAX)));
        let total: i64 = have.iter().flat_map(|h| &h.1).map(|c| c.bytes).sum();
        s.set_note(if total == 0 { "Marquee copies a game's saves each time you finish playing, so you can go back to any earlier point.".into() }
            else { format!("Every copy is a point you can go back to. They take {} together.", disk::human(total as u64)) }.into());
        s.set_folder(saves::shared_folder(&self.db).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().into());
        s.set_games(model(have.iter().map(|(g, l)| Row {
            id: g.id.to_string().into(), name: g.name.as_str().into(), thumb: self.thumb(g),
            note: match l.len() { 0 => "No copies yet".into(), 1 => "1 copy".into(), n => format!("{n} copies, last {}", time::ago(l.iter().map(|c| c.taken).max().unwrap_or(0), now()).to_lowercase()) }.into(), ..Default::default()
        }).collect()));
        let open = self.saves_open.filter(|o| have.iter().any(|h| h.0.id == *o)).or_else(|| have.first().map(|h| h.0.id));
        let here = saves::machine();
        match open.and_then(|o| have.iter().find(|h| h.0.id == o)) {
            Some((g, l)) => {
                s.set_open(g.id.to_string().into());
                s.set_open_name(g.name.as_str().into());
                let mut l: Vec<_> = l.iter().collect();
                l.sort_by_key(|c| std::cmp::Reverse(c.taken));
                s.set_copies(model(l.into_iter().map(|c| {
                    let mut n = vec![format!("{}, {}", if c.files == 1 { "1 file".into() } else { format!("{} files", c.files) }, disk::human(c.bytes as u64))];
                    if !c.note.is_empty() { n.push(c.note.clone()); }
                    if c.machine != here { n.push(format!("From {}", c.machine)); }
                    Row { id: c.id.to_string().into(), name: sentence(&when(c.taken)).into(), note: n.join(". ").into(), on: c.pinned, ..Default::default() }
                }).collect()));
            }
            None => {
                s.set_open("".into());
                s.set_copies(model(vec![]));
            }
        }
        self.saves_open = open;
    }

    pub fn fill_recap(&mut self) {
        let r = self.ui.global::<Recap>();
        let years = recap::years(&self.db);
        if !years.contains(&self.recap_year) {
            if let Some(y) = years.first() {
                self.recap_year = *y;
            }
        }
        let games: HashMap<i64, Game> = self.games.iter().map(|g| (g.id, g.clone())).collect();
        let all = self.db.sessions(None, 0, i64::MAX).unwrap_or_default();
        let c = recap::build(self.recap_year, &all, &games);
        r.set_any(c.total > 0);
        r.set_year(self.recap_year.to_string().into());
        r.set_years(model(years.iter().map(|y| Choice { id: y.to_string().into(), label: y.to_string().into(), on: *y == self.recap_year, ..Default::default() }).collect()));
        let h = c.total / 3600;
        let (n, unit) = if h > 0 { (h, if h == 1 { "hour" } else { "hours" }) } else { (c.total / 60, "minutes") };
        r.set_total(count(n).into());
        r.set_unit(unit.into());
        r.set_line(format!("{} across {}, on {}.", sessions(c.sessions), if c.games.len() == 1 { "1 game".into() } else { format!("{} games", c.games.len()) }, if c.days == 1 { "1 day".into() } else { format!("{} days", c.days) }).into());
        let columns = |v: &[i64], label: &dyn Fn(usize) -> String| {
            let top = v.iter().copied().max().unwrap_or(0).max(1);
            let strong = v.iter().position(|x| *x == top);
            model(v.iter().enumerate().map(|(i, x)| Column { label: label(i).into(), value: *x as f32 / top as f32, note: if *x > 0 { time::length(*x) } else { "Nothing".into() }.into(), strong: strong == Some(i) }).collect())
        };
        r.set_months(columns(&c.months, &|i| time::MONTHS[i][..3].into()));
        r.set_hours(columns(&c.hours, &|i| format!("{i:02}:00")));
        let top = c.games.first().map_or(1, |g| g.1).max(1) as f32;
        r.set_games(model(c.games.iter().take(5).filter_map(|(id, t)| {
            let g = games.get(id)?;
            Some(Row { id: id.to_string().into(), name: g.name.as_str().into(), value: time::length(*t).into(), share: *t as f32 / top, thumb: self.thumb(g), ..Default::default() })
        }).collect()));
        let mut f = vec![];
        let mut fact = |n: &str, v: String| f.push(Row { name: n.into(), value: v.into(), ..Default::default() });
        if let Some((g, t, at)) = c.longest {
            fact("Longest session", format!("{} of {} on {}", time::length(t), games.get(&g).map_or("a game since removed", |g| g.name.as_str()), time::date(at)));
        }
        if let Some((d, t)) = c.busiest {
            fact("Biggest day", format!("{}, {}", time::date(time::start_of_day(d)), time::length(t)));
        }
        if c.streak > 1 { fact("Longest streak", format!("{} days in a row", c.streak)); }
        if let Some((i, _)) = c.weekdays.iter().enumerate().max_by_key(|x| x.1).filter(|x| *x.1 > 0) { fact("Favorite day", time::WEEKDAYS[i].into()); }
        if let Some((g, _)) = c.genres.first() { fact("Favorite genre", g.clone()); }
        if c.new_games > 0 { fact("New games started", c.new_games.to_string()); }
        r.set_facts(model(f));
        self.fill_card();
    }

    pub fn fill_card(&mut self) {
        let tall = self.ui.global::<Recap>().get_tall();
        let (year, games) = (self.recap_year, self.games.clone());
        let all = self.db.sessions(None, 0, i64::MAX).unwrap_or_default();
        job(
            move || {
                let games: HashMap<i64, Game> = games.into_iter().map(|g| (g.id, g)).collect();
                let r = recap::build(year, &all, &games);
                (r.total > 0).then(|| recap::card(&r, &games, tall)).flatten()
            },
            move |a, c| {
                if a.recap_year != year || a.ui.global::<Recap>().get_tall() != tall {
                    return;
                }
                // Shown at exactly the size it has on screen, so the small print stays readable.
                let w = ((if tall { 300.0 } else { 420.0 }) * a.scale()).round() as u32;
                if let Some(p) = c.as_ref().and_then(|c| art::fill(c, w, if tall { w * 16 / 9 } else { w * 9 / 16 }, 0.5)) {
                    a.ui.global::<Recap>().set_card(Image::from_rgba8(covers::from_rgb(&p)));
                }
                a.recap_card = c;
            },
        );
    }

    pub fn fill_free(&mut self) {
        let f = self.ui.global::<Free>();
        let (all, at) = deals::cached();
        let t = now();
        let picture = |url: &str| -> Image { art::load(&deals_art(url)).map(|i| Image::from_rgba8(covers::from_rgb(&i))).unwrap_or_default() };
        let names: std::collections::HashSet<String> = self.games.iter().map(|g| names::loose_key(&g.name)).collect();
        let mine = |n: &str| names.contains(&names::loose_key(n));
        let ends = |e: i64, t: i64| format!("Ends {}", time::until(e, t));
        let offer = |o: &deals::Free| Offer {
            id: o.url.as_str().into(), title: o.title.as_str().into(), store: o.store.as_str().into(), about: o.about.as_str().into(),
            note: if o.starts > t { format!("Free from {}", time::date(o.starts)) } else if mine(&o.title) { "Already in your library".into() } else if o.ends > 0 { ends(o.ends, t) } else { "No end date given".into() }.into(),
            price: if o.starts > t { "" } else { "Free" }.into(), was: o.worth.as_str().into(), art: picture(&o.image), wide: true, ..Default::default()
        };
        let (next, live): (Vec<_>, Vec<_>) = all.iter().filter(|o| o.ends == 0 || o.ends > t).partition(|o| o.starts > t);
        f.set_now(model(live.into_iter().take(24).map(offer).collect()));
        f.set_next(model(next.into_iter().take(8).map(offer).collect()));
        let mut w = deals::wishes(&self.db).unwrap_or_default();
        w.sort_by_key(|w| std::cmp::Reverse(w.discount));
        f.set_wishes(model(w.into_iter().map(|w| Offer {
            id: w.appid.to_string().into(), title: w.name.as_str().into(), store: "Steam".into(), price: w.price_text.as_str().into(), was: if w.discount > 0 { w.full_text.as_str() } else { "" }.into(),
            off: if w.discount > 0 { format!("{}% off", w.discount) } else { String::new() }.into(),
            note: if w.discount > 0 && w.ends > 0 { ends(w.ends, t) } else if w.checked == 0 { "Checking the price".into() } else if w.price_text.is_empty() { "No price yet".into() } else if w.discount > 0 { "On sale".into() } else { "Full price".into() }.into(),
            art: art::load(&deals::wish_art(w.appid)).map(|i| Image::from_rgba8(covers::from_rgb(&i))).unwrap_or_default(), wide: true, ..Default::default()
        }).collect()));
        let online = self.db.flag("online", true);
        f.set_note(if !online { "Looking things up online is turned off in Settings.".into() } else if at > 0 { format!("Giveaways from official stores only. Checked {}.", when(at)) } else { "Giveaways from official stores only.".into() }.into());
        // Pictures are fetched once and kept.
        let missing: Vec<String> = all.iter().filter(|o| o.ends == 0 || o.ends > t).map(|o| o.image.clone()).filter(|u| u.starts_with("https://") && !deals_art(u).exists()).collect();
        if online && !missing.is_empty() && !f.get_loading() {
            f.set_loading(true);
            job(move || missing.iter().filter(|u| fetch_picture(u)).count(), |a, n| {
                a.ui.global::<Free>().set_loading(false);
                if n > 0 && a.page() == "free" {
                    a.fill_free();
                }
            });
        }
        let old = deals::wishes(&self.db).unwrap_or_default().iter().any(|w| t - w.checked > 6 * 3600 && w.checked > 0);
        self.check_free(false);
        if old {
            self.check_wishes();
        }
    }

    pub fn fill_settings(&mut self) {
        let s = self.ui.global::<Setup>();
        let g = |k: &str, d: &str| self.db.setting(k).unwrap_or_else(|| d.into());
        s.set_folders(model(self.db.folders().unwrap_or_default().into_iter().map(|f| {
            let n = self.games.iter().filter(|g| g.is_local() && marquee_core::sys::proc::is_inside(&g.dir, &f.path)).count();
            Choice { id: f.id.to_string().into(), label: f.path.to_string_lossy().as_ref().into(), on: f.enabled,
                note: if !f.path.is_dir() { "Not connected right now".into() } else if n == 1 { "1 game".into() } else { format!("{n} games") }.into(), ..Default::default() }
        }).collect()));
        s.set_ignored(model(self.db.ignored().unwrap_or_default().into_iter().map(|p| Choice { label: p.to_string_lossy().as_ref().into(), ..Default::default() }).collect()));
        s.set_theme(g("theme", "tinted").into());
        s.set_size(g("size", "medium").into());
        s.set_captions(self.db.flag("captions", false));
        s.set_calm(self.db.flag("calm", false));
        s.set_render(g("render", "light").into());
        s.set_render_changed(g("render", "light") != crate::renderer());
        s.set_after(g("after", "close").into());
        s.set_hotkey(platform::hotkey_text(g("hotkey-mods", "3").parse().unwrap_or(3), g("hotkey-key", "71").parse().unwrap_or(0)).into());
        s.set_tray(self.db.flag("tray", true));
        s.set_startup(platform::starts_with_windows());
        s.set_online(self.db.flag("online", true));
        s.set_auto_saves(self.db.flag("auto-saves", true));
        s.set_saves_folder(saves::shared_folder(&self.db).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().into());
        s.set_boost(boost_words(&BoostChoice::default_choice(&self.db)).into());
        s.set_data(self.data_folder().into());
        let known = Knowledge::open_default();
        let at: i64 = g("knowledge-at", "0").parse().unwrap_or(0);
        s.set_knowledge(match (known.is_available(), at) {
            (false, _) => "Missing. Update to recognise more games and find their saves.".into(),
            (true, 0) => "Names, programs and save locations of over 50,000 games. Came with Marquee.".into(),
            (true, t) => format!("Names, programs and save locations of over 50,000 games. Updated {}.", time::ago(t, now()).to_lowercase()),
        }.into());
        let on = self.db.flag("remote", false);
        s.set_remote(on);
        if on && s.get_section() == "phone" {
            match platform::lan_address() {
                Some(ip) => {
                    let url = format!("http://{ip}:47820/?k={}", g("remote-key", ""));
                    if let Some(i) = code(&url) {
                        s.set_remote_code(i);
                    }
                    // The key stays out of sight: whoever has it can start games here.
                    s.set_remote_url(format!("http://{ip}:47820").into());
                }
                None => s.set_remote_url("This PC isn't on a network right now.".into()),
            }
        }
    }
}

fn deals_art(url: &str) -> std::path::PathBuf {
    let h = url.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    marquee_core::sys::paths::home().join("cache").join(format!("offer-{h:016x}.jpg"))
}

fn fetch_picture(url: &str) -> bool {
    let Some(i) = marquee_core::net::bytes(url, 12 << 20).ok().and_then(|b| art::decode(&b)).and_then(|i| art::fill(&i, 480, 270, 0.35)) else { return false };
    art::save_jpeg(&i, &deals_art(url), 86).is_ok()
}

/// A pairing code, one pixel per square and a quiet edge around it.
fn code(url: &str) -> Option<Image> {
    let q = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium).ok()?;
    let n = q.size();
    let mut p = SharedPixelBuffer::<Rgba8Pixel>::new(n as u32, n as u32);
    for (i, d) in p.make_mut_slice().iter_mut().enumerate() {
        let v = if q.get_module(i as i32 % n, i as i32 / n) { 0 } else { 255 };
        *d = Rgba8Pixel { r: v, g: v, b: v, a: 255 };
    }
    Some(Image::from_rgba8(p))
}

fn boost_words(b: &BoostChoice) -> String {
    let mut v = vec![];
    if b.power { v.push("full power".to_string()); }
    if b.slow { v.push("slows background apps".into()); }
    match b.close.len() { 0 => {} 1 => v.push(format!("closes {}", b.close[0].trim_end_matches(".exe"))), n => v.push(format!("closes {n} apps")) }
    if v.is_empty() { "Off.".into() } else { sentence(&v.join(", ")) + "." }
}

/// Hours per week for the last twelve, oldest first.
fn weeks(all: &[(i64, i64)], t: i64) -> Vec<Column> {
    let today = time::local(t).days;
    // Weeks start on Monday. Day 0 was a Thursday.
    let monday = today - (today + 3).rem_euclid(7);
    let mut v = [0i64; 12];
    for (start, total) in all {
        let back = (monday + 6 - time::local(*start).days).div_euclid(7);
        if (0..12).contains(&back) {
            v[11 - back as usize] += total;
        }
    }
    let top = v.iter().copied().max().unwrap_or(0);
    if top == 0 {
        return vec![];
    }
    let strong = v.iter().rposition(|x| *x == top);
    v.iter().enumerate().map(|(i, x)| {
        let (_, m, d) = time::civil_from_days(monday - (11 - i as i64) * 7);
        Column { label: format!("{d} {}", &time::MONTHS[m as usize - 1][..3]).into(), value: *x as f32 / top as f32, note: if *x > 0 { time::length(*x) } else { "Nothing".into() }.into(), strong: strong == Some(i) }
    }).collect()
}

fn sessions(n: usize) -> String {
    if n == 1 { "1 session".into() } else { format!("{} sessions", count(n as i64)) }
}

pub fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_start_with_a_capital() {
        assert_eq!(sentence("today at 18:20"), "Today at 18:20");
    }

    #[test]
    fn sessions_land_in_their_week() {
        let t = time::start_of_day(time::days_from_civil(2026, 12, 25)) + 50_000;
        let w = weeks(&[(t, 3600), (t - 7 * 86400, 7200), (t - 200 * 86400, 9999)], t);
        assert_eq!(w.len(), 12);
        assert_eq!((w[11].value, w[10].value, w[0].value), (0.5, 1.0, 0.0));
        assert!(w[10].strong && !w[11].strong);
        assert_eq!(w[11].label, "21 Dec");
        assert!(weeks(&[(t - 200 * 86400, 9999)], t).is_empty());
    }
}
