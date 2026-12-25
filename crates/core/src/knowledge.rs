//! What is already known about tens of thousands of PC games: their install
//! folder, their real program file and where they keep saves.
//!
//! Built from the Ludusavi manifest (MIT, compiled from PCGamingWiki). It turns
//! "guess the game from a folder name" into "look it up".

use crate::names;
use rusqlite::{params, Connection, OptionalExtension};
use std::io::BufRead;
use std::path::Path;

pub const MANIFEST_URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub name: String,
    pub steam: Option<u32>,
    pub gog: Option<u64>,
    pub alias: Option<String>,
    pub dirs: Vec<String>,
    /// Program files relative to the install folder, `/` separated.
    pub exes: Vec<String>,
    pub saves: Vec<SavePath>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavePath {
    pub path: String,
    /// Settings rather than progress.
    pub config: bool,
}

/// Reads the manifest line by line. A full YAML parser needs hundreds of
/// megabytes for this file; the layout is regular, so indentation is enough.
pub fn read_manifest(input: impl BufRead, mut each: impl FnMut(Entry)) -> std::io::Result<()> {
    struct Item {
        path: String,
        config: bool,
        save: bool,
        any_os: bool,
        windows: bool,
    }
    let mut e = Entry::default();
    let mut section = String::new();
    let mut item: Option<Item> = None;

    fn close(e: &mut Entry, section: &str, item: &mut Option<Item>) {
        let Some(i) = item.take() else { return };
        if i.any_os && !i.windows {
            return;
        }
        match section {
            "files" => e.saves.push(SavePath { path: i.path, config: i.config && !i.save }),
            "launch" => {
                let p = i.path.strip_prefix("<base>/").unwrap_or(&i.path).to_string();
                if p.to_ascii_lowercase().ends_with(".exe") && !p.contains('<') {
                    e.exes.push(p);
                }
            }
            _ => {}
        }
    }

    for line in input.lines() {
        let line = line?;
        let body = line.trim_start();
        if body.is_empty() || body.starts_with('#') || line == "---" {
            continue;
        }
        let indent = line.len() - body.len();
        if indent == 0 {
            close(&mut e, &section, &mut item);
            section.clear();
            let done = std::mem::replace(&mut e, Entry { name: split(body).0, ..Default::default() });
            if !done.name.is_empty() {
                each(done);
            }
        } else if indent == 2 {
            close(&mut e, &section, &mut item);
            let (k, v) = split(body);
            if k == "alias" {
                e.alias = Some(v);
            }
            section = k;
        } else if indent == 4 && !body.starts_with("- ") {
            close(&mut e, &section, &mut item);
            let (k, v) = split(body);
            match section.as_str() {
                "installDir" => e.dirs.push(k),
                "steam" if k == "id" => e.steam = v.parse().ok(),
                "gog" if k == "id" => e.gog = v.parse().ok(),
                "files" | "launch" => {
                    item = Some(Item { path: k, config: false, save: false, any_os: false, windows: false })
                }
                _ => {}
            }
        } else if let Some(i) = &mut item {
            let b = body.trim_start_matches("- ").trim();
            match b {
                "save" => i.save = true,
                "config" => i.config = true,
                _ => {
                    if let Some(os) = b.strip_prefix("os: ") {
                        i.any_os = true;
                        i.windows |= os == "windows";
                    }
                }
            }
        }
    }
    close(&mut e, &section, &mut item);
    if !e.name.is_empty() {
        each(e);
    }
    Ok(())
}

/// Split `key: value`, honouring quotes.
fn split(s: &str) -> (String, String) {
    let (key, rest) = match s.as_bytes().first() {
        Some(q @ (b'"' | b'\'')) => {
            let q = *q as char;
            let mut out = String::new();
            let mut it = s[1..].char_indices();
            let mut end = s.len();
            while let Some((i, c)) = it.next() {
                if c == '\\' && q == '"' {
                    match it.next() {
                        Some((_, 'n')) => out.push('\n'),
                        Some((_, 't')) => out.push('\t'),
                        Some((_, u @ ('x' | 'u' | 'U'))) => {
                            let n = match u { 'x' => 2, 'u' => 4, _ => 8 };
                            let hex: String = it.by_ref().take(n).map(|(_, c)| c).collect();
                            out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        Some((_, c)) => out.push(c),
                        None => break,
                    }
                } else if c == q {
                    if q == '\'' && s[1 + i + 1..].starts_with('\'') {
                        out.push('\'');
                        it.next();
                        continue;
                    }
                    end = 1 + i + 1;
                    break;
                } else {
                    out.push(c);
                }
            }
            (out, s.get(end..).unwrap_or(""))
        }
        _ => match s.find(": ") {
            Some(i) => (s[..i].to_string(), &s[i..]),
            None => (s.trim_end_matches(':').to_string(), ""),
        },
    };
    let v = rest.trim_start_matches(':').trim();
    let v = if v.starts_with(['"', '\'']) { split(v).0 } else { v.to_string() };
    (key, v)
}

/// Build the lookup database next to its final place, then swap it in.
pub fn build(manifest: impl BufRead, out: &Path) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    let tmp = out.with_extension("building");
    let _ = std::fs::remove_file(&tmp);
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut count = 0usize;
    {
        let mut db = Connection::open(&tmp)?;
        db.execute_batch(
            "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA page_size=4096;
             CREATE TABLE game(id INTEGER PRIMARY KEY, name TEXT NOT NULL, key TEXT NOT NULL, loose TEXT NOT NULL, steam INTEGER, gog INTEGER);
             CREATE TABLE dir(key TEXT NOT NULL, game INTEGER NOT NULL, PRIMARY KEY(key, game)) WITHOUT ROWID;
             CREATE TABLE exe(file TEXT NOT NULL, path TEXT NOT NULL, game INTEGER NOT NULL);
             CREATE TABLE save(game INTEGER NOT NULL, path TEXT NOT NULL, config INTEGER NOT NULL);
             CREATE TABLE alias(key TEXT NOT NULL, target TEXT NOT NULL);",
        )?;
        let tx = db.transaction()?;
        let mut failed = None;
        {
            let mut g = tx.prepare("INSERT INTO game VALUES(?,?,?,?,?,?)")?;
            let mut d = tx.prepare("INSERT OR IGNORE INTO dir VALUES(?,?)")?;
            let mut x = tx.prepare("INSERT INTO exe VALUES(?,?,?)")?;
            let mut s = tx.prepare("INSERT INTO save VALUES(?,?,?)")?;
            let mut a = tx.prepare("INSERT INTO alias VALUES(?,?)")?;
            read_manifest(manifest, |e| {
                let mut put = || -> rusqlite::Result<()> {
                    if let Some(t) = &e.alias {
                        a.execute(params![names::key(&e.name), t])?;
                        return Ok(());
                    }
                    count += 1;
                    let id = count as i64;
                    g.execute(params![id, e.name, names::key(&e.name), names::loose_key(&e.name), e.steam, e.gog.map(|v| v as i64)])?;
                    for v in &e.dirs {
                        d.execute(params![names::key(v), id])?;
                    }
                    for v in &e.exes {
                        let l = v.to_lowercase();
                        x.execute(params![l.rsplit('/').next(), l, id])?;
                    }
                    for v in &e.saves {
                        s.execute(params![id, v.path, v.config])?;
                    }
                    Ok(())
                };
                if let Err(err) = put() {
                    failed.get_or_insert(err);
                }
            })?;
        }
        if let Some(e) = failed {
            return Err(e.into());
        }
        if count < 1 {
            return Err("the game database was empty".into());
        }
        tx.commit()?;
        db.execute_batch(
            "CREATE INDEX game_key ON game(key); CREATE INDEX game_loose ON game(loose); CREATE INDEX game_steam ON game(steam);
             CREATE INDEX exe_file ON exe(file); CREATE INDEX save_game ON save(game); CREATE INDEX alias_key ON alias(key);
             VACUUM;",
        )?;
    }
    let _ = std::fs::remove_file(out);
    std::fs::rename(&tmp, out)?;
    Ok(count)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub id: i64,
    pub name: String,
    pub steam: Option<u32>,
}

/// Read-only access. Every lookup is fine with the database missing.
pub struct Knowledge(Option<Connection>);

impl Knowledge {
    pub fn open(path: &Path) -> Self {
        use rusqlite::OpenFlags;
        let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok();
        let c = c.filter(|c| c.query_row("SELECT 1 FROM game LIMIT 1", [], |_| Ok(())).is_ok());
        Self(c)
    }

    /// The user's refreshed copy if there is one, else the copy shipped with the app.
    pub fn open_default() -> Self {
        let own = Self::open(&arcglow_sys::paths::knowledge_db());
        if own.0.is_some() { own } else { Self::open(&arcglow_sys::paths::sibling("knowledge.db")) }
    }

    pub fn none() -> Self {
        Self(None)
    }

    pub fn is_available(&self) -> bool {
        self.0.is_some()
    }

    fn query(&self, sql: &str, arg: &str) -> Vec<Known> {
        let Some(c) = &self.0 else { return vec![] };
        let Ok(mut s) = c.prepare_cached(sql) else { return vec![] };
        s.query_map([arg], |r| Ok(Known { id: r.get(0)?, name: r.get(1)?, steam: r.get(2)? }))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    }

    pub fn by_dir(&self, folder: &str) -> Vec<Known> {
        self.query("SELECT g.id, g.name, g.steam FROM dir d JOIN game g ON g.id=d.game WHERE d.key=? LIMIT 40", &names::key(folder))
    }

    pub fn by_name(&self, name: &str) -> Option<Known> {
        let k = names::key(name);
        if k.is_empty() {
            return None;
        }
        let pick = |v: Vec<Known>| v.iter().find(|x| x.steam.is_some()).or(v.first()).cloned();
        pick(self.query("SELECT id, name, steam FROM game WHERE key=? LIMIT 8", &k))
            .or_else(|| {
                let c = self.0.as_ref()?;
                let t: String = c.query_row("SELECT target FROM alias WHERE key=? LIMIT 1", [&k], |r| r.get(0)).optional().ok()??;
                pick(self.query("SELECT id, name, steam FROM game WHERE key=? LIMIT 8", &names::key(&t)))
            })
            .or_else(|| {
                let l = names::loose_key(name);
                if l.len() < 3 { return None; }
                pick(self.query("SELECT id, name, steam FROM game WHERE loose=? ORDER BY length(key) LIMIT 8", &l))
            })
    }

    /// Every game sharing this title once editions and years are ignored: originals and remakes alike.
    pub fn namesakes(&self, name: &str) -> Vec<Known> {
        let l = names::loose_key(name);
        if l.len() < 3 {
            return vec![];
        }
        self.query("SELECT id, name, steam FROM game WHERE loose=? LIMIT 12", &l)
    }

    pub fn by_steam(&self, appid: u32) -> Option<Known> {
        self.query("SELECT id, name, steam FROM game WHERE steam=CAST(? AS INTEGER) LIMIT 1", &appid.to_string()).pop()
    }

    /// Lowercase program paths relative to the install folder.
    pub fn exes(&self, id: i64) -> Vec<String> {
        self.strings("SELECT path FROM exe WHERE game=?", id)
    }

    pub fn games_with_exe(&self, file: &str) -> Vec<Known> {
        self.query("SELECT DISTINCT g.id, g.name, g.steam FROM exe e JOIN game g ON g.id=e.game WHERE e.file=? LIMIT 12", &file.to_lowercase())
    }

    pub fn saves(&self, id: i64) -> Vec<SavePath> {
        let Some(c) = &self.0 else { return vec![] };
        let Ok(mut s) = c.prepare_cached("SELECT path, config FROM save WHERE game=?") else { return vec![] };
        s.query_map([id], |r| Ok(SavePath { path: r.get(0)?, config: r.get(1)? })).map(|r| r.flatten().collect()).unwrap_or_default()
    }

    fn strings(&self, sql: &str, id: i64) -> Vec<String> {
        let Some(c) = &self.0 else { return vec![] };
        let Ok(mut s) = c.prepare_cached(sql) else { return vec![] };
        s.query_map([id], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const SAMPLE: &str = r#"---
"Quote \"Me\" Not":
  steam:
    id: 11
Star Harbor:
  files:
    "<winAppData>/StarHarbor/<storeUserId>":
      tags:
        - save
      when:
        - os: windows
    "<winAppData>/StarHarbor/settings.xml":
      tags:
        - config
      when:
        - os: windows
    "<xdgData>/starharbor":
      tags:
        - save
      when:
        - os: linux
  installDir:
    STAR HARBOR: {}
  launch:
    "<base>/Game/bin/harbor.exe":
      - when:
          - os: windows
            store: steam
    "<base>/harbor.x86_64":
      - when:
          - os: linux
  steam:
    id: 4242
Star Harbor Old Name:
  alias: Star Harbor
Star Harbor (2024):
  installDir:
    STAR HARBOR REMAKE: {}
  launch:
    "<base>/sh24.exe":
      - when:
          - os: windows
  steam:
    id: 5555
"Crash: The Trainer Years":
  installDir:
    CrashTrainer: {}
  steam:
    id: 77
"#;

    pub fn sample() -> (tempfile::TempDir, Knowledge) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("k.db");
        build(SAMPLE.as_bytes(), &p).unwrap();
        let k = Knowledge::open(&p);
        (d, k)
    }

    #[test]
    fn reads_windows_entries_only() {
        let mut all = vec![];
        read_manifest(SAMPLE.as_bytes(), |e| all.push(e)).unwrap();
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].name, "Quote \"Me\" Not");
        let s = &all[1];
        assert_eq!((s.steam, s.dirs.as_slice(), s.exes.as_slice()), (Some(4242), &["STAR HARBOR".to_string()][..], &["Game/bin/harbor.exe".to_string()][..]));
        assert_eq!(s.saves.len(), 2);
        assert!(!s.saves[0].config && s.saves[1].config);
    }

    #[test]
    fn finds_games_by_folder_name_alias_and_exe() {
        let (_d, k) = sample();
        assert_eq!(k.by_dir("Star Harbor")[0].steam, Some(4242));
        assert_eq!(k.by_name("star harbor - definitive edition").unwrap().steam, Some(4242));
        assert_eq!(k.by_name("Star Harbor Old Name").unwrap().steam, Some(4242));
        assert_eq!(k.games_with_exe("HARBOR.EXE")[0].name, "Star Harbor");
        assert!(k.by_name("Nothing Like It").is_none());
    }

    #[test]
    fn a_missing_database_is_not_an_error() {
        let k = Knowledge::open(Path::new(r"Z:\nope\k.db"));
        assert!(!k.is_available());
        assert!(k.by_dir("x").is_empty() && k.by_name("x").is_none());
    }
}
