//! Turning messy folder and file names into something comparable.

/// Letters and digits only, lowercase, accents folded. Two spellings of the same
/// title ("Batman™: Arkham City" and "Batman - Arkham City") give the same key.
pub fn key(s: &str) -> String {
    words(s).concat()
}

pub fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        let mut push = |t: &str| cur.push_str(t);
        match c {
            '\'' | '’' | '`' | '™' | '®' | '©' => {}
            '&' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                out.push("and".into());
            }
            'à'..='å' | 'À'..='Å' | 'ā' | 'Ā' => push("a"),
            'æ' | 'Æ' => push("ae"),
            'ç' | 'Ç' => push("c"),
            'è'..='ë' | 'È'..='Ë' | 'ē' | 'Ē' => push("e"),
            'ì'..='ï' | 'Ì'..='Ï' | 'ī' => push("i"),
            'ñ' | 'Ñ' => push("n"),
            'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'Ō' => push("o"),
            'œ' | 'Œ' => push("oe"),
            'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'Ū' => push("u"),
            'ß' => push("ss"),
            c if c.is_alphanumeric() => cur.extend(c.to_lowercase()),
            _ => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Phrases that name an edition, not a different game.
const EDITIONS: &[&[&str]] = &[
    &["game", "of", "the", "year", "edition"], &["game", "of", "the", "year"], &["goty", "edition"], &["goty"],
    &["definitive", "edition"], &["complete", "edition"], &["ultimate", "edition"], &["deluxe", "edition"],
    &["digital", "deluxe", "edition"], &["gold", "edition"], &["premium", "edition"], &["special", "edition"],
    &["standard", "edition"], &["enhanced", "edition"], &["legendary", "edition"], &["anniversary", "edition"],
    &["directors", "cut"], &["the", "final", "cut"],
];

/// The key without edition names, versions, build numbers or bracketed notes.
pub fn loose_key(s: &str) -> String {
    let mut depth = 0i32;
    let bare: String = s
        .chars()
        .map(|c| match c {
            '[' | '(' | '{' => {
                depth += 1;
                ' '
            }
            ']' | ')' | '}' => {
                depth -= 1;
                ' '
            }
            c if depth > 0 => {
                let _ = c;
                ' '
            }
            c => c,
        })
        .collect();
    let mut w = words(if bare.trim().is_empty() { s } else { &bare });
    if let Some(i) = w.iter().position(|x| is_version(x) || x == "build" || x == "repack") {
        if i > 0 {
            w.truncate(i);
        }
    }
    let mut by_len: Vec<_> = EDITIONS.to_vec();
    by_len.sort_by_key(|e| std::cmp::Reverse(e.len()));
    for e in by_len {
        if w.len() > e.len() && w[w.len() - e.len()..].iter().zip(e).all(|(a, b)| a == b) {
            w.truncate(w.len() - e.len());
        }
    }
    w.concat()
}

fn is_version(w: &str) -> bool {
    let b = w.as_bytes();
    b.len() >= 2 && b[0] == b'v' && b[1..].iter().all(u8::is_ascii_digit)
}

/// `Some_Game-Name.v1.2` → `Some Game Name`
pub fn tidy(folder: &str) -> String {
    let mut s = folder.trim().to_string();
    if !s.contains(' ') {
        s = s.replace(['_', '.'], " ");
    }
    if let Some(i) = s.find(['[', '(']) {
        if i > 2 {
            s.truncate(i);
        }
    }
    let mut kept: Vec<&str> = Vec::new();
    for w in s.split_whitespace() {
        if !kept.is_empty() && is_version(&w.to_lowercase().replace('.', "")) {
            break;
        }
        kept.push(w);
    }
    let mut out = kept.join(" ");
    // Windows forbids ":" in folder names, so " - " usually stands for it. Only the first one.
    if let Some(i) = out.find(" - ") {
        out.replace_range(i..i + 3, ": ");
    }
    // "SplitCamelCase" when the folder has no spaces at all.
    if !out.contains(' ') && out.chars().any(|c| c.is_lowercase()) {
        let cs: Vec<char> = out.chars().collect();
        let mut t = String::new();
        for (i, c) in cs.iter().enumerate() {
            let prev = i.checked_sub(1).map(|p| cs[p]);
            if prev.is_some_and(|p| (p.is_lowercase() && c.is_uppercase()) || (p.is_lowercase() && c.is_ascii_digit())) {
                t.push(' ');
            }
            t.push(*c);
        }
        out = t;
    }
    out.trim_matches([' ', '-', ':', '_', '.']).to_string()
}

/// `Resident Evil 2` → `re2`
pub fn initials(name: &str) -> String {
    words(name)
        .iter()
        .map(|w| if w.chars().all(|c| c.is_ascii_digit()) { w.clone() } else { w.chars().take(1).collect() })
        .collect()
}

/// 0.0 to 1.0, how alike two names are. Word order and small additions matter little.
pub fn similarity(a: &str, b: &str) -> f32 {
    let (ka, kb) = (key(a), key(b));
    if ka.is_empty() || kb.is_empty() {
        return 0.0;
    }
    if ka == kb {
        return 1.0;
    }
    let (short, long) = if ka.len() < kb.len() { (&ka, &kb) } else { (&kb, &ka) };
    let contain = if short.len() >= 3 && long.contains(short.as_str()) {
        0.55 + 0.45 * short.len() as f32 / long.len() as f32
    } else {
        0.0
    };
    contain.max(dice(&ka, &kb))
}

fn dice(a: &str, b: &str) -> f32 {
    let grams = |s: &str| {
        let c: Vec<char> = s.chars().collect();
        let mut g: Vec<(char, char)> = c.windows(2).map(|w| (w[0], w[1])).collect();
        g.sort_unstable();
        g
    };
    let (x, y) = (grams(a), grams(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut same) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(&y[j]) {
            std::cmp::Ordering::Equal => {
                same += 1;
                i += 1;
                j += 1;
            }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    2.0 * same as f32 / (x.len() + y.len()) as f32
}

/// Name used for sorting: without a leading article.
pub fn sort_name(name: &str) -> String {
    let l = name.to_lowercase();
    for a in ["the ", "a ", "an "] {
        if let Some(r) = l.strip_prefix(a) {
            return r.to_string();
        }
    }
    l
}

/// Instant search. Lower is better, `None` means no match.
/// Understands beginnings, words, initials ("gta") and skipped letters.
pub fn rank(query: &str, name_words: &[String], initials: &str) -> Option<u32> {
    let q = words(query);
    if q.is_empty() {
        return Some(0);
    }
    let joined = name_words.concat();
    let qj = q.concat();
    if joined == qj {
        return Some(0);
    }
    if joined.starts_with(&qj) {
        return Some(1);
    }
    // Every typed word starts some word of the name, in order.
    let mut at = 0;
    if q.iter().all(|t| match name_words[at..].iter().position(|w| w.starts_with(t.as_str())) {
        Some(p) => {
            at += p + 1;
            true
        }
        None => false,
    }) {
        return Some(2);
    }
    if qj.len() >= 2 && initials.starts_with(&qj) {
        return Some(3);
    }
    if joined.contains(&qj) {
        return Some(4);
    }
    if q.iter().all(|t| joined.contains(t.as_str())) {
        return Some(5);
    }
    if qj.len() >= 3 {
        let mut it = joined.chars();
        if qj.chars().all(|c| it.any(|j| j == c)) {
            // Letters in order but spread out: only useful when they aren't too scattered.
            let used = joined.len() - it.as_str().len();
            if used <= qj.len() * 2 {
                return Some(6 + (used - qj.len()) as u32);
            }
        }
        if q.len() == 1 && name_words.iter().any(|w| one_typo(&qj, w)) {
            return Some(20);
        }
    }
    None
}

/// One wrong, missing, extra or swapped letter, for words long enough to be sure.
fn one_typo(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len() < 4 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let p = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[p..], &b[p..]);
    let eq = |x: &[char], y: &[char]| x == y;
    match (ra.len(), rb.len()) {
        (0, _) | (_, 0) => true,
        (x, y) if x == y => {
            eq(&ra[1..], &rb[1..]) || (x >= 2 && ra[0] == rb[1] && ra[1] == rb[0] && eq(&ra[2..], &rb[2..]))
        }
        (x, y) if x > y => eq(&ra[1..], rb),
        _ => eq(ra, &rb[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_ignore_punctuation_marks_and_accents() {
        assert_eq!(key("Batman™: Arkham City"), key("Batman - Arkham City"));
        assert_eq!(key("Pokémon"), "pokemon");
        assert_eq!(key("Assassin's Creed"), key("Assassins Creed"));
        assert_eq!(key("Command & Conquer"), key("Command and Conquer"));
    }

    #[test]
    fn loose_keys_drop_editions_and_versions() {
        let k = loose_key("Control");
        for s in ["Control Ultimate Edition", "Control (2019)", "Control v1.12", "Control [Build 991]", "Control Digital Deluxe Edition"] {
            assert_eq!(loose_key(s), k, "{s}");
        }
        assert_ne!(loose_key("Portal 2"), loose_key("Portal"));
        assert_eq!(loose_key("[Untitled]"), "untitled");
        assert_eq!(loose_key("GOTY"), "goty");
    }

    #[test]
    fn folder_names_become_titles() {
        assert_eq!(tidy("Hollow_Knight"), "Hollow Knight");
        assert_eq!(tidy("Batman - Arkham City"), "Batman: Arkham City");
        assert_eq!(tidy("Celeste v1.4.0.0"), "Celeste");
        assert_eq!(tidy("StardewValley"), "Stardew Valley");
        assert_eq!(tidy("Hades [v1.38]"), "Hades");
        assert_eq!(tidy("DOOM"), "DOOM");
    }

    #[test]
    fn initials_match_how_studios_name_their_files() {
        assert_eq!(initials("Resident Evil 2"), "re2");
        assert_eq!(initials("Metal Gear Solid V: The Phantom Pain"), "mgsvtpp");
    }

    #[test]
    fn search_ranks_the_obvious_answer_first() {
        let r = |q: &str, n: &str| rank(q, &words(n), &initials(n));
        assert!(r("port", "Portal 2") < r("port", "Transport Fever"));
        assert_eq!(r("gta", "Grand Theft Auto V"), Some(3));
        assert_eq!(r("witch 3", "The Witcher 3: Wild Hunt"), Some(2));
        assert!(r("haeds", "Hades").is_some());
        assert!(r("zzz", "Hades").is_none());
        assert!(r("", "Hades").is_some());
        assert!(r("half life", "Half-Life 2").is_some());
    }

    #[test]
    fn sorting_skips_articles() {
        assert_eq!(sort_name("The Witcher 3"), "witcher 3");
        assert_eq!(sort_name("Theme Hospital"), "theme hospital");
    }
}
