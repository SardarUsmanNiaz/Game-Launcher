//! `marquee-cli`: the core without a window.

use marquee_core::{db::Db, detect, knowledge, library, scan};
use marquee_sys::paths;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match a.as_slice() {
        ["knowledge", from, to] => build_knowledge(from, to),
        ["scan"] => scan_all(),
        ["inspect", dir] => inspect(Path::new(dir)),
        ["list"] => list(),
        _ => {
            eprintln!("marquee-cli scan              find every game on this PC\nmarquee-cli list              show the library\nmarquee-cli inspect <folder>  explain what a folder looks like\nmarquee-cli knowledge <manifest.yaml> <out.db>");
            std::process::exit(2);
        }
    };
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

type R = Result<(), Box<dyn std::error::Error + Send + Sync>>;

fn build_knowledge(from: &str, to: &str) -> R {
    let t = Instant::now();
    let n = knowledge::build(std::io::BufReader::new(std::fs::File::open(from)?), Path::new(to))?;
    println!("{n} games in {:.1?}, {:.1} MB", t.elapsed(), std::fs::metadata(to)?.len() as f64 / 1e6);
    Ok(())
}

fn scan_all() -> R {
    let kb = knowledge::Knowledge::open_default();
    let mut db = Db::open_default()?;
    let t = Instant::now();
    if db.folders()?.is_empty() {
        for f in detect::windows::suggest_folders(&|p| p.to_string_lossy().to_lowercase().contains("steamapps"), &kb) {
            println!("watching {}", f.display());
            db.add_folder(&f)?;
        }
    }
    let folders: Vec<PathBuf> = db.folders()?.into_iter().filter(|f| f.enabled).map(|f| f.path).collect();
    println!("suggested folders in {:.0?} (known games database: {})", t.elapsed(), kb.is_available());
    let t = Instant::now();
    let seen = library::look(&folders, &db.ignored()?, &kb, &mut |_| {});
    let looked = t.elapsed();
    let ch = library::merge(&mut db, &seen, &kb)?;
    library::adopt_windows_history(&db, &detect::windows::last_opened())?;
    println!("scan {looked:.0?}, merge {:.0?}: {} new, {} gone, {} moved", t.elapsed() - looked, ch.added.len(), ch.removed.len(), ch.moved.len());
    list()
}

fn list() -> R {
    let mut g = Db::open_default()?.games()?;
    g.sort_by_key(|g| marquee_core::names::sort_name(&g.name));
    for g in g {
        println!("{:<44} {:<10} {:?} steam={:?} last={} hours={:.1} {}", g.name, g.source.label(), g.presence, g.steam_appid, g.last_played, g.playtime as f64 / 3600.0, g.exe.display());
    }
    Ok(())
}

fn inspect(dir: &Path) -> R {
    match scan::inspect(dir, &knowledge::Knowledge::open_default()) {
        None => println!("nothing playable in {}", dir.display()),
        Some(f) => {
            println!("{} steam={:?} game={}", f.name, f.steam, f.looks_like_game);
            for c in f.candidates {
                println!("{:>5}  {}", c.score, c.path.display());
            }
        }
    }
    Ok(())
}
