#![windows_subsystem = "windows"]
//! Arcglow, the game launcher.

mod actions;
mod app;
mod covers;
mod pad;
mod pages;
mod platform;
mod sheets;
mod summon;
mod timing;
mod view;
mod work;

slint::include_modules!();

use app::{post, with, App};
use arcglow_core::db::Db;
use arcglow_core::sys::{ipc, now, paths};
use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
use slint::ComponentHandle;
use std::sync::OnceLock;
use std::time::Duration;

static RENDERER: OnceLock<String> = OnceLock::new();

/// `light` or `gpu`, as this copy was started.
pub fn renderer() -> &'static str {
    RENDERER.get().map_or("light", String::as_str)
}

#[derive(Default)]
struct Args {
    summon: bool,
    play: Option<i64>,
    back_from: Option<String>,
    not_started: Option<String>,
    page: Option<String>,
    after: Option<u32>,
}

fn args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() {
        match x.as_str() {
            "--summon" => a.summon = true,
            "--play" => a.play = it.next().and_then(|v| v.parse().ok()),
            "--back-from" => a.back_from = it.next(),
            "--not-started" => a.not_started = it.next(),
            "--page" => a.page = it.next(),
            "--after" => a.after = it.next().and_then(|v| v.parse().ok()),
            _ => {}
        }
    }
    a
}

/// Leave a note about a crash, so it can be reported.
fn note_crashes() {
    std::panic::set_hook(Box::new(|i| {
        let _ = std::fs::write(paths::home().join("last-crash.txt"), format!("Arcglow {}\n{i}\n", env!("CARGO_PKG_VERSION")));
    }));
}

fn choose_renderer(db: &Db) {
    let r = db.setting("render").unwrap_or_else(|| "light".into());
    if std::env::var_os("SLINT_BACKEND").is_none() {
        use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
        let _ = slint::BackendSelector::new()
            .backend_name("winit".into())
            .renderer_name(if r == "gpu" { "skia" } else { "skia-software" }.into())
            .with_winit_window_attributes_hook(|a| a.with_undecorated_shadow(true).with_class_name("Arcglow"))
            .select();
    }
    let _ = RENDERER.set(r);
}

fn main() {
    note_crashes();
    let args = args();
    if let Some(p) = args.after {
        platform::wait_for_exit(p);
    }
    paths::settle_in();
    let db = match Db::open_default() {
        Ok(d) => d,
        Err(e) => return platform::message(&format!("Your library couldn't be opened: {e}\n\nIt is in {}", paths::home().display())),
    };
    if let Some(id) = args.play {
        // Asked for from a phone: start the game and get out of the way.
        if let Ok(Some(g)) = db.game(id) {
            let _ = arcglow_core::launch::play(&db, &g, false);
        }
        return;
    }
    let Some(show) = ipc::own_signal("Show") else {
        platform::let_others_come_forward();
        ipc::signal(if args.summon { "Summon" } else if args.back_from.is_some() { "Refresh" } else { "Show" });
        return;
    };
    choose_renderer(&db);
    if args.summon {
        return summon::alone(db);
    }
    let ui = match MainWindow::new() {
        Ok(u) => u,
        Err(e) => return platform::message(&format!("The window couldn't be opened: {e}")),
    };
    ui.global::<Shell>().set_version(env!("CARGO_PKG_VERSION").into());
    // Under test there is no screen to fit.
    let place = std::env::var_os("SLINT_BACKEND").is_none().then(|| platform::place(db.setting("window").as_deref()));
    match place {
        Some(p) => {
            ui.window().set_size(slint::LogicalSize::new(p.w, p.h));
            ui.window().set_position(slint::PhysicalPosition::new(p.x, p.y));
        }
        None => {
            let v: Vec<f32> = db.setting("window").unwrap_or_default().split(' ').filter_map(|p| p.parse().ok()).collect();
            ui.window().set_size(slint::LogicalSize::new(*v.first().unwrap_or(&1597.0), *v.get(1).unwrap_or(&949.0)));
        }
    }
    if db.flag("maximized", false) {
        ui.window().set_maximized(true);
    }
    let first_run = !db.flag("welcomed", false);
    connect(&ui);
    timing::mark("interface made");
    let a = App::new(ui.clone_strong(), db, place.map(|p| p.scale));
    timing::mark("library loaded");
    app::install(a);
    if first_run {
        with(|a| a.shell().set_page("welcome".into()));
    }
    listen(show);
    pad::start();
    let _ = ui.show();
    timing::mark("window asked for");
    // Everything that isn't needed for the first picture waits until it's on screen.
    slint::Timer::single_shot(Duration::from_millis(if first_run { 300 } else { 60 }), move || with(move |a| {
        platform::dress(a.ui.window());
        a.check_scale();
        if first_run {
            return a.welcome();
        }
        if let Some(p) = &args.page {
            a.go(p);
        }
        settle(a, args);
    }));
    let _ = slint::run_event_loop_until_quit();
}

/// The quiet work after the library is on screen.
fn settle(a: &mut App, args: Args) {
    let new = a.collect_sessions();
    if !new.is_empty() {
        a.reload();
    }
    if let Some(key) = args.back_from {
        platform::to_front(a.ui.window());
        if let Some((g, s)) = a.db.game_by_key(&key).ok().flatten().and_then(|g| {
            let s = a.db.sessions(Some(g.id), 0, i64::MAX).ok()?.into_iter().max_by_key(|s| s.started)?;
            // Only a session that just ended is news.
            (now() - s.started - s.total < 900).then_some((g.id, s.id))
        }) {
            a.light(g);
            a.ask_receipt(g, s);
        }
    }
    if let Some(g) = args.not_started.and_then(|k| a.db.game_by_key(&k).ok().flatten()) {
        platform::to_front(a.ui.window());
        a.light(g.id);
        a.offer(format!("{} closed right after starting", g.name), "Check how it starts", "edit", g.id);
    }
    a.tell_agent();
    slint::Timer::single_shot(Duration::from_millis(900), || with(|a| {
        a.start_watching();
        a.rescan(false);
        a.receive_saves();
        a.check_free(false);
        let old = arcglow_core::deals::wishes(&a.db).unwrap_or_default().iter().any(|w| now() - w.checked > 12 * 3600);
        if old {
            a.check_wishes();
        }
    }));
}

fn connect(ui: &MainWindow) {
    let d = ui.global::<Do>();
    d.on_act(|name, arg| with(move |a| a.act(&name, &arg)));
    d.on_key(|t, c, s, a| app::answer_key(&t, c, s, a));
    let l = ui.global::<Lib>();
    l.on_scrolled(|y| with(move |a| a.scrolled(y)));
    l.on_laid_out(|w, h| with(move |a| a.laid_out(w, h)));
    ui.window().on_close_requested(|| {
        with(|a| a.quit());
        slint::CloseRequestResponse::HideWindow
    });
    ui.window().on_winit_window_event(|_, e| {
        match e {
            WindowEvent::RedrawRequested if timing::on() => slint::Timer::single_shot(Duration::ZERO, timing::frame),
            WindowEvent::Focused(f) => {
                let f = *f;
                pad::set_active(f);
                with(move |a| a.shell().set_focused(f));
            }
            WindowEvent::Resized(_) => with(|a| {
                let m = a.ui.window().is_maximized();
                a.shell().set_maximized(m);
            }),
            WindowEvent::ScaleFactorChanged { .. } => slint::Timer::single_shot(Duration::from_millis(50), || with(|a| a.check_scale())),
            WindowEvent::HoveredFile(_) => with(|a| a.toast("Drop a game's folder or program to add it, or a picture to use as a cover")),
            WindowEvent::HoveredFileCancelled => with(|a| a.hush()),
            WindowEvent::DroppedFile(p) => {
                let p = p.clone();
                with(move |a| {
                    a.hush();
                    a.dropped(p)
                });
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

/// Wait for the helper or another copy to ask for something.
fn listen(show: isize) {
    let summon = ipc::own_signal("Summon");
    let refresh = ipc::own_signal("Refresh");
    let h: Vec<isize> = [Some(show), summon, refresh].into_iter().flatten().collect();
    std::thread::spawn(move || loop {
        match platform::wait_any(&h) {
            Some(0) => post(|a| {
                platform::to_front(a.ui.window());
                a.refresh_after_play();
            }),
            Some(1) => post(|a| a.open_summon()),
            Some(2) => post(|a| {
                let new = a.collect_sessions();
                a.reload();
                a.tell_agent();
                // The game is over: come back with how it went.
                if let Some((g, s)) = new.last().and_then(|s| Some((a.db.c.query_row("SELECT game FROM session WHERE id=?", [s], |r| r.get::<_, i64>(0)).ok()?, *s))) {
                    if a.db.setting("after").as_deref() == Some("minimize") {
                        platform::to_front(a.ui.window());
                    }
                    if a.sheet.is_none() && a.page() != "couch" {
                        a.light(g);
                        a.ask_receipt(g, s);
                    }
                }
            }),
            _ => return,
        }
    });
}
