//! A year of playing, summed up, and the pictures to share it with.

use crate::art;
use crate::db::{Db, Game, Session};
use crate::time::{self, MONTHS};
use crate::draw::{fit, fonts, width, Page};
use image::{Rgb, RgbImage};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recap {
    pub year: i64,
    pub total: i64,
    pub sessions: usize,
    /// Most played first, with seconds.
    pub games: Vec<(i64, i64)>,
    pub months: [i64; 12],
    pub hours: [i64; 24],
    pub weekdays: [i64; 7],
    /// Longest single session: game, seconds, when.
    pub longest: Option<(i64, i64, i64)>,
    /// Day since 1970 and seconds.
    pub busiest: Option<(i64, i64)>,
    /// Days in a row.
    pub streak: i64,
    pub days: usize,
    /// Games first played this year.
    pub new_games: usize,
    pub genres: Vec<(String, i64)>,
}

/// Spread a session over the hours it really covered, so one starting at 23:50 counts for the next day too.
fn slices(s: &Session) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let (mut t, end) = (s.started, s.started + s.total);
    while t < end {
        let next = (t - t.rem_euclid(3600) + 3600).min(end);
        out.push((t, next - t));
        t = next;
    }
    out
}

pub fn build(year: i64, sessions: &[Session], games: &HashMap<i64, Game>) -> Recap {
    let mut r = Recap { year, ..Default::default() };
    let (mut by_game, mut by_day, mut genres): (HashMap<i64, i64>, BTreeMap<i64, i64>, HashMap<&str, i64>) = Default::default();
    let mut first: HashMap<i64, i64> = HashMap::new();
    for s in sessions {
        let y = time::local(s.started).year;
        first.entry(s.game).and_modify(|f| *f = (*f).min(y)).or_insert(y);
        let mut any = false;
        for (t, n) in slices(s) {
            let l = time::local(t);
            if l.year != year {
                continue;
            }
            any = true;
            r.total += n;
            r.months[(l.month - 1) as usize] += n;
            r.hours[l.hour as usize] += n;
            r.weekdays[l.weekday as usize] += n;
            *by_day.entry(l.days).or_default() += n;
            *by_game.entry(s.game).or_default() += n;
            // A game's time is shared by its first genres, so nothing is counted twice.
            if let Some(g) = games.get(&s.game).and_then(|g| g.genres.first()) {
                *genres.entry(g).or_default() += n;
            }
        }
        if any {
            r.sessions += 1;
            if r.longest.is_none_or(|l| s.total > l.1) {
                r.longest = Some((s.game, s.total, s.started));
            }
        }
    }
    r.games = by_game.into_iter().collect();
    r.games.sort_by_key(|g| (std::cmp::Reverse(g.1), g.0));
    r.genres = genres.into_iter().map(|(g, n)| (g.to_string(), n)).collect();
    r.genres.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    r.busiest = by_day.iter().max_by_key(|d| *d.1).map(|(d, n)| (*d, *n));
    r.days = by_day.len();
    r.streak = longest_run(&by_day.keys().copied().collect());
    // Time from before Marquee means the game isn't new.
    r.new_games = r.games.iter().filter(|(g, _)| first.get(g) == Some(&year) && games.get(g).is_none_or(|x| time::local(x.added).year == year)).count();
    r
}

pub fn longest_run(days: &BTreeSet<i64>) -> i64 {
    let (mut best, mut run, mut last) = (0, 0, i64::MIN);
    for d in days {
        run = if last != i64::MIN && *d == last + 1 { run + 1 } else { 1 };
        best = best.max(run);
        last = *d;
    }
    best
}

/// Years with anything to show, newest first.
pub fn years(db: &Db) -> Vec<i64> {
    let q = |s: &str| db.c.query_row(s, [], |r| r.get::<_, Option<i64>>(0)).ok().flatten();
    match (q("SELECT min(started) FROM session"), q("SELECT max(started+total) FROM session")) {
        (Some(a), Some(b)) => (time::local(a).year..=time::local(b).year).rev().collect(),
        _ => vec![],
    }
}

// Cards

fn hours(secs: i64) -> String {
    match secs / 3600 {
        0 => format!("{} min", secs / 60),
        1 => "1 hour".into(),
        h => format!("{h} hours"),
    }
}

/// Draw the card. `tall` is the phone-story shape, otherwise a wide one for chats and feeds.
pub fn card(r: &Recap, games: &HashMap<i64, Game>, tall: bool) -> Option<RgbImage> {
    let fonts = fonts();
    let (w, h) = if tall { (1080u32, 1920u32) } else { (1920, 1080) };
    let top = games.get(&r.games.first()?.0)?;
    let t = art::tones(art::unpack(top.accent), false);
    let ink = [245, 243, 239];
    let hero = art::load(&art::hero(top.id)).or_else(|| art::load(&art::cover(top.id))).unwrap_or_else(|| art::blank_hero(art::unpack(top.accent)));
    let band = if tall { 1010 } else { 1080 };
    let baked = art::bake_hero(&hero, w, band, t.floor, t.light)?;
    let mut p = Page { img: RgbImage::from_pixel(w, h, Rgb(t.floor)) };
    for y in 0..band.min(h) {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            p.img.put_pixel(x, y, Rgb([baked.rgba[i], baked.rgba[i + 1], baked.rgba[i + 2]]));
        }
    }
    let m = if tall { 84.0 } else { 96.0 };
    let (col, mut y) = if tall { (w as f32 - 2.0 * m, 470.0) } else { (760.0, 118.0) };
    p.text(&fonts.strong, 40.0, m, y, ink, 1.0, &format!("My {} in games", r.year));
    y += 62.0;
    let big = (r.total as f64 / 3600.0).round().max(1.0) as i64;
    let size = if tall { 260.0 } else { 220.0 };
    let n = p.text(&fonts.title, size, m - 6.0, y, ink, 1.0, &time::count(big));
    p.text(&fonts.strong, 48.0, m + n + 14.0, y + size * 0.62, ink, 1.0, if big == 1 { "hour" } else { "hours" });
    y += size + 26.0;
    let line = format!("{} on {}, {}", time::of(r.sessions as usize, "session", "sessions"), time::of(r.days as usize, "day", "days"), time::of(r.games.len(), "game", "games"));
    p.text(&fonts.text, if tall { 38.0 } else { 34.0 }, m, y, ink, 0.85, &line);
    y += if tall { 110.0 } else { 86.0 };

    // The five most played, each with its share of the year as a bar.
    let max = r.games[0].1.max(1) as f32;
    let row = if tall { 144.0 } else { 104.0 };
    let (big_text, small_text) = if tall { (42.0, 36.0) } else { (36.0, 32.0) };
    for (id, secs) in r.games.iter().take(5) {
        let Some(g) = games.get(id) else { continue };
        let (cw, ch) = (row * 0.54, row * 0.81);
        let cover = art::load(&art::cover(*id)).unwrap_or_else(|| art::blank_hero(art::unpack(g.accent)));
        if let Some(c) = art::fill(&cover, cw as u32, ch as u32, 0.3) {
            p.picture(&c, m as u32, y as u32, 8.0);
        }
        let x = m + cw + 28.0;
        let time = hours(*secs);
        let tw = width(&fonts.text, small_text, &time);
        let name = fit(&fonts.strong, big_text, &g.name, col - cw - 28.0 - tw - 24.0);
        p.text(&fonts.strong, big_text, x, y + 8.0, ink, 1.0, &name);
        p.text(&fonts.text, small_text, m + col - tw, y + 10.0, ink, 0.85, &time);
        let full = col - cw - 28.0;
        p.bar(x, y + ch - 26.0, full, 12.0, 6.0, ink, 0.14);
        p.bar(x, y + ch - 26.0, (full * *secs as f32 / max).max(12.0), 12.0, 6.0, t.light, 1.0);
        y += row;
    }

    // Three facts that are only true of this player.
    let mut facts: Vec<(String, String)> = Vec::new();
    if let Some((g, secs, _)) = r.longest {
        facts.push((time::exact(secs), format!("longest session, {}", games.get(&g).map_or("", |g| g.name.as_str()))));
    }
    if let Some(m) = (0..12).max_by_key(|m| r.months[*m]) {
        facts.push((MONTHS[m].into(), "busiest month".into()));
    }
    if r.streak > 1 {
        facts.push((format!("{} days", r.streak), "played in a row".into()));
    }
    if tall {
        y += 36.0;
        let each = col / facts.len().max(1) as f32;
        for (i, (a, b)) in facts.iter().enumerate() {
            let x = m + each * i as f32;
            p.text(&fonts.strong, 46.0, x, y, ink, 1.0, &fit(&fonts.strong, 46.0, a, each - 20.0));
            p.text(&fonts.text, 30.0, x, y + 60.0, ink, 0.75, &fit(&fonts.text, 30.0, b, each - 24.0));
        }
    } else {
        let mut fy = h as f32 - 118.0 - 96.0;
        for (a, b) in facts.iter().rev() {
            let tw = width(&fonts.strong, 40.0, a).max(width(&fonts.text, 26.0, &fit(&fonts.text, 26.0, b, 560.0)));
            let x = w as f32 - m - tw;
            p.text(&fonts.strong, 40.0, x, fy, ink, 1.0, a);
            p.text(&fonts.text, 26.0, x, fy + 50.0, ink, 0.8, &fit(&fonts.text, 26.0, b, 560.0));
            fy -= 118.0;
        }
    }
    p.text(&fonts.strong, 26.0, m, h as f32 - 70.0, ink, 0.6, "Made with Marquee");
    Some(p.img)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(game: i64, started: i64, total: i64) -> Session {
        Session { id: 0, game, started, total, active: total, note: String::new() }
    }

    #[test]
    fn a_session_over_new_year_counts_for_both_years() {
        let new_year = time::start_of_year(2026);
        let all = [s(1, new_year - 3600, 3 * 3600)];
        let (a, b) = (build(2025, &all, &HashMap::new()), build(2026, &all, &HashMap::new()));
        assert_eq!((a.total, b.total), (3600, 7200));
        assert_eq!((a.months[11], b.months[0], b.hours[0], b.hours[1]), (3600, 7200, 3600, 3600));
        assert_eq!((a.sessions, b.sessions), (1, 1));
    }

    #[test]
    fn totals_agree_with_each_other() {
        let t0 = time::start_of_year(2026) + 40 * 86400 + 1234;
        let all: Vec<Session> = (0..50).map(|i| s(i % 7, t0 + i * 50_000, 600 + i * 97)).collect();
        let r = build(2026, &all, &HashMap::new());
        let sum: i64 = all.iter().map(|s| s.total).sum();
        assert_eq!(r.total, sum);
        assert_eq!((r.months.iter().sum::<i64>(), r.hours.iter().sum::<i64>(), r.weekdays.iter().sum::<i64>()), (sum, sum, sum));
        assert_eq!(r.games.iter().map(|g| g.1).sum::<i64>(), sum);
        assert!(r.games.windows(2).all(|w| w[0].1 >= w[1].1));
        assert_eq!(r.longest.unwrap().1, 600 + 49 * 97);
    }

    #[test]
    fn streaks_count_days_in_a_row() {
        assert_eq!(longest_run(&[1, 2, 3, 7, 8].into()), 3);
        assert_eq!(longest_run(&BTreeSet::new()), 0);
        assert_eq!(longest_run(&[5].into()), 1);
    }
}
