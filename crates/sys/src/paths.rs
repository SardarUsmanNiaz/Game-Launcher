//! Where everything lives.

use std::path::{Path, PathBuf};

/// Data folder. `MARQUEE_HOME` wins (used by tests), then a `portable.txt`
/// next to the program, then the user's local app data.
pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("MARQUEE_HOME") {
        return PathBuf::from(h);
    }
    let dir = exe_dir();
    if dir.join("portable.txt").exists() {
        return dir.join("data");
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(dir).join(crate::APP_NAME)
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
