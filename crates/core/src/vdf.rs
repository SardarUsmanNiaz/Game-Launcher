//! Valve's key-value format, text and binary.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Text(String),
    Map(Map),
}

/// Keys are stored lowercase: Steam itself treats them that way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map(pub BTreeMap<String, Value>);

impl Map {
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.0.get(&key.to_lowercase()) {
            Some(Value::Text(s)) => Some(s),
            _ => None,
        }
    }
    pub fn map(&self, key: &str) -> Option<&Map> {
        match self.0.get(&key.to_lowercase()) {
            Some(Value::Map(m)) => Some(m),
            _ => None,
        }
    }
    pub fn path(&self, keys: &[&str]) -> Option<&Map> {
        keys.iter().try_fold(self, |m, k| m.map(k))
    }
    pub fn num(&self, key: &str) -> Option<i64> {
        self.text(key)?.parse().ok()
    }
    pub fn maps(&self) -> impl Iterator<Item = (&str, &Map)> {
        self.0.iter().filter_map(|(k, v)| match v {
            Value::Map(m) => Some((k.as_str(), m)),
            _ => None,
        })
    }
}

/// Reads as much as it can. A file cut short mid-write still yields what came before.
pub fn parse(text: &str) -> Map {
    enum Tok {
        Str(String),
        Open,
        Close,
    }
    fn next(it: &mut std::iter::Peekable<std::str::Chars>) -> Option<Tok> {
        loop {
            match *it.peek()? {
                c if c.is_whitespace() => {
                    it.next();
                }
                '/' => {
                    while it.next().is_some_and(|c| c != '\n') {}
                }
                '{' => {
                    it.next();
                    return Some(Tok::Open);
                }
                '}' => {
                    it.next();
                    return Some(Tok::Close);
                }
                '"' => {
                    it.next();
                    let mut s = String::new();
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => match it.next() {
                                Some('n') => s.push('\n'),
                                Some('t') => s.push('\t'),
                                Some(c) => s.push(c),
                                None => break,
                            },
                            c => s.push(c),
                        }
                    }
                    return Some(Tok::Str(s));
                }
                _ => {
                    let mut s = String::new();
                    while it.peek().is_some_and(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"')) {
                        s.push(it.next().unwrap());
                    }
                    return Some(Tok::Str(s));
                }
            }
        }
    }
    fn body(it: &mut std::iter::Peekable<std::str::Chars>, depth: usize) -> Map {
        let mut m = Map::default();
        while let Some(Tok::Str(k)) = next(it) {
            match next(it) {
                Some(Tok::Str(v)) => m.0.insert(k.to_lowercase(), Value::Text(v)),
                Some(Tok::Open) if depth < 64 => m.0.insert(k.to_lowercase(), Value::Map(body(it, depth + 1))),
                _ => break,
            };
        }
        m
    }
    body(&mut text.trim_start_matches('\u{feff}').chars().peekable(), 0)
}

/// The binary flavour, used by `shortcuts.vdf`.
pub fn parse_binary(data: &[u8]) -> Map {
    fn cstr(d: &[u8], at: &mut usize) -> Option<String> {
        let end = d.get(*at..)?.iter().position(|b| *b == 0)? + *at;
        let s = String::from_utf8_lossy(&d[*at..end]).into_owned();
        *at = end + 1;
        Some(s)
    }
    fn body(d: &[u8], at: &mut usize, depth: usize) -> Map {
        let mut m = Map::default();
        while let Some(&kind) = d.get(*at) {
            *at += 1;
            if kind == 8 || depth > 64 {
                break;
            }
            let Some(key) = cstr(d, at) else { break };
            let v = match kind {
                0 => Value::Map(body(d, at, depth + 1)),
                1 => match cstr(d, at) {
                    Some(s) => Value::Text(s),
                    None => break,
                },
                2 => {
                    let Some(b) = d.get(*at..*at + 4) else { break };
                    *at += 4;
                    Value::Text(u32::from_le_bytes(b.try_into().unwrap()).to_string())
                }
                7 => {
                    let Some(b) = d.get(*at..*at + 8) else { break };
                    *at += 8;
                    Value::Text(u64::from_le_bytes(b.try_into().unwrap()).to_string())
                }
                _ => break,
            };
            m.0.insert(key.to_lowercase(), v);
        }
        m
    }
    body(data, &mut 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nested_maps_escapes_and_comments() {
        let m = parse("// saved by Steam\n\"LibraryFolders\"\n{\n \"0\" { \"path\" \"D:\\\\Steam Library\" \"apps\" { \"620\" \"12\" } }\n}");
        let lib = m.path(&["libraryfolders", "0"]).unwrap();
        assert_eq!(lib.text("PATH"), Some(r"D:\Steam Library"));
        assert_eq!(lib.map("apps").unwrap().num("620"), Some(12));
    }

    #[test]
    fn truncated_files_keep_what_was_readable() {
        let m = parse("\"AppState\" { \"appid\" \"620\" \"name\" \"Port");
        assert_eq!(m.map("appstate").unwrap().text("appid"), Some("620"));
        assert_eq!(parse("").0.len(), 0);
        assert_eq!(parse("}}}{{{").0.len(), 0);
    }

    #[test]
    fn reads_binary_shortcuts() {
        let mut d = b"\x00shortcuts\x00\x000\x00\x01AppName\x00My Game\x00\x02IsHidden\x00".to_vec();
        d.extend([1, 0, 0, 0, 8, 8, 8]);
        let m = parse_binary(&d);
        let s = m.path(&["shortcuts", "0"]).unwrap();
        assert_eq!((s.text("appname"), s.num("ishidden")), (Some("My Game"), Some(1)));
        assert_eq!(parse_binary(&[0, 1, 2, 3]).0.len(), 0);
    }
}
