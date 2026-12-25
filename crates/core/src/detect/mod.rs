//! Reading what each store says is installed.
//!
//! Every reader takes the files or registry values as input, so the tests can
//! feed them samples. A store that isn't installed simply yields nothing.

pub mod amazon;
pub mod battlenet;
pub mod ea;
pub mod epic;
pub mod gog;
pub mod riot;
pub mod steam;
pub mod ubisoft;
pub mod windows;
pub mod xbox;

use std::path::{Path, PathBuf};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Steam, Epic, Gog, Ea, Ubisoft, Xbox, Riot, BattleNet, Amazon, Local,
}

impl Source {
    pub const ALL: [Source; 10] = [
        Source::Steam, Source::Epic, Source::Gog, Source::Ea, Source::Ubisoft, Source::Xbox, Source::Riot,
        Source::BattleNet, Source::Amazon, Source::Local,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Source::Steam => "steam", Source::Epic => "epic", Source::Gog => "gog", Source::Ea => "ea",
            Source::Ubisoft => "ubisoft", Source::Xbox => "xbox", Source::Riot => "riot",
            Source::BattleNet => "battlenet", Source::Amazon => "amazon", Source::Local => "local",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Source::Steam => "Steam", Source::Epic => "Epic Games", Source::Gog => "GOG", Source::Ea => "EA",
            Source::Ubisoft => "Ubisoft", Source::Xbox => "Xbox", Source::Riot => "Riot",
            Source::BattleNet => "Battle.net", Source::Amazon => "Amazon Games", Source::Local => "This PC",
        }
    }
    pub fn parse(s: &str) -> Option<Source> {
        Self::ALL.into_iter().find(|x| x.id() == s)
    }
}

/// One installed game as a store describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub source: Source,
    pub source_id: String,
    pub name: String,
    pub dir: PathBuf,
    /// Relative to `dir` when the store names one.
    pub exe: Option<PathBuf>,
    pub args: String,
    /// Link or command that starts the game through its store.
    pub launch: Option<String>,
    pub steam_appid: Option<u32>,
    pub size: Option<u64>,
    pub last_played: Option<i64>,
    pub playtime: Option<i64>,
}

impl Detected {
    pub fn new(source: Source, id: impl Into<String>, name: impl Into<String>, dir: impl Into<PathBuf>) -> Self {
        Self {
            source, source_id: id.into(), name: name.into(), dir: dir.into(), exe: None, args: String::new(), launch: None,
            steam_appid: None, size: None, last_played: None, playtime: None,
        }
    }
    pub fn key(&self) -> String {
        format!("{}:{}", self.source.id(), self.source_id)
    }
}

/// A registry key flattened to its text values.
#[derive(Clone, Debug, Default)]
pub struct Values {
    pub name: String,
    pub values: std::collections::HashMap<String, String>,
}

impl Values {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.values.get(&k.to_lowercase()).map(String::as_str).filter(|s| !s.trim().is_empty())
    }
    #[cfg(test)]
    pub fn sample(name: &str, pairs: &[(&str, &str)]) -> Self {
        Self { name: name.into(), values: pairs.iter().map(|(k, v)| (k.to_lowercase(), v.to_string())).collect() }
    }
}

fn read_values(k: &RegKey, name: &str) -> Values {
    let mut v = Values { name: name.into(), ..Default::default() };
    for (n, val) in k.enum_values().flatten() {
        let text = match val.vtype {
            winreg::enums::REG_SZ | winreg::enums::REG_EXPAND_SZ => {
                k.get_value::<String, _>(&n).unwrap_or_default()
            }
            winreg::enums::REG_DWORD => k.get_value::<u32, _>(&n).map(|x| x.to_string()).unwrap_or_default(),
            _ => continue,
        };
        v.values.insert(n.to_lowercase(), text);
    }
    v
}

/// Subkeys of a machine-wide key, from both the 32 and 64-bit views.
pub fn machine_subkeys(path: &str) -> Vec<Values> {
    let mut out: Vec<Values> = Vec::new();
    for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ | view) else { continue };
        for n in k.enum_keys().flatten() {
            if out.iter().any(|o| o.name == n) {
                continue;
            }
            if let Ok(s) = k.open_subkey(&n) {
                out.push(read_values(&s, &n));
            }
        }
    }
    out
}

pub fn user_subkeys(path: &str) -> Vec<Values> {
    let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path) else { return vec![] };
    k.enum_keys().flatten().filter_map(|n| k.open_subkey(&n).ok().map(|s| read_values(&s, &n))).collect()
}

/// The "installed apps" list. Many entries are stale, so never trust one without checking the disk.
pub fn installed_programs() -> Vec<Values> {
    const P: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut v = machine_subkeys(P);
    v.extend(user_subkeys(P));
    v
}

pub(crate) fn program_data() -> PathBuf {
    std::env::var_os("ProgramData").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into())
}

pub(crate) fn local_app_data() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default()
}

/// Text between `<tag ...>` and `</tag>`, or the value of `attr="..."`. The store
/// files read this way are tiny and flat; a full XML parser would be overkill.
pub(crate) fn xml_text(doc: &str, tag: &str) -> Option<String> {
    let start = doc
        .match_indices(&format!("<{tag}"))
        .map(|(i, m)| (i, i + m.len()))
        .find(|(_, end)| doc[*end..].starts_with(['>', ' ', '\t', '\r', '\n']))?
        .0;
    let open = start + doc[start..].find('>')? + 1;
    let end = open + doc[open..].find(&format!("</{tag}>"))?;
    Some(xml_plain(&doc[open..end]))
}

pub(crate) fn xml_attr(element: &str, attr: &str) -> Option<String> {
    let at = element.find(&format!("{attr}=\""))? + attr.len() + 2;
    Some(xml_plain(&element[at..at + element[at..].find('"')?]))
}

fn xml_plain(s: &str) -> String {
    s.trim().replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
}

/// Store games read from a list, one per line: store, id, name, folder, program.
fn pretend(list: &Path) -> Vec<Detected> {
    let t = std::fs::read_to_string(list).unwrap_or_default();
    t.lines().filter_map(|l| {
        let f = arcglow_sys::tsv::parse(l);
        let [store, id, name, dir, exe] = f.as_slice() else { return None };
        let mut d = Detected::new(Source::parse(store)?, id, name, dir);
        d.exe = Some(exe.into());
        Some(d)
    }).collect()
}

/// Ask every store. Each runs on its own thread; a slow or broken one can't hold up the rest.
pub fn all_stores() -> Vec<Detected> {
    // Demo and test libraries must never pick up the games that are really on this PC.
    if let Some(list) = std::env::var_os("ARCGLOW_PRETEND_STORES") {
        return pretend(Path::new(&list));
    }
    let jobs: Vec<(&str, fn() -> Vec<Detected>)> = vec![
        ("steam", steam::detect), ("epic", epic::detect), ("gog", gog::detect), ("ea", ea::detect), ("ubisoft", ubisoft::detect),
        ("xbox", xbox::detect), ("riot", riot::detect), ("battle.net", battlenet::detect), ("amazon", amazon::detect),
    ];
    let handles: Vec<_> = jobs.into_iter().map(|(_, f)| std::thread::spawn(f)).collect();
    let mut all: Vec<Detected> = handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect();
    dedupe(&mut all);
    all
}

/// The same folder can be claimed twice: an EA game bought on Steam registers with both.
/// The store that will actually start it wins.
pub fn dedupe(all: &mut Vec<Detected>) {
    let rank = |s: Source| match s {
        Source::Steam => 0, Source::Epic => 1, Source::Xbox => 2, Source::Amazon => 3, Source::Gog => 4, Source::Riot => 5,
        Source::BattleNet => 6, Source::Ubisoft => 7, Source::Ea => 8, Source::Local => 9,
    };
    all.sort_by_key(|d| rank(d.source));
    let mut dirs: Vec<PathBuf> = Vec::new();
    all.retain(|d| {
        if dirs.iter().any(|x| same_dir(x, &d.dir)) {
            return false;
        }
        dirs.push(d.dir.clone());
        true
    });
}

pub fn same_dir(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_registered_with_two_stores_is_listed_once() {
        let mut v = vec![
            Detected::new(Source::Ea, "OFB-1", "Football 26", r"E:\SteamLibrary\steamapps\common\Football 26\"),
            Detected::new(Source::Steam, "99", "Football 26", "e:/steamlibrary/steamapps/common/football 26"),
        ];
        dedupe(&mut v);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].source, Source::Steam);
    }
}
