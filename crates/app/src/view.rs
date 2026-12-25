//! Which games are shown, and in what order.

use arcglow_core::db::{Collection, Game, Presence, Status};
use arcglow_core::detect::Source;
use arcglow_core::names;
use arcglow_core::sys::now;
use std::cmp::Reverse;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Recent,
    Name,
    Played,
    Added,
    Size,
    Released,
    Review,
    Rating,
}

impl Sort {
    pub const ALL: [(Sort, &'static str, &'static str); 8] = [
        (Sort::Recent, "recent", "Recently played"), (Sort::Name, "name", "Name"), (Sort::Played, "played", "Most played"), (Sort::Added, "added", "Newest here"),
        (Sort::Size, "size", "Biggest"), (Sort::Released, "released", "Release date"), (Sort::Review, "review", "Best reviewed"), (Sort::Rating, "rating", "Your rating"),
    ];
    pub fn parse(s: &str) -> Self {
        Self::ALL.iter().find(|x| x.1 == s).map(|x| x.0).unwrap_or_default()
    }
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|x| x.0 == self).unwrap().2
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// `all`, `favorites`, `unplayed`, `s:1` for a status or `c:4` for a collection.
    pub chip: String,
    pub sources: Vec<Source>,
    pub genre: String,
    pub controller: bool,
    pub hidden: bool,
    pub away: bool,
    pub sort: Sort,
    pub query: String,
}

impl View {
    pub fn filters(&self) -> i32 {
        self.sources.len() as i32 + !self.genre.is_empty() as i32 + self.controller as i32 + self.hidden as i32 + self.away as i32
    }

    fn admits(&self, g: &Game, members: &[(i64, i64)]) -> bool {
        g.presence != Presence::Gone
            && g.hidden == self.hidden
            && (self.sources.is_empty() || self.sources.contains(&g.source))
            && (self.genre.is_empty() || g.genres.contains(&self.genre))
            && (!self.controller || g.controller)
            && (!self.away || g.presence == Presence::DriveMissing)
            && match self.chip.split_once(':') {
                Some(("c", c)) => c.parse().is_ok_and(|c: i64| members.contains(&(c, g.id))),
                Some(("s", s)) => s.parse().is_ok_and(|s: i64| g.status as i64 == s),
                _ => match self.chip.as_str() {
                    "favorites" => g.favorite,
                    "unplayed" => g.playtime == 0 && g.last_played == 0,
                    _ => true,
                },
            }
    }

    /// Positions of the games to show. `words` is prepared once per library load.
    pub fn apply(&self, games: &[Game], words: &[(Vec<String>, String)], members: &[(i64, i64)]) -> Vec<usize> {
        let query = self.query.trim();
        if !query.is_empty() {
            // Searching looks through everything that isn't hidden, whatever shelf is open.
            let mut hits: Vec<(u32, Reverse<i64>, usize)> = games
                .iter()
                .enumerate()
                .filter(|(_, g)| g.presence != Presence::Gone && !g.hidden)
                .filter_map(|(i, g)| Some((names::rank(query, &words[i].0, &words[i].1)?, Reverse(g.last_played), i)))
                .collect();
            hits.sort_unstable();
            return hits.into_iter().map(|h| h.2).collect();
        }
        let mut v: Vec<usize> = (0..games.len()).filter(|i| self.admits(&games[*i], members)).collect();
        v.sort_by_cached_key(|i| {
            let g = &games[*i];
            let first = match self.sort {
                Sort::Name => 0,
                // Something just added belongs up front too, until it has been played.
                Sort::Recent => -if g.last_played > 0 { g.last_played } else if now() - g.added < 7 * 86400 { g.added } else { 0 },
                Sort::Played => -g.playtime,
                Sort::Added => -g.added,
                Sort::Size => -g.size,
                Sort::Released => -g.released,
                Sort::Review => -if g.review_count >= 50 { g.review } else { 0 },
                Sort::Rating => -g.rating,
            };
            (first, names::sort_name(&g.name))
        });
        v
    }
}

/// The shelves above the grid. Empty ones aren't offered.
pub fn chips(games: &[Game], collections: &[Collection]) -> Vec<(String, String, usize)> {
    let live = || games.iter().filter(|g| g.presence != Presence::Gone && !g.hidden);
    let mut v = vec![("all".to_string(), "All games".to_string(), live().count())];
    let mut add = |id: String, label: &str, n: usize| {
        if n > 0 {
            v.push((id, label.to_string(), n));
        }
    };
    add("favorites".into(), "Favorites", live().filter(|g| g.favorite).count());
    for s in Status::ALL.into_iter().skip(1) {
        add(format!("s:{}", s as i64), s.label(), live().filter(|g| g.status == s).count());
    }
    add("unplayed".into(), "Not played yet", live().filter(|g| g.playtime == 0 && g.last_played == 0).count());
    for c in collections {
        v.push((format!("c:{}", c.id), c.name.clone(), c.count as usize));
    }
    v
}

pub fn genres(games: &[Game]) -> Vec<(String, usize)> {
    let mut m: BTreeMap<&str, usize> = BTreeMap::new();
    for g in games.iter().filter(|g| g.presence != Presence::Gone && !g.hidden) {
        for x in &g.genres {
            *m.entry(x).or_default() += 1;
        }
    }
    let mut v: Vec<(String, usize)> = m.into_iter().map(|(g, n)| (g.to_string(), n)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

pub fn sources(games: &[Game]) -> Vec<(Source, usize)> {
    Source::ALL.into_iter().map(|s| (s, games.iter().filter(|g| g.source == s && g.presence != Presence::Gone && !g.hidden).count())).filter(|x| x.1 > 0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcglow_core::db::Db;

    fn library(n: usize) -> (Vec<Game>, Vec<(Vec<String>, String)>) {
        let d = Db::memory().unwrap();
        for i in 0..n {
            d.c.execute(
                "INSERT INTO game(key,source,source_id,name,added,store_playtime,last_played,favorite) VALUES(?1,?2,?1,?3,1,?4,?5,?6)",
                rusqlite::params![format!("k{i}"), if i % 2 == 0 { "steam" } else { "local" }, format!("The Game {i}"), i as i64 * 60, (i as i64 % 7) * 1000, i % 5 == 0],
            ).unwrap();
        }
        let g = d.games().unwrap();
        let w = g.iter().map(|g| (names::words(&g.name), names::initials(&g.name))).collect();
        (g, w)
    }

    #[test]
    fn shelves_filters_and_order_combine() {
        let (g, w) = library(40);
        let v = View { chip: "favorites".into(), sort: Sort::Played, ..Default::default() };
        let r = v.apply(&g, &w, &[]);
        assert_eq!(r.len(), 8);
        assert!(r.windows(2).all(|p| g[p[0]].playtime >= g[p[1]].playtime));
        let r = View { sources: vec![Source::Local], ..Default::default() }.apply(&g, &w, &[]);
        assert!(r.len() == 20 && r.iter().all(|i| g[*i].source == Source::Local));
        let r = View { chip: "c:3".into(), ..Default::default() }.apply(&g, &w, &[(3, g[4].id), (2, g[5].id)]);
        assert_eq!(r, [4]);
    }

    #[test]
    fn searching_ignores_the_open_shelf() {
        let (g, w) = library(40);
        let r = View { chip: "favorites".into(), query: "game 17".into(), ..Default::default() }.apply(&g, &w, &[]);
        assert_eq!(g[r[0]].name, "The Game 17");
    }

    #[test]
    fn empty_shelves_are_not_offered() {
        let (g, _) = library(4);
        let c = chips(&g, &[]);
        assert_eq!(c.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["all", "favorites", "unplayed"]);
    }
}
