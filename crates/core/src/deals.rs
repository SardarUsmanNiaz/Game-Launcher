//! Games being given away, and prices for the wishlist.

use crate::db::Db;
use crate::meta;
use crate::net::{self, NetResult};
use crate::sys::{now, paths};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Free {
    pub title: String,
    pub store: String,
    pub about: String,
    pub image: String,
    pub url: String,
    /// Usual price as text, or empty.
    pub worth: String,
    pub starts: i64,
    pub ends: i64,
}

fn file() -> PathBuf {
    paths::home().join("cache").join("free.json")
}

/// The last list that was fetched, and when. Shown at once and when offline.
pub fn cached() -> (Vec<Free>, i64) {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// The store region for prices, such as `US` or `PK`.
pub fn country() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultGeoName;
    let mut b = [0u16; 8];
    unsafe { GetUserDefaultGeoName(b.as_mut_ptr(), 8) };
    let s = crate::sys::from_wide(&b);
    if s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()) { s } else { "US".into() }
}

pub fn fetch_free() -> NetResult<Vec<Free>> {
    let c = country();
    let (epic, others) = std::thread::scope(|s| {
        let e = s.spawn(|| net::json(&format!("https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=en-US&country={c}&allowCountries={c}")).map(|v| epic(&v, now())));
        let g = s.spawn(|| net::json("https://www.gamerpower.com/api/giveaways?platform=pc&type=game").map(|v| gamerpower(&v, now())));
        (e.join().unwrap_or(Err("failed".into())), g.join().unwrap_or(Err("failed".into())))
    });
    let mut all = match (epic, others) {
        (Err(e), Err(_)) => return Err(e),
        (a, b) => a.unwrap_or_default().into_iter().chain(b.unwrap_or_default()).collect::<Vec<_>>(),
    };
    let mut seen = std::collections::HashSet::new();
    all.retain(|f| seen.insert(crate::names::key(&f.title)));
    let _ = marquee_sys::files::write_atomic(&file(), &serde_json::to_vec(&(&all, now())).unwrap_or_default());
    Ok(all)
}

/// `2026-07-24T15:00:00.000Z` or `2026-07-24 15:00:00`
pub fn parse_time(s: &str) -> Option<i64> {
    let n: Vec<i64> = s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).take(6).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let [y, m, d, rest @ ..] = n.as_slice() else { return None };
    if !(1..=12).contains(m) || !(1..=31).contains(d) || !(1970..3000).contains(y) {
        return None;
    }
    let at = |i: usize| rest.get(i).copied().unwrap_or(0);
    Some(crate::time::days_from_civil(*y, *m, *d) * 86400 + at(0) * 3600 + at(1) * 60 + at(2))
}

fn epic(v: &Value, t: i64) -> Vec<Free> {
    let mut out = Vec::new();
    for e in v["data"]["Catalog"]["searchStore"]["elements"].as_array().into_iter().flatten() {
        let offers = |k: &str| -> Vec<(i64, i64)> {
            e["promotions"][k].as_array().into_iter().flatten().flat_map(|g| g["promotionalOffers"].as_array().into_iter().flatten())
                .filter(|o| o["discountSetting"]["discountPercentage"].as_i64() == Some(0))
                .filter_map(|o| Some((parse_time(o["startDate"].as_str()?)?, parse_time(o["endDate"].as_str()?)?))).collect()
        };
        let Some((starts, ends)) = offers("promotionalOffers").into_iter().chain(offers("upcomingPromotionalOffers")).find(|(_, end)| *end > t) else { continue };
        let title = e["title"].as_str().unwrap_or_default();
        if title.is_empty() || title == "Mystery Game" {
            continue;
        }
        let slug = e["catalogNs"]["mappings"].as_array().into_iter().flatten().chain(e["offerMappings"].as_array().into_iter().flatten())
            .filter_map(|m| m["pageSlug"].as_str()).next().or(e["productSlug"].as_str()).unwrap_or_default().trim_end_matches("/home");
        let ok = !slug.is_empty() && slug.chars().all(|c| c.is_ascii_alphanumeric() || "-/_".contains(c));
        let image = |t: &str| e["keyImages"].as_array().into_iter().flatten().find(|i| i["type"] == t).and_then(|i| i["url"].as_str());
        let worth = e["price"]["totalPrice"]["fmtPrice"]["originalPrice"].as_str().unwrap_or_default();
        out.push(Free {
            title: title.into(), store: "Epic Games".into(), about: e["description"].as_str().unwrap_or_default().into(),
            image: image("OfferImageWide").or(image("DieselStoreFrontWide")).or(image("Thumbnail")).unwrap_or_default().into(),
            url: if ok { format!("https://store.epicgames.com/en-US/p/{slug}") } else { "https://store.epicgames.com/en-US/free-games".into() },
            worth: if worth == "0" { String::new() } else { worth.into() }, starts, ends,
        });
    }
    out.sort_by_key(|f| f.starts);
    out
}

/// Only giveaways from the real stores. Key sites and mailing lists are left out.
fn gamerpower(v: &Value, t: i64) -> Vec<Free> {
    let mut out = Vec::new();
    for e in v.as_array().into_iter().flatten() {
        let s = |k: &str| e[k].as_str().unwrap_or_default().to_string();
        let platforms = s("platforms");
        let Some(store) = [("Steam", "Steam"), ("Epic Games Store", "Epic Games"), ("GOG", "GOG"), ("Itch.io", "itch.io"), ("Ubisoft", "Ubisoft"), ("Origin", "EA")]
            .iter().find(|(p, _)| platforms.contains(p)).map(|(_, n)| *n) else { continue };
        let title = s("title");
        // Early access keys and add-ons aren't free games.
        if ["Key Giveaway", "DLC", "Beta", "Pack", "Alpha", "Playtest"].iter().any(|b| title.contains(b)) || s("status") == "Expired" {
            continue;
        }
        let ends = parse_time(&s("end_date")).unwrap_or(0);
        if ends != 0 && ends < t {
            continue;
        }
        let url = s("open_giveaway_url");
        if !url.starts_with("https://www.gamerpower.com/") {
            continue;
        }
        let name = title.split(" (").next().unwrap_or(&title).trim_end_matches(" Giveaway").trim();
        out.push(Free {
            title: name.into(), store: store.into(), about: s("description"), image: s("image"), url,
            worth: Some(s("worth")).filter(|w| w != "N/A").unwrap_or_default(), starts: 0, ends,
        });
    }
    out
}

// Wishlist

#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub appid: u32,
    pub name: String,
    pub price: i64,
    pub full: i64,
    pub discount: i64,
    pub price_text: String,
    pub full_text: String,
    pub ends: i64,
    pub checked: i64,
}

pub fn wishes(db: &Db) -> rusqlite::Result<Vec<Wish>> {
    db.c.prepare("SELECT appid,name,price,full_price,discount,price_text,full_text,ends,checked FROM wish ORDER BY discount DESC, name COLLATE NOCASE")?
        .query_map([], |r| Ok(Wish { appid: r.get(0)?, name: r.get(1)?, price: r.get(2)?, full: r.get(3)?, discount: r.get(4)?, price_text: r.get(5)?, full_text: r.get(6)?, ends: r.get(7)?, checked: r.get(8)? }))?
        .collect()
}

pub fn add_wish(db: &Db, appid: u32, name: &str) -> rusqlite::Result<()> {
    db.c.execute("INSERT OR IGNORE INTO wish(appid,name,added) VALUES(?,?,?)", params![appid, name, now()]).map(|_| ())
}

pub fn remove_wish(db: &Db, appid: u32) -> rusqlite::Result<()> {
    let _ = std::fs::remove_file(wish_art(appid));
    db.c.execute("DELETE FROM wish WHERE appid=?", [appid]).map(|_| ())
}

pub fn wish_art(appid: u32) -> PathBuf {
    paths::home().join("cache").join(format!("wish-{appid}.jpg"))
}

/// Update prices. Returns names that just became cheaper.
pub fn check_wishes(db: &Db) -> NetResult<Vec<String>> {
    let w = wishes(db).map_err(|e| e.to_string())?;
    let mut cheaper = Vec::new();
    for part in w.chunks(40) {
        for i in meta::items(&part.iter().map(|w| w.appid).collect::<Vec<_>>(), &country())? {
            let old = part.iter().find(|w| w.appid == i.appid);
            if old.is_some_and(|o| o.checked > 0 && i.discount > o.discount) {
                cheaper.push(i.name.clone());
            }
            db.c.execute(
                "UPDATE wish SET name=?,price=?,full_price=?,discount=?,price_text=?,full_text=?,ends=?,checked=? WHERE appid=?",
                params![i.name, i.price, i.full_price, i.discount, i.price_text, i.full_text, i.sale_ends, now(), i.appid],
            ).map_err(|e| e.to_string())?;
            if !wish_art(i.appid).exists() {
                if let Some(b) = i.header.and_then(|h| net::bytes(&h, 8 << 20).ok()) {
                    let _ = marquee_sys::files::write_atomic(&wish_art(i.appid), &b);
                }
            }
        }
    }
    Ok(cheaper)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dates() {
        assert_eq!(parse_time("1970-01-02T00:00:01.000Z"), Some(86401));
        assert_eq!(parse_time("2026-12-25 12:00:00"), Some(1798200000));
        assert_eq!(parse_time("N/A"), None);
        assert_eq!(parse_time("2026-99-01"), None);
    }

    #[test]
    fn epic_lists_current_and_coming_games_only() {
        let offer = |a: &str, b: &str, p: i64| serde_json::json!([{"promotionalOffers":[{"startDate":a,"endDate":b,"discountSetting":{"discountPercentage":p}}]}]);
        let g = |t: &str, now: Value, next: Value| serde_json::json!({"title":t,"description":"d","productSlug":"some-game/home","keyImages":[{"type":"OfferImageWide","url":"https://x/y.jpg"}],
            "price":{"totalPrice":{"fmtPrice":{"originalPrice":"$19.99"}}},"promotions":{"promotionalOffers":now,"upcomingPromotionalOffers":next}});
        let none = serde_json::json!([]);
        let v = serde_json::json!({"data":{"Catalog":{"searchStore":{"elements":[
            g("Next", none.clone(), offer("2026-02-01T00:00:00Z", "2026-02-08T00:00:00Z", 0)),
            g("Now", offer("2026-01-01T00:00:00Z", "2026-01-20T00:00:00Z", 0), none.clone()),
            g("Only cheaper", offer("2026-01-01T00:00:00Z", "2026-01-20T00:00:00Z", 50), none.clone()),
            g("Over", offer("2025-01-01T00:00:00Z", "2025-01-20T00:00:00Z", 0), none.clone()),
            {"title":"No offers","promotions":null}
        ]}}}});
        let f = epic(&v, parse_time("2026-01-10").unwrap());
        assert_eq!(f.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["Now", "Next"]);
        assert_eq!((f[0].url.as_str(), f[0].worth.as_str()), ("https://store.epicgames.com/en-US/p/some-game", "$19.99"));
    }

    #[test]
    fn giveaways_from_unknown_sites_are_left_out() {
        let g = |t: &str, p: &str, u: &str| serde_json::json!({"title":t,"platforms":p,"open_giveaway_url":u,"worth":"N/A","end_date":"N/A","status":"Active"});
        let ok = "https://www.gamerpower.com/open/x";
        let v = serde_json::json!([g("Nice (Steam) Giveaway", "PC, Steam", ok), g("Odd", "PC, DRM-Free", ok), g("Bad", "PC, Steam", "https://evil.example/"), g("Thing Key Giveaway", "PC, Steam", ok)]);
        let f = gamerpower(&v, 0);
        assert_eq!(f.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["Nice"]);
    }
}
