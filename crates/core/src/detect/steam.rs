use super::{Detected, Source};
use crate::vdf;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

pub fn root() -> Option<PathBuf> {
    let k = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").ok()?;
    let p: String = k.get_value("SteamPath").ok()?;
    Some(PathBuf::from(p.replace('/', "\\"))).filter(|p| p.is_dir())
}

pub fn detect() -> Vec<Detected> {
    root().map(|r| scan(&r)).unwrap_or_default()
}

pub fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut out = vec![steam.to_path_buf()];
    for p in ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"] {
        let Ok(t) = std::fs::read_to_string(steam.join(p)) else { continue };
        let m = vdf::parse(&t);
        let Some(lib) = m.map("libraryfolders") else { continue };
        for (_, f) in lib.maps() {
            if let Some(p) = f.text("path").map(PathBuf::from) {
                if !out.iter().any(|o| super::same_dir(o, &p)) {
                    out.push(p);
                }
            }
        }
        // Before 2021 the entries were plain "1" "D:\\Library" pairs.
        for (k, v) in &lib.0 {
            if let (true, vdf::Value::Text(p)) = (k.parse::<u32>().is_ok(), v) {
                let p = PathBuf::from(p);
                if !out.iter().any(|o| super::same_dir(o, &p)) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Steam lists its own runtimes as if they were games.
fn is_tool(appid: u32, name: &str) -> bool {
    matches!(appid, 228980 | 1070560 | 1391110 | 1628350 | 1493710 | 4183110)
        || name.starts_with("Proton ")
        || name.starts_with("Steam Linux Runtime")
        || name.starts_with("Steamworks Common")
}

pub fn scan(steam: &Path) -> Vec<Detected> {
    let times = play_times(steam);
    let mut out = Vec::new();
    for lib in libraries(steam) {
        let apps = lib.join("steamapps");
        let Ok(rd) = std::fs::read_dir(&apps) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !(n.starts_with("appmanifest_") && n.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read(e.path()) else { continue };
            if let Some(d) = manifest(&String::from_utf8_lossy(&t), &apps, &times) {
                out.push(d);
            }
        }
    }
    out
}

fn manifest(text: &str, apps: &Path, times: &HashMap<u32, (i64, i64)>) -> Option<Detected> {
    let m = vdf::parse(text);
    let a = m.map("appstate")?;
    let id: u32 = a.text("appid")?.parse().ok()?;
    let name = a.text("name").unwrap_or_default();
    if is_tool(id, name) {
        return None;
    }
    // Bit 4 means fully installed. Without it the game is still downloading or was removed.
    if a.num("stateflags").unwrap_or(0) & 4 == 0 {
        return None;
    }
    let dir = apps.join("common").join(a.text("installdir")?);
    if !dir.is_dir() {
        return None;
    }
    let name = if name.is_empty() { a.text("installdir")? } else { name };
    let mut d = Detected::new(Source::Steam, id.to_string(), name, dir);
    d.launch = Some(format!("steam://rungameid/{id}"));
    d.steam_appid = Some(id);
    d.size = a.num("sizeondisk").filter(|s| *s > 0).map(|s| s as u64);
    let (played, minutes) = times.get(&id).copied().unwrap_or_default();
    d.last_played = Some(a.num("lastplayed").unwrap_or(0).max(played)).filter(|t| *t > 0);
    d.playtime = Some(minutes * 60).filter(|t| *t > 0);
    Some(d)
}

/// Last played and minutes per game, from the account that signed in most recently.
pub fn play_times(steam: &Path) -> HashMap<u32, (i64, i64)> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in std::fs::read_dir(steam.join("userdata")).into_iter().flatten().flatten() {
        let p = e.path().join("config/localconfig.vdf");
        if let Ok(t) = p.metadata().and_then(|m| m.modified()) {
            if best.as_ref().is_none_or(|(b, _)| t > *b) {
                best = Some((t, p));
            }
        }
    }
    let Some(t) = best.and_then(|(_, p)| std::fs::read(p).ok()) else { return HashMap::new() };
    let m = vdf::parse(&String::from_utf8_lossy(&t));
    let Some(apps) = m.path(&["userlocalconfigstore", "software", "valve", "steam", "apps"]) else { return HashMap::new() };
    apps.maps()
        .filter_map(|(id, a)| {
            let v = (a.num("lastplayed").unwrap_or(0), a.num("playtime").unwrap_or(0));
            (v != (0, 0)).then_some((id.parse().ok()?, v))
        })
        .collect()
}

/// A program the player added to Steam by hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub name: String,
    pub exe: PathBuf,
    pub args: String,
}

/// Everyone's own shortcuts whose program still exists.
pub fn shortcuts(steam: &Path) -> Vec<Shortcut> {
    let mut out: Vec<Shortcut> = Vec::new();
    for e in std::fs::read_dir(steam.join("userdata")).into_iter().flatten().flatten() {
        let Ok(b) = std::fs::read(e.path().join("config/shortcuts.vdf")) else { continue };
        let m = vdf::parse_binary(&b);
        let Some(all) = m.map("shortcuts") else { continue };
        for (_, s) in all.maps() {
            let (Some(name), Some(exe)) = (s.text("appname"), s.text("exe")) else { continue };
            // Steam keeps the path in quotes, sometimes with arguments behind it.
            let exe = PathBuf::from(exe.trim().trim_start_matches('"').split('"').next().unwrap_or_default());
            let new = Shortcut { name: name.into(), exe, args: s.text("launchoptions").unwrap_or_default().into() };
            if new.exe.is_file() && !out.iter().any(|o| super::same_dir(&o.exe, &new.exe)) {
                out.push(new);
            }
        }
    }
    out
}

/// Art Steam already downloaded, so covers can show before any network request.
pub fn cached_art(steam: &Path, appid: u32, file: &str) -> Option<PathBuf> {
    let dir = steam.join("appcache/librarycache").join(appid.to_string());
    let direct = dir.join(file);
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path().join(file)).find(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(d: &Path, id: u32, name: &str, flags: u32, make_dir: bool) {
        let a = d.join("steamapps");
        std::fs::create_dir_all(a.join("common")).unwrap();
        if make_dir {
            std::fs::create_dir_all(a.join("common").join(name)).unwrap();
        }
        std::fs::write(a.join(format!("appmanifest_{id}.acf")), format!(
            "\"AppState\"\n{{\n\t\"appid\"\t\"{id}\"\n\t\"name\"\t\"{name}\"\n\t\"StateFlags\"\t\"{flags}\"\n\t\"installdir\"\t\"{name}\"\n\t\"SizeOnDisk\"\t\"1000\"\n\t\"LastPlayed\"\t\"50\"\n}}"
        )).unwrap();
    }

    #[test]
    fn own_shortcuts_are_read() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("Game.exe");
        std::fs::write(&exe, b"x").unwrap();
        let mut b = b"\0shortcuts\0".to_vec();
        for (i, (n, p)) in [("My Game", exe.to_str().unwrap()), ("Gone", r"C:\nowhere\gone.exe")].iter().enumerate() {
            b.extend(format!("\0{i}\0\x01AppName\0{n}\0\x01Exe\0\"{p}\"\0\x01LaunchOptions\0-windowed\0\x08").into_bytes());
        }
        b.extend([8, 8]);
        let d = t.path().join("userdata/1/config");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("shortcuts.vdf"), b).unwrap();
        assert_eq!(shortcuts(t.path()), [Shortcut { name: "My Game".into(), exe, args: "-windowed".into() }]);
    }

    #[test]
    fn reads_every_library_and_skips_what_cannot_be_played() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        lib(a.path(), 620, "Portal 2", 4, true);
        lib(a.path(), 228980, "Steamworks Common Redistributables", 4, true);
        lib(b.path(), 440, "Needs Update", 6, true);
        lib(b.path(), 441, "Still Downloading", 1026, true);
        lib(b.path(), 442, "Folder Gone", 4, false);
        std::fs::write(a.path().join("steamapps/libraryfolders.vdf"), format!(
            "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} \"2\" {{ \"path\" \"Q:\\\\Unplugged\" }} }}",
            a.path().to_string_lossy().replace('\\', "\\\\"), b.path().to_string_lossy().replace('\\', "\\\\"),
        )).unwrap();
        let u = a.path().join("userdata/1/config");
        std::fs::create_dir_all(&u).unwrap();
        std::fs::write(u.join("localconfig.vdf"), "\"UserLocalConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"620\" { \"LastPlayed\" \"70\" \"Playtime\" \"90\" } } } } } }").unwrap();
        let mut v = scan(a.path());
        v.sort_by(|x, y| x.name.cmp(&y.name));
        assert_eq!(v.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Needs Update", "Portal 2"]);
        let p = &v[1];
        assert_eq!((p.playtime, p.last_played, p.size), (Some(5400), Some(70), Some(1000)));
        assert_eq!(p.launch.as_deref(), Some("steam://rungameid/620"));
        assert_eq!(p.key(), "steam:620");
    }
}
