//! The part of Arcglow that stays while you play.
//!
//! It sleeps until Windows tells it something: a different window came to the
//! front, a game exited, the hotkey was pressed. There is no polling loop except
//! for the short moments when a game is starting or handing over.
#![windows_subsystem = "windows"]

mod remote;
mod tracker;

use arcglow_sys::proc::{self, Watched};
use arcglow_sys::{boost, files, ipc, now, paths, tsv, wide, APP_NAME};
use std::cell::RefCell;
use std::path::PathBuf;
use tracker::{is_helper, Event, Tracker, TOO_SHORT};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize, INFINITE};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Entry {
    key: String,
    dir: PathBuf,
    /// Set when the folder is reached through a link.
    real: PathBuf,
    exe: PathBuf,
}

#[derive(Default)]
struct Agent {
    games: Vec<Entry>,
    tracker: Tracker,
    /// Handles for every process in a session, waited on together.
    watched: Vec<Watched>,
    beat_at: i64,
    server: Option<remote::Server>,
    server_config: String,
    hotkey: (u32, u32),
    tray: bool,
}

thread_local! {
    static AGENT: RefCell<Agent> = RefCell::new(Agent::default());
    static HWND_SELF: std::cell::Cell<HWND> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

const TRAY: u32 = WM_APP + 1;
const HOTKEY: i32 = 1;

impl Agent {
    fn read_games(&mut self) {
        let t = std::fs::read_to_string(paths::watch_list()).unwrap_or_default();
        self.games = t
            .lines()
            .filter_map(|l| {
                let f = tsv::parse(l);
                Some(Entry { key: f.first()?.clone(), dir: f.get(1)?.into(), exe: f.get(2)?.into(), real: f.get(4).map(Into::into).unwrap_or_default() })
            })
            .collect();
    }

    fn read_config(&mut self, hwnd: HWND) {
        let t = std::fs::read_to_string(paths::agent_config()).unwrap_or_default();
        let get = |k: &str| t.lines().map(tsv::parse).find(|f| f[0] == k).and_then(|f| f.get(1).cloned()).unwrap_or_default();
        let keys = (get("hotkey-mods").parse().unwrap_or(0), get("hotkey-key").parse().unwrap_or(0));
        if keys != self.hotkey {
            unsafe {
                UnregisterHotKey(hwnd, HOTKEY);
                if keys.1 != 0 {
                    RegisterHotKey(hwnd, HOTKEY, keys.0 | MOD_NOREPEAT, keys.1);
                }
            }
            self.hotkey = keys;
        }
        let wanted = format!("{}|{}|{}", get("remote"), get("remote-port"), get("remote-key"));
        if wanted != self.server_config {
            self.server = None;
            let key = get("remote-key");
            if get("remote") == "1" && key.len() >= 16 {
                self.server = remote::Server::start(get("remote-port").parse().unwrap_or(47820), key, std::env::var_os("ARCGLOW_REMOTE_LOCAL").is_none()).ok();
            }
            self.server_config = wanted;
        }
        let tray = get("tray") != "0";
        if tray != self.tray {
            tray_icon(hwnd, tray);
            self.tray = tray;
        }
    }

    /// Which game does this process belong to?
    fn owner(&self, w: &Watched) -> Option<String> {
        let path = w.path()?;
        let file = path.file_name()?.to_string_lossy().into_owned();
        // The deepest matching folder wins, in case one game lives inside another's.
        let g = self
            .games
            .iter()
            .filter(|g| proc::is_inside(&path, &g.dir) || proc::is_inside(&path, &g.real))
            .max_by_key(|g| g.dir.as_os_str().len())?;
        let is_main = g.exe.file_name().is_some_and(|e| e.eq_ignore_ascii_case(&file));
        (is_main || !is_helper(&file)).then(|| g.key.clone())
    }

    fn check(&mut self, pid: u32) {
        if pid == 0 || self.watched.iter().any(|w| w.pid == pid) {
            return;
        }
        let Some(w) = Watched::open(pid) else { return };
        if let Some(key) = self.owner(&w) {
            if self.tracker.seen(&key, pid, now()) {
                // Written at once, so an open app shows it as playing.
                self.beat();
                ipc::signal("Refresh");
            }
            // Windows can wait on at most 64 things at once.
            if self.watched.len() < 60 {
                self.watched.push(w);
            }
        }
    }

    fn sweep(&mut self) {
        for e in proc::list() {
            self.check(e.pid);
        }
    }

    fn foreground(&mut self, hwnd: HWND) {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        self.check(pid);
        self.tracker.foreground(pid, now());
    }

    fn exited(&mut self, index: usize) {
        let w = self.watched.remove(index);
        self.tracker.exited(w.pid, now());
        // The game's other processes may already be running.
        self.sweep();
    }

    fn tick(&mut self) {
        if self.tracker.needs_polling() {
            self.sweep();
        }
        let t = now();
        for e in self.tracker.tick(t) {
            match e {
                Event::Ended(s) => self.ended(s),
                Event::NeverStarted(p) => {
                    self.restore_boost(&p.game);
                    if p.reopen {
                        open_app(&["--not-started", &p.game]);
                    }
                }
            }
        }
        if !self.tracker.sessions.is_empty() && t - self.beat_at >= 60 {
            self.beat();
        }
    }

    /// Note what is being played, in case the PC loses power.
    fn beat(&mut self) {
        self.beat_at = now();
        let s: String = self.tracker.sessions.iter().map(|s| line(s) + "\n").collect();
        let _ = files::write_atomic(&paths::heartbeat(), s.as_bytes());
    }

    fn ended(&mut self, s: tracker::Session) {
        let kept = s.total() >= TOO_SHORT;
        if kept {
            let _ = files::append_line(&paths::journal(), &line(&s));
        }
        self.restore_boost(&s.game);
        if self.tracker.sessions.is_empty() {
            let _ = std::fs::remove_file(paths::heartbeat());
            trim();
        } else {
            self.beat_at = 0;
        }
        if s.reopen {
            open_app(if kept { &["--back-from"] } else { &["--not-started"] }.iter().copied().chain([s.game.as_str()]).collect::<Vec<_>>().as_slice());
        } else {
            ipc::signal("Refresh");
        }
    }

    fn restore_boost(&self, game: &str) {
        let others = self.tracker.sessions.iter().any(|s| s.game != game);
        if boost::State::load().is_some_and(|b| b.game == game || !others) {
            boost::restore();
        }
    }

    /// Sleep forever unless something needs a clock.
    fn timeout(&self) -> u32 {
        if self.tracker.needs_polling() {
            1500
        } else if !self.tracker.sessions.is_empty() {
            60_000
        } else {
            INFINITE
        }
    }
}

fn line(s: &tracker::Session) -> String {
    tsv::line(&[&s.game, &s.started.to_string(), &s.total().to_string(), &s.active.min(s.total()).to_string()])
}

fn open_app(args: &[&str]) {
    let _ = proc::spawn(&paths::sibling(ipc::APP_EXE), args);
}

/// Hand unused memory back to Windows.
fn trim() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

/// A session was running when the PC lost power: keep what the last heartbeat knew.
fn recover() {
    if let Ok(t) = std::fs::read_to_string(paths::heartbeat()) {
        for l in t.lines() {
            let long_enough = tsv::parse(l).get(2).and_then(|v| v.parse::<i64>().ok()).is_some_and(|t| t >= TOO_SHORT);
            if long_enough {
                let _ = files::append_line(&paths::journal(), l);
            }
        }
        let _ = std::fs::remove_file(paths::heartbeat());
    }
}

fn tray_icon(hwnd: HWND, show: bool) {
    unsafe {
        let mut d: NOTIFYICONDATAW = std::mem::zeroed();
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = hwnd;
        d.uID = 1;
        if show {
            d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            d.uCallbackMessage = TRAY;
            d.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _);
            if d.hIcon.is_null() {
                d.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
            for (i, c) in wide(APP_NAME).into_iter().enumerate().take(127) {
                d.szTip[i] = c;
            }
            Shell_NotifyIconW(NIM_ADD, &d);
        } else {
            Shell_NotifyIconW(NIM_DELETE, &d);
        }
    }
}

fn menu(hwnd: HWND) {
    unsafe {
        let m = CreatePopupMenu();
        for (id, t) in [(1, "Open Arcglow"), (2, "Quick launch"), (0, ""), (3, "Quit")] {
            AppendMenuW(m, if id == 0 { MF_SEPARATOR } else { MF_STRING }, id, wide(t).as_ptr());
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // Without this the menu stays open when you click elsewhere.
        SetForegroundWindow(hwnd);
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, hwnd, std::ptr::null());
        DestroyMenu(m);
        match c {
            1 => open_app(&[]),
            2 => open_app(&["--summon"]),
            3 => PostQuitMessage(0),
            _ => {}
        }
    }
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    AGENT.with(|a| {
        if let Ok(mut a) = a.try_borrow_mut() {
            a.foreground(hwnd);
        }
    });
}

fn command(f: &[String], hwnd: HWND) -> bool {
    let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
    AGENT.with(|a| {
        let Ok(mut a) = a.try_borrow_mut() else { return false };
        match at(0) {
            "play" => {
                a.read_games();
                a.tracker.expect(at(1), at(2) == "1", now());
            }
            // The game couldn't be started after all.
            "cancel" => a.tracker.pending.retain(|p| p.game != at(1)),
            "reload" => {
                a.read_games();
                a.read_config(hwnd);
            }
            "quit" => unsafe { PostQuitMessage(0) },
            _ => return false,
        }
        true
    })
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let d = &*(l as *const COPYDATASTRUCT);
            if d.dwData != 1 || d.cbData > 4096 || d.lpData.is_null() {
                return 0;
            }
            let b = std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize);
            command(&tsv::parse(&String::from_utf8_lossy(b)), hwnd) as LRESULT
        }
        WM_HOTKEY => {
            // The app may be behind other windows, and only we may pass the front spot on.
            AllowSetForegroundWindow(ASFW_ANY);
            if !ipc::signal("Summon") {
                open_app(&["--summon"]);
            }
            0
        }
        TRAY => {
            match l as u32 {
                WM_LBUTTONUP => open_app(&[]),
                WM_RBUTTONUP => menu(hwnd),
                _ => {}
            }
            0
        }
        // Signing out or shutting down mid-game: keep the session and undo Boost now.
        WM_ENDSESSION if w != 0 => {
            AGENT.with(|a| {
                if let Ok(a) = a.try_borrow() {
                    let s: String = a.tracker.sessions.iter().map(|s| line(s) + "\n").collect();
                    if !s.is_empty() {
                        let _ = files::write_atomic(&paths::heartbeat(), s.as_bytes());
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

fn main() {
    if std::env::args().any(|a| a == "--quit") {
        ipc::send(&["quit"]);
        return;
    }
    paths::settle_in();
    let Some(_only) = ipc::own_signal("AgentRunning") else { return };
    recover();
    // A leftover file means the PC went down before Boost could tidy up.
    boost::restore();
    unsafe {
        let class = wide(ipc::scoped("Agent"));
        let inst = GetModuleHandleW(std::ptr::null());
        let mut c: WNDCLASSW = std::mem::zeroed();
        c.lpfnWndProc = Some(window);
        c.hInstance = inst;
        c.lpszClassName = class.as_ptr();
        RegisterClassW(&c);
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), inst, std::ptr::null());
        if hwnd.is_null() {
            return;
        }
        HWND_SELF.set(hwnd);
        AGENT.with(|a| {
            let mut a = a.borrow_mut();
            a.read_games();
            a.read_config(hwnd);
            // A game may already be running, started some other way.
            a.sweep();
        });
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), Some(on_foreground), 0, 0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        trim();
        run();
        AGENT.with(|a| {
            let mut a = a.borrow_mut();
            a.server = None;
            if a.tray {
                tray_icon(hwnd, false);
            }
            for s in std::mem::take(&mut a.tracker.sessions) {
                if s.total() >= TOO_SHORT {
                    let _ = files::append_line(&paths::journal(), &line(&s));
                }
            }
        });
        let _ = std::fs::remove_file(paths::heartbeat());
        boost::restore();
    }
}

unsafe fn run() {
    let mut msg: MSG = std::mem::zeroed();
    let mut beat = std::time::Instant::now();
    loop {
        let (handles, timeout) = AGENT.with(|a| {
            let a = a.borrow();
            (a.watched.iter().map(|w| w.handle).collect::<Vec<_>>(), a.timeout())
        });
        let r = MsgWaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, timeout, QS_ALLINPUT);
        let i = r.wrapping_sub(WAIT_OBJECT_0) as usize;
        if i < handles.len() {
            AGENT.with(|a| a.borrow_mut().exited(i));
        }
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Messages can arrive in bursts; the clock work needs doing at most once a second.
        if beat.elapsed().as_millis() >= 1000 || i < handles.len() {
            beat = std::time::Instant::now();
            AGENT.with(|a| a.borrow_mut().tick());
        }
    }
}

