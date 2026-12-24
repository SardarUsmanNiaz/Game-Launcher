//! Finding games in ordinary folders.
//!
//! For each folder: is this a game, a folder *of* games, or neither? And which
//! of its many programs is the one a player wants to start?

use crate::knowledge::{Known, Knowledge};
use crate::{names, pe};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Relative to the game folder.
    pub path: PathBuf,
    pub score: i32,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub dir: PathBuf,
    pub name: String,
    pub steam: Option<u32>,
    pub knowledge: Option<i64>,
    /// Best first. Never empty.
    pub candidates: Vec<Candidate>,
    /// Is there real evidence this is a game and not some other program?
    pub looks_like_game: bool,
}

impl Found {
    pub fn exe(&self) -> &Candidate {
        &self.candidates[0]
    }
}

const MAX_DEPTH: usize = 6;
/// Enough for any real layout, small enough that a wrong folder can't stall a scan.
const MAX_FOLDERS: usize = 1500;

/// Installers and runtimes. Never the game, whatever its title.
const NEVER: &[&str] = &["unins", "setup", "install", "redist", "vcred", "dxweb", "directx", "dotnet", "ndp4", "quicksfv", "prereq", "crashreport", "crashhandler"];

/// Programs that ship with games but aren't the game, unless the title uses the same word.
const JUNK: &[&str] = &[
    "crash", "report",
    "trainer", "cheat", "editor", "modkit", "server", "benchmark", "config", "settings", "language",
    "selector", "helper", "updater", "patch", "repair", "verify", "artwork", "soundtrack", "artbook", "7za", "unrar",
    "python", "ffmpeg", "cefprocess", "subprocess", "webhelper", "anticheat", "easyanti", "battleye", "beservice",
    "touchup", "cleanup", "activation", "register", "handler", "dump", "shadercompil", "notification",
    "overlay", "steamcmd", "protocol", "diagnos", "feedback", "telemetry", "bootstrapper", "ue4game", "wallpaper",
    "manual", "readme", "support", "tool", "test",
];

const SKIP_FOLDERS: &[&str] = &[
    "redist", "redists", "commonredist", "directx", "dotnet", "dotnetfx", "vcredist", "vcredists", "installer", "installers",
    "support", "easyanticheat", "easyanticheateos", "battleye", "nodvd", "crack", "bonus", "bonuscontent", "artbook", "soundtrack",
    "extras", "mods", "tools", "tool", "sdk", "editor", "logs", "saves", "savegames", "backup", "backups", "docs", "documentation",
    "manual", "prerequisites", "thirdparty", "uninstall", "uninstaller", "server", "dedicatedserver", "node_modules",
    "crashreporter", "movies", "video", "videos", "audio", "sound", "sounds", "textures", "shaders", "localization",
];

/// Folder names that hold a game's binaries, not a game of their own.
const BINARY_FOLDERS: &[&str] = &[
    "bin", "bin32", "bin64", "binaries", "win64", "win32", "wingdk", "win", "windows", "x64", "x86", "system", "game", "retail", "release", "shipping",
    "dx11", "dx12", "vulkan", "build", "app", "exe", "executable", "program", "client", "engine", "content", "data", "win64master", "win64mastermastersteampgo",
];

fn is_junk(stem: &str, title_key: &str) -> bool {
    let k = names::key(stem);
    NEVER.iter().any(|j| k.contains(j)) || JUNK.iter().any(|j| k.contains(j) && !title_key.contains(j))
}

fn skip_folder(name: &str) -> bool {
    let k = names::key(name);
    SKIP_FOLDERS.contains(&k.as_str()) || k.ends_with("fix") || k.starts_with("artwork") || name.starts_with(['.', '$'])
}

struct Walk {
    exes: Vec<(PathBuf, u64)>,
    /// Lowercase relative file names in the top two levels, for engine clues.
    clues: HashSet<String>,
    top_folders: Vec<String>,
}

fn walk(dir: &Path) -> Walk {
    let mut w = Walk { exes: vec![], clues: HashSet::new(), top_folders: vec![] };
    let mut queue = std::collections::VecDeque::from([(dir.to_path_buf(), 0usize)]);
    let mut seen = 0;
    while let Some((d, depth)) = queue.pop_front() {
        seen += 1;
        if seen > MAX_FOLDERS {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            // Links could lead anywhere, including back here.
            if t.is_symlink() {
                continue;
            }
            if depth < 2 {
                w.clues.insert(name.to_lowercase());
            }
            if t.is_dir() {
                if depth == 0 {
                    w.top_folders.push(name.clone());
                }
                if depth + 1 < MAX_DEPTH && !skip_folder(&name) {
                    queue.push_back((e.path(), depth + 1));
                }
            } else if name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                if let Ok(rel) = e.path().strip_prefix(dir) {
                    w.exes.push((rel.to_path_buf(), size));
                }
            }
        }
    }
    w
}

impl Walk {
    fn engine_clue(&self) -> bool {
        const FILES: &[&str] = &[
            "unityplayer.dll", "gameassembly.dll", "steam_api.dll", "steam_api64.dll", "eossdk-win64-shipping.dll", "galaxy64.dll",
            "bink2w64.dll", "binkw64.dll", "binkw32.dll", "fmod.dll", "fmodex.dll", "fmod64.dll", "dstorage.dll", "nvngx_dlss.dll", "d3d12core.dll",
            "sdl2.dll", "sl.interposer.dll", "libxess.dll", "oo2core_9_win64.dll", "amd_ags_x64.dll", "physxloader.dll", "xinput1_3.dll",
        ];
        FILES.iter().any(|f| self.clues.contains(*f))
            || (self.clues.contains("engine") && self.clues.contains("binaries"))
            || self.clues.iter().any(|c| {
                c.ends_with(".pak") || c.ends_with(".ucas") || c.ends_with(".vpk") || c.ends_with(".pck") || c.ends_with("_data") || c.ends_with(".bsa") || c.ends_with(".forge")
            })
    }
}

fn score(dir: &Path, rel: &Path, size: u64, title: &str, known: &[String], w: &Walk) -> Option<i32> {
    let stem = rel.file_stem()?.to_string_lossy().into_owned();
    let slashed = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    let mut s = 0;
    if known.iter().any(|k| *k == slashed) {
        s += 120;
    } else if known.iter().any(|k| k.rsplit('/').next() == slashed.rsplit('/').next()) {
        s += 70;
    }
    let title_key = names::key(title);
    if s == 0 && is_junk(&stem, &title_key) {
        return None;
    }
    let depth = rel.components().count() as i32 - 1;
    let k = names::key(&stem);
    let bare = k.trim_end_matches("win64shipping").trim_end_matches("win32shipping").trim_end_matches("x64").trim_end_matches("64");
    s += (names::similarity(bare, title) * 50.0) as i32;
    let ini = names::initials(title);
    if ini.len() >= 2 && (k == ini || (ini.len() >= 3 && k.starts_with(&ini))) {
        s += 45;
    }
    let mb = (size >> 20).max(1);
    s += (mb.ilog2() as i32 * 3).min(24);
    s -= depth * 5;
    // A small program at the top that starts the big one deeper down (every Unreal game).
    let shipping = w.exes.iter().any(|(p, _)| p.to_string_lossy().to_lowercase().ends_with("-shipping.exe"));
    if shipping {
        s += if depth == 0 { 45 } else if k.ends_with("shipping") { 20 } else { 0 };
    }
    if w.clues.contains(&format!("{}_data", stem.to_lowercase())) {
        s += 60;
    }
    if k.contains("launcher") && !title_key.contains("launcher") {
        s -= 25;
    }
    if k.contains("loader") || k.contains("benchmark") {
        s -= 20;
    }
    let full = dir.join(rel);
    match pe::is_windowed(&full) {
        Some(true) => s += 10,
        Some(false) => s -= 25,
        // Zero-byte or damaged file: not something that can be started.
        None => return None,
    }
    // Reading version info is the slow part, so only for plausible files.
    if s > 0 {
        let v = pe::version(&full);
        if !v.product.is_empty() && names::similarity(&v.product, title) > 0.6 {
            s += 20;
        }
    }
    Some(s)
}

/// Look at one folder as if it were a game. `None` if nothing in it can be played.
pub fn inspect(dir: &Path, kb: &Knowledge) -> Option<Found> {
    let w = walk(dir);
    examine(dir, w, kb)
}

fn examine(dir: &Path, w: Walk, kb: &Knowledge) -> Option<Found> {
    let folder = dir.file_name()?.to_string_lossy().into_owned();
    if w.exes.is_empty() {
        return None;
    }
    let known = identify(&folder, &w, kb);
    let known_exes: Vec<String> = known.as_ref().map(|k| kb.exes(k.id)).unwrap_or_default();
    let title = known.as_ref().map(|k| k.name.clone()).unwrap_or_else(|| names::tidy(&folder));
    let mut candidates: Vec<Candidate> = w
        .exes
        .iter()
        .filter_map(|(p, size)| Some(Candidate { path: p.clone(), size: *size, score: score(dir, p, *size, &title, &known_exes, &w)? }))
        .collect();
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.components().count().cmp(&b.path.components().count())).then_with(|| a.path.cmp(&b.path)));
    candidates.truncate(12);
    let best = candidates.first()?;
    // A folder called "New folder" says nothing, but the program inside usually does.
    let vague = known.is_none() && matches!(names::key(&folder).as_str(), "newfolder" | "game" | "games" | "bin" | "app" | "release" | "build" | "windows" | "win64");
    let mut name = title;
    if vague {
        let v = pe::version(&dir.join(&best.path));
        let from = if v.product.is_empty() { best.path.file_stem()?.to_string_lossy().into_owned() } else { v.product };
        name = names::tidy(&from);
    }
    let looks_like_game = known.is_some() || w.engine_clue();
    Some(Found { dir: dir.to_path_buf(), name, steam: known.as_ref().and_then(|k| k.steam), knowledge: known.map(|k| k.id), candidates, looks_like_game })
}

fn identify(folder: &str, w: &Walk, kb: &Knowledge) -> Option<Known> {
    let paths: Vec<String> = w.exes.iter().map(|(p, _)| format!("/{}", p.to_string_lossy().to_lowercase().replace('\\', "/"))).collect();
    // How well the programs inside agree with what's known: the longer the path they share the better,
    // and a file name in some other place still counts for a little.
    let agrees = |k: &Known| {
        kb.exes(k.id).iter().map(|e| {
            let (whole, file) = (format!("/{e}"), format!("/{}", e.rsplit('/').next().unwrap_or(e)));
            if paths.iter().any(|p| p.ends_with(&whole)) { 1 + e.split('/').count() } else { paths.iter().any(|p| p.ends_with(&file)) as usize }
        }).max().unwrap_or(0)
    };
    let key = names::key(folder);
    let mut found = kb.by_dir(folder);
    for n in kb.by_name(folder).into_iter().chain(kb.namesakes(folder)) {
        if !found.iter().any(|f| f.id == n.id) {
            found.push(n);
        }
    }
    // Several games can share a folder name: trust the program inside first, then the exact title.
    found.sort_by_cached_key(|k| (std::cmp::Reverse(agrees(k)), names::key(&k.name) != key, k.steam.is_none()));
    if let Some(k) = found.into_iter().next() {
        return Some(k);
    }
    // Renamed folder: a program name that belongs to exactly one known game settles it.
    for (p, size) in &w.exes {
        let Some(f) = p.file_name().map(|f| f.to_string_lossy().to_lowercase()) else { continue };
        if *size < 1 << 20 || matches!(f.as_str(), "game.exe" | "launcher.exe" | "start.exe" | "main.exe" | "nw.exe") || is_junk(f.trim_end_matches(".exe"), &key) {
            continue;
        }
        if let [only] = kb.games_with_exe(&f).as_slice() {
            // The file name alone could be a coincidence, so the folder must agree a little.
            if names::similarity(&only.name, folder) > 0.35 || names::initials(&only.name) == key {
                return Some(only.clone());
            }
        }
    }
    None
}

/// Every game under a folder the user picked. `progress` gets each folder as it is examined.
pub fn scan(root: &Path, kb: &Knowledge, skip: &dyn Fn(&Path) -> bool, progress: &mut dyn FnMut(&Path)) -> Vec<Found> {
    let mut out = Vec::new();
    descend(root, 0, kb, skip, progress, &mut out);
    out
}

fn descend(dir: &Path, depth: usize, kb: &Knowledge, skip: &dyn Fn(&Path) -> bool, progress: &mut dyn FnMut(&Path), out: &mut Vec<Found>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut children: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| !skip_folder(&n.to_string_lossy()) && !n.eq_ignore_ascii_case("System Volume Information")))
        .collect();
    children.sort();
    for c in children {
        if skip(&c) {
            continue;
        }
        progress(&c);
        let w = walk(&c);
        if is_container(&c, &w, kb) {
            if depth < 3 {
                descend(&c, depth + 1, kb, skip, progress, out);
            }
        } else if let Some(f) = examine(&c, w, kb) {
            out.push(f);
        }
    }
}

/// "RPGs\Game A, Game B" rather than a game itself.
fn is_container(dir: &Path, w: &Walk, kb: &Knowledge) -> bool {
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let title = names::key(&folder);
    let playable = |p: &Path| p.file_stem().is_some_and(|s| !is_junk(&s.to_string_lossy(), &title));
    if w.exes.iter().any(|(p, _)| p.components().count() == 1 && playable(p)) {
        return false;
    }
    if w.engine_clue() && !kb.by_dir(&folder).is_empty() {
        return false;
    }
    // Which direct children hold programs, not counting the usual binary folders?
    let mut own: HashSet<String> = HashSet::new();
    for (p, _) in w.exes.iter().filter(|(p, _)| playable(p)) {
        if let Some(c) = p.components().next() {
            own.insert(c.as_os_str().to_string_lossy().into_owned());
        }
    }
    if own.is_empty() {
        return false;
    }
    let binary = |n: &str| BINARY_FOLDERS.contains(&names::key(n).as_str());
    if own.iter().any(|n| binary(n)) {
        return false;
    }
    // Unreal keeps its program under "<Project>\Binaries\Win64".
    let unreal = |n: &str| dir.join(n).join("Binaries").is_dir();
    if own.iter().any(|n| unreal(n)) {
        return false;
    }
    let known_child = own.iter().any(|n| !kb.by_dir(n).is_empty());
    let known_self = !kb.by_dir(&folder).is_empty() || kb.by_name(&folder).is_some();
    if known_self && !known_child {
        return false;
    }
    own.len() >= 2 || known_child || own.iter().any(|n| names::similarity(n, &folder) < 0.3)
}

/// From a program deep inside a game, find the folder that is the game.
pub fn game_root(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent()?.to_path_buf();
    while let (Some(name), Some(up)) = (dir.file_name().map(|n| n.to_string_lossy().into_owned()), dir.parent().map(Path::to_path_buf)) {
        // Never climb to a drive root: "D:\" is not a game.
        if up.parent().is_none() {
            break;
        }
        let k = names::key(&name);
        let below_binaries = BINARY_FOLDERS.contains(&k.as_str()) || k.starts_with("win64") || k.starts_with("win32");
        let unreal_project = dir.join("Binaries").is_dir() && (up.join("Engine").is_dir() || has_exe(&up));
        if !(below_binaries || unreal_project) {
            break;
        }
        dir = up;
    }
    Some(dir)
}

fn has_exe(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::knowledge;

    /// A minimal but valid program header, padded to a size.
    pub fn fake_exe(path: &Path, kb: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut b = vec![0u8; kb.max(1) * 1024];
        b[..2].copy_from_slice(b"MZ");
        b[60] = 64;
        b[64..68].copy_from_slice(b"PE\0\0");
        b[64 + 92] = 2;
        std::fs::write(path, b).unwrap();
    }

    fn all(root: &Path, kb: &Knowledge) -> Vec<(String, String)> {
        scan(root, kb, &|_| false, &mut |_| {})
            .into_iter()
            .map(|f| (f.name.clone(), f.exe().path.to_string_lossy().replace('\\', "/")))
            .collect()
    }

    #[test]
    fn a_trainer_bigger_than_the_game_is_not_picked() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("Island Rescue 5");
        fake_exe(&g.join("bin/IslandRescue5.exe"), 210);
        fake_exe(&g.join("bin/ArcadeEditor64.exe"), 56);
        fake_exe(&g.join("bin/Island Rescue 5 v1.0 Plus 21 Trainer.exe"), 1600);
        fake_exe(&g.join("_Redist/dxwebsetup.exe"), 290);
        fake_exe(&g.join("unins000.exe"), 1500);
        assert_eq!(all(d.path(), &Knowledge::none()), [("Island Rescue 5".into(), "bin/IslandRescue5.exe".into())]);
    }

    #[test]
    fn unreal_games_start_from_the_small_program_at_the_top() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("FIGHTER 8");
        fake_exe(&g.join("FIGHTER 8.exe"), 190);
        fake_exe(&g.join("Polar/Binaries/Win64/Polar-Win64-Shipping.exe"), 9000);
        fake_exe(&g.join("Polar/Binaries/Win64/Language Selector.exe"), 36);
        fake_exe(&g.join("Engine/Binaries/Win64/CrashReportClient.exe"), 9900);
        assert_eq!(all(d.path(), &Knowledge::none())[0].1, "FIGHTER 8.exe");
    }

    #[test]
    fn unreal_games_without_a_top_program_use_the_shipping_one() {
        let d = tempfile::tempdir().unwrap();
        fake_exe(&d.path().join("Days Lost/BendGame/Binaries/Win64/DaysLost.exe"), 8000);
        fake_exe(&d.path().join("Days Lost/unins000.exe"), 1500);
        assert_eq!(all(d.path(), &Knowledge::none()), [("Days Lost".into(), "BendGame/Binaries/Win64/DaysLost.exe".into())]);
    }

    #[test]
    fn initials_beat_a_spin_off_with_the_same_prefix() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("Metal Gear Solid V - The Phantom Pain");
        fake_exe(&g.join("mgsvmgo.exe"), 3800);
        fake_exe(&g.join("mgsvtpp.exe"), 5000);
        assert_eq!(all(d.path(), &Knowledge::none())[0].1, "mgsvtpp.exe");
    }

    #[test]
    fn copies_in_fix_folders_and_artbooks_lose() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("Resident Evil 2");
        fake_exe(&g.join("re2.exe"), 5000);
        fake_exe(&g.join("_Windows 7 Fix/re2.exe"), 5000);
        fake_exe(&g.join("Artwork_MiniSoundtrack/DigitalArtwork_MiniSoundtrack.exe"), 9000);
        let f = inspect(&g, &Knowledge::none()).unwrap();
        assert_eq!(f.candidates.len(), 1);
        assert_eq!(f.exe().path, Path::new("re2.exe"));
    }

    #[test]
    fn two_games_with_one_title_and_program_are_told_apart_by_the_folders_inside() {
        let d = tempfile::tempdir().unwrap();
        let k = d.path().join("k.db");
        let yaml = "Hunted:\n  installDir:\n    Hunted 2006: {}\n  launch:\n    \"<base>/hunted.exe\":\n      - when:\n          - os: windows\n  steam:\n    id: 1\n\
                    Hunted (2017):\n  installDir:\n    Hunted: {}\n  launch:\n    \"<base>/Binaries/Moon/x64/Hunted.exe\":\n      - when:\n          - os: windows\n  steam:\n    id: 2\n";
        crate::knowledge::build(yaml.as_bytes(), &k).unwrap();
        let kb = Knowledge::open(&k);
        fake_exe(&d.path().join("new/Hunted/Binaries/Moon/x64/Hunted.exe"), 5000);
        fake_exe(&d.path().join("old/Hunted/hunted.exe"), 5000);
        fake_exe(&d.path().join("other/Hunted/bin/hunted.exe"), 5000);
        let steam = |f: &str| inspect(&d.path().join(f), &kb).unwrap().steam;
        assert_eq!([steam("new/Hunted"), steam("old/Hunted"), steam("other/Hunted")], [Some(2), Some(1), Some(1)]);
    }

    #[test]
    fn a_folder_with_only_saves_is_not_a_game() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Old Game/saves")).unwrap();
        std::fs::write(d.path().join("Old Game/settings.ini"), "x").unwrap();
        fake_exe(&d.path().join("Only Setup/setup.exe"), 900);
        assert!(all(d.path(), &Knowledge::none()).is_empty());
    }

    #[test]
    fn folders_of_games_are_opened_up() {
        let d = tempfile::tempdir().unwrap();
        fake_exe(&d.path().join("RPGs/Moon Tale/MoonTale.exe"), 500);
        fake_exe(&d.path().join("RPGs/Sun Tale/SunTale.exe"), 500);
        fake_exe(&d.path().join("Portal Thing/portalthing.exe"), 500);
        let mut n: Vec<_> = all(d.path(), &Knowledge::none()).into_iter().map(|x| x.0).collect();
        n.sort();
        assert_eq!(n, ["Moon Tale", "Portal Thing", "Sun Tale"]);
    }

    #[test]
    fn a_word_from_the_title_is_never_junk() {
        let d = tempfile::tempdir().unwrap();
        fake_exe(&d.path().join("Crash Fox Trilogy/CrashFoxTrilogy.exe"), 500);
        fake_exe(&d.path().join("Crash Fox Trilogy/UnityCrashHandler64.exe"), 1000);
        assert_eq!(all(d.path(), &Knowledge::none())[0].1, "CrashFoxTrilogy.exe");
    }

    #[test]
    fn known_games_get_their_real_title_and_program() {
        let (_k, kb) = knowledge::tests::sample();
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("STAR HARBOR");
        fake_exe(&g.join("Game/bin/harbor.exe"), 400);
        fake_exe(&g.join("BigOtherThing.exe"), 9000);
        let f = inspect(&g, &kb).unwrap();
        assert_eq!((f.name.as_str(), f.steam), ("Star Harbor", Some(4242)));
        assert_eq!(f.exe().path, Path::new("Game/bin/harbor.exe"));
    }

    #[test]
    fn a_remake_is_told_apart_from_the_original_by_its_program() {
        let (_k, kb) = knowledge::tests::sample();
        let d = tempfile::tempdir().unwrap();
        fake_exe(&d.path().join("Star Harbor/sh24.exe"), 400);
        assert_eq!(inspect(&d.path().join("Star Harbor"), &kb).unwrap().steam, Some(5555));
    }

    #[test]
    fn finds_the_game_folder_from_a_program_inside_it() {
        let d = tempfile::tempdir().unwrap();
        let g = d.path().join("Any Place/Quiet Hill 2");
        let ship = g.join("SHProto/Binaries/Win64/SHProto-Win64-Shipping.exe");
        fake_exe(&ship, 100);
        fake_exe(&g.join("SHProto.exe"), 10);
        assert_eq!(game_root(&ship).unwrap(), g);
        let far = d.path().join("Any Place/Far Isle/bin/FarIsle.exe");
        fake_exe(&far, 10);
        assert_eq!(game_root(&far).unwrap(), d.path().join("Any Place/Far Isle"));
    }
}
