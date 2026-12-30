//! The model sites: what each one allows, its search address, and how to read a link to it.
//!
//! `inside` sites have a public API that lets the app fetch the file. The others don't, and MakerWorld's terms forbid
//! automatic reading, so the app never opens those: a person downloads there and adds the file.

use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use studio3d_spools::{Res, no};

struct Site {
    key: &'static str,
    name: &'static str,
    home: &'static str,
    search: Option<&'static str>,
    about: &'static str,
    inside: bool,
    tip: &'static str,
    /// what the page of one model looks like, with its number
    model: Option<&'static str>,
}

const SITES: [Site; 6] = [
    Site {
        key: "makerworld",
        name: "MakerWorld",
        home: "https://makerworld.com/en",
        search: Some("https://makerworld.com/en/search/models?keyword={q}"),
        about: "Bambu Lab's own library. Most models come with settings for your printer.",
        inside: false,
        tip: "On the model's page, sign in and download the 3MF or STL file. Don't choose Open in Bambu Studio, which skips this app.",
        model: Some(r"^/(?:[a-z]{2}(?:-[a-z]{2})?/)?models/(\d+)"),
    },
    Site {
        key: "printables",
        name: "Printables",
        home: "https://www.printables.com",
        search: Some("https://www.printables.com/search/models?q={q}"),
        about: "Prusa's library. Lots of useful parts, well sorted.",
        inside: false,
        tip: "On the model's page, open Files and press Download.",
        model: Some(r"^/(?:[a-z]{2}/)?model/(\d+)"),
    },
    Site {
        key: "thingiverse",
        name: "Thingiverse",
        home: "https://www.thingiverse.com",
        search: Some("https://www.thingiverse.com/search?q={q}&type=things"),
        about: "The oldest and biggest library.",
        inside: true,
        tip: "On the model's page, press Download all files.",
        model: Some(r"^/thing:(\d+)"),
    },
    Site {
        key: "cults3d",
        name: "Cults",
        home: "https://cults3d.com/en",
        search: Some("https://cults3d.com/en/search?q={q}"),
        about: "Free and paid models from independent designers.",
        inside: false,
        tip: "On the model's page, sign in and press Download. Some models cost money.",
        model: Some(r"^/[a-z]{2}/3d-model/[\w-]+/([\w-]+)"),
    },
    Site {
        key: "myminifactory",
        name: "MyMiniFactory",
        home: "https://www.myminifactory.com",
        search: Some("https://www.myminifactory.com/search/?query={q}"),
        about: "Figures, props and useful parts. Some cost money.",
        inside: false,
        tip: "On the model's page, sign in and press Download.",
        model: Some(r"^/object/[\w-]*?(\d+)/?$"),
    },
    Site {
        key: "stlbuddy",
        name: "STLBuddy",
        home: "https://stlbuddy.com",
        search: None,
        about: "Not a library: you type sizes or words and it makes the part. Some downloads cost money.",
        inside: false,
        tip: "Set your sizes there, then download the STL or 3MF.",
        model: None,
    },
];

/// The host and path of a web address.
fn parts(url: &str) -> Option<(String, &str)> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let (server, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = server.rsplit('@').next()?.split(':').next()?;
    Some((host.to_lowercase(), path.split(['?', '#']).next()?))
}

fn site(url: &str) -> Option<(&'static Site, &str)> {
    let (host, path) = parts(url)?;
    let host = host.strip_prefix("www.").unwrap_or(&host);
    // exact hosts only, so makerworld.com.evil.example is nobody
    let s = SITES.iter().find(|s| host.strip_suffix(".com") == Some(s.key))?;
    Some((s, path))
}

/// Which site an address belongs to.
pub fn site_of(url: &str) -> Option<&'static str> {
    site(url).map(|(s, _)| s.key)
}

/// {site, name, id, page, tip} for a pasted address. `id` is None when it isn't one model's page.
pub fn read_link(url: &str) -> Res {
    let url = url.trim();
    let full = if url.contains("://") {
        url.into()
    } else {
        format!("https://{url}")
    };
    let full: String = full.chars().filter(|c| !matches!(c, '\t' | '\r' | '\n')).collect();
    let Some((s, path)) = site(&full) else {
        return no(
            "That isn't a model site the app knows. Paste the address of the file itself, or download it and add it here.",
        );
    };
    let id = s
        .model
        .and_then(|m| Some(Regex::new(m).ok()?.captures(path)?[1].to_owned()));
    let home = s.home.split("/en").next().unwrap_or(s.home);
    Ok(
        json!({"site": s.key, "name": s.name, "id": id, "page": home.to_owned() + &quote(path, "/:-_.~%"), "tip": s.tip}),
    )
}

pub fn looks_like_link(text: &str) -> bool {
    static LINK: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?i)^(https?://\S+|(www\.)?(makerworld|printables|thingiverse|cults3d|myminifactory|stlbuddy)\.com\b\S*)$").ok()
    });
    LINK.as_ref().is_some_and(|r| r.is_match(text.trim()))
}

pub fn listing(query: &str) -> Vec<Value> {
    let q = quote(query.trim(), "_.-~ ").replace(' ', "+");
    SITES
        .iter()
        .map(|s| {
            let url = match s.search {
                Some(a) if !q.is_empty() => a.replace("{q}", &q),
                _ => s.home.into(),
            };
            json!({"site": s.key, "name": s.name, "about": s.about, "tip": s.tip, "inside": s.inside, "searches": s.search.is_some(), "url": url})
        })
        .collect()
}

/// Everything but plain letters, digits and `safe` written as %XX.
pub fn quote(s: &str, safe: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || safe.as_bytes().contains(&b) {
            out.push(b.into());
        } else {
            out += &format!("%{b:02X}");
        }
    }
    out
}
