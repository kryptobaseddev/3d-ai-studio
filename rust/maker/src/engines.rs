//! Sculta and Blender with no window: fetched and set up by the app, and run one short job at a time, each as a program of its own.
//! Twin of harness/studio3d/maker/engines/__init__.py. What runs inside them (`sculta_job.mjs`, `blender_job.py`, and `allowed.py`,
//! which says what a Blender script may do) is there too.

use crate::web;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha512};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    thread,
};
use studio3d_ready::program::{self, tail};
use studio3d_spools::{Ctx, Fail, Res, journal, no};

const SCULTA: &str = "0.6.0";
const SCULTA_URL: &str = "https://registry.npmjs.org/sculta-3d/-/sculta-3d-0.6.0.tgz";
const SCULTA_SHA: &str = "PJIgDyjYaMhuuAn9WW5cUXvZ83RAOTLLk0c9W88zGkMyB+ipQj9sEEqhN/FPD2b3C9EBwFRl1BRCloy11ES+yw==";
/// Blender while it unpacks
const ROOM: u64 = 3_000_000_000;
/// what a program we start may know of ours
const ENV: [&str; 15] = [
    "PATH",
    "HOME",
    "LANG",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "USERPROFILE",
    "LOCALAPPDATA",
    "APPDATA",
];

/// One job at a time: Blender takes a core and 300 MB or more.
static SCULTA_BUSY: Mutex<()> = Mutex::new(());
static BLENDER_BUSY: Mutex<()> = Mutex::new(());
static SETUP: Mutex<(State, String)> = Mutex::new((State::Idle, String::new()));
static NEWS: Condvar = Condvar::new();

#[derive(Clone, Copy, PartialEq)]
enum State {
    Idle,
    Working,
    Done,
    Failed,
}

impl State {
    fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Failed => "failed",
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn stop<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

/// Which Blender this computer can have.
struct Kind {
    version: &'static str,
    python: &'static str,
    wants: &'static str,
}

fn kind() -> Option<Kind> {
    let arm = cfg!(target_arch = "aarch64");
    let old = || {
        let said = Command::new("sw_vers").arg("-productVersion").output();
        let said = said
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default();
        said.trim().split('.').next().and_then(|n| n.parse().ok()).unwrap_or(13) < 13
    };
    if cfg!(target_os = "macos") && (!arm || old()) {
        // the last line for Intel Macs and older macOS
        return Some(Kind {
            version: "4.5.18",
            python: "3.11",
            wants: "blender-4.5.txt",
        });
    }
    (!(cfg!(target_os = "linux") && arm)).then_some(Kind {
        version: "5.3.1",
        python: "3.13",
        wants: "blender-5.3.txt",
    })
}

fn home(ctx: &Ctx) -> PathBuf {
    env::var_os("STUDIO3D_ENGINES")
        .filter(|d| !d.is_empty())
        .map_or_else(|| ctx.config.join("engines"), PathBuf::from)
}

/// Where Blender and its Python are.
fn blender_dir(ctx: &Ctx) -> PathBuf {
    home(ctx).join(kind().map_or_else(|| "blender".into(), |k| format!("blender-{}", k.version)))
}

fn python(ctx: &Ctx) -> PathBuf {
    blender_dir(ctx).join("bin/python")
}

fn sculta_dir(ctx: &Ctx) -> PathBuf {
    home(ctx).join(format!("sculta-{SCULTA}"))
}

/// Our own files that go with them.
fn ours(ctx: &Ctx) -> PathBuf {
    ctx.data.join("maker/engines")
}

pub fn ready(ctx: &Ctx, engine: &str) -> bool {
    if engine == "blender" {
        home(ctx).join("blender.ok").is_file() && python(ctx).exists()
    } else {
        sculta_dir(ctx).join("lib/index.mjs").is_file()
    }
}

pub fn status(ctx: &Ctx) -> Value {
    let (state, mut text) = lock(&SETUP).clone();
    if state == State::Working && text.starts_with("Downloading") {
        text += &format!(", {} MB so far", size(&home(ctx).join(".new")) as u64 / 1_000_000);
    }
    let k = kind();
    json!({"ready": ready(ctx, "blender"), "possible": k.is_some(), "version": k.map(|k| k.version), "state": state.word(), "text": text})
}

fn size(dir: &Path) -> f64 {
    let each = fs::read_dir(dir).into_iter().flatten().flatten();
    each.map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => size(&e.path()),
        Ok(m) => m.len() as f64 / m.nlink().max(1) as f64,
        Err(_) => 0.0,
    })
    .sum()
}

// ---- fetching them

/// The installer, which comes with the app.
pub(crate) fn uv(ctx: &Ctx) -> Option<PathBuf> {
    let beside = ctx.python.as_ref().and_then(|p| Some(p.parent()?.join("uv")));
    let own = env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin/uv"));
    [ctx.data.join("../../.venv/bin/uv")]
        .into_iter()
        .chain(beside)
        .chain(find("uv"))
        .chain(own)
        .chain([PathBuf::from("/opt/homebrew/bin/uv")])
        .find(|p| p.is_file())
}

/// A program by its name, as a terminal would find it.
pub fn find(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// A program that gets nothing of ours but what it needs.
pub(crate) fn clean(cmd: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(cmd);
    c.env_clear()
        .envs(env::vars_os().filter(|(k, _)| k.to_str().is_some_and(|k| ENV.contains(&k.to_uppercase().as_str()))));
    c
}

fn say(text: impl Into<String>, state: State) {
    *lock(&SETUP) = (state, text.into());
    NEWS.notify_all();
}

/// Start fetching Blender, unless it is here or on its way. Only after a person said yes.
pub fn set_up(ctx: &Ctx, wait: bool) -> Value {
    let mut now = lock(&SETUP);
    if now.0 != State::Working && !ready(ctx, "blender") {
        *now = (State::Working, "Checking this computer".into());
        let ctx = ctx.clone();
        thread::spawn(move || {
            let got = std::panic::catch_unwind(|| fetch_blender(&ctx));
            fs::remove_dir_all(home(&ctx).join(".new")).ok();
            match got {
                Ok(Ok(version)) => say(format!("Blender {version} is ready"), State::Done),
                Ok(Err(e)) => say(e.words().chars().take(400).collect::<String>(), State::Failed),
                Err(_) => say("Blender couldn't be set up", State::Failed),
            }
        });
    }
    if wait {
        now = NEWS
            .wait_while(now, |s| s.0 == State::Working)
            .unwrap_or_else(PoisonError::into_inner);
    }
    drop(now);
    status(ctx)
}

fn fetch_blender(ctx: &Ctx) -> Res<&'static str> {
    let Some(kind) = kind() else {
        return stop("There is no Blender for this kind of computer. Sculta works here instead");
    };
    let Some(tool) = uv(ctx) else {
        return stop("The installer that comes with the app is missing. Update the app and try again");
    };
    let (home, place) = (home(ctx), blender_dir(ctx));
    let new = home.join(".new");
    fs::create_dir_all(&home)?;
    fs::remove_dir_all(&new).ok();
    let disk = rustix::fs::statvfs(&home).map_err(std::io::Error::from)?;
    if disk.f_bavail * disk.f_frsize < ROOM {
        return stop(format!(
            "Blender needs {} GB free on this computer while it is set up",
            ROOM / 1_000_000_000
        ));
    }
    fs::remove_dir_all(&place).ok();
    say("Downloading Blender", State::Working);
    let list = ours(ctx).join(kind.wants);
    let run = |set: &dyn Fn(&mut Command)| {
        let mut c = clean(&tool);
        // everything it fetches stays in one folder, and nothing of the person's own Python setup is read
        c.env("UV_CACHE_DIR", new.join("cache"))
            .env("UV_PYTHON_INSTALL_DIR", home.join("python"))
            .envs([
                ("UV_PYTHON_PREFERENCE", "only-managed"),
                ("UV_NO_CONFIG", "1"),
                ("UV_NO_PROGRESS", "1"),
                ("UV_HTTP_TIMEOUT", "120"),
            ]);
        set(&mut c);
        let Some(r) = program::ask(&mut c, None, 3600.0)? else {
            return stop("The download took too long. Try again");
        };
        if r.code != 0 {
            let said = String::from_utf8_lossy(&r.err);
            eprintln!("{}", tail(&said, 3000));
            let e = Fail::Runtime(why(&said));
            journal::line(
                "models.blender",
                &serde_json::json!({"exit": r.code, "error": journal::kind(&e)}),
            );
            return Err(e);
        }
        Ok(())
    };
    run(&|c| {
        c.args(["venv", "--python", kind.python]).arg(&place);
    })?;
    run(&|c| {
        c.args(["pip", "install", "--python"]).arg(python(ctx));
        c.args(["--require-hashes", "--only-binary", ":all:", "-r"]).arg(&list);
    })?;
    say("Trying it out", State::Working);
    let job = Job {
        script: "bpy.ops.mesh.primitive_cube_add(size=10)",
        params: &json!({}),
        start: None,
        seconds: 180.0,
        guide: None,
    };
    if blender(ctx, &job, &Folder::new()?.0)?["files"]
        .as_array()
        .is_none_or(Vec::is_empty)
    {
        return stop("Blender was downloaded but made nothing");
    }
    fs::write(home.join("blender.ok"), kind.version)?;
    Ok(kind.version)
}

fn why(said: &str) -> String {
    let low = said.to_lowercase();
    if low.contains("no space") {
        return "This computer ran out of space".into();
    }
    if low.contains("hash") && low.contains("mismatch") {
        return "The download was not the file it should be, so it was thrown away".into();
    }
    if ["dns", "connect", "timed out", "network", "failed to fetch"]
        .iter()
        .any(|w| low.contains(w))
    {
        return "Couldn't download Blender. Check the internet connection and try again".into();
    }
    let last: String = said
        .trim()
        .lines()
        .last()
        .unwrap_or("no reason given")
        .chars()
        .take(200)
        .collect();
    format!("Blender couldn't be set up: {last}")
}

pub fn remove(ctx: &Ctx) -> Res {
    let _one = lock(&BLENDER_BUSY);
    if lock(&SETUP).0 == State::Working {
        return no("Blender is still being set up");
    }
    match fs::remove_file(home(ctx).join("blender.ok")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    fs::remove_dir_all(blender_dir(ctx)).ok();
    fs::remove_dir_all(home(ctx).join("python")).ok();
    say("", State::Idle);
    Ok(status(ctx))
}

fn fetch_sculta(ctx: &Ctx) -> Res<()> {
    if ready(ctx, "sculta") {
        return Ok(());
    }
    let away = || Fail::Runtime("Sculta couldn't be downloaded. Check the internet connection".into());
    let mut r = web::open(SCULTA_URL).map_err(|_| away())?;
    if !r.status().is_success() {
        return Err(away());
    }
    let mut body = vec![];
    r.body_mut()
        .as_reader()
        .take(20_000_000)
        .read_to_end(&mut body)
        .map_err(|_| away())?;
    unpack(&home(ctx), &sculta_dir(ctx), &body)
}

fn unpack(home: &Path, place: &Path, body: &[u8]) -> Res<()> {
    if STANDARD.encode(Sha512::digest(body)) != SCULTA_SHA {
        return stop("The Sculta download was not the file it should be, so it was thrown away");
    }
    fs::create_dir_all(home)?;
    let tmp = Folder::within(home)?;
    let mut all = tar::Archive::new(flate2::read::GzDecoder::new(body));
    for part in all.entries()? {
        let mut part = part?;
        let name = part.path()?.into_owned();
        let name = name.strip_prefix("package").unwrap_or(&name);
        let plain = name.components().all(|c| matches!(c, Component::Normal(_)));
        let wanted = ["LICENSE", "package.json"].iter().any(|w| name == Path::new(w))
            || name.starts_with("lib")
            || name.starts_with("wasm");
        if part.header().entry_type().is_file() && plain && wanted {
            let to = tmp.0.join(name);
            fs::create_dir_all(to.parent().unwrap_or(&tmp.0))?;
            std::io::copy(&mut part, &mut fs::File::create(to)?)?;
        }
    }
    fs::remove_dir_all(place).ok();
    Ok(fs::rename(&tmp.0, place)?)
}

// ---- running a script

/// A folder that is gone when we are done with it.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Res<Self> {
        Self::within(&env::temp_dir())
    }

    fn within(dir: &Path) -> Res<Self> {
        let d = dir.join(format!("studio3d_{}", uuid::Uuid::new_v4().simple()));
        fs::DirBuilder::new().mode(0o700).create(&d)?;
        Ok(Self(d))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

pub struct Job<'a> {
    pub script: &'a str,
    pub params: &'a Value,
    /// An STL: `current` in Blender, load("current.stl") in Sculta.
    pub start: Option<&'a Path>,
    pub seconds: f64,
    /// a topic of Sculta's own reference, instead of a script
    guide: Option<&'a str>,
}

impl<'a> Job<'a> {
    pub fn new(script: &'a str, params: &'a Value, start: Option<&'a Path>, seconds: f64) -> Self {
        Self {
            script,
            params,
            start,
            seconds,
            guide: None,
        }
    }
}

/// Runs it in the folder `into`: the names of the files it made there, and what it printed.
pub fn run(ctx: &Ctx, engine: &str, mut job: Job, into: &Path) -> Res {
    if !["sculta", "blender"].contains(&engine) {
        return no("choose sculta or blender");
    }
    if job.script.chars().count() > 200_000 {
        return no("that script is too long");
    }
    if engine == "blender" {
        if !ready(ctx, "blender") {
            return stop(format!(
                "Blender isn't set up here. {}",
                if kind().is_some() {
                    "The person can press Set up in Settings, and the app does the rest"
                } else {
                    "There is none for this kind of computer. Use Sculta"
                }
            ));
        }
        let _one = lock(&BLENDER_BUSY);
        return blender(ctx, &job, into);
    }
    let _one = lock(&SCULTA_BUSY);
    fetch_sculta(ctx)?;
    job.seconds = job.seconds.min(120.0);
    sculta(ctx, &job, into)
}

/// Sculta's own short reference for its language, or one of its topics.
pub fn guide(ctx: &Ctx, topic: &str) -> Res {
    let _one = lock(&SCULTA_BUSY);
    fetch_sculta(ctx)?;
    let mut job = Job::new("", &Value::Null, None, 30.0);
    let none = json!({});
    (job.params, job.guide) = (&none, Some(topic));
    Ok(sculta(ctx, &job, &Folder::new()?.0)?["said"].take())
}

fn sculta(ctx: &Ctx, job: &Job, into: &Path) -> Res {
    let Some(node) = find("node") else {
        return stop("Sculta needs Node.js, which the app itself runs on. Start the app from a computer that has it");
    };
    let (lib, dir, ours) = (
        sculta_dir(ctx).canonicalize()?,
        into.canonicalize()?,
        ours(ctx).canonicalize()?,
    );
    // its engine is WebAssembly, which can't touch the computer; Node itself may only read it and write the job's folder
    let mut c = clean(node);
    c.arg("--permission");
    for d in [&lib, &ours, &dir] {
        c.arg(format!("--allow-fs-read={}", d.display()));
    }
    c.arg(format!("--allow-fs-write={}", dir.display()));
    c.arg(ours.join("sculta_job.mjs")).arg(&lib).arg(&dir);
    go(c, job, &dir)
}

fn blender(ctx: &Ctx, job: &Job, into: &Path) -> Res {
    let dir = into.canonicalize()?;
    let mut c = clean(python(ctx));
    c.env("OMP_NUM_THREADS", "4")
        .arg("-I")
        .arg(ours(ctx).join("blender_job.py"))
        .arg(&dir);
    go(c, job, &dir)
}

fn go(mut cmd: Command, job: &Job, dir: &Path) -> Res {
    let mut given = json!({"script": job.script, "params": job.params, "start": job.start.is_some()});
    if let Some(topic) = job.guide {
        given["guide"] = topic.into();
    }
    fs::File::create(dir.join("job.json"))?.write_all(given.to_string().as_bytes())?;
    if let Some(start) = job.start {
        fs::copy(start, dir.join("current.stl"))?;
    }
    cmd.current_dir(dir).env("HOME", dir).env("TMPDIR", dir);
    let Some(r) = program::ask(&mut cmd, None, job.seconds)? else {
        return stop(format!(
            "the script was still going after {} seconds, so it was stopped. Use fewer faces or a bigger voxel size",
            job.seconds
        ));
    };
    let Some(out) = fs::read(dir.join("out.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        let raw = [r.out, r.err].concat();
        let raw = String::from_utf8_lossy(&raw);
        let lib = raw.lines().find(|x| x.contains("cannot open shared object"));
        return stop(format!(
            "it stopped without an answer. {}",
            lib.unwrap_or_else(|| tail(raw.trim(), 600))
        ));
    };
    let word = |k: &str| out[k].as_str().unwrap_or_default();
    if !word("refused").is_empty() {
        return no(word("refused"));
    }
    let said = word("said");
    if !word("error").is_empty() {
        let printed = if said.is_empty() {
            String::new()
        } else {
            format!("\nIt printed: {}", tail(said, 800))
        };
        return stop(format!("{}{printed}", tail(word("error"), 2500)));
    }
    let files = out["files"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let files: Vec<&str> = files.filter_map(|n| Path::new(n).file_name()?.to_str()).collect();
    Ok(json!({"files": files, "said": said.chars().take(20_000).collect::<String>()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_download_is_thrown_away() {
        let d = Folder::new().unwrap();
        let e = unpack(&d.0, &d.0.join("sculta"), b"not it").unwrap_err();
        assert!(e.words().contains("not the file"));
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 0);
    }
}
