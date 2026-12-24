//! Dates in the player's own time zone, and durations the way people say them.

/// Days since 1970 for a calendar date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    /// Days since 1970 in local time. Good for "same day" and "yesterday".
    pub days: i64,
    /// 0 is Monday.
    pub weekday: i64,
}

/// Seconds to add to universal time to get local time at that moment, daylight saving included.
fn offset(t: i64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime};
    let ft = (t + 11_644_473_600).max(0) * 10_000_000;
    unsafe {
        let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let (mut u, mut l): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed();
        let mut out: FILETIME = std::mem::zeroed();
        if FileTimeToSystemTime(&f, &mut u) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 || SystemTimeToFileTime(&l, &mut out) == 0 {
            return 0;
        }
        let o = ((out.dwHighDateTime as i64) << 32 | out.dwLowDateTime as i64) - ft;
        (o as f64 / 10_000_000.0).round() as i64
    }
}

pub fn local(t: i64) -> Local {
    let s = t + offset(t);
    let days = s.div_euclid(86400);
    let (year, month, day) = civil_from_days(days);
    let sec = s.rem_euclid(86400);
    Local { year, month, day, hour: sec / 3600, minute: sec / 60 % 60, days, weekday: (days + 3).rem_euclid(7) }
}

/// The moment a local calendar day begins.
pub fn start_of_day(days: i64) -> i64 {
    let t = days * 86400;
    t - offset(t - offset(t))
}

pub fn start_of_year(year: i64) -> i64 {
    start_of_day(days_from_civil(year, 1, 1))
}

pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// `25 December 2026`
pub fn date(t: i64) -> String {
    let l = local(t);
    format!("{} {} {}", l.day, MONTHS[(l.month - 1) as usize], l.year)
}

pub fn clock(t: i64) -> String {
    let l = local(t);
    format!("{:02}:{:02}", l.hour, l.minute)
}

/// `Today`, `Yesterday`, `Tuesday`, `3 weeks ago`, `March 2024`
pub fn ago(t: i64, now: i64) -> String {
    if t <= 0 {
        return "Never".into();
    }
    let (a, n) = (local(t), local(now));
    match n.days - a.days {
        i64::MIN..=0 => "Today".into(),
        1 => "Yesterday".into(),
        d @ 2..=6 => format!("{d} days ago"),
        7..=13 => "Last week".into(),
        d @ 14..=59 => format!("{} weeks ago", d / 7),
        d @ 60..=364 => format!("{} months ago", d / 30),
        _ => format!("{} {}", MONTHS[(a.month - 1) as usize], a.year),
    }
}

/// The same inside a sentence: `today`, `3 weeks ago`, but months keep their capital.
pub fn ago_within(t: i64, now: i64) -> String {
    let s = ago(t, now);
    if MONTHS.iter().any(|m| s.starts_with(m)) { s } else { s.to_lowercase() }
}

/// `45 min`, `3.5 hours`, `120 hours`
pub fn length(secs: i64) -> String {
    match secs {
        ..=0 => "0 min".into(),
        1..=59 => "Under a minute".into(),
        60..=3599 => format!("{} min", secs / 60),
        _ => {
            let h = secs as f64 / 3600.0;
            if h >= 10.0 { format!("{:.0} hours", h) } else if (h * 10.0).round() == 10.0 { "1 hour".into() } else { format!("{} hours", format!("{h:.1}").trim_end_matches(".0")) }
        }
    }
}

/// `2 h 14 min`, for a single session.
pub fn exact(secs: i64) -> String {
    match (secs / 3600, secs / 60 % 60) {
        (0, m) => format!("{} min", m.max(1)),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `in 3 days`, `in 5 hours`
pub fn until(t: i64, now: i64) -> String {
    let s = t - now;
    match s {
        ..=0 => "now".into(),
        1..=3599 => format!("in {} min", (s / 60).max(1)),
        3600..=7199 => "in 1 hour".into(),
        7200..=86399 => format!("in {} hours", s / 3600),
        86400..=172799 => "in 1 day".into(),
        _ => format!("in {} days", s / 86400),
    }
}

/// "1 game", "12 games", "2,000 games".
pub fn of(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {many}", count(n as i64)) }
}

/// `1234567` as `1,234,567`
pub fn count(n: i64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| ((i > 0 && c != '-' && (s.len() - i) % 3 == 0).then_some(',')).into_iter().chain([c])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_numbers_get_commas() {
        assert_eq!((count(7), count(1234), count(1234567)), ("7".into(), "1,234".into(), "1,234,567".into()));
    }

    #[test]
    fn calendars_round_trip() {
        for d in [-1, 0, 59, 60, 11016, 19782, 20812, 50000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        let l = local(1_798_200_000);
        assert_eq!((l.year, l.month), (2026, 12));
        assert!((3..=5).contains(&l.weekday), "25 December 2026 is a Friday, give or take a time zone");
        assert_eq!(local(start_of_year(2026)).days, days_from_civil(2026, 1, 1));
        assert_eq!((local(start_of_year(2026)).hour, local(start_of_year(2026)).minute), (0, 0));
    }

    #[test]
    fn months_keep_their_capital_inside_a_sentence() {
        let now = 1_800_000_000;
        assert_eq!(ago_within(now - 60, now), ago(now - 60, now).to_lowercase());
        let old = ago_within(now - 500 * 86400, now);
        assert!(old.starts_with(|c: char| c.is_uppercase()), "{old}");
    }

    #[test]
    fn one_of_something_is_not_plural() {
        assert_eq!([of(0, "game", "games"), of(1, "game", "games"), of(2000, "game", "games")], ["0 games", "1 game", "2,000 games"]);
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(length(0), "0 min");
        assert_eq!(length(3600), "1 hour");
        assert_eq!(length(5400), "1.5 hours");
        assert_eq!(length(7200), "2 hours");
        assert_eq!(length(432_000), "120 hours");
        assert_eq!(exact(8040), "2 h 14 min");
        assert_eq!(ago(0, 100), "Never");
        assert_eq!(until(3 * 86400 + 5, 0), "in 3 days");
    }
}
