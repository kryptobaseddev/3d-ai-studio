//! What a problem report may say about this app, and a last look at what the person typed. docs/APP.md, "Reports and ideas".
//!
//! `details` is put together from an allow-list: numbers, fixed words and strict patterns. It never cuts things out of raw text. `look` only
//! answers which box seems to hold something private. Neither keeps, logs or sends anything: the person's own browser opens GitHub, after
//! they have read every word. An agent can prepare a report (prepared.rs) and never more than that.

use crate::{
    Desk, Request, Said,
    agents::{Call, Out},
    each, hold,
    log::{self, Ask},
    need, prepared, serve,
};
use fancy_regex::{Match, Regex, RegexBuilder};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    env,
    net::{IpAddr, Ipv4Addr},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use studio3d_settings as settings;
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, or_text, text},
};

/// Errors and alerts in one report.
const MOST: usize = 20;
const MOST_TEXT: usize = 20_000;
const MOST_BODY: usize = 150_000;
/// For each person.
const LOOKS_A_MINUTE: usize = 30;
/// Numbers in one text that are compared with a saved access code.
const MOST_CODES: usize = 10;

// ---- what the app adds

/// The boxes of the form that the app can fill in, as far as this person may see. The names are the ids in
/// .github/ISSUE_TEMPLATE/problem.yml.
pub fn details(desk: &Desk) -> Value {
    let ctx = desk.ctx();
    let (number, commit) = log::here(ctx);
    let cpu = match env::consts::ARCH {
        "x86_64" => "x86-64",
        "aarch64" => "ARM64",
        _ => "another processor",
    };
    let place = if serve::in_container() {
        "Docker"
    } else {
        "Without Docker"
    };
    let printers = if desk.may("prints") { printers(desk) } else { vec![] };
    json!({"version": number.or(commit).unwrap_or_default(), "where": format!("{place}, {cpu}"), "printer": printers.join("; "),
           "details": lately(desk)})
}

fn model(ctx: &Ctx, m: &Value) -> String {
    let tag = m.as_str().and_then(|_| settings::tag(ctx, m).ok());
    tag.unwrap_or_else(|| "another printer".into())
}

/// Model, firmware and state of each saved printer: fixed words and one strict pattern, never a name. Nothing is asked of a printer: the
/// firmware is there only when its own reports name it, as they do while a newer one is waiting.
fn printers(desk: &Desk) -> Vec<String> {
    let (all, ctx) = (desk.app.printers(), desk.ctx());
    let saved = all.all().unwrap_or_default();
    let now = all.now().unwrap_or_default();
    let firm = |v: &str| {
        let p: Vec<&str> = v.split('.').collect();
        p.len() == 4 && p.iter().all(|x| x.len() == 2 && x.bytes().all(|b| b.is_ascii_digit()))
    };
    each(&now)
        .map(|p| {
            let name = or_text(&p["name"]);
            let up = all.up(&name).filter(|_| p["online"] == true);
            let mut said = vec![model(ctx, &saved.get(&name).unwrap_or(&Value::Null)["model"])];
            if let Some(up) = &up {
                let raw = up.raw();
                let new = each(&raw["upgrade_state"]["new_ver_list"]).find(|v| v["name"] == "ota");
                if let Some(v) = new.and_then(|v| v["cur_ver"].as_str()).filter(|v| firm(v)) {
                    said.push(format!("firmware {v}"));
                }
            }
            said.push(match (up.is_some(), p["state"].as_str()) {
                (false, _) => "not connected".into(),
                (true, Some(s)) if studio3d_printers::state::word(s).is_some() => {
                    studio3d_printers::state::word(s).unwrap_or_default().into()
                }
                _ => "connected".into(),
            });
            said.join(", ")
        })
        .collect()
}

fn lately(desk: &Desk) -> String {
    let may: BTreeSet<_> = desk.rights().into_iter().collect();
    let mut found = vec![];
    for kind in ["error", "alert"] {
        let ask = Ask {
            kind,
            limit: MOST,
            ..Ask::default()
        };
        match log::read(desk.ctx(), &desk.home, &may, &ask) {
            Ok(mut d) => found.extend(d["entries"].as_array_mut().map(std::mem::take).unwrap_or_default()),
            Err(_) => return "The activity log could not be read.".into(),
        }
    }
    let last = |e: &Value| e["last"].as_f64().unwrap_or(0.0);
    found.sort_by(|a, b| last(b).total_cmp(&last(a)));
    let mut lines: Vec<String> = found.iter().take(MOST).map(|e| line(desk.ctx(), e)).collect();
    if lines.is_empty() {
        return String::new();
    }
    lines.insert(0, "Newest errors and alerts, times in UTC:".into());
    lines.join("\n")
}

fn line(ctx: &Ctx, e: &Value) -> String {
    let at = chrono::DateTime::from_timestamp(e["last"].as_f64().unwrap_or(0.0) as i64, 0).unwrap_or_default();
    let mut said = vec![
        or_text(&e["code"]),
        format!("{}x", e["count"]),
        at.format("%Y-%m-%d %H:%M").to_string(),
    ];
    said.extend(e["version"].as_str().map(String::from));
    if e["printer"].is_object() {
        said.push(model(ctx, &e["printer"]["model"]));
    }
    for (k, v) in e["fields"].as_object().into_iter().flatten() {
        let v = match v {
            Value::Bool(true) => "yes".into(),
            Value::Bool(false) => "no".into(),
            v => text(v),
        };
        said.push(format!("{k}={v}"));
    }
    format!("- {}", said.join(", "))
}

// ---- what the person typed
// Anyone signed in may ask, so no text may take long: repeats are bounded, and what looks at a whole word starts only where one starts.

/// Never 01, so firmware 01.04.00.00 is no address.
const BYTE: &str = r"(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)";
const IS_NOT: &str = r"(?!(?:wrong|not|right|correct|incorrect|needed|required|refused|rejected|asked|empty|missing|invalid|accepted|changed|hidden|shown|set|too|the|an?|in|on|still|never|always|now)\b)";
/// Said about an SSID, and none itself.
const NO_NAME: &str = r"(?!(?:list|names?|field|box|scan|search|settings?|page|dialog|error|networks?|wpa\d?|wep|(?:2\.4|5|6) ?ghz)(?![\w-]))";
const NO_CODE: &str = r"(?!(?:sha-?\d{1,3}|md5|aes-?\d{1,3}|base64|utf-?8)(?![\w-]))";
const VERSION: &str = r"(?:version|firmware|studio|slicer|release)";

fn pattern(p: &str) -> Option<Regex> {
    let made = RegexBuilder::new(p)
        .backtrack_limit(200_000_000)
        .delegate_size_limit(100 << 20)
        .build();
    made.inspect_err(|e| eprintln!("a pattern for reports: {e}")).ok()
}

struct Looks {
    all: Vec<(&'static str, Option<Regex>)>,
    v4: Option<Regex>,
    v6: Option<Regex>,
    just_after: Option<Regex>,
    named: Option<Regex>,
    version: Option<Regex>,
    uuid: Option<Regex>,
    times: Option<Regex>,
    error: Option<Regex>,
    eight: Option<Regex>,
    code: Option<Regex>,
    maybe: Option<Regex>,
    says_error: Option<Regex>,
}

static LOOKS: LazyLock<Looks> = LazyLock::new(|| {
    let told = format!(r"[ \t]{{0,5}}(?:[:=][ \t]{{0,5}}|(?:is|was)[ \t]{{1,5}}{IS_NOT})[^\s:=]");
    let network = [
        r"(?i)(?<![\w-])[\w-]{1,63}\.(?:local|localdomain|lan|internal|home\.arpa|ts\.net)\b(?!\()|\bfritz\.box\b",
        r"|https?://(?!localhost\b)[a-z0-9-]{1,63}(?![\w-]|\.\w)",
        &format!(r"|\b(?:ssid|(?:wi-?fi|network)(?: network)? name){told}"),
        r#"|\b(?:ssid|wi-?fi)(?: network)? (?:(?:called|named) \S|["“'])"#,
    ]
    .concat();
    let name =
        format!(r"(?i:\bssid)[ \t]{{1,5}}(?i:{IS_NOT}{NO_NAME})(?!Bambu)(?=[^\sA-Z0-9]{{0,30}}[A-Z0-9])[^\s]{{3}}");
    let key = [
        r"\b(?:msy_|sk-|gh[opsu]_|github_pat_|xox[abp]-|AKIA|AIza|eyJ|[sr]k_(?:live|test)_|hf_)[\w-]{4}|\bagent_[\w-]{20}|\bBearer\s{1,5}\S{8}|PRIVATE KEY-----",
        r"|://[^\s/:@]{1,64}:[^\s/@]{1,64}@",
        &format!(r"|(?i:\b(?:password|passcode|passwd|pwd?|secret|token|api[ _-]?key){told})"),
        // said without "is": then it must look like one, with letters and digits
        &format!(r"|(?i:\b(?:password|passcode|passwd|pwd?)[ \t]{{1,5}}{NO_CODE}(?!v?\d{{1,4}}\.)(?=[^\s\d]{{0,30}}\d)(?=[^\sa-z]{{0,30}}[a-z])[^\s]{{6}})"),
    ]
    .concat();
    let access = format!(
        r"(?i)\baccess[ _-]?code(?:{told}|[ \t]{{1,5}}(?!err(?:or)?\d)(?=[a-z]{{0,11}}\d)(?=\d{{0,11}}[a-z])[a-z0-9]{{6,16}}(?![a-z0-9]))"
    );
    let date = r"20\d\d(?:0[1-9]|1[0-2])(?:0[1-9]|[12]\d|3[01])";
    let all: [(&'static str, &str); 8] = [
        ("a network name", &network),
        ("a network name", &name),
        (
            "a network device's address",
            r"(?i)(?<![\w:-])[0-9a-f]{2}([:-])[0-9a-f]{2}(?:\1[0-9a-f]{2}){4}(?![\w:-])",
        ),
        (
            "an email address",
            r"[\w.+-]@[\w-]{1,63}(?:\.[\w-]{1,63}){0,5}\.[A-Za-z]{2}",
        ),
        ("a key or password", &key),
        ("an access code", &access),
        ("a folder of your NAS", r"(?<!\w)/volume\d{1,2}/[^\s/]"),
        (
            "a folder with someone's name",
            r"(?<!\w)/(?:Users|home)/(?!Shared\b|(?:node|app|user|root|pi|runner)\b)[^\s/<]|(?i:\b[a-z]:\\Users\\(?!Public\b)[^\s\\<])",
        ),
    ];
    Looks {
        all: all.map(|(says, p)| (says, pattern(p))).into(),
        v4: pattern(&format!(r"(?<![\w.]){BYTE}(?:\.{BYTE}){{3}}(?!\w|\.\d)")),
        v6: pattern(r"(?<![\w:])[0-9A-Fa-f:]{6,39}(?![\w:])"),
        just_after: pattern(&format!(
            r"(?i)(?:{VERSION}(?: (?:is|was|number))?|\bver\.?)[ :=]{{0,3}}v?$"
        )),
        named: pattern(
            r"\b(?!(?:IP|Address|Host|Server|Open|Ping|At|From|To|Use|On|My|The|And|Printer|Router|Gateway|DNS)\b)[A-Z][A-Za-z]{2,30} v?$",
        ),
        version: pattern(&format!(r"(?i){VERSION}\b")),
        uuid: pattern(r"(?i)(?<![\w-])[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}(?![\w-])"),
        times: pattern(&format!(r"\A(?:{date}(?:T?\d{{4}}(?:\d\d)?Z?)?)\z")),
        error: pattern(r"\A(?:[01][0-9A-F]00[0-9A-F]{4}(?:[0-9A-F]{8})?)\z"), // what a printer calls a problem, such as 0300 8000
        eight: pattern(r"(?<![\w.-])(?<!\d{4} )\d{4} ?\d{4}(?![\w-]|\.\d| \d{4}\b)"),
        code: pattern(r"(?i)\b(?:access|password|passcode|pin|lan)\b"),
        maybe: pattern(r"(?i)\b(?:code|key)\b"),
        says_error: pattern(r"(?i)\berror\b"),
    }
});

/// Whether it is there. One that can't be decided counts as there: the person takes another look.
fn has(p: &Option<Regex>, text: &str) -> bool {
    p.as_ref().is_none_or(|p| p.is_match(text).unwrap_or(true))
}

fn hits<'t>(p: &Option<Regex>, text: &'t str) -> Vec<Match<'t>> {
    p.iter().flat_map(|p| p.find_iter(text)).flatten().collect()
}

/// So many letters before a place, and after it.
fn around(text: &str, from: usize, to: usize, n: usize) -> (&str, &str) {
    let start = text[..from].char_indices().rev().nth(n - 1).map_or(0, |(i, _)| i);
    let end = text[to..].char_indices().nth(n).map_or(text.len(), |(i, _)| to + i);
    (&text[start..from], &text[to..end])
}

/// What this seems to hold that shouldn't be public, in words. Never the thing itself.
pub fn look(desk: &Desk, text: &str, admin: bool) -> Vec<&'static str> {
    let l = &*LOOKS;
    let text = &*l
        .uuid
        .as_ref()
        .map_or_else(|| text.into(), |p| p.replace_all(text, " "));
    let mut found = vec![];
    if hits(&l.v6, text)
        .iter()
        .any(|m| m.as_str().parse::<std::net::Ipv6Addr>().is_ok())
        || hits(&l.v4, text).iter().any(|m| is_v4(text, m))
    {
        found.push("an IP address");
    }
    found.extend(l.all.iter().filter(|(_, p)| has(p, text)).map(|(says, _)| *says));
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|w| is_key(w)) {
        found.push("a key or password");
    }
    if words.iter().any(|w| is_serial(w)) {
        found.push("a serial number");
    }
    if hits(&l.eight, text).iter().any(|m| is_code(text, m)) {
        found.push("an access code");
    }
    if admin {
        // for anyone else the answer would tell what the printers are called and where they are
        found.extend(saved(desk, text, &words));
    }
    let mut seen = HashSet::new();
    found.retain(|f| seen.insert(*f));
    found
}

/// Programs have versions of four numbers too. Bambu Studio 2.4.0.70 is one.
fn is_v4(text: &str, m: &Match) -> bool {
    let l = &*LOOKS;
    let (before, _) = around(text, m.start(), m.end(), 60);
    let before = before.rsplit('\n').next().unwrap_or_default();
    if has(&l.just_after, before) {
        return false;
    }
    let first = m
        .as_str()
        .split('.')
        .next()
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(0);
    let named = has(&l.named, before) && first < 30;
    !m.as_str().parse().is_ok_and(is_global) || !(named || has(&l.version, before))
}

fn is_global(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || ip.is_broadcast()
        || a == 0
        || a >= 240
        || a == 100 && (64..128).contains(&b)
        || a == 192 && b == 0 && c == 0
        || a == 198 && (18..20).contains(&b))
        && IpAddr::V4(ip).is_ipv4()
}

fn is_key(w: &str) -> bool {
    let any = |f: fn(&u8) -> bool| w.bytes().any(|b| f(&b));
    w.len() >= 24 && any(u8::is_ascii_digit) && any(u8::is_ascii_lowercase) && any(u8::is_ascii_uppercase)
}

fn is_serial(w: &str) -> bool {
    let l = &*LOOKS;
    if !(12..=31).contains(&w.len()) || has(&l.times, w) || has(&l.error, w) {
        return false;
    }
    let digits = w.bytes().filter(u8::is_ascii_digit).count();
    if digits == w.len() { w.len() >= 14 } else { digits >= 4 }
}

fn is_code(text: &str, m: &Match) -> bool {
    let l = &*LOOKS;
    let (code, (before, after)) = (m.as_str().replace(' ', ""), around(text, m.start(), m.end(), 40));
    if has(&l.times, &code) {
        return false;
    }
    if has(&l.error, &code) {
        // still a code when that is what they call it
        return has(&l.code, before) && !has(&l.says_error, before);
    }
    [&l.code, &l.maybe].iter().any(|p| has(p, before) || has(p, after))
}

fn squeezed(v: &Value) -> String {
    let t: String = or_text(v)
        .chars()
        .filter(|c| !c.is_whitespace() && !":_-".contains(*c))
        .collect();
    t.to_lowercase()
}

/// Is one of this app's own values in it? With many numbers that could be a code the answer is always yes, so nobody can search for one
/// this way.
fn saved(desk: &Desk, text: &str, words: &[&str]) -> Vec<&'static str> {
    let mut found = vec![];
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let mut tried: HashSet<String> = words.iter().map(|w| w.to_lowercase()).collect();
    tried.extend(hits(&LOOKS.eight, text).iter().map(|m| m.as_str().replace(' ', "")));
    for (name, p) in desk.app.printers().all().unwrap_or_default() {
        let (serial, code) = (squeezed(&p["serial"]), squeezed(&p["access_code"]));
        if serial.chars().count() >= 4 {
            let all: Vec<String> = serial
                .chars()
                .map(|c| fancy_regex::escape(&c.to_string()).into_owned())
                .collect();
            let p = pattern(&format!(r"(?<![^\W_]){}(?![^\W_])", all.join(r"[\s:_-]?")));
            if has(&p, &plain) {
                found.push("a serial number");
            }
        }
        let like = |w: &&String| w.len() == code.len() && !w.chars().all(char::is_alphabetic);
        if code.len() >= 4 && (tried.contains(&code) || tried.iter().filter(like).count() > MOST_CODES) {
            found.push("an access code");
        }
        if whole(&or_text(&p["host"]), &plain) {
            found.push("a printer's address");
        }
        if whole(&name, &plain) && !only_a_model(desk.ctx(), &name) {
            found.push("a printer's name");
        }
    }
    found
}

fn tidy(v: &str) -> String {
    v.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn whole(v: &str, plain: &str) -> bool {
    let v = tidy(v);
    !v.is_empty() && has(&pattern(&format!(r"(?<!\w){}(?!\w)", fancy_regex::escape(&v))), plain)
}

/// Someone who calls their printer A1 gives nothing away.
fn only_a_model(ctx: &Ctx, name: &str) -> bool {
    let name = tidy(name);
    let name = name.strip_prefix("bambu ").unwrap_or(&name);
    let name = name.strip_prefix("lab ").unwrap_or(name);
    let all = settings::choices(ctx, "printers").unwrap_or_default();
    all.iter().any(|(_, p)| or_text(&p["tag"]).to_lowercase() == name)
}

/// When each person asked, in the last minute.
fn not_too_often(home: &str) -> Res<()> {
    static LOOKED: Mutex<Option<HashMap<String, VecDeque<Instant>>>> = Mutex::new(None);
    let mut all = hold(&LOOKED);
    let all = all.get_or_insert_with(HashMap::new);
    let minute = Duration::from_secs(60);
    for mine in all.values_mut() {
        mine.retain(|t| t.elapsed() < minute);
    }
    all.retain(|_, v| !v.is_empty());
    let mine = all.entry(home.into()).or_default();
    if mine.len() >= LOOKS_A_MINUTE {
        return no("this was checked many times. Wait a minute");
    }
    mine.push_back(Instant::now());
    Ok(())
}

fn look_at(r: &Request) -> Res {
    not_too_often(&r.desk.home)?;
    if r.body.len() > MOST_BODY {
        return no("that is too much text");
    }
    let d = r.json()?;
    let Some(boxes) = d["boxes"].as_object().filter(|b| b.values().all(Value::is_string)) else {
        return no("bad request");
    };
    let size = |s: &str| s.chars().count();
    if boxes.iter().map(|(k, v)| size(k) + size(&or_text(v))).sum::<usize>() > MOST_TEXT {
        return no("that is too much text");
    }
    let admin = r.desk.may("admin");
    Ok(json!({"found": found(&r.desk, boxes, admin)}))
}

fn found(desk: &Desk, boxes: &Obj, admin: bool) -> Vec<Value> {
    let one = |(k, v): (&String, &Value)| {
        let says = look(desk, &or_text(v), admin);
        says.into_iter()
            .map(|s| json!({"box": k, "looks": s}))
            .collect::<Vec<_>>()
    };
    boxes.iter().flat_map(one).collect()
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private {
        return None;
    }
    let out = &r.desk.out;
    let waiting = || Ok(json!({"waiting": prepared::waiting(out)?}));
    let done = match asked {
        "GET /api/report" => Ok(details(&r.desk)),
        "POST /api/report/look" => look_at(r),
        "GET /api/report/prepared" => waiting(),
        "POST /api/report/delete" => r
            .json()
            .and_then(|d| prepared::delete(out, &text(need(&d, "id")?)))
            .and_then(|()| waiting()),
        _ => return None,
    };
    Some(done.map(Into::into))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    (name == "report_prepare").then(|| prepare(c, a).map(Into::into))
}

fn prepare(c: &Call, a: &Obj) -> Res {
    if !c.may("reports") {
        let more = if c.key.is_null() {
            ". An agent without a key isn't listed there, and has to be connected first"
        } else {
            ""
        };
        return Err(Fail::Denied(format!(
            "nothing was prepared: only the person can allow this. At {} they open this agent and turn on \"Prepare reports for me\"{more}",
            c.page("/settings/connections")
        )));
    }
    let mut given = a.clone();
    given.shift_remove("kind");
    let details = given.shift_remove("details").is_none_or(|d| d == true);
    let by = prepared::By {
        key: c.key["id"].as_str().unwrap_or_default(),
        name: &c.who,
    };
    let r = prepared::add(&c.desk.out, &by, &or_text(at(a, "kind")), &given.into(), details)?;
    c.did("Prepared a report");
    // as for someone who is no admin: an agent must not find out a saved code or address by asking
    let private = found(&c.desk, r["v"].as_object().unwrap_or(&Obj::new()), false);
    Ok(json!({
        "waits_for_the_person_at": c.page(&format!("/report?prepared={}", or_text(&r["id"]))), "looks_private": private,
        "next": "Nothing was sent. Give the person the address: they read it, change it, and decide. If looks_private names a box, tell them which."}))
}
