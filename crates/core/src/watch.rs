//! Notice new and removed games as they happen.

use crate::detect;
use notify::{EventKind, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Dropping this stops watching.
pub struct Watch {
    _w: notify::RecommendedWatcher,
}

/// Where stores write when they finish installing or removing something.
pub fn store_folders() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = detect::steam::root().map(|r| detect::steam::libraries(&r)).unwrap_or_default().into_iter().map(|l| l.join("steamapps")).collect();
    if let Some(p) = std::env::var_os("ProgramData") {
        v.push(Path::new(&p).join(r"Epic\EpicGamesLauncher\Data\Manifests"));
    }
    v.retain(|p| p.is_dir());
    v
}

/// Calls `changed` once things have gone quiet, so a game that's still copying isn't scanned half done.
pub fn start(folders: &[PathBuf], changed: impl Fn() + Send + 'static) -> Option<Watch> {
    start_with(folders, &store_folders(), Duration::from_secs(4), changed)
}

fn start_with(folders: &[PathBuf], stores: &[PathBuf], quiet: Duration, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    let (tx, rx) = channel::<()>();
    let mut w = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
        // Files being written to is the everyday noise of a running game. Only comings and goings count.
        if e.is_ok_and(|e| matches!(e.kind, EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(notify::event::ModifyKind::Name(_)))) {
            let _ = tx.send(());
        }
    })
    .ok()?;
    for f in folders {
        let _ = w.watch(f, RecursiveMode::Recursive);
    }
    for f in stores {
        let _ = w.watch(f, RecursiveMode::NonRecursive);
    }
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            let first = Instant::now();
            loop {
                match rx.recv_timeout(quiet) {
                    // A very long copy still gets looked at now and then.
                    Ok(()) if first.elapsed() < quiet * 20 => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                    _ => break,
                }
            }
            changed();
        }
    });
    Some(Watch { _w: w })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_changes_is_reported_once_and_only_after_it_ends() {
        let t = tempfile::tempdir().unwrap();
        let (tx, rx) = channel();
        let w = start_with(&[t.path().to_path_buf()], &[], Duration::from_millis(300), move || tx.send(Instant::now()).unwrap()).unwrap();
        for i in 0..5 {
            std::fs::write(t.path().join(format!("{i}")), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        let end = Instant::now();
        let at = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(at > end);
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err());
        drop(w);
    }
}
