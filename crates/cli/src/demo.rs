//! A made-up library for screenshots, tests and measurements. Nothing in it is a real game.

use arcglow_core::db::Db;
use arcglow_core::{knowledge::Knowledge, library, meta, time};
use arcglow_sys::{now, tsv};
use rusqlite::params;
use std::path::Path;

/// Folder, store shown, gigabytes, hours played, days since last played.
const GAMES: &[(&str, &str, f64, f64, i64)] = &[
    ("Hades II", "steam", 10.4, 96.0, 0), ("Cyberpunk 2077", "gog", 83.1, 142.0, 4), ("ELDEN RING", "steam", 62.8, 188.0, 12), ("Hollow Knight Silksong", "steam", 7.9, 41.0, 2),
    ("Baldurs Gate 3", "steam", 146.0, 210.0, 61), ("Balatro", "local", 0.2, 73.0, 1), ("Control", "epic", 44.7, 18.0, 240), ("Celeste", "local", 1.2, 26.0, 90),
    ("Disco Elysium", "gog", 11.6, 34.0, 310), ("Stardew Valley", "steam", 0.7, 120.0, 20), ("Outer Wilds", "local", 8.3, 22.0, 400), ("Red Dead Redemption 2", "epic", 119.5, 67.0, 200),
    ("The Witcher 3 Wild Hunt", "gog", 57.2, 156.0, 520), ("DOOM Eternal", "steam", 86.4, 29.0, 260), ("Alan Wake 2", "epic", 92.3, 21.0, 45), ("Portal 2", "steam", 13.1, 15.0, 700),
    ("Sea of Stars", "local", 4.6, 12.0, 33), ("Dave the Diver", "steam", 9.8, 38.0, 75), ("Factorio", "local", 3.4, 164.0, 8), ("Inside", "local", 2.1, 4.0, 600),
    ("Slay the Spire", "steam", 0.6, 88.0, 30), ("Cuphead", "local", 3.9, 0.0, 0), ("Death Stranding", "epic", 71.0, 0.0, 0), ("God of War", "steam", 68.9, 31.0, 150),
    ("Horizon Zero Dawn", "steam", 74.2, 44.0, 380), ("Hi-Fi RUSH", "xbox", 16.3, 11.0, 120), ("Forza Horizon 5", "xbox", 138.0, 52.0, 18), ("It Takes Two", "ea", 41.6, 13.0, 210),
    ("Titanfall 2", "ea", 57.8, 19.0, 440), ("Anno 1800", "ubisoft", 82.7, 63.0, 95), ("Vampire Survivors", "steam", 0.9, 47.0, 27), ("Subnautica", "local", 9.2, 36.0, 330),
    ("Terraria", "steam", 0.6, 93.0, 170), ("Tunic", "local", 2.8, 14.0, 65), ("Pentiment", "xbox", 7.4, 16.0, 290), ("Lies of P", "steam", 47.5, 0.0, 0),
    ("Sifu", "epic", 22.4, 17.0, 135), ("Inscryption", "gog", 3.1, 0.0, 0), ("Return of the Obra Dinn", "local", 2.3, 9.0, 480), ("Deep Rock Galactic", "steam", 4.1, 58.0, 40),
];

/// Same numbers every time, so screenshots can be compared.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n.max(1)
    }
}

type R = Result<(), Box<dyn std::error::Error + Send + Sync>>;

/// Fill the library at `ARCGLOW_HOME` with pretend games kept in `folder`.
pub fn make(folder: &Path) -> R {
    if std::env::var_os("ARCGLOW_HOME").is_none() {
        return Err("Set ARCGLOW_HOME to a new folder first, so a real library is never touched.".into());
    }
    // Runs of the app need the same setting, or the games really on this PC would join in.
    let list = arcglow_sys::paths::home().join("stores.tsv");
    std::env::set_var("ARCGLOW_PRETEND_STORES", &list);
    let game = std::env::current_exe()?.with_file_name("demo-game.exe");
    let kb = Knowledge::open_default();
    let mut db = Db::open_default()?;
    if !db.games()?.is_empty() {
        return Err("That library already has games in it.".into());
    }
    let mut stores = String::new();
    for (i, (name, store, ..)) in GAMES.iter().enumerate() {
        let d = folder.join(name);
        std::fs::create_dir_all(&d)?;
        // The program a known game is expected to have, so detection is really exercised.
        let exe = kb.by_dir(name).into_iter().chain(kb.by_name(name)).find_map(|k| kb.exes(k.id).into_iter().next()).unwrap_or_else(|| format!("{}.exe", name.replace(' ', "")));
        let to = d.join(exe.replace('/', "\\"));
        std::fs::create_dir_all(to.parent().unwrap_or(&d))?;
        std::fs::copy(&game, &to)?;
        std::fs::write(d.join("steam_api64.dll"), b"demo")?;
        if *store != "local" {
            stores += &tsv::line(&[store, &format!("demo-{i}"), &kb.by_dir(name).into_iter().chain(kb.by_name(name)).next().map_or(name.to_string(), |k| k.name), &d.to_string_lossy(), &exe.replace('/', "\\")]);
            stores.push('\n');
        }
    }
    std::fs::write(&list, stores)?;
    db.add_folder(folder)?;
    let seen = library::look(&[folder.to_path_buf()], &[], &kb, &mut |_| {});
    let ch = library::merge(&mut db, &seen, &kb)?;
    println!("{} of {} pretend games were recognised", ch.added.len(), GAMES.len());

    let (t, mut dice) = (now(), Dice(20261225));
    let today = time::local(t).days;
    let tx = db.c.transaction()?;
    for (i, (name, _, gb, hours, idle)) in GAMES.iter().enumerate() {
        let id: i64 = match tx.query_row("SELECT id FROM game WHERE dir=? COLLATE NOCASE", [folder.join(name).to_string_lossy()], |r| r.get(0)) {
            Ok(id) => id,
            Err(_) => { println!("missing: {name}"); continue }
        };
        let packed = matches!(*name, "Factorio" | "Subnautica" | "Outer Wilds");
        let size = (gb * 1e9) as i64;
        tx.execute(
            "UPDATE game SET size=?, saved=?, size_at=?, added=?, favorite=?, status=?, rating=?, save_paths=? WHERE id=?",
            params![size, if packed { size / 4 } else { 0 }, t + 400 * 86400, t - (idle + 40) * 86400 - i as i64 * 3600, matches!(i, 0 | 3 | 5 | 9), match i { 0 | 3 => 1, 21 | 22 | 35 | 37 => 2, 7 | 8 | 10 | 15 => 3, _ => 0 },
                if *hours > 60.0 { 5 } else if *hours > 25.0 { 4 } else { 0 }, folder.join(name).join("Saves").to_string_lossy(), id],
        )?;
        if *hours == 0.0 {
            continue;
        }
        // Evenings, mostly, spread back from the last time it was played.
        let (mut left, mut day) = ((hours * 3600.0) as i64, today - idle);
        let mut n = 0;
        while left > 600 && n < 90 && day > today - 720 {
            let long = (1200 + dice.roll(8400) as i64).min(left);
            let hour = [19, 20, 20, 21, 21, 22, 23, 16, 14, 11][dice.roll(10) as usize];
            let start = (time::start_of_day(day) + hour * 3600 + dice.roll(3000) as i64).min(t - long - 600);
            tx.execute("INSERT OR IGNORE INTO session(game,started,total,active) VALUES(?,?,?,?)", params![id, start, long, long - dice.roll(500) as i64])?;
            (left, n) = (left - long, n + 1);
            day -= 1 + dice.roll(3) as i64;
        }
        tx.execute("UPDATE game SET own_playtime=(SELECT COALESCE(SUM(total),0) FROM session WHERE game=?1), last_played=(SELECT MAX(started+total) FROM session WHERE game=?1), store_playtime=?2 WHERE id=?1", params![id, left.max(0)])?;
    }
    for (c, list) in [("Couch co-op", &["It Takes Two", "Cuphead", "Stardew Valley", "Deep Rock Galactic"][..]), ("Short and great", &["Inside", "Portal 2", "Celeste", "Tunic", "Return of the Obra Dinn"][..])] {
        tx.execute("INSERT INTO collection(name) VALUES(?)", [c])?;
        let c = tx.last_insert_rowid();
        for g in list {
            tx.execute("INSERT OR IGNORE INTO in_collection SELECT ?, id FROM game WHERE dir=? COLLATE NOCASE", params![c, folder.join(g).to_string_lossy()])?;
        }
    }
    tx.commit()?;
    let ok = std::sync::atomic::AtomicUsize::new(0);
    meta::refresh_many(db.games()?, &|_, r| {
        if r.is_ok() { ok.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    });
    println!("{} looked up", ok.into_inner());
    db.put_flag("welcomed", true)?;
    Ok(())
}

/// Copy the library at `ARCGLOW_HOME` until it holds `n` games, for measuring big libraries.
pub fn grow(n: usize) -> R {
    if std::env::var_os("ARCGLOW_HOME").is_none() {
        return Err("Set ARCGLOW_HOME first, so a real library is never touched.".into());
    }
    let db = Db::open_default()?;
    let have = db.games()?;
    let mut dice = Dice(7);
    const WORDS: [&str; 24] = ["Shadow", "Iron", "Last", "Star", "Crimson", "Hollow", "Silent", "Ember", "Frost", "Neon", "Deep", "Lost", "Valley", "Kingdom", "Drift", "Signal", "Harbor", "Echo", "Rally", "Garden", "Protocol", "Voyage", "Knights", "Tides"];
    db.c.execute_batch("BEGIN")?;
    for i in have.len()..n {
        let from = &have[i % have.len()];
        let name = format!("{} {} {}", WORDS[dice.roll(24) as usize], WORDS[dice.roll(24) as usize], i);
        db.c.execute(
            "INSERT INTO game(key,source,source_id,name,dir,exe,added,size,size_at,meta_at,description,genres,accent,art) SELECT ?1,'local','',?2,?3,'game.exe',added,size,size_at,meta_at,description,genres,accent,1 FROM game WHERE id=?4",
            params![format!("local:grown-{i}"), name, format!(r"Z:\Pretend\{i}"), from.id],
        )?;
        let id = db.c.last_insert_rowid();
        for f in [arcglow_core::art::cover, arcglow_core::art::hero, arcglow_core::art::phone] {
            let _ = std::fs::hard_link(f(from.id), f(id));
        }
    }
    db.c.execute_batch("COMMIT")?;
    println!("{n} games");
    Ok(())
}
