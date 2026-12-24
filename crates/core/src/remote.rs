//! The copy of the library a paired phone sees. Only names, pictures and play time:
//! no folders, no account names, nothing else about the PC.

use crate::db::Db;
use crate::sys::{files, now, paths};
use crate::{art, time};

pub fn export(db: &Db) -> std::io::Result<()> {
    let e = std::io::Error::other::<rusqlite::Error>;
    let mut games = db.games().map_err(e)?;
    games.retain(|g| g.installed() && !g.hidden);
    games.sort_by_key(|g| (std::cmp::Reverse(g.last_played), g.name.to_lowercase()));
    let week: i64 = db.sessions(None, now() - 7 * 86400, i64::MAX).map_err(e)?.iter().map(|s| s.total).sum();
    let list: Vec<_> = games
        .iter()
        .map(|g| {
            serde_json::json!({"id": g.id, "key": g.key, "name": g.name, "cover": art::phone(g.id).exists(), "art": g.art,
                "playtime": g.playtime})
        })
        .collect();
    let v = serde_json::json!({"games": list, "week": if week > 0 { format!("{} this week", time::length(week)) } else { String::new() }});
    files::write_atomic(&paths::remote_library(), &serde_json::to_vec(&v)?)
}
