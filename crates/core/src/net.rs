//! Web requests. Only ever to the public addresses listed in the docs. The only thing
//! they say about the user is the store region, and only when asking for prices.

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

pub type NetResult<T> = Result<T, String>;

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Marquee/1.0")
            .tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
            .build()
            .into()
    })
}

pub fn bytes(url: &str, limit: u64) -> NetResult<Vec<u8>> {
    let mut last = String::new();
    // One quiet retry covers the usual hiccup without hammering a server that is down.
    for wait in [0, 700] {
        std::thread::sleep(Duration::from_millis(wait));
        match agent().get(url).call() {
            Ok(mut r) => {
                let mut b = Vec::new();
                return match r.body_mut().as_reader().take(limit + 1).read_to_end(&mut b) {
                    Ok(_) if b.len() as u64 > limit => Err("the file was larger than expected".into()),
                    Ok(_) => Ok(b),
                    Err(e) => Err(plain(&e.to_string())),
                };
            }
            Err(ureq::Error::StatusCode(c)) if c < 500 => return Err(format!("the server answered {c}")),
            Err(e) => last = plain(&e.to_string()),
        }
    }
    Err(last)
}

fn plain(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("resolve") || l.contains("host") || l.contains("dns") || l.contains("connect") || l.contains("os error") {
        "no connection to the internet".into()
    } else if l.contains("timeout") || l.contains("timed out") {
        "the server took too long to answer".into()
    } else {
        e.to_string()
    }
}

pub fn json(url: &str) -> NetResult<serde_json::Value> {
    serde_json::from_slice(&bytes(url, 32 << 20)?).map_err(|_| "the server sent something unexpected".into())
}

pub fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b => o += &format!("%{b:02X}"),
        }
    }
    o
}
