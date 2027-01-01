//! One lasting list of what went wrong and what happened, for people and agents who look into a problem. docs/APP.md, "The activity log".
//!
//! An entry is a code and the few fields that code may carry, each a number, one of a few fixed words, or a short pattern. The table is
//! app/log.json, written from harness/studio3d/journal.py. There is no place for free text, so a key, a name, an address or an error's own
//! message can't end up here, whatever a caller passes.
//!
//! A note only checks and queues. One thread writes. Only the running app starts it (`begin`), never the command line or an agent's own
//! process.

use crate::{
    Request, Said,
    agents::{Call, Out},
    each, hold, json_file, now, secret,
};
use regex::Regex;
use rusqlite::{Connection, OptionalExtension, functions::FunctionFlags, named_params, params, types::ValueRef};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicI64, Ordering::SeqCst},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime},
};
use studio3d_printers::saved::Printers;
use studio3d_spools::{
    Ctx, Fail, Res, journal, keep, no,
    py::{Obj, at, or_text, repr},
};

const FILE: &str = "log.db";
const BROKEN: &str = "log.broken";
/// {printer's name: number}; the log itself has only the number
const NAMES: &str = "log-printers.json";
const DAYS: f64 = 30.0;
const MOST: i64 = 20 << 20;
/// Seconds within which the same thing again is one entry with a count.
const SAME: f64 = 24.0 * 3600.0;
/// What is written at once, and so the most a sudden end can lose.
const GATHER: Duration = Duration::from_secs(1);
/// Before a log that can't be written is tried again.
const AGAIN: Duration = Duration::from_secs(60);
const KINDS: [&str; 3] = ["error", "alert", "info"];
/// What the web server may call an error.
const NAMED: [&str; 10] = [
    "Error",
    "TypeError",
    "RangeError",
    "SyntaxError",
    "ReferenceError",
    "AbortError",
    "TimeoutError",
    "ZodError",
    "EngineAway",
    "APIError",
];

struct Code {
    kind: String,
    says: String,
    fields: Obj,
    whose: String,
    each: bool,
}

type Codes = BTreeMap<String, Code>;

/// Every code there is, and their parts in the table's order.
fn codes(ctx: &Ctx) -> &'static (Codes, Vec<String>) {
    static CODES: OnceLock<(Codes, Vec<String>)> = OnceLock::new();
    CODES.get_or_init(|| {
        let d = json_file(&ctx.data.join("app/log.json")).unwrap_or_default();
        let (mut all, mut parts) = (Codes::new(), vec![]);
        for (k, c) in d.as_object().into_iter().flatten() {
            let part = part_of(k).to_string();
            if !parts.contains(&part) {
                parts.push(part);
            }
            let one = Code {
                kind: or_text(&c["kind"]),
                says: or_text(&c["says"]),
                fields: c["fields"].as_object().cloned().unwrap_or_default(),
                whose: or_text(&c["whose"]),
                each: c["each"] == true,
            };
            all.insert(k.clone(), one);
        }
        (all, parts)
    })
}

fn part_of(code: &str) -> &str {
    code.split('.').next().unwrap_or(code)
}

fn whole(pattern: &str, s: &str) -> bool {
    Regex::new(&format!("^(?:{pattern})$")).is_ok_and(|r| r.is_match(s)) && !s.ends_with('\n')
}

/// What is kept of a field, or None for "leave it out".
fn kept(what: &Value, v: &Value) -> Option<Value> {
    if let (Some(least), Some(most)) = (what["least"].as_f64(), what["most"].as_f64()) {
        let v = v.as_f64().filter(|v| (least..=most).contains(v))?;
        return Some(json!(v.round_ties_even() as i64));
    }
    if what["yes"] == true {
        return v.as_bool().map(Value::from);
    }
    let s = v.as_str()?;
    let fine = if what["error"] == true {
        NAMED.contains(&s) || OURS.iter().any(|(_, n)| *n == s)
    } else if let Some(p) = what["like"].as_str() {
        whole(p, s)
    } else {
        each(&what["one"]).any(|w| w == s)
    };
    fine.then(|| s.into())
}

/// What the kinds of errors were always called here, so that one entry goes on counting.
const OURS: [(&str, &str); 7] = [
    ("value", "ValueError"),
    ("missing", "KeyError"),
    ("no file", "FileNotFoundError"),
    ("runtime", "RuntimeError"),
    ("denied", "PermissionError"),
    ("printer", "PrinterError"),
    ("broken", "OSError"),
];

fn class(kind: &str) -> &'static str {
    OURS.iter().find(|(k, _)| *k == kind).map_or("OSError", |(_, n)| n)
}

struct Entry {
    at: f64,
    code: String,
    home: Option<String>,
    /// its name, only until the writer has turned it into a number
    printer: Option<String>,
    fields: String,
}

enum Msg {
    Entry(Entry),
    Flush(SyncSender<()>),
    End,
}

struct Log {
    ctx: Ctx,
    here: Here,
    to: SyncSender<Msg>,
    lost: AtomicI64,
    /// people who were removed: nothing is written for them any more
    gone: Mutex<HashSet<String>>,
    /// those of them whose entries are still to be deleted
    leaving: Mutex<HashSet<String>>,
    writer: Mutex<Option<JoinHandle<()>>>,
}

static LOG: OnceLock<Arc<Log>> = OnceLock::new();

/// Writes this down soon. Never fails, waits or touches the disk, so it is safe anywhere, also in the middle of a print.
fn put(log: &Log, code: &str, printer: &str, facts: &Obj, home: Option<String>) {
    let Some(c) = codes(&log.ctx).0.get(code) else {
        log.lost.fetch_add(1, SeqCst);
        return;
    };
    let mut fields: BTreeMap<&str, Value> = BTreeMap::new();
    for (k, v) in facts {
        if let Some((k, v)) = c.fields.get(k).and_then(|what| Some((k, kept(what, v)?))) {
            fields.insert(k, v);
        }
    }
    let entry = Entry {
        at: now(),
        code: code.into(),
        home: home.filter(|h| c.whose == "person" && (h == crate::MAIN || crate::is_home(h))),
        printer: (c.whose == "printer").then(|| printer.into()),
        fields: studio3d_chat::work::dumps(&json!(fields)),
    };
    if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) = log.to.try_send(Msg::Entry(entry)) {
        log.lost.fetch_add(1, SeqCst);
    }
}

fn sink((code, printer, why, facts): journal::Line, home: Option<String>) {
    let Some(log) = LOG.get() else { return };
    let mut facts = serde_json::from_str::<Obj>(&facts).unwrap_or_default();
    let named = at(&facts, "error").as_str().map(String::from);
    if let Some(kind) = Some(why.to_string()).filter(|w| !w.is_empty()).or(named) {
        facts.insert("error".into(), class(&kind).into());
    }
    put(log, &code, &printer, &facts, home);
}

/// The app starts writing. The start is the first line.
pub fn begin(ctx: &Ctx) {
    let (to, from) = mpsc::sync_channel(2000);
    let log = Arc::new(Log {
        ctx: ctx.clone(),
        here: here(ctx),
        to,
        lost: AtomicI64::new(0),
        gone: Mutex::default(),
        leaving: Mutex::default(),
        writer: Mutex::default(),
    });
    if LOG.set(log.clone()).is_err() {
        return;
    }
    let (mine, at) = (log.clone(), now());
    *hold(&log.writer) = Some(thread::spawn(move || Writer::new(mine).run(&from, at)));
    journal::sink(sink);
    let (done, _) = mpsc::sync_channel(1);
    log.to.try_send(Msg::Flush(done)).ok(); // so the start is written now, and not with the first thing that happens
}

/// Writes what is left. Called when the app is stopped.
pub fn close() {
    let Some(log) = LOG.get() else { return };
    let writer = hold(&log.writer).take();
    let end = Instant::now() + Duration::from_secs(3);
    while let Err(TrySendError::Full(_)) = log.to.try_send(Msg::End) {
        if Instant::now() > end {
            return;
        }
        crate::rest(0.05);
    }
    while writer.as_ref().is_some_and(|w| !w.is_finished()) && Instant::now() < end {
        crate::rest(0.02);
    }
}

fn flush() {
    let Some(log) = LOG.get() else { return };
    let (done, over) = mpsc::sync_channel(1);
    if log.to.try_send(Msg::Flush(done)).is_ok() {
        over.recv_timeout(Duration::from_secs(5)).ok();
    }
}

/// An account was removed. The writer deletes its entries, and tries again later when it can't now.
pub fn forget(who: &str) {
    let Some(log) = LOG.get() else { return };
    hold(&log.gone).insert(who.into());
    hold(&log.leaving).insert(who.into());
    flush();
}

/// A backup is made while the app runs. This tells a start from that copy that nothing crashed. It must never stop a backup.
pub fn copied(path: &Path) {
    if let Ok(db) = Connection::open(path) {
        db.execute("update mark set state = 'copy'", []).ok();
    }
}

pub fn is_log(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == FILE)
}

// ---- writing, in one thread

/// The version that runs: its number, and the start of its commit.
type Here = (Option<String>, Option<String>);

pub fn here(ctx: &Ctx) -> Here {
    let v = crate::features::updates::here(ctx);
    let commit: String = or_text(&v["revision"]).chars().take(7).collect();
    let number = Some(or_text(&v["version"])).filter(|n| crate::features::updates::is_version(n));
    (number, Some(commit).filter(|c| whole("[0-9a-f]{7}", c)))
}

struct Writer {
    log: Arc<Log>,
    db: Option<Connection>,
    tried: Option<Instant>,
    trimmed: Option<Instant>,
    /// the start is written once, as soon as the log can be opened
    began: bool,
}

fn past(t: Option<Instant>, time: Duration) -> bool {
    t.is_none_or(|t| t.elapsed() >= time)
}

impl Writer {
    fn new(log: Arc<Log>) -> Self {
        Self {
            log,
            db: None,
            tried: None,
            trimmed: None,
            began: false,
        }
    }

    fn run(mut self, from: &Receiver<Msg>, at: f64) {
        let mut going = true;
        while going {
            let first = if hold(&self.log.leaving).is_empty() {
                from.recv().ok()
            } else {
                match from.recv_timeout(AGAIN) {
                    Ok(m) => Some(m),
                    // nothing new, but someone's entries must still go
                    Err(RecvTimeoutError::Timeout) => {
                        self.batch(&[], at);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => None,
                }
            };
            let end = Instant::now() + GATHER;
            let (mut entries, mut waiting, mut next) = (vec![], None, first);
            loop {
                match next {
                    Some(Msg::Entry(e)) => entries.push(e),
                    Some(Msg::Flush(done)) => {
                        waiting = Some(done);
                        break;
                    }
                    Some(Msg::End) | None => {
                        going = false;
                        break;
                    }
                }
                let left = end.saturating_duration_since(Instant::now());
                if entries.len() >= 500 || left.is_zero() {
                    break;
                }
                match from.recv_timeout(left) {
                    Ok(m) => next = Some(m),
                    Err(_) => break,
                }
            }
            self.batch(&entries, at);
            if let Some(done) = waiting {
                done.try_send(()).ok();
            }
        }
    }

    fn batch(&mut self, entries: &[Entry], at: f64) {
        let missed = |log: &Log| log.lost.fetch_add(entries.len() as i64, SeqCst);
        if self.db.is_none() && past(self.tried, AGAIN) {
            self.tried = Some(Instant::now());
            self.db = open(&self.log.ctx).ok();
        }
        let Some(mut db) = self.db.take() else {
            missed(&self.log);
            return;
        };
        // a full disk, a damaged file, a folder that is gone: the app goes on without a log
        match self.write(&mut db, entries, at) {
            Ok(()) => self.db = Some(db),
            Err(_) => {
                missed(&self.log);
            }
        }
    }

    fn write(&mut self, db: &mut Connection, entries: &[Entry], at: f64) -> rusqlite::Result<()> {
        let log = self.log.clone();
        let (lost, leaving) = (log.lost.load(SeqCst), hold(&log.leaving).clone());
        let trim_now = past(self.trimmed, Duration::from_secs(3600));
        let t = db.transaction()?;
        if trim_now {
            trim(&log.ctx, &t)?;
        }
        if !self.began {
            // whatever happened before this, the start is the first line
            let first = entries.iter().map(|e| e.at).fold(at, f64::min);
            before(&log, &t, first - 0.001)?;
        }
        for e in entries {
            if e.home.as_ref().is_none_or(|h| !hold(&log.gone).contains(h)) {
                keep_one(&log, &t, e)?;
            }
        }
        for who in &leaving {
            t.execute("delete from log where home = ?", [who])?;
        }
        if lost > 0 {
            keep_one(
                &log,
                &t,
                &ours(now(), "log.skipped", json!({"number": lost.min(999_999)})),
            )?;
        }
        if size(&t)? > MOST {
            trim(&log.ctx, &t)?;
        }
        t.commit()?;
        if trim_now {
            self.trimmed = Some(Instant::now());
            db.query_row("pragma incremental_vacuum", [], |_| Ok(()))
                .optional()
                .ok();
        }
        if !leaving.is_empty() {
            fs::remove_file(log.ctx.config.join(BROKEN)).ok();
            hold(&log.leaving).retain(|w| !leaving.contains(w));
        }
        self.began = true;
        log.lost.fetch_sub(lost, SeqCst);
        Ok(())
    }
}

fn ours(at: f64, code: &str, fields: Value) -> Entry {
    Entry {
        at,
        code: code.into(),
        home: None,
        printer: None,
        fields: studio3d_chat::work::dumps(&fields),
    }
}

fn open(ctx: &Ctx) -> rusqlite::Result<Connection> {
    let path = ctx.config.join(FILE);
    match connect(&path) {
        // the file itself is damaged. Locked, full or not writable is something else: then it may be fine
        Err(e) if is_damaged(&e) => {
            let broken = ctx.config.join(BROKEN);
            fs::rename(&path, &broken).ok();
            touch(&broken); // it is kept as long as an entry, from now on
            for end in ["-wal", "-shm"] {
                fs::remove_file(ctx.config.join(format!("{FILE}{end}"))).ok();
            }
            connect(&path)
        }
        done => done,
    }
}

fn is_damaged(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(e.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase)) || matches!(e, rusqlite::Error::InvalidQuery)
}

fn touch(path: &Path) {
    if let Ok(f) = fs::File::options().append(true).open(path) {
        f.set_modified(SystemTime::now()).ok();
    }
}

fn connect(path: &Path) -> rusqlite::Result<Connection> {
    use std::os::unix::fs::OpenOptionsExt;
    // only this person may read it
    fs::File::options()
        .create(true)
        .append(true)
        .mode(keep::PRIVATE)
        .open(path)
        .ok();
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(10))?;
    db.execute_batch("pragma auto_vacuum = incremental; pragma journal_mode = wal; pragma synchronous = normal; pragma journal_size_limit = 1000000;")?;
    let fine: String = db.query_row("pragma quick_check", [], |r| r.get(0))?;
    if fine != "ok" {
        return Err(rusqlite::Error::InvalidQuery);
    }
    // the id is random: one that counts up would tell people how much there is that they may not see
    db.execute_batch(
        "create table if not exists log (id integer primary key, at real not null, last real not null, count integer not null default 1,
           code text not null, version text, revision text, home text, printer integer, model text, fields text not null);
         create index if not exists log_last on log (last); create index if not exists log_code on log (code, last);
         create table if not exists mark (one integer primary key check (one = 1), state text not null, version text, revision text);",
    )?;
    Ok(db)
}

/// How the app ended the last time, and if this is another version.
fn before(log: &Log, db: &Connection, at: f64) -> rusqlite::Result<()> {
    type Was = (String, Option<String>, Option<String>);
    let was: Option<Was> = db
        .query_row("select state, version, revision from mark", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    if let Some((state, version, revision)) = was {
        if state != "server.stopped" {
            let how = if state == "copy" {
                "backups.restored"
            } else {
                "server.cut_off"
            };
            keep_one(log, db, &ours(at - 0.002, how, json!({})))?;
        }
        if revision != log.here.1 {
            let before = version.map_or_else(|| json!({}), |v| json!({"before": v}));
            keep_one(log, db, &ours(at - 0.001, "updates.finished", before))?;
        }
    }
    keep_one(log, db, &ours(at, "server.started", json!({})))
}

fn keep_one(log: &Log, db: &Connection, e: &Entry) -> rusqlite::Result<()> {
    let (number, model) = match &e.printer {
        Some(name) => number_of(&log.ctx, db, name)?,
        None => (None, None),
    };
    let (version, revision) = &log.here;
    let every = codes(&log.ctx).0.get(&e.code).is_some_and(|c| c.each);
    let same: Option<i64> = if every {
        None
    } else {
        db.query_row(
            "select id from log where code = ? and last > ? and fields = ? and home is ? and printer is ? and revision is ? order by last desc limit 1",
            params![e.code, e.at - SAME, e.fields, e.home, number, revision],
            |r| r.get(0),
        )
        .optional()?
    };
    if let Some(id) = same {
        db.execute(
            "update log set count = count + 1, last = max(last, ?) where id = ?",
            params![e.at, id],
        )?;
    } else {
        let id = secret(8).iter().fold(0_u64, |n, b| n << 8 | u64::from(*b)) >> 11;
        db.execute(
            "insert into log (id, at, last, code, version, revision, home, printer, model, fields) values (?,?,?,?,?,?,?,?,?,?)",
            params![id as i64, e.at, e.at, e.code, version, revision, e.home, number, model, e.fields],
        )?;
    }
    if ["server.started", "server.stopped"].contains(&e.code.as_str()) {
        // apart from the entries: their times can't be trusted when the clock was wrong
        db.execute(
            "insert or replace into mark values (1, ?, ?, ?)",
            params![e.code, version, revision],
        )?;
    }
    Ok(())
}

fn names(ctx: &Ctx) -> BTreeMap<String, i64> {
    let d = json_file(&ctx.config.join(NAMES)).unwrap_or_default();
    let all = d.as_object().into_iter().flatten();
    all.filter_map(|(k, v)| Some((k.clone(), v.as_i64()?))).collect()
}

/// The saved printers, each with its model if it is one we know.
fn models(ctx: &Ctx) -> BTreeMap<String, Option<String>> {
    let known = studio3d_settings::choices(ctx, "printers").unwrap_or_default();
    let model = |p: &Value| {
        let m = p["model"].as_str()?;
        known.iter().any(|(k, _)| k == m).then(|| m.to_string())
    };
    let all = Printers::of(ctx).all().unwrap_or_default();
    all.iter().map(|(n, p)| (n.clone(), model(p))).collect()
}

/// Its number here, the same for as long as it is saved, and its model. 0 for one that isn't saved any more.
fn number_of(ctx: &Ctx, db: &Connection, name: &str) -> rusqlite::Result<(Option<i64>, Option<String>)> {
    let (saved, mut names) = (models(ctx), names(ctx));
    let Some(model) = saved.get(name) else {
        return Ok((Some(0), None));
    };
    if let Some(n) = names.get(name) {
        return Ok((Some(*n), model.clone()));
    }
    names.retain(|k, _| saved.contains_key(k));
    let most: i64 = db.query_row("select coalesce(max(printer), 0) from log", [], |r| r.get(0))?;
    let n = names.values().copied().fold(most, i64::max) + 1;
    names.insert(name.into(), n);
    let kept = keep::write(&ctx.config.join(NAMES), json!(names).to_string(), keep::PRIVATE);
    kept.map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    Ok((Some(n), model.clone()))
}

fn size(db: &Connection) -> rusqlite::Result<i64> {
    let ask = |what: &str| db.query_row(&format!("pragma {what}"), [], |r| r.get::<_, i64>(0));
    Ok((ask("page_count")? - ask("freelist_count")?) * ask("page_size")?)
}

fn trim(ctx: &Ctx, db: &Connection) -> rusqlite::Result<()> {
    let now = now();
    let old = now - DAYS * 24.0 * 3600.0;
    // from when the clock was ahead
    db.execute("update log set at = min(at, ?1), last = ?1 where last > ?1", [now])?;
    db.execute("delete from log where last < ?", [old])?;
    let broken: PathBuf = ctx.config.join(BROKEN);
    let age = broken
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a.as_secs_f64() > DAYS * 24.0 * 3600.0) {
        fs::remove_file(broken).ok();
    }
    let less =
        "delete from log where id in (select id from log order by last limit (select count(*) / 10 + 1 from log))";
    while size(db)? > MOST && db.execute(less, [])? > 0 {}
    Ok(())
}

// ---- reading

/// What this person may see: their own, the printers' with that right, and the app's own for an admin. An admin also gets other people's
/// errors and alerts, put together as if they were all one person's: what happened again within SAME is one entry, whoever it happened to,
/// and its id is made of what it says.
fn seen(codes: &Codes) -> String {
    let bad = codes
        .iter()
        .filter(|(_, c)| c.kind != "info")
        .map(|(k, _)| format!("'{k}'"));
    let bad = bad.collect::<Vec<_>>().join(",");
    format!(
        "with theirs as (select *, max(last) over (partition by code, fields, revision order by at, id rows between unbounded preceding and 1 preceding) as until
    from log where :admin and home != :home and code in ({bad})),
  runs as (select *, sum(until is null or at >= until + {SAME}) over (partition by code, fields, revision order by at, id rows unbounded preceding) as run from theirs)
select * from (
  select id, at, last, count, code, version, revision, printer, model, fields, 0 as other from log
    where (printer is null or :prints) and (home = :home or home is null and (printer is not null or :admin))
  union all select mixed(code, fields, revision, min(at)), min(at), max(last), sum(count), code, max(version), revision, null, null, fields, 1 from runs group by code, fields, revision, run)"
    )
}

/// What to look for.
#[derive(Default)]
pub struct Ask<'a> {
    pub kind: &'a str,
    pub part: &'a str,
    pub printer: Option<i64>,
    /// `next` of the answer before, for what came earlier
    pub before: &'a str,
    pub limit: usize,
    /// with the printers' own names, for the screen
    pub named: bool,
}

struct Row {
    id: i64,
    last: f64,
    shown: Value,
    printer: Option<i64>,
    model: Option<String>,
}

pub fn read(ctx: &Ctx, who: &str, may: &BTreeSet<&'static str>, ask: &Ask) -> Res {
    let (codes, parts) = codes(ctx);
    if !ask.kind.is_empty() && !KINDS.contains(&ask.kind) {
        return no(format!("kind is one of {}", KINDS.join(", ")));
    }
    if !ask.part.is_empty() && !parts.iter().any(|p| p == ask.part) {
        return no(format!("part is one of {}", parts.join(", ")));
    }
    let before = if ask.before.is_empty() {
        None
    } else {
        let cut = ask
            .before
            .split_once('-')
            .filter(|_| whole(r"[0-9]{1,12}(?:\.[0-9]{1,9})?-[0-9]{1,16}", ask.before));
        let at = cut.and_then(|(at, id)| Some((at.parse::<f64>().ok()?, id.parse::<i64>().ok()?)));
        match at {
            Some(at) => Some(at),
            None => return no("before is what next was in the answer before"),
        }
    };
    let limit = ask.limit.clamp(1, 100);
    let (prints, admin) = (may.contains("prints"), may.contains("admin"));
    let wanted = codes
        .iter()
        .filter(|(k, c)| (ask.kind.is_empty() || c.kind == ask.kind) && (ask.part.is_empty() || part_of(k) == ask.part))
        .map(|(k, _)| format!("'{k}'"))
        .collect::<Vec<_>>();
    let mut rows = vec![];
    if !wanted.is_empty() {
        let q = format!(
            "{} where code in ({}) and (:printer is null or printer = :printer) and (:last is null or last < :last or last = :last and id < :id)
             order by last desc, id desc limit :most",
            seen(codes),
            wanted.join(",")
        );
        let look = |db: &Connection| -> rusqlite::Result<Vec<Row>> {
            db.create_scalar_function("mixed", 4, FunctionFlags::SQLITE_UTF8, |c| {
                let all = (0..4).map(|i| match c.get_raw(i) {
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(n) => json!(n),
                    ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    ValueRef::Null | ValueRef::Blob(_) => Value::Null,
                });
                let all: Vec<String> = all.map(|v| repr(&v)).collect();
                let d = Sha256::digest(format!("({})", all.join(", ")));
                Ok(d[..6].iter().fold(0_i64, |n, b| n << 8 | i64::from(*b)))
            })?;
            let given = named_params! {":home": who, ":prints": prints, ":admin": admin, ":printer": ask.printer,
            ":last": before.map(|b| b.0), ":id": before.map(|b| b.1), ":most": limit as i64 + 1};
            let mut q = db.prepare(&q)?;
            let all = q.query_map(given, |r| row(codes, r))?;
            all.collect()
        };
        let path = ctx.config.join(FILE);
        if path.exists() {
            let found = Connection::open(&path).and_then(|db| {
                db.busy_timeout(Duration::from_secs(10))?;
                look(&db)
            });
            match found {
                Ok(all) => rows = all,
                Err(e) if is_damaged(&e) => {
                    return crate::runtime("the log is damaged. A new one begins when the app is started again");
                }
                Err(e) if e.to_string().contains("no such table") => {} // it is just being made
                Err(_) => return crate::runtime("the log can't be read right now"),
            }
        }
    }
    let more = rows.len() > limit;
    rows.truncate(limit);
    let names: BTreeMap<i64, String> = if prints {
        names(ctx).into_iter().map(|(k, v)| (v, k)).collect()
    } else {
        BTreeMap::new()
    };
    let models = if names.is_empty() { BTreeMap::new() } else { models(ctx) };
    let shown = |i: i64, model: Option<&String>| {
        let mut out = json!({"id": i, "model": model});
        if ask.named {
            out["name"] = json!(names.get(&i));
        }
        out
    };
    let next = rows.last().filter(|_| more).map(|r| format!("{:?}-{}", r.last, r.id));
    let entry = |r: &Row| {
        let mut e = r.shown.clone();
        e["printer"] = r.printer.map_or(Value::Null, |i| shown(i, r.model.as_ref()));
        e
    };
    let sees = |p: &&String| {
        codes
            .iter()
            .any(|(k, c)| part_of(k) == p.as_str() && (c.whose == "person" || admin || c.whose == "printer" && prints))
    };
    let printers = names
        .iter()
        .map(|(i, n)| shown(*i, models.get(n).and_then(Option::as_ref)));
    Ok(
        json!({"entries": rows.iter().map(entry).collect::<Vec<_>>(), "next": next, "parts": parts.iter().filter(sees).collect::<Vec<_>>(),
              "printers": printers.collect::<Vec<_>>()}),
    )
}

fn row(codes: &Codes, r: &rusqlite::Row) -> rusqlite::Result<Row> {
    let (id, at, last, count): (i64, f64, f64, i64) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
    let (code, version, revision): (String, Option<String>, Option<String>) = (r.get(4)?, r.get(5)?, r.get(6)?);
    let (fields, other): (String, i64) = (r.get(9)?, r.get(10)?);
    let c = codes.get(&code);
    let shown = json!({"id": id.to_string(), "at": at, "last": last, "count": count, "kind": c.map(|c| &c.kind), "part": part_of(&code),
                       "code": code, "says": c.map(|c| &c.says), "fields": serde_json::from_str::<Value>(&fields).unwrap_or_default(),
                       "version": version.or(revision), "whose": if other == 1 { Some("someone else") } else { None }});
    Ok(Row {
        id,
        last,
        shown,
        printer: r.get(7)?,
        model: r.get(8)?,
    })
}

// ---- the screen, the web server and agents

fn number(s: &str) -> Res<Option<i64>> {
    if s.is_empty() {
        return Ok(None);
    }
    if s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return no("printer and limit are whole numbers");
    }
    s.parse()
        .map(Some)
        .map_err(|_| Fail::Value("printer and limit are whole numbers".into()))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    let desk = &r.desk;
    let may: BTreeSet<_> = desk.rights().into_iter().collect();
    let done = match (asked, private) {
        ("GET /api/log", false) => number(r.q("printer")).and_then(|printer| {
            let ask = Ask {
                kind: r.q("kind"),
                part: r.q("part"),
                printer,
                before: r.q("before"),
                limit: number(r.q("limit"))?.filter(|n| *n > 0).unwrap_or(50) as usize,
                named: true,
            };
            read(desk.ctx(), &desk.home, &may, &ask)
        }),
        // from the web server, which has no log of its own. It goes through the same table
        ("POST /private/log", true) => r.json().map(|d| {
            if let (Some(log), Some(code), Some(fields)) = (LOG.get(), d["code"].as_str(), d["fields"].as_object()) {
                put(log, code, "", fields, journal::home());
            }
            json!({"ok": true})
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    if name != "activity_log" {
        return None;
    }
    let word = |k: &str| at(a, k).as_str().unwrap_or_default();
    let may: BTreeSet<_> = c.desk.rights().into_iter().collect();
    let ask = Ask {
        kind: word("kind"),
        part: word("part"),
        printer: at(a, "printer").as_i64(),
        before: word("before"),
        limit: at(a, "limit").as_u64().unwrap_or(50) as usize,
        named: false,
    };
    Some(read(c.desk.ctx(), &c.desk.home, &may, &ask).map(Into::into))
}
