//! One record per line, fields separated by tabs, with the few characters that
//! would break that escaped.

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

pub fn line(fields: &[&str]) -> String {
    fields.iter().map(|f| escape(f)).collect::<Vec<_>>().join("\t")
}

pub fn parse(line: &str) -> Vec<String> {
    line.trim_end_matches(['\r', '\n']).split('\t').map(unescape).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_awkward_text() {
        let fields = ["C:\\Games\\New\tFolder", "line\nbreak", "", "plain"];
        assert_eq!(parse(&line(&fields)), fields);
    }

    #[test]
    fn windows_paths_starting_with_t_and_n_survive() {
        let p = r"D:\temp\new\readme";
        assert_eq!(parse(&line(&[p])), [p]);
    }
}
