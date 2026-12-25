//! The running app: what it knows, what's on screen, and how the two stay in step.

use crate::covers::{self, Cache, Hero, HeroWant, Key, Pixels, Want, Workers};
use crate::sheets::Sheet;
use crate::view::{self, Sort, View};
use crate::*;
use arcglow_core::db::{Db, Game, Presence};
use arcglow_core::storage::Progress;
use arcglow_core::sys::{ipc, now, paths, tsv};
use arcglow_core::{library, names, time};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run something with the app, now if possible and a moment later if it's busy.
pub fn with(f: impl FnOnce(&mut App) + 'static) {
    let busy = APP.with(|a| match a.try_borrow_mut() {
        Ok(mut a) => {
            if let Some(a) = a.as_mut() {
                f(a);
            }
            None
        }
        Err(_) => Some(f),
    });
    if let Some(f) = busy {
        slint::Timer::single_shot(Duration::from_millis(1), move || with(f));
    }
}

/// The same, from any thread.
pub fn post(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || with(f));
}

/// Do slow work elsewhere, then come back with the result.
pub fn job<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
    std::thread::spawn(move || {
        let r = work();
        post(move |a| done(a, r));
    });
}

pub fn install(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

pub fn answer_key(text: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(|a| {
        a.shell().set_pad(false);
        a.key(text, ctrl, shift, alt)
    }))).unwrap_or(false)
}

/// Turn a list into something the interface can show.
pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub struct LongJob {
    pub label: String,
    pub progress: Arc<Progress>,
    pub _clock: slint::Timer,
}

pub struct App {
    pub ui: MainWindow,
    pub db: Db,
    pub games: Vec<Game>,
    words: Vec<(Vec<String>, String)>,
    pub members: Vec<(i64, i64)>,
    pub shown: Vec<usize>,
    pub view: View,
    pub lit: Option<i64>,
    pub running: HashSet<String>,
    cards: Rc<VecModel<Card>>,
    couch: Rc<VecModel<Card>>,
    wall: Rc<VecModel<Card>>,
    workers: Workers,
    cache: Cache,
    hero_shown: Option<(i64, i64)>,
    size: (f32, f32),
    cover_px: u32,
    cell_px: (u32, u32),
    pub cols: usize,
    scroll: f32,
    pub sheet: Option<Sheet>,
    pub menu: Vec<(String, String)>,
    pub toast_act: Option<(String, String)>,
    toast_clock: slint::Timer,
    resize_clock: slint::Timer,
    quiet_clock: slint::Timer,
    pub type_clock: slint::Timer,
    couch_clock: slint::Timer,
    pub long: Option<LongJob>,
    pub fetching: usize,
    pub scanning: bool,
    pub rescan_again: bool,
    pub watch: Option<arcglow_core::watch::Watch>,
    pub recap_card: Option<image::RgbImage>,
    pub recap_year: i64,
    pub saves_open: Option<i64>,
    pub storage_view: String,
    pub summon: Option<summon::Bar>,
    pub before_couch: (String, View),
    early_scale: Option<f32>,
    laid_scale: f32,
    pub theme_black: bool,
}

pub fn index(games: &[Game]) -> Vec<(Vec<String>, String)> {
    games.iter().map(|g| (names::words(&g.name), names::initials(&g.name))).collect()
}

/// Keys of the games being played right now, as the helper sees it.
pub fn running_now() -> HashSet<String> {
    // The helper writes this every minute while a game runs. An old one was left by a crash.
    let age = std::fs::metadata(paths::heartbeat()).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
    if age.is_none_or(|a| a.as_secs() > 150) {
        return HashSet::new();
    }
    let t = std::fs::read_to_string(paths::heartbeat()).unwrap_or_default();
    t.lines().filter_map(|l| tsv::parse(l).into_iter().next()).filter(|k| !k.is_empty()).collect()
}

impl App {
    pub fn new(ui: MainWindow, db: Db, early_scale: Option<f32>) -> Self {
        let mut games = db.games().unwrap_or_default();
        games.retain(|g| g.presence != Presence::Gone);
        let words = index(&games);
        let view = View { chip: "all".into(), sort: Sort::parse(&db.setting("sort").unwrap_or_default()), ..Default::default() };
        let (cards, couch, wall) = (Rc::new(VecModel::default()), Rc::new(VecModel::default()), Rc::new(VecModel::default()));
        ui.global::<Lib>().set_cards(cards.clone().into());
        ui.global::<Couch>().set_cards(couch.clone().into());
        ui.global::<Welcome>().set_cards(wall.clone().into());
        let mut a = Self {
            members: db.members().unwrap_or_default(), theme_black: db.setting("theme").as_deref() == Some("black"), ui, db, games, words, shown: vec![], view, lit: None,
            running: running_now(), cards, couch, wall, workers: Workers::start(), cache: Cache::default(), hero_shown: None, size: (0.0, 0.0), cover_px: 0,
            cell_px: (1, 1), cols: 1, scroll: 0.0, sheet: None, menu: vec![], toast_act: None, toast_clock: Default::default(), resize_clock: Default::default(), quiet_clock: Default::default(),
            type_clock: Default::default(), couch_clock: Default::default(), long: None, fetching: 0, scanning: false, rescan_again: false, watch: None, recap_card: None,
            recap_year: time::local(now()).year, saves_open: None, storage_view: "big".into(), summon: None, before_couch: Default::default(), early_scale, laid_scale: 0.0,
        };
        a.apply_look();
        a.refresh();
        let last = a.db.setting("last-lit").and_then(|s| s.parse().ok());
        let first = last.filter(|l| a.shown.iter().any(|i| a.games[*i].id == *l)).or_else(|| a.best_to_light());
        if let Some(id) = first {
            a.light(id);
        }
        a
    }

    pub fn shell(&self) -> Shell<'_> {
        self.ui.global::<Shell>()
    }
    pub fn page(&self) -> String {
        self.shell().get_page().into()
    }
    pub fn game(&self, id: i64) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }
    /// The toolkit only knows the screen's scale once the window exists, and the first covers are
    /// prepared before that.
    pub fn scale(&self) -> f32 {
        self.early_scale.unwrap_or_else(|| self.ui.window().scale_factor())
    }
    /// The window is up, or moved to another screen: prepare the pictures again if they don't fit.
    pub fn check_scale(&mut self) {
        self.early_scale = None;
        if self.laid_scale > 0.0 && self.laid_scale != self.scale() {
            self.redraw();
        }
    }

    // Loading

    /// Read the library again after anything changed in it.
    pub fn reload(&mut self) {
        self.games = self.db.games().unwrap_or_default();
        self.games.retain(|g| g.presence != Presence::Gone);
        self.words = index(&self.games);
        self.members = self.db.members().unwrap_or_default();
        self.running = running_now();
        self.refresh();
        if self.lit.is_none_or(|l| self.game(l).is_none()) {
            self.lit = None;
            if let Some(id) = self.best_to_light() {
                self.light(id);
            }
        } else {
            self.relight();
        }
    }

    /// One game changed: cheaper than reading everything.
    pub fn reload_one(&mut self, id: i64) {
        let Ok(Some(g)) = self.db.game(id) else { return self.reload() };
        match self.games.iter().position(|x| x.id == id) {
            Some(i) => {
                self.words[i] = (names::words(&g.name), names::initials(&g.name));
                self.games[i] = g;
                self.refresh();
                if self.lit == Some(id) {
                    self.relight();
                }
            }
            None => self.reload(),
        }
    }

    /// Work out what the grid shows.
    pub fn refresh(&mut self) {
        self.shown = self.view.apply(&self.games, &self.words, &self.members);
        let lib = self.ui.global::<Lib>();
        lib.set_total(self.shown.len() as i32);
        lib.set_all(self.games.len() as i32);
        lib.set_sort(self.view.sort.label().into());
        lib.set_filters(self.view.filters());
        let collections = self.db.collections().unwrap_or_default();
        let chips = view::chips(&self.games, &collections);
        // The shelf we were on may be empty now.
        if !chips.iter().any(|c| c.0 == self.view.chip) {
            self.view.chip = "all".into();
            self.shown = self.view.apply(&self.games, &self.words, &self.members);
            lib.set_total(self.shown.len() as i32);
        }
        lib.set_chips(model(
            chips.into_iter().map(|(id, label, n)| Choice { on: id == self.view.chip, id: id.into(), label: label.into(), note: n.to_string().into(), ..Default::default() }).collect(),
        ));
        let q = self.view.query.trim();
        let (title, text) = if self.games.is_empty() {
            ("No games yet".to_string(), "Add a folder that holds your games, or one game's program. You can also drop either of them onto this window.".to_string())
        } else if !q.is_empty() {
            (format!("Nothing called \u{201c}{q}\u{201d}"), "Check the spelling, or add the game if it isn't in your library yet.".into())
        } else {
            ("Nothing here".into(), "No game fits these filters.".into())
        };
        lib.set_empty_title(title.into());
        lib.set_empty_text(text.into());
        self.mark();
        self.place();
        if self.page() == "couch" {
            self.place_couch();
        }
    }

    /// Point the ring at the lit game.
    fn mark(&self) {
        let at = self.lit.and_then(|l| self.shown.iter().position(|i| self.games[*i].id == l));
        self.ui.global::<Lib>().set_picked(at.map_or(-1, |i| i as i32));
        self.ui.global::<Couch>().set_picked(at.unwrap_or(0) as i32);
    }

    // The grid

    pub fn laid_out(&mut self, w: f32, h: f32) {
        if w < 10.0 || h < 10.0 {
            return;
        }
        self.size = (w, h);
        let s = self.scale();
        self.laid_scale = s;
        let lib = self.ui.global::<Lib>();
        let target = match self.db.setting("size").as_deref() { Some("small") => 132.0, Some("large") => 212.0, _ => 168.0 };
        let gap = (22.0 * s).round();
        let room = ((w - 2.0 * 48.0) * s).floor();
        let cols = ((room + gap) / (target * s + gap)).floor().max(1.0);
        let cover = ((room - (cols - 1.0) * gap) / cols).floor();
        let caption = if lib.get_captions() { (54.0 * s).round() } else { 0.0 };
        self.cols = cols as usize;
        self.cover_px = cover as u32;
        self.cell_px = ((cover + gap) as u32, (cover * 1.5 + gap + caption).round() as u32);
        lib.set_cols(cols as i32);
        lib.set_cover_w(cover / s);
        lib.set_cover_h(self.cover_px as f32 * 1.5 / s);
        lib.set_cell_w(self.cell_px.0 as f32 / s);
        lib.set_cell_h(self.cell_px.1 as f32 / s);
        lib.set_margin((arcglow_core::art::COVER_MARGIN * s).round() / s);
        let rows = (h * s / self.cell_px.1 as f32).ceil() as usize + 1;
        let slots = rows * self.cols;
        // Everything in view and one row in reserve.
        self.cache.room = slots + self.cols;
        self.cards.set_vec(vec![Card { idx: -1, ..Default::default() }; slots]);
        self.place();
        if self.hero_shown.is_none() {
            self.want_hero();
        }
        // The panel is repainted once the size settles; until then it stretches.
        self.resize_clock.start(slint::TimerMode::SingleShot, Duration::from_millis(140), || with(|a| {
            a.want_hero();
            if a.page() == "couch" { a.place_couch() }
        }));
    }

    pub fn scrolled(&mut self, y: f32) {
        self.scroll = y;
        self.place();
    }

    fn card(&mut self, idx: usize, w: u32, wants: &mut Vec<Want>) -> Card {
        let scale = self.scale();
        let g = &self.games[self.shown[idx]];
        let key = Key { id: g.id, art: g.art, w };
        let (name, note) = (SharedString::from(&g.name), SharedString::from(note(g)));
        let base = Card {
            idx: idx as i32, id: g.id as i32, name, note, favorite: g.favorite, running: self.running.contains(&g.key), away: g.presence == Presence::DriveMissing,
            new: g.last_played == 0 && g.playtime == 0 && now() - g.added < 3 * 86400 && self.db_is_old(), ..Default::default()
        };
        match self.cache.get(&key) {
            Some(i) => Card { art: i, ready: true, ..base },
            None => {
                wants.push(Want::new(&self.games[self.shown[idx]], w, scale));
                base
            }
        }
    }

    /// "New" only means something once the library has been around for a while.
    fn db_is_old(&self) -> bool {
        self.games.iter().map(|g| g.added).min().is_some_and(|m| now() - m > 3 * 86400)
    }

    fn fill(&mut self, m: Rc<VecModel<Card>>, base: usize, w: u32) {
        let n = m.row_count();
        if n == 0 || w == 0 {
            return;
        }
        let mut wants = Vec::new();
        for s in 0..n {
            // Each slot keeps its place on screen for as long as its game is visible.
            let mut i = base - base % n + s;
            if i < base {
                i += n;
            }
            let c = if i < self.shown.len() { self.card(i, w, &mut wants) } else { Card { idx: -1, ..Default::default() } };
            if m.row_data(s).as_ref() != Some(&c) {
                m.set_row_data(s, c);
            }
        }
        // Workers take from the end, and the top of the screen should come first.
        let order = |id: i64| self.shown.iter().position(|i| self.games[*i].id == id).unwrap_or(usize::MAX);
        wants.sort_by_cached_key(|w| std::cmp::Reverse(order(w.key.id)));
        self.workers.want(wants);
    }

    pub fn place(&mut self) {
        if self.cell_px.1 <= 1 || self.page() == "couch" {
            return;
        }
        let first = (self.scroll.max(0.0) * self.scale() / self.cell_px.1 as f32).floor() as usize;
        self.fill(self.cards.clone(), first * self.cols, self.cover_px);
    }

    pub fn cover_ready(&mut self, k: Key, p: Pixels) {
        self.quiet_clock.start(slint::TimerMode::SingleShot, Duration::from_millis(1500), || {
            std::thread::spawn(crate::platform::give_back_memory);
        });
        let img = self.cache.put(k, p);
        for m in [&self.cards, &self.couch, &self.wall] {
            for s in 0..m.row_count() {
                let Some(c) = m.row_data(s) else { continue };
                if c.idx >= 0 && c.id as i64 == k.id && !c.ready {
                    let right = if Rc::ptr_eq(m, &self.couch) { self.couch_px() } else if Rc::ptr_eq(m, &self.wall) { self.wall_px() } else { self.cover_px };
                    if right == k.w {
                        m.set_row_data(s, Card { art: img.clone(), ready: true, ..c });
                    }
                }
            }
        }
        self.note_when_full();
    }

    /// Search the way someone types, one letter at a time, and note how long each letter took.
    pub fn time_search(&mut self) {
        let mut each = Vec::new();
        for word in ["witcher", "hollow", "the last", "stardew", "racing", "zzzz"] {
            for n in 1..=word.len() {
                let t = std::time::Instant::now();
                self.search(&word[..n]);
                each.push(t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        self.search("");
        crate::timing::took("one letter of a search, on average", each.iter().sum::<f64>() / each.len() as f64);
        crate::timing::took("one letter of a search, at worst", each.iter().copied().fold(0.0, f64::max));
    }

    /// Has everything in view been drawn?
    fn note_when_full(&self) {
        if crate::timing::on() && self.cards.iter().all(|c| c.idx < 0 || c.ready) {
            crate::timing::covers_ready();
        }
    }

    // The lit game

    /// The first game on the shelf, or the first one with pictures if that isn't far away.
    pub fn best_to_light(&self) -> Option<i64> {
        let near = || self.shown.iter().take(24).map(|i| &self.games[*i]);
        near().find(|g| g.art > 0).or_else(|| near().next()).map(|g| g.id)
    }

    pub fn light(&mut self, id: i64) {
        if self.lit == Some(id) {
            return;
        }
        self.lit = Some(id);
        self.mark();
        self.want_hero();
    }

    /// The lit game's words changed, but it's still the same game.
    pub fn relight(&mut self) {
        self.mark();
        match self.lit.and_then(|l| self.game(l)).map(|g| (g.id, g.art)) {
            Some(x) if self.hero_shown == Some(x) => self.lit_words(),
            _ => self.want_hero(),
        }
    }

    pub fn hero_size(&self) -> (u32, u32) {
        let (w, h) = if self.size.0 > 0.0 { self.size } else { let s = self.ui.window().size(); (s.width as f32 / self.scale(), s.height as f32 / self.scale()) };
        let high = match self.page().as_str() {
            "couch" => h,
            "game" => (h * 0.56).clamp(360.0, 600.0) + 20.0,
            _ => (h * 0.52).clamp(340.0, 560.0) + 40.0,
        };
        let s = self.scale();
        ((w * s).round().max(64.0) as u32, (high * s).round().max(64.0) as u32)
    }

    pub fn want_hero(&mut self) {
        if self.size.0 <= 0.0 {
            return;
        }
        let Some(g) = self.lit.and_then(|l| self.game(l)) else { return };
        let s = self.scale();
        let w = HeroWant { id: g.id, art: g.art, accent: covers::accent(g), size: self.hero_size(), logo: ((360.0 * s) as u32, (124.0 * s) as u32), black: self.theme_black };
        self.workers.want_hero(w);
    }

    pub fn hero_ready(&mut self, h: Hero) {
        // The player has moved on already.
        if self.lit != Some(h.id) || h.size != self.hero_size() {
            return;
        }
        let lit = self.ui.global::<Lit>();
        let s = self.scale();
        let same = self.hero_shown == Some((h.id, h.art));
        let pic = Image::from_rgba8_premultiplied(h.picture);
        let logo = h.logo.map(Image::from_rgba8_premultiplied);
        lit.set_has_logo(logo.is_some());
        if let Some(l) = logo {
            let z = l.size();
            lit.set_logo_w(z.width as f32 / s);
            lit.set_logo_h(z.height as f32 / s);
            lit.set_logo(l);
        }
        let b = lit.get_show_b();
        if self.hero_shown.is_none() || same {
            if b { lit.set_hero_b(pic) } else { lit.set_hero_a(pic) }
        } else {
            // Paint the new picture on the hidden layer, then cross over.
            if b { lit.set_hero_a(pic) } else { lit.set_hero_b(pic) }
            lit.set_show_b(!b);
            slint::Timer::single_shot(Duration::from_millis(700), || with(|a| {
                let l = a.ui.global::<Lit>();
                // Only the visible picture has to stay in memory.
                if l.get_show_b() { l.set_hero_a(Image::default()) } else { l.set_hero_b(Image::default()) }
            }));
        }
        self.hero_shown = Some((h.id, h.art));
        let c = |c: [u8; 3]| slint::Color::from_rgb_u8(c[0], c[1], c[2]);
        let look = self.ui.global::<Look>();
        look.set_floor(c(h.tones.floor));
        look.set_raised(c(h.tones.raised));
        look.set_light(c(h.tones.light));
        look.set_on_light(c(h.tones.on_light));
        self.lit_words();
    }

    pub fn lit_words(&mut self) {
        let Some(g) = self.lit.and_then(|l| self.game(l)).cloned() else { return };
        let l = self.ui.global::<Lit>();
        let running = self.running.contains(&g.key);
        l.set_id(g.id as i32);
        l.set_name(g.name.as_str().into());
        l.set_line(line(&g, running).into());
        l.set_favorite(g.favorite);
        l.set_can_play(!running && g.presence == Presence::Installed);
        l.set_play(if running { "Playing now" } else if g.presence == Presence::DriveMissing { "Drive not connected" } else { "Play" }.into());
        if self.page() == "game" {
            self.fill_game(&g);
        }
    }

    // Moving around

    pub fn pick(&mut self, idx: usize) {
        if let Some(i) = self.shown.get(idx) {
            let id = self.games[*i].id;
            self.light(id);
            self.ui.invoke_reveal((idx / self.cols) as i32);
        }
    }

    pub fn go(&mut self, page: &str) {
        let from = self.page();
        if from == page {
            if page == "library" {
                self.ui.invoke_to_top();
            }
            return;
        }
        self.shell().set_page(page.into());
        self.ui.invoke_unfocus();
        match page {
            "library" => {
                self.want_hero();
                self.place();
            }
            "game" => {
                self.ui.global::<Page>().set_scroll(0.0);
                self.want_hero();
                self.lit_words();
            }
            "storage" => self.fill_storage(),
            "saves" => self.fill_saves(),
            "recap" => self.fill_recap(),
            "free" => self.fill_free(),
            "settings" => self.fill_settings(),
            _ => {}
        }
        if from == "couch" {
            self.couch_clock.stop();
        }
    }

    pub fn back(&mut self) {
        match self.page().as_str() {
            "couch" => self.leave_couch(),
            "library" if !self.view.query.is_empty() => self.search(""),
            "library" => {}
            _ => self.go("library"),
        }
    }

    pub fn search(&mut self, q: &str) {
        if self.page() != "library" {
            self.go("library");
        }
        self.view.query = q.to_string();
        let lib = self.ui.global::<Lib>();
        if lib.get_query() != q {
            lib.set_query(q.into());
        }
        self.ui.invoke_to_top();
        self.scroll = 0.0;
        self.refresh();
        // The best match is lit as you type, so Enter starts it.
        if !q.trim().is_empty() {
            if let Some(i) = self.shown.first() {
                self.light(self.games[*i].id);
            }
        }
    }

    // Couch mode

    pub fn couch_px(&self) -> u32 {
        (self.size.1 * 0.27 * self.scale()).clamp(180.0, 620.0) as u32 * 2 / 3
    }

    pub fn enter_couch(&mut self) {
        if self.page() == "couch" || self.games.is_empty() {
            return;
        }
        self.before_couch = (self.page(), self.view.clone());
        self.view.query.clear();
        self.ui.global::<Lib>().set_query("".into());
        self.shell().set_page("couch".into());
        self.ui.window().set_fullscreen(true);
        self.ui.invoke_unfocus();
        self.refresh();
        self.tell_time();
        self.want_hero();
        self.couch_clock.start(slint::TimerMode::Repeated, Duration::from_secs(10), || with(|a| a.tell_time()));
    }

    pub fn leave_couch(&mut self) {
        self.ui.window().set_fullscreen(false);
        let (page, view) = std::mem::take(&mut self.before_couch);
        self.view = View { sort: view.sort, ..view };
        self.shell().set_page("".into());
        self.go(if page == "game" { "game" } else { "library" });
        self.couch.set_vec(vec![]);
        self.refresh();
    }

    fn tell_time(&self) {
        let c = self.ui.global::<Couch>();
        c.set_clock(time::clock(now()).into());
        c.set_battery(platform::battery().into());
    }

    pub fn place_couch(&mut self) {
        let (s, px) = (self.scale(), self.couch_px());
        let c = self.ui.global::<Couch>();
        c.set_cover_w(px as f32 / s);
        c.set_cover_h(px as f32 * 1.5 / s);
        c.set_margin((arcglow_core::art::COVER_MARGIN * s).round() / s);
        c.set_total(self.shown.len() as i32);
        let shelf = view::chips(&self.games, &self.db.collections().unwrap_or_default()).into_iter().find(|x| x.0 == self.view.chip).map(|x| x.1);
        c.set_shelf(shelf.unwrap_or_else(|| "All games".into()).into());
        let slots = (self.size.0 / (px as f32 / s + 24.0)).ceil() as usize + 4;
        if self.couch.row_count() != slots {
            self.couch.set_vec(vec![Card { idx: -1, ..Default::default() }; slots]);
        }
        self.cache.room = self.cache.room.max(slots * 2);
        let at = c.get_picked().max(0) as usize;
        self.fill(self.couch.clone(), at.saturating_sub(2), px);
    }

    pub fn couch_pick(&mut self, idx: i64) {
        if self.shown.is_empty() {
            return;
        }
        let idx = idx.clamp(0, self.shown.len() as i64 - 1) as usize;
        self.light(self.games[self.shown[idx]].id);
        self.place_couch();
    }

    pub fn couch_shelf(&mut self, step: i64) {
        let chips = view::chips(&self.games, &self.db.collections().unwrap_or_default());
        let at = chips.iter().position(|c| c.0 == self.view.chip).unwrap_or(0) as i64;
        self.view.chip = chips[(at + step).rem_euclid(chips.len() as i64) as usize].0.clone();
        self.refresh();
        self.couch_pick(0);
    }

    // First run

    pub fn wall_px(&self) -> u32 {
        (176.0 * self.scale()) as u32
    }

    /// Hang another poster on the welcome wall.
    pub fn hang(&mut self, id: i64) {
        let n = self.wall.row_count();
        if n >= 60 || (0..n).any(|i| self.wall.row_data(i).is_some_and(|c| c.id as i64 == id)) {
            return;
        }
        let Some(g) = self.game(id) else { return };
        let want = Want::new(g, self.wall_px(), self.scale());
        self.cache.room = self.cache.room.max(80);
        job(move || covers::pixels_for(&want).map(|p| (want.key, p)), |a, r| {
            if let Some((k, p)) = r {
                let art = Image::from_rgba8_premultiplied(p);
                a.wall.push(Card { idx: a.wall.row_count() as i32, id: k.id as i32, art, ready: true, ..Default::default() });
            }
        });
    }
    /// A small library still deserves a full wall: hang its posters more than once.
    pub fn fill_wall(&mut self) {
        let n = self.wall.row_count();
        for i in n..if n == 0 { 0 } else { 36 } {
            if let Some(c) = self.wall.row_data((i * 7 + i / n) % n) {
                self.wall.push(c);
            }
        }
    }
    pub fn clear_wall(&mut self) {
        self.wall.set_vec(vec![]);
    }

    // Looks

    pub fn apply_look(&mut self) {
        let s = |k: &str, d: &str| self.db.setting(k).unwrap_or_else(|| d.into());
        self.theme_black = s("theme", "tinted") == "black";
        self.ui.global::<Lib>().set_captions(self.db.flag("captions", false));
        self.ui.global::<Look>().set_calm(self.db.flag("calm", false) || platform::wants_calm());
        if self.theme_black {
            self.ui.global::<Look>().set_floor(slint::Color::from_rgb_u8(0, 0, 0));
        }
    }

    /// Lay everything out again after a setting changed how it should look.
    pub fn redraw(&mut self) {
        self.apply_look();
        self.cache.clear();
        let (w, h) = self.size;
        self.laid_out(w, h);
        self.want_hero();
    }

    // Small messages

    pub fn toast(&mut self, text: impl Into<String>) {
        self.say(text.into(), None, false);
    }
    pub fn oops(&mut self, text: impl Into<String>) {
        self.say(text.into(), None, true);
    }
    pub fn offer(&mut self, text: impl Into<String>, label: &str, cmd: &str, arg: impl ToString) {
        self.say(text.into(), Some((label, cmd, arg.to_string())), false);
    }

    fn say(&mut self, text: String, act: Option<(&str, &str, String)>, bad: bool) {
        let s = self.ui.global::<Shell>();
        s.set_toast_bad(bad);
        s.set_toast_label(act.as_ref().map_or("", |a| a.0).into());
        // Longer messages stay longer.
        let stay = 2600 + text.chars().count() as u64 * 55 + if act.is_some() { 2500 } else { 0 };
        s.set_toast(text.into());
        self.toast_act = act.map(|a| (a.1.to_string(), a.2));
        self.toast_clock.start(slint::TimerMode::SingleShot, Duration::from_millis(stay), || with(|a| a.hush()));
    }
    pub fn hush(&mut self) {
        self.shell().set_toast("".into());
        self.toast_act = None;
    }

    pub fn busy(&self, text: &str, share: f32) {
        self.shell().set_busy(text.into());
        self.shell().set_busy_share(share);
    }

    // The helper

    /// Write what the helper needs and tell it to look.
    pub fn tell_agent(&self) {
        let g = |k: &str| self.db.setting(k).unwrap_or_default();
        let on = |k: &str, d: bool| if self.db.flag(k, d) { "1" } else { "0" }.to_string();
        let hot = |k: &str, d: &str| self.db.setting(k).unwrap_or_else(|| d.into());
        let rows = [
            ("hotkey-mods", hot("hotkey-mods", "3")), ("hotkey-key", hot("hotkey-key", "71")), ("tray", on("tray", true)),
            ("remote", on("remote", false)), ("remote-key", g("remote-key")), ("remote-port", "47820".into()),
        ];
        let t: String = rows.iter().map(|(k, v)| tsv::line(&[k, v]) + "\n").collect();
        let _ = arcglow_core::sys::files::write_atomic(&paths::agent_config(), t.as_bytes());
        if self.db.flag("remote", false) {
            let _ = arcglow_core::remote::export(&self.db);
        }
        std::thread::spawn(|| {
            // Finding out where folder links lead touches the disk.
            if let Some(db) = crate::sheets::open_db() {
                let _ = library::write_watch_list(&db);
            }
            if ipc::agent_window().is_some() {
                ipc::send(&["reload"]);
            } else {
                ipc::ensure_agent();
            }
        });
    }

    pub fn remember(&self) {
        if let Some(l) = self.lit {
            let _ = self.db.put("last-lit", &l.to_string());
        }
        let w = self.ui.window();
        let _ = self.db.put_flag("maximized", w.is_maximized());
        if !w.is_maximized() && !w.is_fullscreen() && !w.is_minimized() {
            let s = w.size().to_logical(w.scale_factor());
            let p = w.position();
            let _ = self.db.put("window", &format!("{} {} {} {}", s.width.round(), s.height.round(), p.x, p.y));
        }
    }

    pub fn quit(&mut self) {
        self.remember();
        if let Some(j) = &self.long {
            j.progress.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let _ = self.ui.hide();
        let _ = slint::quit_event_loop();
    }
}

pub fn note(g: &Game) -> String {
    match () {
        _ if g.presence == Presence::DriveMissing => "Drive not connected".into(),
        _ if g.playtime > 0 => time::length(g.playtime),
        _ if g.last_played > 0 => time::ago(g.last_played, now()),
        _ => "Not played yet".into(),
    }
}

/// The one line under a game's name.
pub fn line(g: &Game, running: bool) -> String {
    if running {
        return "Running now. Play time is being counted.".into();
    }
    if g.presence == Presence::DriveMissing {
        return format!("Stored on {}, which isn't connected", g.dir.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default());
    }
    let last = match time::ago(g.last_played, now()) {
        s if g.last_played <= 0 => { let _ = s; String::new() }
        s if s.ends_with(|c: char| c.is_ascii_digit()) => format!("last played in {s}"),
        s => format!("last played {}", s.to_lowercase()),
    };
    match (g.playtime > 0, last.is_empty()) {
        (true, false) => format!("{} played, {last}", time::length(g.playtime)),
        (true, true) => format!("{} played", time::length(g.playtime)),
        (false, false) => { let mut c = last; c[..1].make_ascii_uppercase(); c }
        (false, true) => "Not played yet".into(),
    }
}
