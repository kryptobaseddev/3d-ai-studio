//! Is there a newer version, and the Update button. docs/UPDATES.md has the whole picture.
//!
//! Looking is a few small questions to the image's registry, with no account. Updating is done by a helper beside the app (rust/updater),
//! because whoever controls Docker controls the machine. All this module can do is tell it "fetch" and "install". Going back to a backup
//! (backups.rs) waits and stops the app in the same way, so it goes through here too.

use super::told;
use crate::{
    App, Desk, Request, Said,
    agents::{Call, Out},
    changelog::{numbered, releases, time},
    each, hold, json_file, now, runtime, some, work,
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
use studio3d_chat::line::{self, Turn, WORK};
use studio3d_maker::{engines, meshy, orca};
use studio3d_spools::{
    Ctx, Fail, Res, journal,
    py::{or_text, text, truthy},
};
use ureq::tls::{RootCerts, TlsConfig};

const EVERY: f64 = 6.0 * 3600.0;
/// For what must not be cut off, before giving up on an update.
const MOST_WAIT: Duration = Duration::from_secs(24 * 3600);
/// Without an answer before the helper counts as gone.
const SILENT: Duration = Duration::from_secs(90);
const KINDS: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, \
                     application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
const LABEL: &str = "org.opencontainers.image.";
/// Which version brought which entry of the changelog. bin/version.mjs writes it.
const NOTES: &str = "bambuly.notes";
const RAW: &str = "https://raw.githubusercontent.com";

fn full(k: &str) -> Option<String> {
    env::var(k).ok().filter(|v| !v.is_empty())
}

fn root(ctx: &Ctx) -> PathBuf {
    ctx.data.ancestors().nth(2).unwrap_or(&ctx.data).to_path_buf()
}

/// Which version runs. Empty when it wasn't built as an image.
pub fn here(ctx: &Ctx) -> Value {
    let file = full("STUDIO3D_VERSION_FILE").map_or_else(|| root(ctx).join("version.json"), PathBuf::from);
    json_file(&file).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

pub fn is_version(s: &str) -> bool {
    let p: Vec<&str> = s.split('.').collect();
    let digits = |s: &str, least, most| (least..=most).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    matches!(p[..], [y, m, n] if digits(y, 4, 4) && digits(m, 1, 2) && digits(n, 1, 6))
}

fn image(ctx: &Ctx) -> String {
    let brand = json_file(&ctx.data.join("app/brand.json")).unwrap_or_default();
    full("STUDIO3D_IMAGE").unwrap_or_else(|| or_text(&brand["image"]) + ":latest")
}

// ---- asking the registry

struct Asked {
    status: u16,
    /// how to get a pass, when one is needed
    pass: String,
    body: Vec<u8>,
}

fn ask_net(url: &str, token: &str, seconds: u64, most: u64) -> Result<Asked, String> {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    // the registry sends us on to a store that must not get the pass; this client leaves it out there by itself
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("update-check")
        .http_status_as_error(false)
        .timeout_per_call(Some(Duration::from_secs(seconds)))
        .build()
        .into();
    let mut q = agent.get(url).header("Accept", KINDS);
    if !token.is_empty() {
        q = q.header("Authorization", format!("Bearer {token}"));
    }
    let mut r = q.call().map_err(|e| e.to_string())?;
    let pass = r.headers().get("www-authenticate").and_then(|v| v.to_str().ok());
    let mut out = Asked {
        status: r.status().as_u16(),
        pass: pass.unwrap_or_default().into(),
        body: vec![],
    };
    let body = r.body_mut().as_reader().take(most).read_to_end(&mut out.body);
    body.map_err(|e| e.to_string())?;
    Ok(out)
}

fn as_json(a: Asked) -> Result<Value, String> {
    if a.status != 200 {
        return Err(format!("it answered {}", a.status));
    }
    serde_json::from_slice(&a.body).map_err(|e| e.to_string())
}

/// The commit, time and source of what a tag points at now. Nothing is downloaded but its description.
pub fn newest(name: &str) -> Result<Value, String> {
    let (host, rest) = name.split_once('/').ok_or("no such image")?;
    let rest = rest.split('@').next().unwrap_or(rest);
    let (repo, tag) = rest.rsplit_once(':').ok_or("the image has no tag")?;
    let local = ["localhost", "127.0.0.1"].contains(&host.split(':').next().unwrap_or(host));
    let base = format!("{}://{host}/v2/{repo}", if local { "http" } else { "https" });
    let mut token = String::new();
    let first = ask_net(&format!("{base}/manifests/{tag}"), "", 20, 4 << 20)?;
    let mut m = if first.status == 401 {
        let word = Regex::new(r#"(\w+)="([^"]*)""#).map_err(|e| e.to_string())?;
        let find = |k: &str| {
            let mut all = word.captures_iter(&first.pass);
            all.find(|m| &m[1] == k).map(|m| m[2].to_string())
        };
        let realm = find("realm")
            .filter(|r| r.starts_with("https://"))
            .ok_or("it wants an account")?;
        let service = find("service").unwrap_or_else(|| host.into());
        let more = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("service", &service)
            .append_pair("scope", &format!("repository:{repo}:pull"))
            .finish();
        let pass = as_json(ask_net(&format!("{realm}?{more}"), "", 20, 4 << 20)?)?;
        token = pass["token"].as_str().ok_or("it gave no pass")?.into();
        as_json(ask_net(&format!("{base}/manifests/{tag}"), &token, 20, 4 << 20)?)?
    } else {
        as_json(first)?
    };
    let get = |url: String| as_json(ask_net(&url, &token, 20, 4 << 20)?);
    if m["manifests"].is_array() {
        // one for each kind of processor
        let arch = if env::consts::ARCH == "aarch64" {
            "arm64"
        } else {
            "amd64"
        };
        let real: Vec<&Value> = each(&m["manifests"])
            .filter(|x| x["platform"]["os"] == "linux")
            .collect();
        let mine = real
            .iter()
            .find(|x| x["platform"]["architecture"] == arch)
            .or(real.first());
        let digest = mine.map(|x| text(&x["digest"])).ok_or("it has none for Linux")?;
        m = get(format!("{base}/manifests/{digest}"))?;
    }
    let digest = m["config"]["digest"].as_str().ok_or("it has no description")?;
    let labels = get(format!("{base}/blobs/{digest}"))?["config"]["Labels"].take();
    let label = |k: &str| labels[format!("{LABEL}{k}")].clone();
    let mut found = json!({"revision": label("revision"), "at": label("created"), "source": label("source")});
    // images from before the numbers say "latest" there
    if let Some(v) = label("version").as_str().filter(|v| is_version(v)) {
        let mut notes = json!({});
        for x in or_text(&labels[NOTES]).split_whitespace() {
            let when = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b":TZ-".contains(&b));
            let cut = x.split_once('=').and_then(|(at, r)| Some((at, r.split_once('/')?)));
            if let Some((at, (v, out))) = cut.filter(|(at, (v, out))| when(at) && is_version(v) && when(out)) {
                notes[at] = json!({"version": v, "at": out});
            }
        }
        found["version"] = v.into();
        found["notes"] = notes;
    }
    Ok(found)
}

fn brief(v: &Value) -> Value {
    if v["revision"].is_string() {
        json!({"revision": v["revision"], "at": v["at"], "version": v["version"]})
    } else {
        Value::Null
    }
}

pub fn is_newer(new: &Value, old: &Value) -> bool {
    let (Some(a), Some(b)) = (some(new, "revision"), some(old, "revision")) else {
        return false;
    };
    let at = |v: &Value| v["at"].as_str().and_then(time);
    a != b && !matches!((at(new), at(old)), (Some(n), Some(o)) if n <= o)
}

// ---- what changed

pub fn ours(ctx: &Ctx) -> Vec<Value> {
    let text = fs::read_to_string(root(ctx).join("CHANGELOG.md")).unwrap_or_default();
    numbered(releases(&text), &here(ctx)["notes"])
}

/// The list as it is in exactly the version that is on offer.
pub fn theirs(new: &Value) -> Result<Vec<Value>, String> {
    let name = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    let (source, commit) = (or_text(&new["source"]), or_text(&new["revision"]));
    let repo = source
        .strip_prefix("https://github.com/")
        .map(|r| r.trim_end_matches('/'))
        .map(|r| r.strip_suffix(".git").unwrap_or(r))
        .filter(|r| r.split_once('/').is_some_and(|(a, b)| name(a) && name(b)));
    let hash = commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let repo = repo.filter(|_| hash).ok_or("no address for its changes")?;
    let r = ask_net(&format!("{RAW}/{repo}/{commit}/CHANGELOG.md"), "", 8, 256 << 10)?;
    if r.status != 200 {
        return Err(format!("it answered {}", r.status));
    }
    Ok(numbered(releases(&String::from_utf8_lossy(&r.body)), &new["notes"]))
}

// ---- the helper

/// One word to the helper, and how it is doing. None when there is no helper.
pub fn helper(word: &str) -> Option<Value> {
    let mut s = UnixStream::connect(full("STUDIO3D_UPDATES").unwrap_or("/run/updates/updates.sock".into())).ok()?;
    let slow = Some(Duration::from_secs(5));
    s.set_read_timeout(slow).ok()?;
    s.set_write_timeout(slow).ok()?;
    s.write_all(format!("{word}\n").as_bytes()).ok()?;
    let mut said = String::new();
    BufReader::new(s).read_line(&mut said).ok()?;
    serde_json::from_str(&said).ok()
}

/// The same, for as long as it takes to get an answer. Writing a new version to the disk can keep the whole computer busy, and the helper
/// still does what it was told, so after silence it is only asked how it is doing. None when it stays silent.
fn ask(word: &str) -> Option<Value> {
    let end = Instant::now() + SILENT;
    let mut said = helper(word);
    while said.is_none() && Instant::now() < end {
        crate::rest(0.5);
        said = helper("status");
    }
    said
}

fn hold_all(app: &App, on: bool) {
    app.ask("printer.hold", json!({"on": on})).ok();
    meshy::hold(on);
}

/// What must end before the app may stop, in words that follow "Waiting for". Not what carries on afterwards: docs/APP.md, "Restarts,
/// crashes and being away". What is left holds the app's turn (a design tool, a plate, an account being removed) or is an outside agent's
/// work, and nothing repeats those.
fn waiting_for(app: &App) -> Option<String> {
    if let Some(why) = app
        .ask("printer.unfinished", json!({}))
        .ok()
        .and_then(|v| v.as_str().map(String::from))
    {
        return Some(why);
    }
    if meshy::unfinished() {
        return Some("Meshy to take an order".into());
    }
    if line::busy(WORK) && !work::cut_off_safely() || app.agents.unfinished() {
        return Some("a model that is being made".into());
    }
    if orca::working() {
        return Some("OrcaSlicer's download".into());
    }
    (engines::status(&app.ctx)["state"] == "working").then(|| "Blender's download".into())
}

#[derive(Default)]
struct State {
    new: Value,
    checked: Option<f64>,
    problem: Option<&'static str>,
    /// what it does: "" is nothing
    state: &'static str,
    why: Option<String>,
    /// the backup it goes back to; None for an update
    back: Option<String>,
    /// the newer version's changes, by its commit
    notes: (String, Vec<Value>),
}

#[derive(Default)]
struct Updates {
    now: Mutex<State>,
    looking: Mutex<()>,
    stop: AtomicBool,
    ring: Condvar,
}

static IT: LazyLock<Updates> = LazyLock::new(Updates::default);

/// Whether an update is going on, for pages that wait.
pub fn busy() -> bool {
    !hold(&IT.now).state.is_empty()
}

/// What going back to a backup is doing: its state, why it waits, and if it is over.
pub fn going_back() -> Option<(&'static str, Option<String>)> {
    let s = hold(&IT.now);
    s.back.as_ref()?;
    Some((s.state, s.why.clone()))
}

fn is_any(s: &str) -> &str {
    if s.is_empty() { "idle" } else { s }
}

fn sentence(s: &str) -> String {
    format!("{}.", studio3d_designs::list::capital(s).trim_end_matches('.'))
}

/// Why the helper gave up, as a sentence.
pub fn why_of(said: &Value, usual: &str) -> String {
    sentence(some(said, "why").unwrap_or(usual))
}

impl Updates {
    fn look(&self, desk: &Desk) {
        let _one = self.looking.lock().unwrap_or_else(PoisonError::into_inner);
        let ctx = desk.ctx();
        let mine = here(ctx);
        match newest(&image(ctx)) {
            Ok(new) => {
                let fresh = {
                    let mut s = hold(&self.now);
                    let fresh = new["revision"] != s.new["revision"] && is_newer(&new, &mine);
                    s.new = new.clone();
                    s.problem = None;
                    fresh
                };
                if fresh {
                    journal::line("updates.found", &json!({"version": new["version"]}));
                    // once for each version that runs, not for each that comes out
                    told(desk, "notices.app", json!({"kind": "update", "what": mine["revision"]}));
                }
            }
            Err(e) => {
                journal::line("updates.unread", &json!({"error": "broken"}));
                eprintln!("looking for a newer version failed: {e}");
                hold(&self.now).problem = Some("Couldn't ask for the newest version. Try again later.");
            }
        }
        hold(&self.now).checked = Some(now());
    }

    fn newer(&self, ctx: &Ctx) -> Option<Value> {
        let new = hold(&self.now).new.clone();
        is_newer(&new, &here(ctx)).then_some(new)
    }

    /// Every version and what it brought. Asked for only by someone at the page, so it never holds up looking or updating.
    fn changes(&self, ctx: &Ctx) -> Value {
        let (new, ours) = (self.newer(ctx), ours(ctx));
        let commit = new.as_ref().map(|n| or_text(&n["revision"])).unwrap_or_default();
        if let Some(new) = new.as_ref().filter(|_| hold(&self.now).notes.0 != commit) {
            match theirs(new) {
                Ok(all) => hold(&self.now).notes = (commit.clone(), all),
                Err(e) => {
                    journal::line("updates.notes", &json!({"error": "broken"}));
                    eprintln!("reading what the newer version changes failed: {e}");
                }
            }
        }
        let notes = hold(&self.now).notes.clone();
        let read = new.is_some() && notes.0 == commit;
        let known = |r: &&Value| ours.iter().any(|o| o["at"] == r["at"]);
        let coming: Vec<&Value> = notes.1.iter().filter(|r| read && !known(r)).collect();
        let update = new.as_ref().map(|_| if read { "read" } else { "unread" });
        json!({"here": brief(&here(ctx)), "new": new.as_ref().map(brief), "update": update, "coming": coming, "releases": ours})
    }

    fn show(&self, ctx: &Ctx) -> Value {
        let (mine, h, new) = (here(ctx), helper("status"), self.newer(ctx));
        let h_ = h.clone().unwrap_or_default();
        let failed = Some(&h_["last"])
            .filter(|l| l.is_object() && !truthy(&l["ok"]))
            .map(|l| &l["to"]);
        let short = |v: &Value| or_text(&v["revision"]).chars().take(12).collect::<String>();
        let changes = new.as_ref().and_then(|n| {
            let src = some(n, "source").filter(|s| s.starts_with("https://github.com/"))?;
            Some(format!("{src}/compare/{}...{}", short(&mine), short(n)))
        });
        let s = hold(&self.now);
        let idle = s.back.is_some();
        json!({"here": brief(&mine), "new": new.as_ref().map(brief), "changes": changes, "checked": s.checked, "problem": s.problem,
               "button": h.is_some() || !s.state.is_empty(), "state": if idle { "idle" } else { is_any(s.state) },
               "percent": if truthy(&h_["percent"]) { h_["percent"].clone() } else { json!(0) }, "why": if idle { None } else { s.why.clone() },
               "failed": failed})
    }

    /// Whether to stop, after so many seconds at most.
    fn stopped(&self, seconds: f64) -> bool {
        let s = hold(&self.now);
        let go_on = |_: &mut State| !self.stop.load(SeqCst);
        let wait = Duration::from_secs_f64(seconds);
        let waited = self.ring.wait_timeout_while(s, wait, go_on);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
        self.stop.load(SeqCst)
    }

    fn cancel(&self) {
        let _one = hold(&self.now);
        self.stop.store(true, SeqCst);
        self.ring.notify_all();
    }

    fn set(&self, state: &'static str, why: Option<String>) {
        let mut s = hold(&self.now);
        s.state = state;
        s.why = why;
    }

    fn begin(&'static self, app: &Arc<App>, back: Option<String>) -> Res<()> {
        {
            let mut s = hold(&self.now);
            if !s.state.is_empty() {
                return Ok(());
            }
            if helper("status").is_none() {
                return runtime("the update helper isn't running; see docs/UPDATES.md");
            }
            s.state = if back.is_some() { "waiting" } else { "downloading" };
            s.why = None;
            s.back = back.clone();
            self.stop.store(false, SeqCst);
        }
        let app = app.clone();
        thread::spawn(move || {
            let went = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(&app, back.as_deref())));
            // whatever happened, prints must be possible again
            hold_all(&app, false);
            let why = went.unwrap_or_else(|_| Some("Something went wrong. Nothing was changed.".into()));
            let step = hold(&self.now).state;
            if let Some(why) = &why {
                journal::line("updates.failed", &json!({"step": step}));
                eprintln!("the update stopped while {step}: {why}");
            }
            self.set("", why);
        });
        Ok(())
    }

    /// Gives back why it didn't happen. When it does happen, this program is gone before the end.
    fn run(&self, app: &Arc<App>, back: Option<&str>) -> Option<String> {
        if back.is_some() && self.stopped(2.0) {
            return None; // the page gets its answer before we are stopped
        }
        let is = |s: &Option<Value>, all: &[&str]| s.as_ref().is_some_and(|s| all.iter().any(|w| s["state"] == *w));
        let mut s = ask(if back.is_some() { "status" } else { "fetch" });
        while is(&s, &["fetching", "copying"]) {
            // a backup being made comes first
            if self.stopped(1.0) {
                return None;
            }
            let again = is(&s, &["copying"]) && back.is_none();
            s = ask(if again { "fetch" } else { "status" });
        }
        if s.is_none() || back.is_none() && !is(&s, &["ready"]) {
            return Some(why_of(&s.unwrap_or_default(), "the update helper stopped"));
        }
        self.set("waiting", None);
        let end = Instant::now() + MOST_WAIT;
        loop {
            let mut why = waiting_for(app);
            if why.is_none() {
                hold_all(app, true); // from here nothing new starts, so look once more
                why = waiting_for(app);
                if why.is_none() {
                    let mine = Turn::now(WORK);
                    if mine.is_some() || work::cut_off_safely() {
                        return self.install(back);
                    }
                }
                hold_all(app, false);
            }
            self.set("waiting", why);
            if self.stopped(2.0) {
                return None;
            }
            if Instant::now() > end {
                return Some("Something was busy for a whole day. Try again later.".into());
            }
        }
    }

    fn install(&self, back: Option<&str>) -> Option<String> {
        {
            let mut s = hold(&self.now);
            if self.stop.load(SeqCst) {
                return None;
            }
            s.state = "installing";
            s.why = None;
        }
        // it reads the whole backup before it stops us
        let end = Instant::now() + Duration::from_secs(if back.is_some() { 1800 } else { 600 });
        let mut s = ask(&back.map_or_else(|| "install".into(), |b| format!("restore {b}")));
        while Instant::now() < end
            && s.as_ref()
                .is_some_and(|s| s["state"] == "installing" || s["state"] == "restoring")
        {
            crate::rest(0.5); // it stops us long before
            s = ask("status");
        }
        Some(why_of(&s.unwrap_or_default(), "the update helper did not finish"))
    }
}

/// Goes back to a backup.
pub fn restore(app: &Arc<App>, name: &str) -> Res<()> {
    IT.begin(app, Some(name.into()))
}

pub fn stop_going_back() {
    if going_back().is_some() {
        IT.cancel();
    }
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let (method, what) = asked.split_once(" /api/updates").filter(|_| !private)?;
    let (desk, ctx) = (&r.desk, r.desk.ctx());
    Some(match (method, what) {
        ("GET", "") => Ok(IT.show(ctx).into()),
        ("GET", "/changes") => Ok(IT.changes(ctx).into()),
        ("POST", "/check") => {
            IT.look(desk);
            Ok(IT.show(ctx).into())
        }
        // no private address and no tool: only an admin at the page may replace the app
        ("POST", "/install") => desk
            .need("admin")
            .and_then(|()| IT.begin(&desk.app, None))
            .map(|()| IT.show(ctx).into()),
        ("POST", "/cancel") => {
            IT.cancel();
            Ok(IT.show(ctx).into())
        }
        _ => return None,
    })
}

pub fn start(app: &Arc<App>) {
    let last = helper("status").unwrap_or_default()["last"].take();
    if last["ok"] == false && now() - last["at"].as_f64().unwrap_or(0.0) < 900.0 {
        journal::line("updates.undone", &json!({})); // it just put us back
    }
    if some(&here(&app.ctx), "revision").is_none() {
        return;
    }
    let app = app.clone();
    thread::spawn(move || {
        crate::rest(20.0); // the app's own start comes first
        loop {
            match app.own_desk() {
                Ok(desk) => IT.look(&desk),
                Err(e) => eprintln!("looking for a newer version: {}", Fail::words(&e)),
            }
            crate::rest(EVERY);
        }
    });
}

pub fn tool(c: &Call, name: &str) -> Option<Res<Out>> {
    if name != "app_version" {
        return None;
    }
    let ctx = c.desk.ctx();
    let s = IT.show(ctx);
    let mut out = json!({});
    for k in ["here", "new", "changes", "checked", "problem", "state"] {
        out[k] = s[k].clone();
    }
    out["brings"] = IT.changes(ctx)["coming"].take();
    out["to_update"] = format!(
        "An admin presses Update at {}. There is no tool for it.",
        c.page("/settings/system")
    )
    .into();
    Some(Ok(out.into()))
}
