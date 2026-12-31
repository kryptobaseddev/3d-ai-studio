//! Fetch a model file from an address someone pasted (find/link.py).
//!
//! The app often sits inside a home network, so an address may never lead it to another machine there: every name is looked
//! up first, only public addresses are used, and the connection goes to exactly the address that was checked. Each redirect
//! is checked again. Sites that only let people download are refused, their file servers included.

use crate::{
    inbox::{self, Part},
    sites::quote,
};
use regex::Regex;
use std::{
    io::{self, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs},
    path::Path,
    time::{Duration, Instant},
};
use studio3d_spools::{Fail, Res, no};
use ureq::{
    Agent,
    config::Config,
    http::Uri,
    tls::{RootCerts, TlsConfig},
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::{Host, Url};

const MOST: u64 = 200 << 20;
const TIME: Duration = Duration::from_secs(300);
const HOPS: usize = 6;
const PEOPLE_ONLY: [(&str, &str); 8] = [
    ("makerworld.com", "MakerWorld"),
    ("makerworld.com.cn", "MakerWorld"),
    ("bblmw.com", "MakerWorld"),
    ("bambulab.com", "MakerWorld"),
    ("printables.com", "Printables"),
    ("cults3d.com", "Cults"),
    ("myminifactory.com", "MyMiniFactory"),
    ("stlbuddy.com", "STLBuddy"),
];
const NOT_A_FILE: &str =
    "That address is a web page, not a file. Copy the address of the download itself, or download it and add it here.";
const PRIVATE: &str = "That address is inside a private network, so the app won't open it.";
const NOWHERE: &str = "Can't find that website. Check the address.";
const AWAY: &str = "Can't reach that website. Check the address and the internet connection.";
/// The start of the word an error of ours carries through ureq.
const OURS: &str = "studio3d: ";

/// Everything that is not for the whole internet, from the lists the world keeps of them (IANA).
const HOME_V4: [([u8; 4], u32); 14] = [
    ([0, 0, 0, 0], 8),
    ([10, 0, 0, 0], 8),
    ([100, 64, 0, 0], 10),
    ([127, 0, 0, 0], 8),
    ([169, 254, 0, 0], 16),
    ([172, 16, 0, 0], 12),
    ([192, 0, 0, 0], 24),
    ([192, 0, 2, 0], 24),
    ([192, 168, 0, 0], 16),
    ([198, 18, 0, 0], 15),
    ([198, 51, 100, 0], 24),
    ([203, 0, 113, 0], 24),
    ([224, 0, 0, 0], 4),
    ([240, 0, 0, 0], 4),
];
/// The last four carry an IPv4 address inside, which could be a private one.
const HOME_V6: [(&str, u32); 12] = [
    ("::", 128),
    ("::1", 128),
    ("100::", 64),
    ("2001:db8::", 32),
    ("3fff::", 20),
    ("fc00::", 7),
    ("fe80::", 10),
    ("ff00::", 8),
    ("64:ff9b::", 96),
    ("64:ff9b:1::", 48),
    ("2002::", 16),
    ("2001::", 23),
];
/// Parts of 2001::/23 that are for everyone.
const OPEN_V6: [(&str, u32); 6] = [
    ("2001:1::1", 128),
    ("2001:1::2", 128),
    ("2001:3::", 32),
    ("2001:4:112::", 48),
    ("2001:20::", 28),
    ("2001:30::", 28),
];

pub fn public(ip: IpAddr) -> bool {
    let v4 = |a: Ipv4Addr| {
        let within = |(net, bits): &([u8; 4], u32)| (a.to_bits() ^ u32::from_be_bytes(*net)) >> (32 - bits) == 0;
        [Ipv4Addr::new(192, 0, 0, 9), Ipv4Addr::new(192, 0, 0, 10)].contains(&a) || !HOME_V4.iter().any(within)
    };
    match ip {
        IpAddr::V4(a) => v4(a),
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or_else(
            || {
                let within = |(net, bits): &(&str, u32)| {
                    net.parse::<Ipv6Addr>()
                        .is_ok_and(|n| (a.to_bits() ^ n.to_bits()) >> (128 - bits) == 0)
                };
                OPEN_V6.iter().any(within) || !HOME_V6.iter().any(within)
            },
            v4,
        ),
    }
}

/// Looks a name up and refuses it when any of its addresses is private. ureq connects to what this gives, and nothing else.
#[derive(Debug)]
struct Checked;

impl Resolver for Checked {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let ours = |why: &str| ureq::Error::Other(format!("{OURS}{why}").into());
        let host = uri
            .host()
            .unwrap_or_default()
            .trim_start_matches('[')
            .trim_end_matches(']');
        let found: Vec<SocketAddr> = (host, 443).to_socket_addrs().map_err(|_| ours(NOWHERE))?.collect();
        if found.is_empty() || !found.iter().all(|a| public(a.ip())) {
            return Err(ours(PRIVATE));
        }
        let mut out = self.empty();
        for a in found.into_iter().take(16) {
            out.push(a);
        }
        Ok(out)
    }
}

/// The address, tidied, or why it can't be used.
pub fn check(url: &str) -> Res<String> {
    let url: String = url
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let bad = || Fail::Value("Paste an address that starts with https://".into());
    let rest = url
        .get(..8)
        .filter(|s| s.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
        .ok_or_else(bad)?;
    let rest = rest.split('#').next().unwrap_or_default();
    let cut = rest.find(['/', '?', '\\']).unwrap_or(rest.len());
    let (host, rest) = rest.split_at(cut);
    let (host, port) = match host.rsplit_once(':') {
        Some((h, p)) if !p.contains(']') => (h, p),
        _ => (host, ""),
    };
    if host.is_empty() || host.contains('@') || !matches!(port, "" | "443") || rest.starts_with('\\') {
        return Err(bad());
    }
    let host = match Host::parse(host.trim_end_matches('.')) {
        Ok(h) => h.to_string().to_lowercase(),
        Err(_) => return no("That isn't a web address."),
    };
    for (site, name) in PEOPLE_ONLY {
        if host
            .strip_suffix(site)
            .is_some_and(|h| h.is_empty() || h.ends_with('.'))
        {
            return no(format!(
                "{name} only lets people download, not apps. Download it there and add the file here."
            ));
        }
    }
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut path = quote(if path.is_empty() { "/" } else { path }, "/%:@!$&'()*+,;=~-._");
    if host == "github.com"
        && let Some((repo, file)) = path.split_once("/blob/")
        && repo.matches('/').count() == 2
        && !repo.contains("//")
        && !repo.ends_with('/')
        && !file.is_empty()
    {
        path = format!("{repo}/raw/{file}"); // the page that shows a file, to the file
    }
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", quote(query, "/%:@!$&()*+,;=~-._?"))
    };
    Ok(format!("https://{host}{path}{query}"))
}

/// What came back from a website, before its body is read.
pub struct Said {
    pub status: u16,
    pub to: Option<String>,
    pub kind: String,
    pub file: Option<String>,
    pub body: Box<dyn Read>,
}

fn get(url: &str) -> Res<Said> {
    let slow = Some(Duration::from_secs(30));
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .proxy(None) // it would do the looking up for us, unchecked
        .https_only(true)
        .user_agent("studio3d")
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .timeout_connect(slow)
        .timeout_recv_response(slow)
        .timeout_per_read(slow)
        .build();
    let r = Agent::with_parts(config, DefaultConnector::default(), Checked)
        .get(url)
        .call()
        .map_err(|e| {
            let e = e.to_string();
            match e.split_once(OURS) {
                Some((_, why)) if why == PRIVATE => Fail::Value(why.into()),
                Some((_, why)) => Fail::Runtime(why.into()),
                None => Fail::Runtime(AWAY.into()),
            }
        })?;
    let head = |k: &str| {
        r.headers()
            .get(k)
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    };
    Ok(Said {
        status: r.status().as_u16(),
        to: head("location"),
        kind: head("content-type")
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase(),
        file: head("content-disposition"),
        body: Box::new(r.into_body().into_with_config().limit(MOST + 1).reader()),
    })
}

fn unquote(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = |n: usize| b.get(i + n).and_then(|c| char::from(*c).to_digit(16));
        if b[i] == b'%'
            && let (Some(h), Some(l)) = (hex(1), hex(2))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the site calls the file, else the end of the address.
pub fn name(url: &str, said: Option<&str>) -> String {
    let find = |re: &str| Some(Regex::new(re).ok()?.captures(said?)?[1].to_owned());
    if let Some(n) = find(r"(?i)filename\*\s*=\s*utf-8''([^;]+)") {
        return unquote(&n);
    }
    if let Some(n) = find(r#"(?i)filename\s*=\s*"?([^";]+)"#) {
        return n.trim().into();
    }
    let path = url
        .split_once("://")
        .map_or(url, |u| u.1)
        .split_once('/')
        .map_or("", |u| u.1);
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    unquote(path.rsplit('/').next().unwrap_or_default())
}

/// Save the file in `folder` and return its name there.
pub fn fetch(address: &str, folder: &Path) -> Res<String> {
    fetch_by(address, folder, get)
}

fn fetch_by(address: &str, folder: &Path, get: impl Fn(&str) -> Res<Said>) -> Res<String> {
    let runtime = |why: &str| Err(Fail::Runtime(why.into()));
    let (mut url, end) = (check(address)?, Instant::now() + TIME);
    for _ in 0..HOPS {
        let r = get(&url)?;
        if let (301 | 302 | 303 | 307 | 308, Some(to)) = (r.status, r.to.as_ref().filter(|t| !t.is_empty())) {
            let next = Url::parse(&url).and_then(|u| u.join(to));
            url = check(
                next.map_err(|_| Fail::Value("That isn't a web address.".into()))?
                    .as_str(),
            )?;
            continue;
        }
        match r.status {
            200 => {}
            401 | 403 => {
                return runtime(
                    "That website doesn't let the app have the file. Download it yourself and add it here.",
                );
            }
            404 | 410 => return runtime("There is no file at that address."),
            s => return runtime(&format!("That website had a problem ({s}). Try again in a minute.")),
        }
        if ["text/html", "application/xhtml+xml"].contains(&r.kind.as_str()) {
            return no(NOT_A_FILE);
        }
        let name = inbox::clean(&name(&url, r.file.as_deref()));
        if !inbox::wanted(&name) {
            return no("That isn't a model file. The app takes STL, 3MF, OBJ, PLY, GLB, or a zip of them.");
        }
        return save(r.body, &name, folder, end);
    }
    runtime("That address kept leading somewhere else, so the download was stopped.")
}

fn save(mut from: impl Read, name: &str, folder: &Path, end: Instant) -> Res<String> {
    let broken = |e: io::Error| Fail::Broken(e.to_string());
    let mut part = Part::new(folder).map_err(broken)?;
    let mut start = Vec::new();
    from.by_ref()
        .take(512)
        .read_to_end(&mut start)
        .map_err(|_| Fail::Runtime(AWAY.into()))?;
    if start.is_empty() {
        return no("That file is empty.");
    }
    let text = start.trim_ascii_start().to_ascii_lowercase();
    if text.starts_with(b"<!doctype html") || text.starts_with(b"<html") {
        return no(NOT_A_FILE);
    }
    part.write_all(&start).map_err(broken)?;
    let (mut size, mut piece) = (start.len() as u64, vec![0; 1 << 18]);
    loop {
        let n = from.read(&mut piece).map_err(|_| Fail::Runtime(AWAY.into()))?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > MOST {
            return no("That file is too big. The most is 200 MB.");
        }
        if Instant::now() > end {
            return Err(Fail::Runtime("That download took too long, so it was stopped.".into()));
        }
        part.write_all(&piece[..n]).map_err(broken)?;
    }
    part.keep(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, env, fs, process};

    fn said(status: u16, body: &'static [u8]) -> Said {
        Said {
            status,
            to: None,
            kind: "application/octet-stream".into(),
            file: None,
            body: Box::new(body),
        }
    }

    fn to(address: &str) -> Said {
        Said {
            to: Some(address.into()),
            ..said(302, b"")
        }
    }

    /// Fetch from made-up websites. -> the name or what was said, and which addresses were asked for
    fn run(address: &str, pages: Vec<(&str, Said)>) -> (Result<String, String>, Vec<String>) {
        let d = env::temp_dir().join(format!(
            "studio3d-link-{}-{:?}",
            process::id(),
            std::thread::current().id()
        ));
        let pages: RefCell<HashMap<String, Said>> =
            RefCell::new(pages.into_iter().map(|(k, v)| (k.into(), v)).collect());
        let asked = RefCell::new(vec![]);
        let got = fetch_by(address, &d, |url| {
            asked.borrow_mut().push(url.to_string());
            pages.borrow_mut().remove(url).ok_or(Fail::Runtime(AWAY.into()))
        });
        let left = fs::read_dir(&d).map_or(0, Iterator::count);
        fs::remove_dir_all(&d).ok();
        let got = got.map_err(|e| match e {
            Fail::Value(w) | Fail::Runtime(w) => w,
            _ => "broken".into(),
        });
        assert_eq!(left, usize::from(got.is_ok()), "nothing half done stays behind");
        (got, asked.into_inner())
    }

    #[test]
    fn a_link_leads_to_the_file() {
        let last = Said {
            file: Some("attachment; filename=\"../my hook.STL\"".into()),
            ..said(200, b"solid x")
        };
        let pages = vec![
            (
                "https://github.com/a/b/raw/main/my%20hook.stl",
                to("//raw.example.org/x?y=1"),
            ),
            ("https://raw.example.org/x?y=1", last),
        ];
        assert_eq!(
            run("https://github.com/a/b/blob/main/my hook.stl", pages).0.unwrap(),
            "my hook.stl"
        );
        let round = (0..9).map(|_| ("https://x.org/a.stl", to("/a.stl"))).collect();
        assert!(run("https://x.org/a.stl", round).0.is_err());
    }

    #[test]
    fn what_is_no_model_is_refused() {
        let kind = |k: &str| Said {
            kind: k.into(),
            ..said(200, b"x")
        };
        for (url, answer, why) in [
            ("https://x.org/a.stl", said(200, b" \n<!DOCTYPE html>"), "web page"),
            ("https://x.org/a.stl", kind("text/html"), "web page"),
            ("https://x.org/a.exe", said(200, b"x"), "isn't a model"),
            ("https://x.org/a.stl", said(403, b""), "doesn't let"),
            ("https://x.org/a.stl", said(404, b""), "no file"),
            ("https://x.org/a.stl", said(500, b""), "(500)"),
            ("https://x.org/a.stl", said(200, b""), "empty"),
            ("https://x.org/a.stl", to("http://x.org/b.stl"), "https"),
            (
                "https://x.org/a.stl",
                to("https://files.printables.com/b.stl"),
                "only lets people",
            ),
            ("https://x.org/a.stl", to("https://me@x.org/b.stl"), "https"),
        ] {
            let (got, asked) = run(url, vec![(url, answer)]);
            assert!(got.as_ref().is_err_and(|e| e.contains(why)), "{url} {got:?}");
            assert_eq!(asked, [url]);
        }
    }

    #[test]
    fn the_home_network_is_never_reached() {
        for host in [
            "127.0.0.1",
            "localhost",
            "[::1]",
            "2130706433",
            "0x7f.1",
            "192.168.1.1",
            "[::ffff:10.0.0.1]",
        ] {
            assert!(
                matches!(get(&format!("https://{host}/a.stl")), Err(Fail::Value(why)) if why == PRIVATE),
                "{host}"
            );
        }
    }
}
