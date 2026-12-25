//! Starting games.

use crate::db::{Db, Game, Presence};
use crate::detect::Source;
use crate::library;
use crate::sys::{boost, ipc, power, proc};
use std::path::Path;

/// Boost choices as stored in the library: empty means "use my default".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoostChoice {
    pub power: bool,
    pub slow: bool,
    pub close: Vec<String>,
}

impl BoostChoice {
    pub fn parse(s: &str) -> Self {
        let mut b = Self::default();
        for p in s.split(';') {
            match p.trim() {
                "power" => b.power = true,
                "slow" => b.slow = true,
                p => {
                    if let Some(e) = p.strip_prefix("close:").filter(|e| !e.is_empty()) {
                        b.close.push(e.to_string());
                    }
                }
            }
        }
        b
    }

    /// `off` rather than nothing, because nothing means "follow the default".
    pub fn to_text(&self) -> String {
        let mut v: Vec<String> = Vec::new();
        if self.power {
            v.push("power".into());
        }
        if self.slow {
            v.push("slow".into());
        }
        v.extend(self.close.iter().map(|c| format!("close:{c}")));
        if v.is_empty() { "off".into() } else { v.join(";") }
    }

    /// What this game will really use.
    pub fn of(db: &Db, g: &Game) -> Self {
        if g.boost.is_empty() { Self::default_choice(db) } else { Self::parse(&g.boost) }
    }

    pub fn default_choice(db: &Db) -> Self {
        Self::parse(&db.setting("boost").unwrap_or_else(|| "off".into()))
    }

    pub fn profile(&self) -> boost::Profile {
        boost::Profile {
            // On these chips the high performance plan parks the wrong half and games lose speed.
            high_performance: self.power && !power::high_performance_hurts(&power::cpu_name()),
            slow_background: self.slow,
            close: self.close.clone(),
        }
    }
}

/// What will be opened: a store link, or a program with arguments and a folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Link(String),
    Program { exe: std::path::PathBuf, args: String, cwd: std::path::PathBuf, admin: bool },
}

pub fn target(g: &Game) -> Result<Target, String> {
    match g.presence {
        Presence::DriveMissing => return Err(format!("{} is on a drive that isn't connected. Plug it in and try again.", g.name)),
        Presence::Gone => return Err(format!("{} isn't installed any more.", g.name)),
        Presence::Installed => {}
    }
    if !g.launch.is_empty() {
        return Ok(Target::Link(match (g.source, g.args.trim()) {
            (Source::Steam, a) if !a.is_empty() => format!("steam://run/{}//{}/", g.source_id, crate::net::encode(a)),
            _ => g.launch.clone(),
        }));
    }
    let exe = g.exe_path().ok_or_else(|| format!("Arcglow doesn't know which program starts {}. Choose it on the game's page.", g.name))?;
    if !exe.is_file() {
        return Err(format!("{} is missing. Choose the right program on the game's page.", exe.display()));
    }
    let cwd = if g.cwd.is_empty() { exe.parent().unwrap_or(&g.dir).to_path_buf() } else { g.dir.join(&g.cwd) };
    if !cwd.is_dir() {
        return Err(format!("The start folder {} doesn't exist.", cwd.display()));
    }
    Ok(Target::Program { exe, args: g.args.trim().to_string(), cwd, admin: g.admin })
}

/// Start a game. `reopen` asks the agent to bring the app back when the game ends.
pub fn play(db: &Db, g: &Game, reopen: bool) -> Result<boost::Report, String> {
    let t = target(g)?;
    let _ = library::write_watch_list(db);
    // Without the agent the game still starts; only play time for this session is lost.
    let agent = ipc::ensure_agent() && ipc::send(&["play", &g.key, if reopen { "1" } else { "0" }]);
    let report = boost::apply(&g.key, &BoostChoice::of(db, g).profile(), Some(&g.dir)).unwrap_or_default();
    let r = match &t {
        Target::Link(l) => proc::open(l, None, None, false),
        Target::Program { exe, args, cwd, admin } => {
            proc::open(&exe.to_string_lossy(), (!args.is_empty()).then_some(args.as_str()), Some(cwd), *admin)
        }
    };
    if let Err(e) = r {
        boost::restore();
        if agent {
            ipc::send(&["cancel", &g.key]);
        }
        return Err(e);
    }
    Ok(report)
}

/// Is any program from this folder running right now?
pub fn is_running(dir: &Path) -> bool {
    let ours = proc::belongs_to(dir);
    !dir.as_os_str().is_empty() && proc::list().iter().filter_map(|e| proc::path_of(e.pid)).any(|p| ours(&p))
}

/// Split a registered uninstall command into program and arguments.
pub fn split_command(c: &str) -> Option<(String, String)> {
    let c = c.trim();
    if let Some(rest) = c.strip_prefix('"') {
        let (exe, args) = rest.split_once('"')?;
        return Some((exe.to_string(), args.trim().to_string()));
    }
    // Unquoted paths with spaces: the program ends at the first ".exe".
    let at = c.to_ascii_lowercase().find(".exe").map(|i| i + 4).or_else(|| c.find(' ')).unwrap_or(c.len());
    Some((c[..at].to_string(), c[at..].trim().to_string())).filter(|(e, _)| !e.is_empty())
}

/// Hand removal over to whoever installed the game.
pub fn uninstall_with_store(g: &Game) -> Result<String, String> {
    let open = |l: &str| proc::open(l, None, None, false);
    match g.source {
        Source::Steam => open(&format!("steam://uninstall/{}", g.source_id)).map(|_| "Steam is asking you to confirm.".into()),
        Source::Ubisoft => open(&format!("uplay://uninstall/{}", g.source_id)).map(|_| "Ubisoft Connect is asking you to confirm.".into()),
        Source::Epic => open("com.epicgames.launcher://store/library").map(|_| "Opened your Epic library. Choose Uninstall from the game's menu there.".into()),
        Source::Xbox => open("ms-settings:appsfeatures").map(|_| "Opened Windows' app list. Find the game there and choose Uninstall.".into()),
        _ => match crate::detect::windows::uninstaller(&g.dir).as_deref().and_then(split_command) {
            Some((exe, args)) => proc::open(&exe, (!args.is_empty()).then_some(args.as_str()), None, false).map(|_| "The game's own uninstaller is open.".into()),
            None => open("ms-settings:appsfeatures").map(|_| "Opened Windows' app list. Find the game there and choose Uninstall.".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boost_choices_round_trip() {
        let b = BoostChoice { power: true, slow: false, close: vec!["chrome.exe".into(), "slack.exe".into()] };
        assert_eq!(BoostChoice::parse(&b.to_text()), b);
        assert_eq!(BoostChoice::default().to_text(), "off");
        assert_eq!(BoostChoice::parse("off"), BoostChoice::default());
    }

    #[test]
    fn uninstall_commands_are_split_safely() {
        let s = |c| split_command(c).unwrap();
        assert_eq!(s(r#""C:\Games\A B\unins000.exe" /x"#), (r"C:\Games\A B\unins000.exe".into(), "/x".into()));
        assert_eq!(s(r"C:\Games\A B\unins000.exe /SILENT"), (r"C:\Games\A B\unins000.exe".into(), "/SILENT".into()));
        assert_eq!(s("MsiExec.exe /X{1}"), ("MsiExec.exe".into(), "/X{1}".into()));
        assert!(split_command("  ").is_none());
    }

    #[test]
    fn a_game_that_cannot_start_says_why() {
        let t = tempfile::tempdir().unwrap();
        let mut db = Db::memory().unwrap();
        crate::scan::tests::fake_exe(&t.path().join("Tiny/bin/Tiny.exe"), 40);
        let id = library::add_program(&mut db, &t.path().join("Tiny/bin/Tiny.exe"), &crate::knowledge::Knowledge::none()).unwrap();
        let g = db.game(id).unwrap().unwrap();
        let Target::Program { exe, cwd, .. } = target(&g).unwrap() else { panic!() };
        assert!(exe.ends_with("Tiny.exe") && cwd == exe.parent().unwrap());
        std::fs::remove_file(&exe).unwrap();
        assert!(target(&g).unwrap_err().contains("missing"));
        assert!(target(&Game { presence: Presence::DriveMissing, ..g }).unwrap_err().contains("isn't connected"));
    }
}
