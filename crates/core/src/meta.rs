//! Descriptions, genres, reviews and art, from Steam's public store pages.
//!
//! No key and no account needed. It also covers most games that aren't from Steam,
//! because nearly every PC game is sold there too. Everything is stored locally, so
//! each game is looked up once and the library then works offline.

use crate::db::{Db, Game};
use crate::net::{self, NetResult};
use crate::{art, detect, icon, names};
use serde_json::Value;
use std::collections::HashMap;

const API: &str = "https://api.steampowered.com";
const CDN: &str = "https://shared.akamai.steamstatic.com/store_item_assets/";

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub appid: u32,
    pub name: String,
}

/// Games on Steam matching a typed name, best first.
pub fn search(name: &str) -> NetResult<Vec<Hit>> {
    let v = net::json(&format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US", net::encode(name)))?;
    let mut hits: Vec<Hit> = v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| Some(Hit { appid: i["id"].as_u64()? as u32, name: i["name"].as_str()?.to_string() }))
        .collect();
    hits.sort_by_key(|h| std::cmp::Reverse((closeness(name, &h.name) * 1000.0) as i32));
    Ok(hits)
}

/// Close enough to accept without asking? Add-ons and soundtracks share most of a game's name,
/// so anything extra in the title counts against it.
fn closeness(wanted: &str, found: &str) -> f32 {
    if names::loose_key(wanted) == names::loose_key(found) {
        return 1.0;
    }
    let extra = ["soundtrack", "dlc", "pack", "pass", "demo", "artbook", "upgrade", "skin", "costume", "bundle", "playtest", "server"];
    let (w, f) = (names::key(wanted), names::key(found));
    let penalty = if extra.iter().any(|e| f.contains(e) && !w.contains(e)) { 0.4 } else { 0.0 };
    names::similarity(wanted, found) - penalty
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub appid: u32,
    pub name: String,
    pub description: String,
    pub developer: String,
    pub publisher: String,
    pub released: i64,
    pub tags: Vec<u32>,
    pub review: i64,
    pub review_count: i64,
    pub controller: bool,
    pub cover: Option<String>,
    pub hero: Option<String>,
    pub header: Option<String>,
    pub logo: String,
    pub price: i64,
    pub full_price: i64,
    pub discount: i64,
    pub price_text: String,
    pub full_text: String,
    pub sale_ends: i64,
}

pub fn items(ids: &[u32], country: &str) -> NetResult<Vec<Item>> {
    let ids: Vec<String> = ids.iter().map(|i| format!("{{\"appid\":{i}}}")).collect();
    let q = format!(
        r#"{{"ids":[{}],"context":{{"language":"english","country_code":"{country}"}},"data_request":{{"include_assets":true,"include_release":true,"include_basic_info":true,"include_tag_count":10,"include_reviews":true}}}}"#,
        ids.join(",")
    );
    let v = net::json(&format!("{API}/IStoreBrowseService/GetItems/v1?input_json={}", net::encode(&q)))?;
    Ok(v["response"]["store_items"].as_array().into_iter().flatten().filter_map(item).collect())
}

fn item(v: &Value) -> Option<Item> {
    if v["success"].as_i64() != Some(1) {
        return None;
    }
    let s = |x: &Value| x.as_str().unwrap_or_default().trim().to_string();
    let money = |x: &Value| x.as_str().and_then(|t| t.parse().ok()).or(x.as_i64()).unwrap_or(0);
    let people = |x: &Value| x.as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).take(2).collect::<Vec<_>>().join(", ");
    let appid = v["appid"].as_u64()? as u32;
    let a = &v["assets"];
    let format = a["asset_url_format"].as_str().unwrap_or_default();
    let url = |keys: &[&str]| {
        keys.iter().find_map(|k| a[*k].as_str()).filter(|_| format.contains("${FILENAME}")).map(|f| format!("{CDN}{}", format.replace("${FILENAME}", f)))
    };
    let info = &v["basic_info"];
    let buy = &v["best_purchase_option"];
    let price = money(&buy["final_price_in_cents"]);
    Some(Item {
        appid,
        name: s(&v["name"]),
        description: s(&info["short_description"]).replace("\r\n", "\n"),
        developer: people(&info["developers"]),
        publisher: people(&info["publishers"]),
        released: v["release"]["steam_release_date"].as_i64().unwrap_or(0),
        tags: v["tags"].as_array().into_iter().flatten().filter_map(|t| Some(t["tagid"].as_u64()? as u32)).collect(),
        review: v["reviews"]["summary_filtered"]["percent_positive"].as_i64().unwrap_or(0),
        review_count: v["reviews"]["summary_filtered"]["review_count"].as_i64().unwrap_or(0),
        controller: v["categories"]["controller_categoryids"].as_array().is_some_and(|c| c.iter().any(|x| matches!(x.as_i64(), Some(18 | 28)))),
        cover: url(&["library_capsule_2x", "library_capsule"]),
        hero: url(&["library_hero_2x", "library_hero"]),
        header: url(&["header_2x", "header"]),
        logo: format!("{CDN}steam/apps/{appid}/logo.png"),
        price,
        full_price: Some(money(&buy["original_price_in_cents"])).filter(|p| *p > 0).unwrap_or(price),
        discount: buy["discount_pct"].as_i64().unwrap_or(0),
        price_text: s(&buy["formatted_final_price"]),
        full_text: s(&buy["formatted_original_price"]),
        sale_ends: buy["active_discounts"].as_array().into_iter().flatten().filter_map(|d| d["discount_end_date"].as_i64()).min().unwrap_or(0),
    })
}

/// Tag numbers to names. Kept for a month: they hardly ever change.
pub fn tag_names() -> HashMap<u32, String> {
    let file = art::dir().join("tags.json");
    let fresh = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 30 * 86400));
    let saved = || std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<HashMap<u32, String>>(&b).ok());
    if fresh {
        if let Some(m) = saved() {
            return m;
        }
    }
    let got: Option<HashMap<u32, String>> = net::json(&format!("{API}/IStoreService/GetTagList/v1/?language=english")).ok().and_then(|v| {
        Some(v["response"]["tags"].as_array()?.iter().filter_map(|t| Some((t["tagid"].as_u64()? as u32, t["name"].as_str()?.to_string()))).collect())
    });
    match got {
        Some(m) if !m.is_empty() => {
            if let Ok(b) = serde_json::to_vec(&m) {
                let _ = arcglow_sys::files::write_atomic(&file, &b);
            }
            m
        }
        _ => saved().unwrap_or_default(),
    }
}

/// Player tags include opinions and trivia. These are the ones useful as genres.
const GENRES: &[&str] = &[
    "Action", "Adventure", "RPG", "Strategy", "Simulation", "Sports", "Racing", "Fighting", "Shooter", "FPS", "Third-Person Shooter", "Platformer",
    "Metroidvania", "Souls-like", "Roguelike", "Roguelite", "Puzzle", "Horror", "Survival", "Survival Horror", "Open World", "Sandbox", "Stealth",
    "Hack and Slash", "Beat 'em up", "City Builder", "Base Building", "Tower Defense", "Turn-Based Strategy", "Turn-Based Tactics", "RTS", "4X", "Grand Strategy", "MOBA",
    "MMORPG", "Battle Royale", "Card Game", "Deckbuilding", "Visual Novel", "Point & Click", "Walking Simulator", "Management", "Farming Sim", "Life Sim",
    "Rhythm", "Party Game", "Soccer", "Football", "Basketball", "Driving", "Flight", "JRPG", "Action RPG", "CRPG", "Tactical RPG", "Bullet Hell", "Immersive Sim",
    "Interactive Fiction", "Choices Matter", "Story Rich", "Co-op", "Multiplayer", "Singleplayer", "Indie", "Casual",
];

pub fn genres(tags: &[u32], names: &HashMap<u32, String>) -> Vec<String> {
    let mut v: Vec<String> = tags.iter().filter_map(|t| names.get(t)).filter(|n| GENRES.contains(&n.as_str())).cloned().collect();
    v.dedup();
    // Broad words are only worth a place when nothing more specific is there.
    let broad = ["Singleplayer", "Multiplayer", "Indie", "Casual", "Story Rich"];
    if v.iter().filter(|g| !broad.contains(&g.as_str())).count() >= 2 {
        v.retain(|g| !broad.contains(&g.as_str()));
    }
    v.truncate(4);
    v
}

/// Which Steam page describes this game? `None` when nothing is close enough: a wrong
/// match is worse than none.
pub fn find_match(g: &Game) -> NetResult<Option<u32>> {
    if g.steam_appid.is_some() {
        return Ok(g.steam_appid);
    }
    let hits = search(&g.name)?;
    Ok(hits.first().filter(|h| closeness(&g.name, &h.name) > 0.82).map(|h| h.appid))
}

/// Look up one game and store what was found. Returns true if anything visible changed.
/// An error means "try again later"; a game that simply isn't listed is not an error.
pub fn refresh(db: &Db, g: &Game, tags: &HashMap<u32, String>) -> NetResult<bool> {
    let found = match find_match(g)? {
        Some(id) => items(&[id], "US")?.pop(),
        None => None,
    };
    let e = |e: rusqlite::Error| e.to_string();
    match &found {
        Some(i) => {
            db.c.execute(
                "UPDATE game SET steam_appid=CASE WHEN appid_locked THEN steam_appid ELSE ?1 END, description=?2, developer=?3, publisher=?4, released=?5,
                 genres=?6, review=?7, review_count=?8, controller=?9, name=CASE WHEN name_locked OR source<>'local' THEN name ELSE ?10 END WHERE id=?11",
                rusqlite::params![i.appid, i.description, i.developer, i.publisher, i.released, genres(&i.tags, tags).join("\n"), i.review, i.review_count, i.controller, better_name(&g.name, &i.name), g.id],
            )
            .map_err(e)?;
            fetch_art(g, i);
        }
        None => own_art(g),
    }
    finish_art(db, g).map_err(e)?;
    db.set(g.id, "meta_at", arcglow_sys::now()).map_err(e)?;
    Ok(true)
}

/// Refresh several games at once, each worker with its own database connection.
/// `done` runs on the worker threads.
pub fn refresh_many(games: Vec<Game>, done: &(dyn Fn(i64, Result<(), String>) + Sync)) {
    if games.is_empty() {
        return;
    }
    let tags = tag_names();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..games.len().min(4) {
            s.spawn(|| {
                let Ok(db) = Db::open_default() else { return };
                while let Some(g) = games.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    done(g.id, refresh(&db, g, &tags).map(|_| ()));
                }
            });
        }
    });
}

/// Keep the title the user knows unless the store's is the same thing written properly.
fn better_name(ours: &str, store: &str) -> String {
    let store = store.replace(['™', '®', '©'], "").split_whitespace().collect::<Vec<_>>().join(" ");
    let shouting = |s: &str| s.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
    if names::key(ours) == names::key(&store) && !(shouting(&store) && !shouting(ours)) { store } else { ours.to_string() }
}

fn custom(id: i64, kind: &str) -> bool {
    art::dir().join(format!("{id}-{kind}.custom")).exists()
}

fn fetch_art(g: &Game, i: &Item) {
    let steam = detect::steam::root();
    let local = |file: &str| steam.as_ref().and_then(|s| detect::steam::cached_art(s, i.appid, file)).and_then(|p| std::fs::read(p).ok());
    let get = |url: &Option<String>| url.as_ref().and_then(|u| net::bytes(u, 24 << 20).ok());
    std::thread::scope(|s| {
        s.spawn(|| {
            if custom(g.id, "cover") {
                return;
            }
            let b = get(&i.cover).or_else(|| local("library_600x900.jpg")).or_else(|| get(&i.header));
            if let Some(img) = b.and_then(|b| art::decode(&b)) {
                let _ = art::store_cover(g.id, &img);
            }
        });
        s.spawn(|| {
            if let Some(img) = get(&i.hero).or_else(|| local("library_hero.jpg")).and_then(|b| art::decode(&b)) {
                let _ = art::store_hero(g.id, &img);
            }
        });
        s.spawn(|| {
            // Newer games keep the logo at an address the public data doesn't list, so Steam's own copy comes first.
            if let Some(b) = local("logo.png").or_else(|| net::bytes(&i.logo, 8 << 20).ok()) {
                let _ = art::store_logo(g.id, &b);
            }
        });
    });
}

/// Nothing online: look for art the game itself ships. Its icon is used by the interface directly.
fn own_art(g: &Game) {
    for f in ["library_600x900.jpg", "cover.jpg", "cover.png", "folder.jpg", "poster.jpg", "poster.png"] {
        if let Some(img) = art::load(&g.dir.join(f)) {
            if !custom(g.id, "cover") && art::store_cover(g.id, &img).is_ok() {
                return;
            }
        }
    }
}

fn finish_art(db: &Db, g: &Game) -> rusqlite::Result<()> {
    let accent = art::load(&art::hero(g.id))
        .or_else(|| art::load(&art::cover(g.id)))
        .map(|i| art::dominant(&i))
        .or_else(|| icon::extract(&g.exe_path()?, 64).map(|i| art::dominant(&image::DynamicImage::ImageRgba8(i).into_rgb8())))
        .unwrap_or_else(|| art::colour_for_name(&g.name));
    db.c.execute("UPDATE game SET accent=?, art=art+1 WHERE id=?", rusqlite::params![art::pack(accent), g.id]).map(|_| ())
}

/// Use the player's own picture as the cover, and keep it when details refresh.
pub fn set_cover(db: &Db, g: &Game, bytes: &[u8]) -> Result<(), String> {
    let img = art::decode(bytes).ok_or("That file isn't a picture Arcglow can read. JPG, PNG and WebP work.")?;
    art::store_cover(g.id, &img).map_err(|e| e.to_string())?;
    let _ = std::fs::write(art::dir().join(format!("{}-cover.custom", g.id)), b"");
    finish_art(db, g).map_err(|e| e.to_string())
}

pub fn clear_custom_cover(id: i64) {
    let _ = std::fs::remove_file(art::dir().join(format!("{id}-cover.custom")));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soundtracks_and_add_ons_are_not_the_game() {
        assert!(closeness("Moon Tale", "Moon Tale") > closeness("Moon Tale", "Moon Tale Soundtrack"));
        assert!(closeness("Moon Tale", "Moon Tale - Season Pass") < 0.82);
        assert!(closeness("Moon Tale", "Moon Tale™ - GOTY Edition") > 0.82);
        assert!(closeness("Moon Tale", "Moon Tale II") < 1.0);
    }

    #[test]
    fn reads_a_store_item() {
        let v: Value = serde_json::from_str(r#"{"success":1,"appid":7,"name":"X","basic_info":{"short_description":"Hi","developers":[{"name":"A"},{"name":"B"}]},
            "assets":{"asset_url_format":"steam/apps/7/${FILENAME}?t=1","library_capsule":"abc/library_capsule.jpg"},"reviews":{"summary_filtered":{"percent_positive":91,"review_count":10}},
            "categories":{"controller_categoryids":[28]},"best_purchase_option":{"final_price_in_cents":"999","original_price_in_cents":"1999","discount_pct":50,"formatted_final_price":"$9.99"}}"#).unwrap();
        let i = item(&v).unwrap();
        assert_eq!(i.cover.as_deref(), Some("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/7/abc/library_capsule.jpg?t=1"));
        assert_eq!((i.developer.as_str(), i.review, i.controller, i.price, i.discount), ("A, B", 91, true, 999, 50));
        assert!(i.hero.is_none());
        assert!(item(&serde_json::json!({"success": 0})).is_none());
    }

    #[test]
    fn genres_prefer_the_specific() {
        let n: HashMap<u32, String> = [(1, "Souls-like"), (2, "Difficult"), (3, "Action RPG"), (4, "Singleplayer")].map(|(k, v)| (k, v.to_string())).into();
        assert_eq!(genres(&[1, 2, 3, 4], &n), ["Souls-like", "Action RPG"]);
        assert_eq!(genres(&[4], &n), ["Singleplayer"]);
    }

    #[test]
    fn titles_are_cleaned_not_replaced() {
        assert_eq!(better_name("Far Isle 5", "Far Isle® 5"), "Far Isle 5");
        assert_eq!(better_name("Fighter 8", "FIGHTER 8"), "Fighter 8");
        assert_eq!(better_name("My Mod", "Other"), "My Mod");
    }
}
