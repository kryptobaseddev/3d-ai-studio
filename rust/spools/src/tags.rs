//! Links, labels and NFC tag contents for a spool.
//!
//! A tag or label holds a plain web link to the spool's page. An iPhone XS or later opens such a tag with no app; so does
//! Android. The optional second record follows the simple OpenSpool format, so other people's readers can use the tag too.
//!
//! Bambu's own tags are signed by Bambu. Nobody else can make one the printer accepts, so our tags are for people and
//! phones: they never make the AMS recognise a spool by itself.

use crate::{
    Ctx, Res, no,
    py::{ascii_json, text, truthy},
    store,
};
use serde_json::{Value, json};

/// room for user data in the common sticker types, less 2-4 bytes of wrapping and an end marker
const ROOM: [(&str, usize); 3] = [("NTAG213", 144), ("NTAG215", 504), ("NTAG216", 888)];

/// The address phones use for this app. Saved, because it ends up on every tag.
pub fn link_base(ctx: &Ctx, value: &Value) -> Res<Option<String>> {
    let key = json!("link_base");
    if value.is_null() {
        return Ok(store::meta(ctx, &key, &Value::Null)?.as_str().map(String::from));
    }
    let v = text(value).trim().trim_end_matches('/').to_string();
    let Some(host) = host(&v).filter(|_| v.chars().count() <= 120) else {
        return no("the address must look like http://my-mac.local:8765");
    };
    if ["localhost", "127.0.0.1", "::1"].contains(&host.as_str()) {
        return no(
            "phones cannot open localhost; use this computer's name on your network, like http://my-mac.local:8765",
        );
    }
    store::meta(ctx, &key, &json!(v))?;
    Ok(Some(v))
}

/// The computer in an address that is only http(s)://name or http(s)://name:port.
fn host(v: &str) -> Option<String> {
    let (scheme, rest) = v.split_once("://")?;
    if !["http", "https"].contains(&scheme.to_lowercase().as_str()) || rest.contains(['/', '?', '#', '@', '\\']) {
        return None;
    }
    let name = match rest.strip_prefix('[') {
        Some(six) => six.split_once(']')?.0,
        None => rest.split(':').next()?,
    };
    Some(name.to_lowercase()).filter(|n| !n.is_empty() && !n.contains(char::is_whitespace))
}

/// The spool key in one of our own links, as a scan of a label gives it.
pub fn key_in(code: &str) -> Option<&str> {
    let rest = code.strip_prefix("https://").or_else(|| code.strip_prefix("http://"))?;
    let (host, key) = rest.split_once("/s/")?;
    let hex = key.strip_suffix('k')?;
    let ok = hex.len() == 10 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (ok && !host.is_empty() && !host.contains(['/', '?', '#'])).then_some(key)
}

fn record(first: bool, last: bool, tnf: u8, kind: &[u8], payload: &[u8]) -> Vec<u8> {
    let short = u8::try_from(payload.len());
    let mut out = vec![
        if first { 0x80 } else { 0 } | if last { 0x40 } else { 0 } | if short.is_ok() { 0x10 } else { 0 } | tnf,
        kind.len() as u8,
    ];
    match short {
        Ok(n) => out.push(n),
        Err(_) => out.extend((payload.len() as u32).to_be_bytes()),
    }
    out.extend(kind);
    out.extend(payload);
    out
}

/// The NDEF message for a tag. The link comes first: iPhones open the first link they find.
fn ndef(url: &str, extra: Option<&Value>) -> Vec<u8> {
    let (code, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(r), _) => (4, r),
        (_, Some(r)) => (3, r),
        _ => (0, url),
    };
    let mut out = record(true, extra.is_none(), 1, b"U", &[&[code], rest.as_bytes()].concat());
    if let Some(x) = extra {
        out.extend(record(false, true, 2, b"application/json", ascii_json(x).as_bytes()));
    }
    out
}

pub fn tag(ctx: &Ctx, spool: &Value, base: &Value) -> Res {
    let s = store::get(ctx, spool)?;
    let base = if truthy(base) {
        Some(text(base))
    } else {
        link_base(ctx, &Value::Null)?
    };
    let Some(base) = base.filter(|b| !b.is_empty()) else {
        return no("first set the address phones should open, so tags and labels point somewhere");
    };
    let url = format!("{base}/s/{}", text(&s["key"]));
    let brand = if truthy(&s["brand"]) {
        s["brand"].clone()
    } else {
        json!("Generic")
    };
    let open = json!({"protocol": "openspool", "version": "1.0", "type": s["material"],
                      "color_hex": text(&s["color"]).trim_start_matches('#'), "brand": brand});
    let full = ndef(&url, Some(&open));
    let need = full.len() + if full.len() < 255 { 3 } else { 5 };
    let link_only = ndef(&url, None).len() + 3;
    let fits = |n: usize| ROOM.iter().filter(|r| n <= r.1).map(|r| r.0).collect::<Vec<_>>();
    let hex: String = full.iter().map(|b| format!("{b:02x}")).collect();
    Ok(
        json!({"spool": s["id"], "url": url, "json": open, "ndef_hex": hex, "bytes": need, "fits": fits(need),
              "link_only_fits": fits(link_only)}),
    )
}
