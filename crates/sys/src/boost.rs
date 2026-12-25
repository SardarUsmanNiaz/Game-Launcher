//! Boost: give a game more of the PC while it runs, then put everything back.
//!
//! The original state is written to disk *before* anything changes. If the PC
//! loses power mid-game, the next start finds that file and restores from it.
//! The game itself is never touched; Boost only makes everything else step back.

use crate::proc::{self, Watched};
use crate::{files, paths, power, tsv};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetPriorityClass, GetProcessInformation, OpenProcess, ProcessPowerThrottling, SetPriorityClass,
    SetProcessInformation, IDLE_PRIORITY_CLASS, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, GW_OWNER, WM_CLOSE,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub high_performance: bool,
    pub slow_background: bool,
    /// Program file names, such as `chrome.exe`, to close while playing.
    pub close: Vec<String>,
}

impl Profile {
    pub fn is_empty(&self) -> bool {
        !self.high_performance && !self.slow_background && self.close.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Power { previous: String },
    Slowed { pid: u32, started: u64, name: String, priority: u32, control: u32, state: u32 },
    Closed { path: PathBuf },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub game: String,
    pub changes: Vec<Change>,
}

impl State {
    pub fn to_text(&self) -> String {
        let mut out = tsv::line(&["game", &self.game]) + "\n";
        for c in &self.changes {
            out += &match c {
                Change::Power { previous } => tsv::line(&["power", previous]),
                Change::Slowed { pid, started, name, priority, control, state } => tsv::line(&[
                    "slowed", &pid.to_string(), &started.to_string(), name, &priority.to_string(), &control.to_string(),
                    &state.to_string(),
                ]),
                Change::Closed { path } => tsv::line(&["closed", &path.to_string_lossy()]),
            };
            out.push('\n');
        }
        out
    }

    pub fn from_text(text: &str) -> Self {
        let mut s = State::default();
        for l in text.lines() {
            let f = tsv::parse(l);
            let at = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
            match at(0) {
                "game" => s.game = at(1).into(),
                "power" => s.changes.push(Change::Power { previous: at(1).into() }),
                "closed" => s.changes.push(Change::Closed { path: at(1).into() }),
                "slowed" => {
                    if let (Ok(pid), Ok(started), Ok(priority), Ok(control), Ok(state)) =
                        (at(1).parse(), at(2).parse(), at(4).parse(), at(5).parse(), at(6).parse())
                    {
                        s.changes.push(Change::Slowed { pid, started, name: at(3).into(), priority, control, state });
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn load() -> Option<Self> {
        std::fs::read_to_string(paths::boost_state()).ok().map(|t| Self::from_text(&t))
    }
}

/// Apps that must keep full speed while playing: voice, capture, input and audio tools,
/// store clients the game may depend on, and anti-cheat.
const LEAVE_ALONE: &[&str] = &[
    "discord", "teamspeak", "ts3client", "mumble", "obs64", "obs32", "streamlabs", "medal", "outplayed", "steam",
    "steamwebhelper", "gameoverlayui", "epicgameslauncher", "epicwebhelper", "eadesktop", "eabackgroundservice",
    "ubisoftconnect", "upc", "uplaywebcore", "galaxyclient", "riotclientservices", "battle.net", "vgc", "vgtray",
    "easyanticheat", "beservice", "faceit", "voicemeeter", "audiodg", "icue", "lghub", "razer", "rtss",
    "msiafterburner", "nvidia", "nvcontainer", "radeonsoftware", "amdrsserv", "explorer", "sharex", "wallpaper",
    "ctfmon", "textinputhost", "spotify", "vrserver", "vrmonitor", "virtualdesktop",
];

pub fn should_leave_alone(exe_name: &str) -> bool {
    let n = exe_name.to_ascii_lowercase();
    n.starts_with("arcglow") || LEAVE_ALONE.iter().any(|k| n.starts_with(k))
}

fn slow_candidates(game_dir: Option<&Path>, close: &[String]) -> Vec<Change> {
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| r"C:\Windows".into());
    let me = unsafe { GetCurrentProcessId() };
    let mut out = Vec::new();
    let of_game = game_dir.map(proc::belongs_to);
    for e in proc::list() {
        if e.pid <= 4 || e.pid == me || should_leave_alone(&e.name) || close.iter().any(|c| c.eq_ignore_ascii_case(&e.name)) {
            continue;
        }
        let Some(w) = Watched::open(e.pid) else { continue };
        let Some(path) = w.path() else { continue };
        if proc::is_inside(&path, &windows) || of_game.as_ref().is_some_and(|f| f(&path)) {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, e.pid);
            if h.is_null() {
                continue;
            }
            let priority = GetPriorityClass(h);
            let mut t: PROCESS_POWER_THROTTLING_STATE = std::mem::zeroed();
            t.Version = PROCESS_POWER_THROTTLING_CURRENT_VERSION;
            let size = std::mem::size_of_val(&t) as u32;
            if GetProcessInformation(h, ProcessPowerThrottling, &mut t as *mut _ as _, size) == 0 {
                (t.ControlMask, t.StateMask) = (0, 0);
            }
            CloseHandle(h);
            if priority != 0 {
                out.push(Change::Slowed {
                    pid: e.pid, started: w.started(), name: e.name, priority, control: t.ControlMask, state: t.StateMask,
                });
            }
        }
    }
    out
}

fn throttle(pid: u32, started: u64, priority: u32, control: u32, state: u32) -> bool {
    // The pid may have been handed to a different program since we looked.
    if Watched::open(pid).map(|w| w.started()) != Some(started) {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let t = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: control, StateMask: state,
        };
        let a = SetProcessInformation(h, ProcessPowerThrottling, &t as *const _ as _, std::mem::size_of_val(&t) as u32);
        let b = SetPriorityClass(h, priority);
        CloseHandle(h);
        a != 0 && b != 0
    }
}

/// What Boost did, in words a player can check.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub power: Option<String>,
    pub slowed: usize,
    pub closed: Vec<String>,
    pub refused: Vec<String>,
}

pub fn apply(game: &str, profile: &Profile, game_dir: Option<&Path>) -> std::io::Result<Report> {
    // Never stack two boosts: the second would record the first's changes as the original state.
    restore();
    let mut report = Report::default();
    if profile.is_empty() {
        return Ok(report);
    }
    let mut state = State { game: game.into(), changes: Vec::new() };
    let target = power::HIGH_PERFORMANCE;
    let switch = profile.high_performance
        && power::exists(&target)
        && !power::high_performance_hurts(&power::cpu_name())
        && power::active().is_some_and(|g| !power::same(&g, &target));
    if switch {
        if let Some(g) = power::active() {
            state.changes.push(Change::Power { previous: power::format_guid(&g) });
        }
    }
    let to_close: Vec<_> = windowed_apps()
        .into_iter()
        .filter(|a| profile.close.iter().any(|c| c.eq_ignore_ascii_case(&a.exe_name())))
        .collect();
    for a in &to_close {
        if !state.changes.contains(&Change::Closed { path: a.path.clone() }) {
            state.changes.push(Change::Closed { path: a.path.clone() });
        }
    }
    if profile.slow_background {
        state.changes.extend(slow_candidates(game_dir, &profile.close));
    }
    files::write_atomic(&paths::boost_state(), state.to_text().as_bytes())?;

    if switch && power::set_active(&target) {
        report.power = power::name(&target);
    }
    for a in &to_close {
        unsafe { PostMessageW(a.hwnd as HWND, WM_CLOSE, 0, 0) };
    }
    for c in &state.changes {
        if let Change::Slowed { pid, started, .. } = c {
            let on = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
            report.slowed += throttle(*pid, *started, IDLE_PRIORITY_CLASS, on, on) as usize;
        }
    }
    if !to_close.is_empty() {
        // Apps with unsaved work may ask first. Those stay open; nothing is ever killed.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < deadline && to_close.iter().any(|a| Watched::open(a.pid).is_some_and(|w| w.path().is_some() && alive(&w))) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        for a in &to_close {
            let still = Watched::open(a.pid).is_some_and(|w| alive(&w));
            let list = if still { &mut report.refused } else { &mut report.closed };
            if !list.contains(&a.title_or_name()) {
                list.push(a.title_or_name());
            }
            if still {
                state.changes.retain(|c| *c != Change::Closed { path: a.path.clone() });
            }
        }
        files::write_atomic(&paths::boost_state(), state.to_text().as_bytes())?;
    }
    Ok(report)
}

fn alive(w: &Watched) -> bool {
    unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(w.handle, 0) != 0 }
}

/// Put everything back. Safe to call at any time, including when nothing changed.
pub fn restore() -> bool {
    let Some(state) = State::load() else { return false };
    let running: Vec<PathBuf> = proc::list().iter().filter_map(|e| proc::path_of(e.pid)).collect();
    for c in &state.changes {
        match c {
            Change::Power { previous } => {
                if let Some(g) = power::parse_guid(previous) {
                    power::set_active(&g);
                }
            }
            Change::Slowed { pid, started, priority, control, state, .. } => {
                throttle(*pid, *started, *priority, *control, *state);
            }
            Change::Closed { path } => {
                if path.exists() && !running.iter().any(|r| r == path) {
                    let _ = proc::open(&path.to_string_lossy(), None, path.parent(), false);
                }
            }
        }
    }
    let _ = std::fs::remove_file(paths::boost_state());
    true
}

#[derive(Clone, Debug)]
pub struct App {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub path: PathBuf,
}

impl App {
    pub fn exe_name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
    pub fn title_or_name(&self) -> String {
        self.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.title.clone())
    }
}

/// Apps with a real window on the desktop: the ones a player might pick to close.
pub fn windowed_apps() -> Vec<App> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> i32 {
        let out = &mut *(out as *mut Vec<App>);
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() || GetWindowTextLengthW(hwnd) == 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut buf = [0u16; 256];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if let Some(path) = proc::path_of(pid) {
            out.push(App { hwnd: hwnd as isize, pid, title: crate::from_wide(&buf), path });
        }
        1
    }
    let mut out: Vec<App> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut out as *mut _ as LPARAM) };
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    out.retain(|a| !proc::is_inside(&a.path, Path::new(&windows)) && !a.exe_name().to_lowercase().starts_with("arcglow"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_survives_a_restart() {
        let s = State {
            game: "steam:620".into(),
            changes: vec![
                Change::Power { previous: "381b4222-f694-41f0-9685-ff5bb260df2e".into() },
                Change::Slowed { pid: 12, started: 99, name: "some app.exe".into(), priority: 32, control: 1, state: 0 },
                Change::Closed { path: r"C:\Program Files\Browser\b.exe".into() },
            ],
        };
        assert_eq!(State::from_text(&s.to_text()), s);
    }

    #[test]
    fn damaged_state_keeps_the_readable_part() {
        let s = State::from_text("game\tx\nslowed\tnot-a-pid\npower\t381b4222-f694-41f0-9685-ff5bb260df2e\n???");
        assert_eq!(s.changes.len(), 1);
    }

    #[test]
    fn voice_chat_and_our_own_programs_keep_full_speed() {
        assert!(should_leave_alone("Discord.exe"));
        assert!(should_leave_alone("arcglow-agent.exe"));
        assert!(should_leave_alone("EasyAntiCheat_EOS.exe"));
        assert!(!should_leave_alone("chrome.exe"));
    }
}
