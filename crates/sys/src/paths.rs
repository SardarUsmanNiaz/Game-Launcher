//! Where everything lives.

use std::path::{Path, PathBuf};

/// Data folder. `ARCGLOW_HOME` wins (used by tests), then a `portable.txt`
/// next to the program, then the user's local app data.
pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("ARCGLOW_HOME") {
        return PathBuf::from(h);
    }
    let dir = exe_dir();
    if dir.join("portable.txt").exists() {
        return dir.join("data");
    }
    where_kept(&local().unwrap_or(dir))
}

fn local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Arcglow was called Marquee at first. Until a library from then has been moved, it's used where it is.
fn where_kept(base: &Path) -> PathBuf {
    let (new, old) = (base.join(crate::APP_NAME), base.join("Marquee"));
    if !new.exists() && old.join("library.db").is_file() { old } else { new }
}

/// Bring a library from before the new name along, with everything in it. Only the programs call this,
/// once, as they start: looking up a path must never change anything on the disk.
pub fn settle_in() {
    if let (None, false, Some(base)) = (std::env::var_os("ARCGLOW_HOME"), exe_dir().join("portable.txt").exists(), local()) {
        settle(&base);
    }
}

fn settle(base: &Path) {
    let (now, new) = (where_kept(base), base.join(crate::APP_NAME));
    if now != new {
        // Not possible while the old version is still open. There's always a next time.
        let _ = std::fs::rename(now, new);
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

pub fn sibling(exe: &str) -> PathBuf {
    exe_dir().join(exe)
}

fn agent(name: &str) -> PathBuf {
    home().join("agent").join(name)
}

/// Games the agent recognises. Written by the app.
pub fn watch_list() -> PathBuf { agent("games.tsv") }
/// Hotkey and remote settings for the agent. Written by the app.
pub fn agent_config() -> PathBuf { agent("config.tsv") }
/// Finished play sessions waiting to be read by the app. Appended by the agent.
pub fn journal() -> PathBuf { agent("sessions.tsv") }
/// The session in progress, refreshed every minute so a crash loses little.
pub fn heartbeat() -> PathBuf { agent("current.tsv") }
/// What Boost changed, written before it changes anything.
pub fn boost_state() -> PathBuf { agent("boost.tsv") }
/// Library snapshot served to a paired phone. Written by the app.
pub fn remote_library() -> PathBuf { agent("remote.json") }

pub fn library_db() -> PathBuf { home().join("library.db") }
pub fn knowledge_db() -> PathBuf { home().join("knowledge.db") }
pub fn art() -> PathBuf { home().join("art") }
pub fn saves() -> PathBuf { home().join("saves") }

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_library_from_before_the_new_name_moves_over_once() {
        let base = std::env::temp_dir().join(format!("arcglow-settle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (old, new) = (base.join("Marquee"), base.join("Arcglow"));
        fs::create_dir_all(old.join("art")).unwrap();
        // Without a library in it, the old folder isn't ours to touch.
        settle(&base);
        assert!(old.exists() && where_kept(&base) == new);
        fs::write(old.join("library.db"), "games").unwrap();
        fs::write(old.join("art/1.jpg"), "cover").unwrap();
        // Asking where it is changes nothing.
        assert_eq!(where_kept(&base), old);
        assert!(old.join("library.db").exists() && !new.exists());
        settle(&base);
        assert_eq!(where_kept(&base), new);
        assert_eq!(fs::read_to_string(new.join("art/1.jpg")).unwrap(), "cover");
        assert!(!old.exists());
        // A library that's already here always wins, and nothing is overwritten.
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("library.db"), "other").unwrap();
        settle(&base);
        assert_eq!(where_kept(&base), new);
        assert_eq!(fs::read_to_string(new.join("library.db")).unwrap(), "games");
        assert!(old.join("library.db").exists());
        fs::remove_dir_all(&base).unwrap();
    }
}
