//! Phone remote: a very small web server, only running when the user turned it on.
//!
//! Anyone on the network can reach the port, so every request must carry the key
//! from the QR code. It can list games, show covers and start a game. Nothing else.

use arcglow_sys::{ipc, paths, proc};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const PAGE: &str = include_str!("remote.html");

pub struct Server {
    stop: Arc<AtomicBool>,
    port: u16,
}

impl Server {
    pub fn start(port: u16, key: String, lan: bool) -> std::io::Result<Self> {
        let l = TcpListener::bind((if lan { "0.0.0.0" } else { "127.0.0.1" }, port))?;
        let port = l.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let busy = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
            for c in l.incoming().flatten() {
                if s.load(Ordering::Relaxed) {
                    break;
                }
                // A handful of requests at once is plenty for a phone or two.
                if busy.load(Ordering::Relaxed) >= 8 {
                    continue;
                }
                busy.fetch_add(1, Ordering::Relaxed);
                let (k, b) = (key.clone(), busy.clone());
                let spawned = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
                    let _ = serve(c, &k);
                    b.fetch_sub(1, Ordering::Relaxed);
                });
                if spawned.is_err() {
                    busy.fetch_sub(1, Ordering::Relaxed);
                }
            }
        })?;
        Ok(Self { stop, port })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake the listener so it notices.
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(200));
    }
}

/// Compare without leaking how many characters matched.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && !a.is_empty() && a.bytes().zip(b.bytes()).fold(0, |x, (p, q)| x | (p ^ q)) == 0
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub key: String,
}

pub fn parse(head: &str) -> Option<Request> {
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_string(), first.next()?);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let from_query = query.split('&').find_map(|p| p.strip_prefix("k="));
    let from_header = lines.find_map(|l| {
        let (n, v) = l.split_once(':')?;
        n.eq_ignore_ascii_case("x-key").then(|| v.trim())
    });
    Some(Request { method, path: path.to_string(), key: from_header.or(from_query).unwrap_or("").to_string() })
}

fn serve(mut c: TcpStream, key: &str) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(5)))?;
    c.set_write_timeout(Some(Duration::from_secs(10)))?;
    let mut head = String::new();
    let mut r = BufReader::new((&c).take(8192));
    while r.read_line(&mut head)? > 0 && !head.ends_with("\r\n\r\n") && !head.ends_with("\n\n") {}
    let Some(q) = parse(&head) else { return reply(&mut c, "400 Bad Request", "text/plain", b"") };
    // The page itself holds nothing private; the data behind it needs the key.
    if q.path == "/" && q.method == "GET" {
        return reply(&mut c, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes());
    }
    if !same(&q.key, key) {
        return reply(&mut c, "403 Forbidden", "text/plain", b"Scan the code in Arcglow again.");
    }
    match (q.method.as_str(), q.path.as_str()) {
        ("GET", "/library") => {
            let body = std::fs::read(paths::remote_library()).unwrap_or_else(|_| b"{\"games\":[]}".to_vec());
            reply(&mut c, "200 OK", "application/json", &body)
        }
        ("GET", "/now") => {
            let game = std::fs::read_to_string(paths::heartbeat()).ok().and_then(|t| arcglow_sys::tsv::parse(t.lines().next()?).into_iter().next());
            reply(&mut c, "200 OK", "text/plain; charset=utf-8", game.unwrap_or_default().as_bytes())
        }
        ("GET", p) if p.starts_with("/cover/") => {
            // Digits only, so the name can never climb out of the folder.
            match p[7..].parse::<u64>().ok().and_then(|id| std::fs::read(paths::art().join(format!("{id}-phone.jpg"))).ok()) {
                Some(b) => reply(&mut c, "200 OK", "image/jpeg", &b),
                None => reply(&mut c, "404 Not Found", "text/plain", b""),
            }
        }
        ("POST", p) if p.starts_with("/play/") => match p[6..].parse::<u64>() {
            Ok(id) if proc::spawn(&paths::sibling(ipc::APP_EXE), &["--play", &id.to_string()]).is_ok() => reply(&mut c, "200 OK", "text/plain", b"ok"),
            _ => reply(&mut c, "500 Internal Server Error", "text/plain", b""),
        },
        _ => reply(&mut c, "404 Not Found", "text/plain", b""),
    }
}

fn reply(c: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let cache = if kind == "image/jpeg" { "private, max-age=86400" } else { "no-store" };
    write!(
        c,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src 'self' data:\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    c.write_all(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(port: u16, req: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        c.write_all(req.as_bytes()).unwrap();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        s
    }

    #[test]
    fn nothing_private_without_the_key() {
        let dir = std::env::temp_dir().join(format!("arcglow-remote-{}", std::process::id()));
        std::env::set_var("ARCGLOW_HOME", &dir);
        std::fs::create_dir_all(dir.join("agent")).unwrap();
        std::fs::write(paths::remote_library(), r#"{"games":[{"id":1,"name":"Secret"}]}"#).unwrap();
        let s = Server::start(0, "goodkey".into(), false).unwrap();
        assert!(ask(s.port, "GET / HTTP/1.1\r\n\r\n").contains("<title>"));
        for bad in ["GET /library HTTP/1.1\r\n\r\n", "GET /library?k=goodke HTTP/1.1\r\n\r\n", "POST /play/1?k= HTTP/1.1\r\n\r\n"] {
            let r = ask(s.port, bad);
            assert!(r.starts_with("HTTP/1.1 403") && !r.contains("Secret"), "{bad}");
        }
        assert!(ask(s.port, "GET /library HTTP/1.1\r\nX-Key: goodkey\r\n\r\n").contains("Secret"));
        assert!(ask(s.port, "GET /cover/..%2f..%2flibrary.db?k=goodkey HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
        assert!(ask(s.port, "GET /nope?k=goodkey HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
