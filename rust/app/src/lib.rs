//! The app behind the web server. Every address the screens ask is one line in a module of `features`, and so is every tool of an outside
//! agent. What they do is in the other parts, which `studio3d_chat::call` knows by name; this says who may do it and in what words. How it
//! all fits: docs/APP.md.

pub mod agents;
mod auth;
mod changelog;
mod features;
pub mod local;
pub mod log;
mod prepared;
#[doc(hidden)]
pub mod probe;
pub mod serve;
mod work;

pub use agents::stdio;
pub use features::spools::{sync, use_file};
pub use features::start as features_start;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use studio3d_chat::line::{Turn, WORK};
use studio3d_designs::Me;
use studio3d_find::Place;
use studio3d_printers::saved::Printers;
use studio3d_spools::{
    Ctx, Fail, Res, journal,
    py::{Obj, or_text, truthy},
};

/// The first account's folder is the app's own.
pub const MAIN: &str = "main";
/// A call of the web server itself that touches nobody's things.
const NOBODY: &str = "nobody";
/// What a person may be allowed, and what they hear when they are not.
const RIGHTS: [(&str, &str); 8] = [
    ("admin", "only an admin can do that"),
    ("prints", "an admin hasn't given you the printers yet"),
    ("filament", "an admin hasn't let you change filament yet"),
    ("settings", "an admin hasn't let you change saved print settings yet"),
    ("share", "an admin hasn't let you share with others yet"),
    ("agents", "an admin hasn't let you connect agents yet"),
    ("chat", "an admin hasn't given you the chat yet"),
    ("credits", "an admin hasn't let you spend Meshy credits yet"),
];
/// The largest file someone can send.
const MAX_BODY: usize = 200 << 20;

type Rights = BTreeSet<&'static str>;

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> f64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0.0, |d| d.as_secs_f64())
}

/// Letters nobody can guess.
fn secret(bytes: usize) -> Vec<u8> {
    let mut b = vec![0; bytes];
    let filled = fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b));
    if filled.is_err() {
        // no such file on this system: these come from the system's own generator too
        for (to, from) in b
            .iter_mut()
            .zip(std::iter::repeat_with(|| uuid::Uuid::new_v4().into_bytes()).flatten())
        {
            *to = from;
        }
    }
    b
}

fn token(bytes: usize) -> String {
    URL_SAFE_NO_PAD.encode(secret(bytes))
}

fn hex(bytes: usize) -> String {
    studio3d_chat::work::hex(&secret(bytes))
}

fn json_file(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn gone<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::NoFile(why.into()))
}

fn runtime<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

/// What must be there, as the person hears it when it isn't.
fn need<'a>(d: &'a Value, k: &str) -> Res<&'a Value> {
    d.get(k).ok_or_else(|| Fail::Value(format!("missing '{k}'")))
}

/// One that has words in it.
fn some<'a>(d: &'a Value, k: &str) -> Option<&'a str> {
    d[k].as_str().filter(|s| !s.is_empty())
}

fn each(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn file_name(p: impl AsRef<Path>) -> String {
    let p = p.as_ref();
    p.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// The ending of a file's name, with its dot, in small letters.
fn ending(name: &str) -> String {
    let name = name.rsplit('/').next().unwrap_or_default();
    match name.trim_start_matches('.').rfind('.') {
        Some(_) => name[name.rfind('.').unwrap_or(0)..].to_lowercase(),
        None => String::new(),
    }
}

fn stem(name: &str) -> &str {
    &name[..name.len() - ending(name).len().min(name.len())]
}

/// What ends the name in the header of a download: plain letters only.
fn plain_file(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn percent(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// What this kind of file is sent as.
fn kind_of(name: &str) -> &'static str {
    match ending(name).as_str() {
        ".stl" => "model/stl",
        ".glb" => "model/gltf-binary",
        ".3mf" => "model/3mf",
        ".step" | ".stp" => "model/step",
        ".obj" => "model/obj",
        ".zip" => "application/zip",
        ".png" => "image/png",
        ".jpg" | ".jpeg" => "image/jpeg",
        ".webp" => "image/webp",
        ".gif" => "image/gif",
        ".svg" => "image/svg+xml",
        ".json" => "application/json",
        ".py" => "text/x-python",
        ".txt" => "text/plain",
        _ => "application/octet-stream",
    }
}

// ---- the app and its people

/// What the program keeps while it runs.
pub struct App {
    pub ctx: Ctx,
    pub out: PathBuf,
    pub downloads: Option<PathBuf>,
    /// what the web server shows with every call
    pub secret: String,
    /// what a terminal on this computer shows to use the tools
    terminal: String,
    /// the newest known rights of each person, also for work they started earlier
    people: Mutex<HashMap<String, Known>>,
    agents: agents::Agents,
}

#[derive(Clone, Default)]
struct Known {
    may: Rights,
    user: String,
    name: String,
}

/// One person's folder, and what they may do.
#[derive(Clone)]
pub struct Desk {
    app: Arc<App>,
    home: String,
    out: PathBuf,
    uploads: PathBuf,
}

fn rights(said: &str) -> Rights {
    let said: BTreeSet<&str> = said.split(',').map(str::trim).collect();
    RIGHTS.iter().map(|(r, _)| *r).filter(|r| said.contains(r)).collect()
}

fn is_home(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl App {
    pub fn new(ctx: Ctx, out: &Path, downloads: Option<PathBuf>, secret: Option<String>) -> Res<Arc<Self>> {
        let app = Arc::new(Self {
            agents: agents::Agents::new(&ctx)?,
            out: std::path::absolute(out)?,
            downloads,
            secret: secret.unwrap_or_else(|| token(32)),
            terminal: token(32),
            people: Mutex::default(),
            ctx,
        });
        fs::create_dir_all(app.out.join("_uploads"))?;
        Ok(app)
    }

    fn folder(&self, home: &str) -> Res<PathBuf> {
        match home {
            MAIN => Ok(self.out.clone()),
            id if is_home(id) => Ok(self.out.join("_people").join(id)),
            _ => Err(Fail::Denied("not allowed".into())),
        }
    }

    /// The desk for a call.
    fn desk(self: &Arc<Self>, home: &str, may: &str, user: &str, name: &str) -> Res<Desk> {
        let (out, uploads) = if home == NOBODY {
            ("/nowhere".into(), "/nowhere".into())
        } else {
            let out = self.folder(home)?;
            let uploads = out.join("_uploads");
            fs::create_dir_all(&uploads)?;
            let mut all = hold(&self.people);
            let known = all.entry(home.into()).or_default();
            known.may = rights(may);
            for (new, old) in [(user, &mut known.user), (name, &mut known.name)] {
                if !new.is_empty() {
                    *old = new.into();
                }
            }
            (out, uploads)
        };
        Ok(Desk {
            app: self.clone(),
            home: home.into(),
            out,
            uploads,
        })
    }

    /// The first account's, with every right, for work of the app itself and for an agent on this computer.
    pub fn own_desk(self: &Arc<Self>) -> Res<Desk> {
        let all: Vec<&str> = RIGHTS.iter().map(|(r, _)| *r).collect();
        self.desk(MAIN, &all.join(","), "", "")
    }

    /// Deletes everything a person made. The first account's folder is the app's own, so never that one.
    fn forget(&self, home: &str) -> Res<()> {
        let d = self.folder(home)?;
        if d == self.out {
            return Err(Fail::Value(
                "the first account's things can't be deleted this way".into(),
            ));
        }
        fs::remove_dir_all(d).ok();
        hold(&self.people).remove(home);
        Ok(())
    }

    fn ask(&self, name: &str, args: Value) -> Res {
        let a = if let Value::Object(a) = args { a } else { Obj::new() };
        studio3d_chat::call(&self.ctx, name, &a)
    }

    fn printers(&self) -> Arc<Printers> {
        Printers::of(&self.ctx)
    }
}

impl Desk {
    fn known(&self) -> Known {
        hold(&self.app.people).get(&self.home).cloned().unwrap_or_default()
    }

    fn may(&self, right: &str) -> bool {
        self.known().may.contains(right)
    }

    fn rights(&self) -> Vec<&'static str> {
        self.known().may.into_iter().collect()
    }

    fn need(&self, right: &str) -> Res<()> {
        if self.may(right) {
            return Ok(());
        }
        let why = RIGHTS
            .iter()
            .find(|(r, _)| *r == right)
            .map_or("not allowed", |(_, w)| w);
        Err(Fail::Denied(why.into()))
    }

    /// Who asks, for the parts that keep things by person. Null: the first account.
    fn who(&self) -> Value {
        let k = self.known();
        match (k.user.is_empty(), self.home.as_str()) {
            (false, _) => json!([k.user, k.name]),
            (true, MAIN) => Value::Null,
            _ => json!([NOBODY, ""]),
        }
    }

    fn me(&self) -> Res<Me> {
        match self.who() {
            Value::Null => studio3d_designs::first(&self.app.ctx),
            who => Ok(Me {
                id: or_text(&who[0]),
                name: or_text(&who[1]),
            }),
        }
    }

    /// Makes this thread work for this person: their library is ready, and the activity log knows whose work it is.
    fn enter(&self) -> Res<()> {
        journal::work_for((self.home != NOBODY).then(|| self.home.clone()));
        let k = self.known();
        if self.home != NOBODY && !k.user.is_empty() {
            self.app.ask(
                "carry.arrive",
                json!({"user": k.user, "name": k.name, "home": self.home, "out": self.out}),
            )?;
        }
        Ok(())
    }

    /// Any part of the app, by its name, for this person.
    fn ask(&self, name: &str, mut args: Value) -> Res {
        if !args.is_object() {
            args = json!({});
        }
        args["me"] = self.who();
        self.app.ask(name, args)
    }

    fn ctx(&self) -> &Ctx {
        &self.app.ctx
    }

    fn turn(&self) -> Turn {
        Turn::of(WORK)
    }

    fn job_dir(&self, job: &str) -> Res<PathBuf> {
        let mut b = job.bytes();
        let small = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        if !b.next().is_some_and(small) || !b.all(|b| small(b) || b == b'_' || b == b'-') {
            return Err(Fail::Value("unknown job".into()));
        }
        let d = self.out.join(job);
        if d.is_dir() { Ok(d) } else { gone("unknown job") }
    }

    fn plan(&self, job: &str) -> Res<Value> {
        json_file(&self.job_dir(job)?.join("plan.json")).map_or_else(|| gone("that print is gone"), Ok)
    }

    /// The only way a name sent by a browser becomes a path.
    fn upload_path(&self, name: &str) -> Res<PathBuf> {
        let name = file_name(name);
        let name = name.trim_start_matches('.');
        let p = self.uploads.join(name);
        if !name.is_empty() && !name.contains('\0') && p.is_file() {
            Ok(p)
        } else {
            gone("upload that file again")
        }
    }

    /// The computer's own Downloads belong to its owner.
    fn downloads(&self) -> Option<PathBuf> {
        if self.home == MAIN {
            return self.app.downloads.clone();
        }
        Some(self.out.join("_downloads")) // never made
    }

    fn place(&self) -> Place {
        Place::new(&self.out, self.downloads())
    }

    fn prints(&self) -> studio3d_prints::Desk {
        studio3d_prints::Desk {
            out: self.out.clone(),
            data: self.app.ctx.data.clone(),
            main: self.home == MAIN,
        }
    }

    fn maker(&self) -> PathBuf {
        self.out.join("_maker")
    }

    /// The engine that draws fins, and what it calls our settings.
    fn fins(&self) -> (PathBuf, PathBuf) {
        let data = &self.app.ctx.data;
        (
            data.join("easy/vendor/support-fins.mjs"),
            data.join("data/fin_settings.json"),
        )
    }

    /// How the chat's parts are told whose model they work on.
    fn chat(&self, chat: &str) -> Value {
        let (script, names) = self.fins();
        let fins = json!({"node": serve::program("node"), "script": script, "names": names});
        json!({"root": self.maker(), "chat": chat, "out": self.out, "me": self.who(), "home": self.home, "fins": fins})
    }

    fn work(&self) -> Res<studio3d_chat::work::Work> {
        let desk = studio3d_chat::work::Desk::new(&self.app.ctx, &self.chat("app"))?;
        studio3d_chat::work::Work::with(&desk)
    }

    /// Gets a model ready. Whoever calls has the app's turn.
    fn prepare(&self, a: Value) -> Res {
        self.work()?.job_now("pipeline.prepare", a)
    }

    /// Keeps a file that is sliced already, to be printed as it is.
    fn keep_sliced(&self, a: Value) -> Res {
        self.work()?.job_now("pipeline.sliced", a)
    }

    fn prepare_plate(&self, a: Value) -> Res {
        self.work()?.job_now("pipeline.prepare_plate", a)
    }
}

// ---- a call and its answer

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    /// file name, forwarded host and the like, by their small names
    pub heads: HashMap<String, String>,
    pub body: Vec<u8>,
    pub desk: Desk,
}

impl Request {
    fn json(&self) -> Res {
        if self.body.is_empty() {
            return Ok(json!({}));
        }
        let d: Value = serde_json::from_slice(&self.body).map_err(|_| Fail::Value("bad request".into()))?;
        if d.is_object() {
            Ok(d)
        } else {
            Err(Fail::Value("bad request".into()))
        }
    }

    fn q(&self, k: &str) -> &str {
        self.query.get(k).map_or("", String::as_str)
    }

    fn head(&self, k: &str) -> &str {
        self.heads.get(k).map_or("", String::as_str)
    }

    /// The name of the file in the body, without folders.
    fn file(&self) -> String {
        file_name(percent(self.head("x-file-name")))
    }
}

/// Pieces of an answer, until there are none.
pub type Parts = Box<dyn FnMut() -> Option<Vec<u8>> + Send>;

pub enum Reply {
    Json(Value),
    /// another answer than "fine"
    Said(u16, Value),
    Bytes(Vec<u8>, Heads),
    File(PathBuf, Heads),
    Stream(Parts, Heads),
}

/// What goes with a file.
#[derive(Default, Clone)]
pub struct Heads {
    kind: Cow<'static, str>,
    save_as: Option<String>,
    cache: Option<&'static str>,
    size: Option<u64>,
}

/// A picture that never changes at this address is asked for once a day.
const A_DAY: &str = "private, max-age=86400";

impl Heads {
    fn of(kind: impl Into<Cow<'static, str>>) -> Self {
        Self {
            kind: kind.into(),
            ..Self::default()
        }
    }

    fn save(mut self, name: impl Into<String>) -> Self {
        self.save_as = Some(name.into());
        self
    }

    fn cache(mut self, how: &'static str) -> Self {
        self.cache = Some(how);
        self
    }
}

impl From<Value> for Reply {
    fn from(v: Value) -> Self {
        Self::Json(v)
    }
}

fn not_found() -> Reply {
    Reply::Said(404, json!({"error": "not found"}))
}

type Said = Option<Res<Reply>>;

/// Runs what someone asked for, and turns what went wrong into words.
pub fn answer(r: &Request, private: bool) -> Reply {
    let Some((feature, said)) = features::route(r, private) else {
        return not_found();
    };
    said.unwrap_or_else(|e| failed(&e, "server.request", feature))
}

fn failed(e: &Fail, code: &str, feature: &str) -> Reply {
    match e {
        Fail::Missing(what) => Reply::Said(400, json!({"error": format!("missing '{}'", what.trim_matches('\''))})),
        Fail::Broken(why) => {
            eprintln!("{feature}: {why}");
            journal::line(code, &json!({"feature": feature, "error": "broken"}));
            Reply::Said(500, json!({"error": "Something went wrong."}))
        }
        e => Reply::Said(400, json!({"error": e.words()})),
    }
}

/// Whether it is switched on, where leaving it out means `usual`.
fn yes(d: &Value, k: &str, usual: bool) -> bool {
    d.get(k).map_or(usual, truthy)
}

fn rest(seconds: f64) {
    std::thread::sleep(Duration::from_secs_f64(seconds));
}
