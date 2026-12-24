//! The library database.

use crate::detect::Source;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};

pub type Result<T> = rusqlite::Result<T>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Folder not found any more. Kept for its history, out of the way.
    Gone = 0,
    Installed = 1,
    /// The whole drive is missing: probably unplugged, so don't treat it as uninstalled.
    DriveMissing = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    None = 0,
    Playing = 1,
    Backlog = 2,
    Finished = 3,
    Dropped = 4,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::None, Status::Playing, Status::Backlog, Status::Finished, Status::Dropped];
    pub fn from(i: i64) -> Self {
        Self::ALL.into_iter().find(|s| *s as i64 == i).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        match self {
            Status::None => "No status", Status::Playing => "Playing", Status::Backlog => "Backlog", Status::Finished => "Finished", Status::Dropped => "Dropped",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Game {
    pub id: i64,
    /// `steam:620`, or `local:<something stable>`
    pub key: String,
    pub source: Source,
    pub source_id: String,
    pub name: String,
    pub dir: PathBuf,
    pub exe: PathBuf,
    pub args: String,
    pub cwd: String,
    pub admin: bool,
    pub launch: String,
    pub presence: Presence,
    pub size: i64,
    pub added: i64,
    pub last_played: i64,
    /// Seconds. Tracked here, plus whatever the store reported before.
    pub playtime: i64,
    pub favorite: bool,
    pub hidden: bool,
    pub status: Status,
    pub rating: i64,
    pub notes: String,
    pub steam_appid: Option<u32>,
    pub knowledge: Option<i64>,
    pub description: String,
    pub developer: String,
    pub publisher: String,
    pub released: i64,
    pub genres: Vec<String>,
    pub review: i64,
    pub review_count: i64,
    pub controller: bool,
    pub meta_at: i64,
    /// Bumped whenever the pictures change, so views know to reload.
    pub art: i64,
    pub accent: u32,
    pub boost: String,
    pub save_paths: Vec<String>,
    /// Bytes that compressing keeps free.
    pub saved: i64,
}

impl Game {
    pub fn exe_path(&self) -> Option<PathBuf> {
        (!self.exe.as_os_str().is_empty()).then(|| self.dir.join(&self.exe))
    }
    pub fn is_local(&self) -> bool {
        self.source == Source::Local
    }
    pub fn installed(&self) -> bool {
        self.presence == Presence::Installed
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: i64,
    pub game: i64,
    pub started: i64,
    /// Seconds the game was open.
    pub total: i64,
    /// Seconds it was the window in front.
    pub active: i64,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: i64,
    pub path: PathBuf,
    pub enabled: bool,
}

pub struct Db {
    pub c: Connection,
}

/// Each entry moves the schema one version up. Never edit one that has shipped; add another.
const MIGRATIONS: &[&str] = &["
CREATE TABLE game(
  id INTEGER PRIMARY KEY, key TEXT NOT NULL UNIQUE, source TEXT NOT NULL, source_id TEXT NOT NULL,
  name TEXT NOT NULL, name_locked INTEGER NOT NULL DEFAULT 0,
  dir TEXT NOT NULL DEFAULT '', exe TEXT NOT NULL DEFAULT '', exe_locked INTEGER NOT NULL DEFAULT 0,
  args TEXT NOT NULL DEFAULT '', cwd TEXT NOT NULL DEFAULT '', admin INTEGER NOT NULL DEFAULT 0, launch TEXT NOT NULL DEFAULT '',
  presence INTEGER NOT NULL DEFAULT 1, size INTEGER NOT NULL DEFAULT 0, size_at INTEGER NOT NULL DEFAULT 0,
  added INTEGER NOT NULL, last_played INTEGER NOT NULL DEFAULT 0,
  store_playtime INTEGER NOT NULL DEFAULT 0, own_playtime INTEGER NOT NULL DEFAULT 0,
  favorite INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0, status INTEGER NOT NULL DEFAULT 0,
  rating INTEGER NOT NULL DEFAULT 0, notes TEXT NOT NULL DEFAULT '',
  steam_appid INTEGER, appid_locked INTEGER NOT NULL DEFAULT 0, knowledge INTEGER,
  description TEXT NOT NULL DEFAULT '', developer TEXT NOT NULL DEFAULT '', publisher TEXT NOT NULL DEFAULT '',
  released INTEGER NOT NULL DEFAULT 0, genres TEXT NOT NULL DEFAULT '', review INTEGER NOT NULL DEFAULT 0, review_count INTEGER NOT NULL DEFAULT 0,
  controller INTEGER NOT NULL DEFAULT 0, meta_at INTEGER NOT NULL DEFAULT 0, art INTEGER NOT NULL DEFAULT 0, accent INTEGER NOT NULL DEFAULT 0,
  boost TEXT NOT NULL DEFAULT '', save_paths TEXT NOT NULL DEFAULT '', fingerprint TEXT NOT NULL DEFAULT ''
);
CREATE TABLE session(
  id INTEGER PRIMARY KEY, game INTEGER NOT NULL REFERENCES game(id) ON DELETE CASCADE,
  started INTEGER NOT NULL, total INTEGER NOT NULL, active INTEGER NOT NULL, note TEXT NOT NULL DEFAULT '',
  UNIQUE(game, started)
);
CREATE INDEX session_time ON session(started);
CREATE TABLE collection(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE in_collection(collection INTEGER NOT NULL REFERENCES collection(id) ON DELETE CASCADE,
  game INTEGER NOT NULL REFERENCES game(id) ON DELETE CASCADE, PRIMARY KEY(collection, game)) WITHOUT ROWID;
CREATE TABLE folder(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE COLLATE NOCASE, enabled INTEGER NOT NULL DEFAULT 1);
CREATE TABLE ignored(path TEXT PRIMARY KEY COLLATE NOCASE);
CREATE TABLE setting(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE snapshot(
  id INTEGER PRIMARY KEY, game INTEGER NOT NULL REFERENCES game(id) ON DELETE CASCADE, file TEXT NOT NULL UNIQUE,
  taken INTEGER NOT NULL, machine TEXT NOT NULL, bytes INTEGER NOT NULL, files INTEGER NOT NULL,
  hash TEXT NOT NULL, note TEXT NOT NULL DEFAULT '', pinned INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX snapshot_game ON snapshot(game, taken);
CREATE TABLE wish(appid INTEGER PRIMARY KEY, name TEXT NOT NULL, added INTEGER NOT NULL, price INTEGER NOT NULL DEFAULT 0,
  full_price INTEGER NOT NULL DEFAULT 0, discount INTEGER NOT NULL DEFAULT 0, price_text TEXT NOT NULL DEFAULT '', full_text TEXT NOT NULL DEFAULT '',
  ends INTEGER NOT NULL DEFAULT 0, checked INTEGER NOT NULL DEFAULT 0);
", "
ALTER TABLE game ADD COLUMN saved INTEGER NOT NULL DEFAULT 0;
", "
-- Save folders the player chose inside the game's own folder move along with it.
CREATE TRIGGER saves_move_too AFTER UPDATE OF dir ON game WHEN old.dir <> new.dir AND old.dir <> '' AND new.dir <> '' AND new.save_paths <> '' BEGIN
  UPDATE game SET save_paths = replace(save_paths, old.dir || '\', new.dir || '\') WHERE id = new.id;
END;
"];

const COLUMNS: &str = "id,key,source,source_id,name,dir,exe,args,cwd,admin,launch,presence,size,added,last_played,store_playtime+own_playtime,\
favorite,hidden,status,rating,notes,steam_appid,knowledge,description,developer,publisher,released,genres,review,review_count,controller,meta_at,art,accent,boost,save_paths,saved";

fn game(r: &Row) -> Result<Game> {
    let text = |i: usize| r.get::<_, String>(i);
    let list = |i: usize, sep: char| -> Result<Vec<String>> { Ok(text(i)?.split(sep).filter(|s| !s.is_empty()).map(str::to_string).collect()) };
    Ok(Game {
        id: r.get(0)?, key: text(1)?, source: Source::parse(&text(2)?).unwrap_or(Source::Local), source_id: text(3)?, name: text(4)?,
        dir: text(5)?.into(), exe: text(6)?.into(), args: text(7)?, cwd: text(8)?, admin: r.get(9)?, launch: text(10)?,
        presence: match r.get::<_, i64>(11)? { 0 => Presence::Gone, 2 => Presence::DriveMissing, _ => Presence::Installed },
        size: r.get(12)?, added: r.get(13)?, last_played: r.get(14)?, playtime: r.get(15)?, favorite: r.get(16)?, hidden: r.get(17)?,
        status: Status::from(r.get(18)?), rating: r.get(19)?, notes: text(20)?, steam_appid: r.get(21)?, knowledge: r.get(22)?,
        description: text(23)?, developer: text(24)?, publisher: text(25)?, released: r.get(26)?, genres: list(27, '\n')?,
        review: r.get(28)?, review_count: r.get(29)?, controller: r.get(30)?, meta_at: r.get(31)?, art: r.get(32)?, accent: r.get(33)?,
        boost: text(34)?, save_paths: list(35, '\n')?, saved: r.get(36)?,
    })
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        Self::setup(Connection::open(path)?)
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&marquee_sys::paths::library_db())
    }

    pub fn memory() -> Result<Self> {
        Self::setup(Connection::open_in_memory()?)
    }

    fn setup(mut c: Connection) -> Result<Self> {
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-1024; PRAGMA temp_store=MEMORY;")?;
        let at: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, m) in MIGRATIONS.iter().enumerate().skip(at as usize) {
            let tx = c.transaction()?;
            tx.execute_batch(m)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
            tx.commit()?;
        }
        Ok(Self { c })
    }

    pub fn games(&self) -> Result<Vec<Game>> {
        self.c.prepare_cached(&format!("SELECT {COLUMNS} FROM game"))?.query_map([], game)?.collect()
    }

    pub fn game(&self, id: i64) -> Result<Option<Game>> {
        self.c.prepare_cached(&format!("SELECT {COLUMNS} FROM game WHERE id=?"))?.query_row([id], game).optional()
    }

    pub fn game_by_key(&self, key: &str) -> Result<Option<Game>> {
        self.c.prepare_cached(&format!("SELECT {COLUMNS} FROM game WHERE key=?"))?.query_row([key], game).optional()
    }

    /// Change one column. The name must be a literal in our own code, never user text.
    pub fn set(&self, id: i64, column: &'static str, v: impl rusqlite::ToSql) -> Result<()> {
        self.c.prepare_cached(&format!("UPDATE game SET {column}=? WHERE id=?"))?.execute(params![v, id]).map(|_| ())
    }

    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        self.c.execute("UPDATE game SET name=?, name_locked=1 WHERE id=?", params![name, id]).map(|_| ())
    }

    pub fn choose_exe(&self, id: i64, exe: &Path) -> Result<()> {
        self.c.execute("UPDATE game SET exe=?, exe_locked=1 WHERE id=?", params![exe.to_string_lossy(), id]).map(|_| ())
    }

    /// The user said which game this really is. Rescans won't overrule it.
    pub fn choose_match(&self, id: i64, appid: u32, name: &str) -> Result<()> {
        self.c.execute(
            "UPDATE game SET steam_appid=?, appid_locked=1, name=?, name_locked=1, meta_at=0, knowledge=NULL WHERE id=?",
            params![appid, name, id],
        ).map(|_| ())
    }

    /// Forget a game. With `ignore`, its folder is also left out of future scans.
    pub fn forget(&self, id: i64, ignore: bool) -> Result<()> {
        if ignore {
            self.c.execute("INSERT OR IGNORE INTO ignored SELECT dir FROM game WHERE id=? AND dir<>''", [id])?;
        }
        self.c.execute("DELETE FROM game WHERE id=?", [id]).map(|_| ())
    }

    pub fn ignored(&self) -> Result<Vec<PathBuf>> {
        self.c.prepare("SELECT path FROM ignored ORDER BY path")?.query_map([], |r| r.get::<_, String>(0).map(PathBuf::from))?.collect()
    }

    pub fn unignore(&self, path: &Path) -> Result<()> {
        self.c.execute("DELETE FROM ignored WHERE path=?", [path.to_string_lossy()]).map(|_| ())
    }

    // Sessions

    /// `false` if this session was already recorded.
    pub fn add_session(&self, game: i64, started: i64, total: i64, active: i64, note: &str) -> Result<bool> {
        let n = self.c.execute("INSERT OR IGNORE INTO session(game,started,total,active,note) VALUES(?,?,?,?,?)", params![game, started, total, active, note])?;
        if n > 0 {
            self.c.execute("UPDATE game SET own_playtime=own_playtime+?, last_played=max(last_played,?) WHERE id=?", params![total, started + total, game])?;
        }
        Ok(n > 0)
    }

    pub fn sessions(&self, game: Option<i64>, from: i64, to: i64) -> Result<Vec<Session>> {
        self.c
            .prepare_cached("SELECT id,game,started,total,active,note FROM session WHERE started>=?1 AND started<?2 AND (?3 IS NULL OR game=?3) ORDER BY started DESC")?
            .query_map(params![from, to, game], |r| Ok(Session { id: r.get(0)?, game: r.get(1)?, started: r.get(2)?, total: r.get(3)?, active: r.get(4)?, note: r.get(5)? }))?
            .collect()
    }

    // Collections

    pub fn collections(&self) -> Result<Vec<Collection>> {
        self.c
            .prepare_cached("SELECT c.id, c.name, count(g.id) FROM collection c LEFT JOIN in_collection i ON i.collection=c.id LEFT JOIN game g ON g.id=i.game AND g.hidden=0 AND g.presence<>0 GROUP BY c.id ORDER BY c.name COLLATE NOCASE")?
            .query_map([], |r| Ok(Collection { id: r.get(0)?, name: r.get(1)?, count: r.get(2)? }))?
            .collect()
    }

    pub fn add_collection(&self, name: &str) -> Result<i64> {
        self.c.execute("INSERT OR IGNORE INTO collection(name) VALUES(?)", [name.trim()])?;
        self.c.query_row("SELECT id FROM collection WHERE name=?", [name.trim()], |r| r.get(0))
    }

    pub fn remove_collection(&self, id: i64) -> Result<()> {
        self.c.execute("DELETE FROM collection WHERE id=?", [id]).map(|_| ())
    }

    pub fn members(&self) -> Result<Vec<(i64, i64)>> {
        self.c.prepare_cached("SELECT collection, game FROM in_collection")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    }

    pub fn put_in_collection(&self, collection: i64, game: i64, on: bool) -> Result<()> {
        let sql = if on { "INSERT OR IGNORE INTO in_collection VALUES(?,?)" } else { "DELETE FROM in_collection WHERE collection=? AND game=?" };
        self.c.execute(sql, [collection, game]).map(|_| ())
    }

    // Folders

    pub fn folders(&self) -> Result<Vec<Folder>> {
        self.c
            .prepare_cached("SELECT id,path,enabled FROM folder ORDER BY path COLLATE NOCASE")?
            .query_map([], |r| Ok(Folder { id: r.get(0)?, path: r.get::<_, String>(1)?.into(), enabled: r.get(2)? }))?
            .collect()
    }

    pub fn add_folder(&self, p: &Path) -> Result<()> {
        let s = p.to_string_lossy().replace('/', "\\");
        let s = if s.len() > 3 { s.trim_end_matches('\\') } else { &s };
        self.c.execute("INSERT OR IGNORE INTO folder(path) VALUES(?)", [s]).map(|_| ())
    }

    pub fn remove_folder(&self, id: i64) -> Result<()> {
        self.c.execute("DELETE FROM folder WHERE id=?", [id]).map(|_| ())
    }

    // Settings

    pub fn setting(&self, key: &str) -> Option<String> {
        self.c.prepare_cached("SELECT value FROM setting WHERE key=?").ok()?.query_row([key], |r| r.get(0)).optional().ok()?
    }

    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.setting(key).map_or(default, |v| v == "1")
    }

    pub fn put(&self, key: &str, value: &str) -> Result<()> {
        self.c.execute("INSERT INTO setting VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", [key, value]).map(|_| ())
    }

    pub fn put_flag(&self, key: &str, on: bool) -> Result<()> {
        self.put(key, if on { "1" } else { "0" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_game() -> (Db, i64) {
        let d = Db::memory().unwrap();
        d.c.execute("INSERT INTO game(key,source,source_id,name,added,store_playtime) VALUES('steam:1','steam','1','One',5,100)", []).unwrap();
        (d, 1)
    }

    #[test]
    fn sessions_add_to_playtime_once() {
        let (d, g) = with_game();
        assert!(d.add_session(g, 1000, 60, 40, "").unwrap());
        assert!(!d.add_session(g, 1000, 60, 40, "").unwrap());
        let x = d.game(g).unwrap().unwrap();
        assert_eq!((x.playtime, x.last_played), (160, 1060));
    }

    #[test]
    fn forgetting_a_game_removes_its_history_and_can_ignore_its_folder() {
        let (d, g) = with_game();
        d.set(g, "dir", r"D:\Games\One").unwrap();
        d.add_session(g, 1, 60, 60, "").unwrap();
        let c = d.add_collection("Cosy").unwrap();
        d.put_in_collection(c, g, true).unwrap();
        d.forget(g, true).unwrap();
        assert!(d.sessions(None, 0, 9999).unwrap().is_empty());
        assert_eq!(d.collections().unwrap()[0].count, 0);
        assert_eq!(d.ignored().unwrap(), [PathBuf::from(r"D:\Games\One")]);
    }

    #[test]
    fn reopening_keeps_data() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("sub/library.db");
        Db::open(&p).unwrap().put("a", "b").unwrap();
        assert_eq!(Db::open(&p).unwrap().setting("a").as_deref(), Some("b"));
    }
}
