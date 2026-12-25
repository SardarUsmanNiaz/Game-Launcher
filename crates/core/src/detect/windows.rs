//! Clues Windows itself keeps about games that belong to no store.

use super::Values;
use crate::knowledge::Knowledge;
use crate::{names, scan};
use std::path::{Path, PathBuf};

/// Programs the Xbox Game Bar has seen running as games. Old entries stay forever,
/// so only files that still exist are returned.
pub fn game_bar_programs() -> Vec<PathBuf> {
    super::user_subkeys(r"System\GameConfigStore\Children")
        .iter()
        .filter_map(|v| v.get("MatchedExeFullPath").map(PathBuf::from))
        .filter(|p| p.is_file())
        .collect()
}

/// Folders worth suggesting on first run: where games without a store actually live.
pub fn suggest_folders(claimed: &dyn Fn(&Path) -> bool, kb: &Knowledge) -> Vec<PathBuf> {
    let mut games: Vec<PathBuf> = game_bar_programs().iter().filter_map(|e| scan::game_root(e)).collect();
    for p in super::installed_programs() {
        if let Some(d) = installed_game(&p, kb) {
            games.push(d);
        }
    }
    games.retain(|g| !claimed(g));
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if p.is_dir() && !is_unsafe(&p) && !out.iter().any(|o| super::same_dir(o, &p) || crate::sys::proc::is_inside(&p, o)) {
            out.push(p);
        }
    };
    for g in &games {
        if let Some(parent) = g.parent() {
            add(parent.to_path_buf());
        }
    }
    for d in drives() {
        for n in ["Games", "Game", "PC Games", "My Games", "XboxGames"] {
            let p = d.join(n);
            if p.is_dir() && n != "XboxGames" {
                add(p);
            }
        }
    }
    out
}

/// An installed-apps entry that is a game: its folder must exist, and the name must be known
/// or the folder must show a game engine. That filters out browsers, drivers and old ghosts.
fn installed_game(p: &Values, kb: &Knowledge) -> Option<PathBuf> {
    let dir = PathBuf::from(p.get("InstallLocation")?.trim_matches('"'));
    if !dir.is_dir() || p.get("SystemComponent") == Some("1") {
        return None;
    }
    let known = kb.by_name(p.get("DisplayName")?).is_some() || !kb.by_dir(&dir.file_name()?.to_string_lossy()).is_empty();
    (known && scan::inspect(&dir, kb).is_some_and(|f| f.looks_like_game)).then_some(dir)
}

/// Places that must never be scanned as a games folder or offered for deletion.
pub fn is_unsafe(p: &Path) -> bool {
    if p.parent().is_none() || p.components().count() < 2 {
        return true;
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let system = [env("SystemRoot"), env("ProgramFiles"), env("ProgramFiles(x86)"), env("ProgramData"), env("USERPROFILE"), env("APPDATA"), env("LOCALAPPDATA"), env("PUBLIC")];
    let up = env("USERPROFILE");
    let personal = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music", "OneDrive", "AppData", "Saved Games"];
    system.iter().flatten().any(|s| super::same_dir(s, p) || crate::sys::proc::is_inside(s, p))
        || env("SystemRoot").is_some_and(|w| crate::sys::proc::is_inside(p, &w))
        || up.is_some_and(|u| personal.iter().any(|n| super::same_dir(&u.join(n), p)))
}

pub fn drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let bits = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|i| bits & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i as u8) as char))
        // 3 is a fixed disk, 2 is removable. Network drives are left out: too slow to probe.
        .filter(|d| matches!(unsafe { GetDriveTypeW(arcglow_sys::wide(d).as_ptr()) }, 2 | 3))
        .map(PathBuf::from)
        .collect()
}

/// Uninstaller registered for a folder, if the game came with one.
pub fn uninstaller(dir: &Path) -> Option<String> {
    super::installed_programs().into_iter().find_map(|p| {
        let at = PathBuf::from(p.get("InstallLocation")?.trim_matches('"'));
        super::same_dir(&at, dir).then(|| p.get("UninstallString").map(str::to_string))?
    })
}

/// Last time each program was opened from Explorer or the Start menu.
pub fn last_opened() -> Vec<(PathBuf, i64)> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let mut out = Vec::new();
    let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist") else { return out };
    for g in k.enum_keys().flatten() {
        let Ok(c) = k.open_subkey(format!(r"{g}\Count")) else { continue };
        for (n, v) in c.enum_values().flatten() {
            if v.bytes.len() < 68 {
                continue;
            }
            let name: String = n.chars().map(rot13).collect();
            let ft = i64::from_le_bytes(v.bytes[60..68].try_into().unwrap());
            if ft > 0 && name.to_lowercase().ends_with(".exe") && name.as_bytes().get(1) == Some(&b':') {
                out.push((PathBuf::from(name), ft / 10_000_000 - 11_644_473_600));
            }
        }
    }
    out
}

fn rot13(c: char) -> char {
    match c {
        'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char,
        'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char,
        c => c,
    }
}

/// Used to recognise a game that moved: same program name and size somewhere new.
pub fn fingerprint(exe: &Path) -> Option<String> {
    let size = exe.metadata().ok()?.len();
    Some(format!("{}:{size}", names::key(&exe.file_name()?.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_places_are_off_limits() {
        for p in [r"C:\", r"C:\Windows", r"C:\Windows\System32", r"C:\Program Files", r"C:\Users"] {
            assert!(is_unsafe(Path::new(p)), "{p}");
        }
        let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        assert!(is_unsafe(&home) && is_unsafe(&home.join("Documents")));
        assert!(!is_unsafe(Path::new(r"D:\Games")));
        assert!(!is_unsafe(Path::new(r"C:\Program Files\Some Game")));
    }
}
