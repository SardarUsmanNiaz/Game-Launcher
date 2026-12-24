//! The quick-launch bar. Works inside the running app, or on its own without loading the rest.

use crate::app::{self, App};
use crate::*;
use marquee_core::db::{Db, Game, Presence};
use marquee_core::launch;
use marquee_core::sys::now;
use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Image};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub struct Bar {
    w: SummonWindow,
    games: Rc<Vec<Game>>,
    rows: Rc<RefCell<Vec<i64>>>,
}

const ROWS: usize = 6;

impl Bar {
    /// `chosen` gets the game to start; `closed` runs when the bar goes away without one.
    pub fn new(mut games: Vec<Game>, black: bool, chosen: impl Fn(i64) + 'static, closed: impl Fn() + 'static) -> Option<Self> {
        games.retain(|g| g.presence == Presence::Installed && !g.hidden);
        let words = app::index(&games);
        let games = Rc::new(games);
        let w = SummonWindow::new().ok()?;
        let rows: Rc<RefCell<Vec<i64>>> = Default::default();
        let look = w.global::<Look>();
        // Lit by whatever was played last.
        if let Some(g) = games.iter().max_by_key(|g| g.last_played) {
            let t = marquee_core::art::tones(covers::accent(g), black);
            let c = |c: [u8; 3]| slint::Color::from_rgb_u8(c[0], c[1], c[2]);
            look.set_floor(c(t.floor));
            look.set_raised(c(t.raised));
            look.set_light(c(t.light));
            look.set_on_light(c(t.on_light));
        }
        let fill = {
            let (games, rows, weak) = (games.clone(), rows.clone(), w.as_weak());
            move |q: &str| {
                let Some(w) = weak.upgrade() else { return };
                let v = view::View { chip: "all".into(), query: q.into(), ..Default::default() };
                let hits: Vec<&Game> = v.apply(&games, &words, &[]).into_iter().take(ROWS).map(|i| &games[i]).collect();
                *rows.borrow_mut() = hits.iter().map(|g| g.id).collect();
                let px = (32.0 * w.window().scale_factor()).ceil() as u32;
                w.set_at(0);
                let n = hits.len() as f32;
                w.window().set_size(slint::LogicalSize::new(640.0, 76.0 + if n > 0.0 { n * 62.0 + 10.0 } else { 0.0 }));
                w.set_rows(app::model(hits.iter().map(|g| Row {
                    id: g.id.to_string().into(), name: g.name.as_str().into(), note: app::line(g, false).into(), thumb: Image::from_rgba8(covers::thumb(g, px)), ..Default::default()
                }).collect()));
            }
        };
        fill("");
        w.on_edited(move |q| fill(&q));
        let done = Rc::new(Cell::new(false));
        let closed = Rc::new(closed);
        {
            let (rows, weak, done) = (rows.clone(), w.as_weak(), done.clone());
            w.on_chosen(move |i| {
                let Some(id) = rows.borrow().get(i.max(0) as usize).copied() else { return };
                if !done.replace(true) {
                    if let Some(w) = weak.upgrade() {
                        let _ = w.hide();
                    }
                    chosen(id);
                }
            });
        }
        let close = {
            let (weak, done) = (w.as_weak(), done);
            Rc::new(move || {
                if !done.replace(true) {
                    if let Some(w) = weak.upgrade() {
                        let _ = w.hide();
                    }
                    closed();
                }
            })
        };
        let c = close.clone();
        w.on_closed(move || c());
        let born = Instant::now();
        w.window().on_winit_window_event(move |_, e| {
            // Clicking anywhere else puts it away. Windows can shuffle focus while it opens, so not at once.
            if matches!(e, WindowEvent::Focused(false)) && born.elapsed() > Duration::from_millis(350) {
                close();
            }
            EventResult::Propagate
        });
        Some(Self { w, games, rows })
    }

    pub fn show(&self) {
        let (x, y, w, h) = platform::work_area();
        let s = platform::cursor_scale();
        self.w.window().set_position(slint::PhysicalPosition::new(x + (w - (640.0 * s) as i32) / 2, y + h * 22 / 100));
        let _ = self.w.show();
        let weak = self.w.as_weak();
        slint::Timer::single_shot(Duration::from_millis(20), move || {
            if let Some(w) = weak.upgrade() {
                platform::dress(w.window());
                platform::to_front(w.window());
            }
        });
        let _ = (&self.games, &self.rows);
    }
}

impl App {
    pub fn open_summon(&mut self) {
        let b = Bar::new(
            self.games.clone(), self.theme_black,
            |id| app::with(move |a| { a.summon = None; a.play(id) }),
            || slint::Timer::single_shot(Duration::from_millis(50), || app::with(|a| a.summon = None)),
        );
        if let Some(b) = &b {
            b.show();
        }
        self.summon = b;
    }
}

/// The bar by itself: nothing else is loaded, and the program ends with it.
pub fn alone(db: Db) {
    let games = db.games().unwrap_or_default();
    let black = db.setting("theme").as_deref() == Some("black");
    let db = Rc::new(db);
    let bar = Bar::new(games, black, move |id| {
        if let Ok(Some(g)) = db.game(id) {
            let _ = db.set(id, "last_played", now().max(g.last_played));
            if let Err(e) = launch::play(&db, &g, false) {
                platform::message(&e);
            }
        }
        let _ = slint::quit_event_loop();
    }, || { let _ = slint::quit_event_loop(); });
    if let Some(b) = bar {
        b.show();
        let _ = slint::run_event_loop_until_quit();
    }
}
