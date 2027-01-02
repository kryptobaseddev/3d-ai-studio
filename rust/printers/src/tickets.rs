//! Starting a print: a ticket, a person's yes, then one attempt.
//!
//! STARTING needs all of: `allow_start` for that printer, a ticket for one exact sliced file and filament slot, and a yes to that ticket: a
//! person's on the page, or an outside agent's that a person switched prints on for.

use crate::{
    ftp,
    keep::{MODELS, SENDING},
    saved::{Printers, Table, broke, hold, refuse},
    state::{list, print_slot},
    storage::Store,
};
use openssl::{hash::Hasher, hash::MessageDigest, memcmp};
use serde_json::{Map, Value, json};
use std::{
    fs,
    io::Read,
    path::Path,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use studio3d_ready::{colors::far, slice::objects};
use studio3d_spools::{
    Ctx, Fail, Res, journal, keep, no,
    py::{int, or_text, text, truthy},
};

const TTL: f64 = 30.0 * 60.0;
/// closer than this looks like the color that was meant
const NEAR: f64 = 110.0;
const NEEDS_DEV: &str = "the printer only accepts this in Developer Mode. Use Bambu Studio or Bambu Handy instead";
const PENDING: &str = "waiting for a person to approve it on the local page";

/// Where each model looks for a file we sent.
fn place(model: &str) -> Option<&'static str> {
    match model {
        "a1" => Some("file:///sdcard/"),
        "h3c" => Some("ftp:///"),
        _ => None,
    }
}

fn denied<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Denied(why.into()))
}

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha(path: &Path) -> Res<String> {
    let mut f = fs::File::open(path).map_err(broke)?;
    let mut h = Hasher::new(MessageDigest::sha256()).map_err(broke)?;
    let mut block = vec![0; 1 << 20];
    loop {
        match f.read(&mut block).map_err(broke)? {
            0 => return Ok(hex(&h.finish().map_err(broke)?)),
            n => h.update(&block[..n]).map_err(broke)?,
        }
    }
}

fn json_in(path: &Path) -> Res {
    serde_json::from_slice(&fs::read(path).map_err(broke)?).map_err(broke)
}

fn ticket(job: &Path) -> Res {
    match fs::read(job.join("ticket.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(|_| Fail::Value("the print request is damaged; ask again".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => denied("ask for the print first"),
        Err(e) => Err(broke(e)),
    }
}

fn save_ticket(job: &Path, t: &Value) -> Res<()> {
    keep::write(&job.join("ticket.json"), t.to_string(), keep::USUAL).map_err(broke)
}

fn old(t: &Value) -> bool {
    now() - t["made"].as_f64().unwrap_or(0.0) > TTL
}

// ---- standing still while the app is replaced

pub fn not_held(t: &Table) -> Res<()> {
    if t.held {
        return refuse("the app is being updated; try again in a minute");
    }
    Ok(())
}

/// While one of these lives, a print is on its way.
struct Sending<'a>(&'a Printers);

impl<'a> Sending<'a> {
    fn begin(me: &'a Printers) -> Res<Self> {
        let mut t = hold(&me.table);
        not_held(&t)?;
        t.sending += 1;
        Ok(Self(me))
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        let mut t = hold(&self.0.table);
        t.sending -= 1;
        t.sent = Some(Instant::now());
    }
}

/// What would go wrong if the app stopped now, in words that follow "Waiting for". Not a print that runs: the printer
/// does that by itself, and the filament records pick it up again. Nor heat: `recover` still switches it off in time.
pub fn unfinished(me: &Printers) -> Value {
    let t = hold(&me.table);
    // the printer takes a moment to say that it prints
    if t.sending > 0 || t.sent.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return "a print that is being sent".into();
    }
    Value::Null
}

// ---- after a restart

/// While this lives, the file on the disk says that a print is being sent. The person gets an answer when it ends, so only
/// a restart leaves the note behind.
struct Noted<'a> {
    me: &'a Printers,
    name: &'a str,
    what: Value,
}

impl Noted<'_> {
    fn step(&mut self, step: &str) -> Res<()> {
        self.what["step"] = step.into();
        self.me.note(SENDING, self.name, || true, |_| Some(self.what.clone()))
    }
}

impl Drop for Noted<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.me.note(SENDING, self.name, || true, |_| None) {
            eprintln!("{SENDING} could not be written: {e:?}");
        }
    }
}

/// A print that was being sent is not forgotten. Nothing is ever sent again by itself.
pub fn recover(me: &Printers) {
    let mut left = me.notes(SENDING);
    left.retain(|_, x| x.is_object());
    hold(&me.table).left = left;
}

/// Prints a restart interrupted while they were sent. `started` is "no", or "unclear" when the printer may have got the
/// command.
pub fn cut_off(me: &Printers) -> Res {
    let (left, mut out) = (hold(&me.table).left.clone(), vec![]);
    for (name, x) in &left {
        let s = me.up(name).map(|l| l.summary()).unwrap_or_default();
        let sent = x["step"] == "start";
        if sent && truthy(&s["busy"]) && s["job"] == x["title"] {
            seen_cut_off(me, name)?; // it did start, and shows as printing
            continue;
        }
        out.push(json!({"printer": name, "job": x["job"], "title": x["title"], "at": x["at"], "started": if sent { "unclear" } else { "no" }}));
    }
    Ok(out.into())
}

pub fn seen_cut_off(me: &Printers, name: &str) -> Res<()> {
    let was = || hold(&me.table).left.shift_remove(name).is_some();
    me.note(SENDING, name, was, |_| None)
}

// ---- which slot

pub fn no_room(s: &Value, model: &str) -> Option<String> {
    let put = match model {
        "h3c" => "USB drive (FAT32 or exFAT) into the port on the left of the printer's screen",
        "a1" => "memory card into the printer",
        _ => "USB drive or memory card into the printer",
    };
    match s["storage"].as_str()? {
        "missing" => Some(format!(
            "the printer has nowhere to save the file. Put a {put}, then try again"
        )),
        "unusable" => Some(format!(
            "the printer can't write to its storage. Put a different {put}, then try again"
        )),
        _ => None,
    }
}

fn ready(s: Value, model: &str) -> Res {
    if truthy(&s["busy"]) {
        return refuse(format!(
            "the printer is busy: {}",
            text(&s["state_text"]).to_lowercase()
        ));
    }
    if truthy(&s["problems"]) {
        return refuse("the printer reports a problem; clear it on its screen first");
    }
    if s["developer_mode"] == false {
        return refuse(NEEDS_DEV);
    }
    if let Some(why) = no_room(&s, model) {
        return refuse(why);
    }
    if s["nozzle_mm"].as_f64().is_some_and(|n| n != 0.4) {
        return refuse(format!(
            "this job is for a 0.4 mm nozzle, and the printer has {} mm",
            s["nozzle_mm"]
        ));
    }
    Ok(s)
}

/// Each AMS 3H slot has its own hotend.
fn size(s: &Value, f: &Value) -> f64 {
    if f["kind"] != 6 {
        return 0.4;
    }
    s["hotends"][text(&f["slot"])].as_f64().unwrap_or(0.4)
}

fn spot(f: &Value) -> Value {
    json!([f["unit"], f["slot"]])
}

/// [unit, slot] as numbers, from numbers or text.
fn wanted(v: &Value) -> Res {
    let all: Option<Vec<i64>> = v.as_array().map(|a| a.iter().map(int).collect()).unwrap_or_default();
    all.map(Value::from)
        .ok_or_else(|| Fail::Value("a slot is two numbers, unit and slot".into()))
}

fn holds(f: &Value, material: &str) -> bool {
    truthy(&f["loaded"]) && or_text(&f["material"]).to_uppercase() == material
}

fn choose(s: &Value, material: &Value, want: &Value) -> Res {
    let material = text(material);
    let mut fits: Vec<&Value> = list(&s["filaments"])
        .iter()
        .filter(|f| holds(f, &material.to_uppercase()))
        .collect();
    if !want.is_null() {
        let want = wanted(want)?;
        fits.retain(|f| spot(f) == want);
        if fits.is_empty() {
            return refuse(format!("that slot does not hold {material}"));
        }
    }
    let f = match fits[..] {
        [] => return refuse(format!("no {material} is loaded")),
        [f] => f,
        _ => {
            let each = |f: &&Value| {
                format!(
                    "{} {} [{},{}]",
                    text(&f["label"]),
                    or_text(&f["color"]),
                    f["unit"],
                    f["slot"]
                )
            };
            let all = fits.iter().map(each).collect::<Vec<_>>().join("; ");
            return refuse(format!("more than one {material} is loaded; choose a slot: {all}"));
        }
    };
    let size = size(s, f);
    if size != 0.4 {
        return refuse(format!(
            "{} feeds a {size} mm nozzle, and this job is for 0.4 mm",
            text(&f["label"])
        ));
    }
    Ok(f.clone())
}

/// A loaded slot for each color of a print: the one asked for, or else the nearest color of the same material. Never one
/// slot twice.
pub fn matches(s: &Value, plan: &Value, slots: &Value) -> Res<Vec<Value>> {
    let mut asked = std::collections::BTreeMap::new();
    for (k, v) in slots.as_object().into_iter().flatten() {
        let n: i64 = k
            .trim()
            .parse()
            .map_err(|_| Fail::Value(format!("{k} is not a color of this print")))?;
        asked.insert(n, wanted(v)?);
    }
    let colors = list(&plan["colors"]);
    let number = |c: &Value| int(&c["filament"]).unwrap_or(0);
    if let Some(extra) = asked.keys().find(|n| !colors.iter().any(|c| number(c) == **n)) {
        return no(format!("this print has no color {extra}"));
    }
    let mut todo: Vec<&Value> = colors.iter().collect();
    // what a person chose goes first
    todo.sort_by_key(|c| (!asked.contains_key(&number(c)), !truthy(&c["slot"])));
    let (mut taken, mut out): (Vec<Value>, Vec<(i64, &Value)>) = (vec![], vec![]);
    for c in &todo {
        let material = text(&c["material"]);
        let fits = list(&s["filaments"])
            .iter()
            .filter(|f| holds(f, &material) && size(s, f) == 0.4);
        let fits: Vec<&Value> = fits.collect();
        let free: Vec<&Value> = fits.iter().copied().filter(|f| !taken.contains(&spot(f))).collect();
        let f = if let Some(want) = asked.get(&number(c)) {
            match free.iter().find(|f| spot(f) == *want) {
                Some(f) => *f,
                None if taken.contains(want) => return refuse("two colors can't come from one slot"),
                None => return refuse(format!("that slot does not hold {material} for a 0.4 mm nozzle")),
            }
        } else if let Some(kept) = free.iter().find(|f| spot(f) == c["slot"]) {
            kept
        } else {
            let mut best: Option<(f64, &Value)> = None;
            for f in &free {
                let d = far(&f["color"], &c["color"])?;
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, f));
                }
            }
            let Some((_, f)) = best else {
                let are = if fits.len() == 1 { "is" } else { "are" };
                return refuse(format!(
                    "this print needs {} slots with {material}, and only {} {are} loaded",
                    todo.len(),
                    fits.len()
                ));
            };
            f
        };
        taken.push(spot(f));
        out.push((number(c), f));
    }
    let outside = out.iter().filter(|(_, f)| f["unit"] == 254).count();
    if outside > 0 && outside < out.len() {
        return refuse("the spool holder and the AMS can't be used in one print");
    }
    let each = |c: &Value| {
        let f = out
            .iter()
            .find(|(n, _)| *n == number(c))
            .map_or(&Value::Null, |(_, f)| *f);
        Ok(
            json!({"filament": c["filament"], "wants": c["color"], "slot": spot(f), "label": f["label"], "material": f["material"],
                  "color": f["color"], "near": far(&f["color"], &c["color"])? < NEAR}),
        )
    };
    colors.iter().map(each).collect()
}

// ---- asking

/// Whether two names mean the same filament. Which spool of it doesn't matter.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.split(", spool ").next().unwrap_or("").to_lowercase();
    plain(a) == plain(b)
}

fn few(f: &Value) -> Value {
    json!({"label": f["label"], "material": f["material"], "color": f["color"]})
}

/// `slot` for a print in one color; `slots`, {filament number: [unit, slot]}, for one with several.
pub fn request(me: &Arc<Printers>, name: &str, job: &Path, slot: &Value, slots: &Value) -> Res {
    not_held(&hold(&me.table))?;
    let p = me.get(name)?;
    let model = text(&p["model"]);
    if place(&model).is_none() {
        let m = model.to_uppercase();
        return denied(format!(
            "starting prints on the {m} is not supported; use 'Open in Bambu Studio'"
        ));
    }
    if !truthy(&p["allow_start"]) {
        return denied("starting prints from this app is off for this printer. The switch is on the Printers screen");
    }
    let sliced = job.join("print.gcode.3mf");
    if !sliced.exists() {
        return Err(Fail::NoFile("this job has not been sliced yet".into()));
    }
    let plan = json_in(&job.join("plan.json"))?;
    let made_for = text(&plan["printer"]);
    if made_for.to_lowercase() != model {
        return denied(format!(
            "this job was made for the {made_for}, not {name} ({})",
            model.to_uppercase()
        ));
    }
    let s = ready(me.link(name)?.summary(), &model)?;
    let several = truthy(&plan["colors"]);
    // a file that came here sliced names its filament by a number of its own, also when it is the only one
    let only = list(&plan["colors"]).len() == 1 && !slot.is_null() && slots.is_null();
    let chosen = if only {
        matches(&s, &plan, &json!({text(&plan["colors"][0]["filament"]): slot}))?
    } else if several {
        matches(&s, &plan, slots)?
    } else {
        vec![choose(&s, &plan["material"], slot)?]
    };
    let known = me.summary(name)?;
    let inside = |at: &Value| {
        let f = list(&known["filaments"]).iter().find(|f| spot(f) == *at)?;
        f["filament"].as_str().filter(|n| !n.is_empty()).map(String::from)
    };
    let ready_sliced = truthy(&plan["ready_sliced"]);
    let mut warnings = vec![];
    if ready_sliced {
        warnings.push("This file was sliced somewhere else, and Bambuly can't check its settings. Print it only if you trust where it came from.".to_string());
        warnings.extend(list(&plan["warnings"]).iter().map(text)); // nobody looked at it here before, so they belong beside the yes
    }
    if several {
        for (c, m) in list(&plan["colors"]).iter().zip(&chosen) {
            let label = text(&m["label"]);
            if !truthy(&m["near"]) {
                let wanted = if ready_sliced {
                    "the color this file was sliced for"
                } else {
                    "the color you designed"
                };
                warnings.push(format!(
                    "{label} is not {wanted}. Load the right one, choose another slot, or print it like this."
                ));
            }
            if let (Some(has), Some(made)) = (inside(&m["slot"]), c["tuned_for"].as_str().filter(|m| !m.is_empty()))
                && !same(&has, made)
            {
                let label = label.to_lowercase();
                warnings.push(format!(
                    "One color was made for {made}, but {label} holds {has}. Get it ready again to match."
                ));
            }
        }
    } else if let (Some(has), Some(made)) = (
        inside(&spot(&chosen[0])),
        plan["tuned_for"].as_str().filter(|m| !m.is_empty()),
    ) && !same(&has, made)
    {
        let label = text(&chosen[0]["label"]).to_lowercase();
        warnings.push(format!(
            "This was made for {made}, but {label} holds {has}. Get it ready again to match."
        ));
    }
    let first = &chosen[0];
    let mut id = [0; 8];
    openssl::rand::rand_bytes(&mut id).map_err(broke)?;
    let warning = (!warnings.is_empty()).then(|| warnings.join(" "));
    let at = if several { first["slot"].clone() } else { spot(first) };
    let mut t = json!({"warning": warning, "id": hex(&id), "printer": name, "sha256": sha(&sliced)?, "made": now(), "approved": false, "plate": int(&plan["plate"]).unwrap_or(1),
                       "material": plan["material"], "slot": at, "filament": few(first)});
    let mut out = json!({"ticket": t["id"], "printer": name, "filament": t["filament"]});
    if several {
        t["filaments"] = json!(chosen);
        t["filaments_in_file"] = plan["filaments_in_file"].clone();
        out["filaments"] = json!(chosen);
    }
    save_ticket(job, &t)?;
    if warning.is_some() {
        out["warning"] = json!(warning);
    }
    out["status"] = PENDING.into();
    Ok(out)
}

/// A print someone (often an agent) asked for, that a person has not answered yet.
pub fn waiting(job: &Path) -> Value {
    let Ok(t) = ticket(job) else {
        return Value::Null;
    };
    if truthy(&t["approved"]) || old(&t) {
        return Value::Null;
    }
    let mut out = json!({"ticket": t["id"], "printer": t["printer"], "filament": t["filament"]});
    for k in ["filaments", "warning"] {
        if truthy(&t[k]) {
            out[k] = t[k].clone();
        }
    }
    out
}

pub fn refuse_it(job: &Path) -> Res {
    match fs::remove_file(job.join("ticket.json")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(broke(e)),
        _ => Ok(Value::Null),
    }
}

/// Called by the page's button, and for an agent the person lets start prints.
pub fn approve(job: &Path, id: &str) -> Res {
    let mut t = ticket(job)?;
    let known = or_text(&t["id"]);
    let right = !id.is_empty() && known.len() == id.len() && memcmp::eq(known.as_bytes(), id.as_bytes());
    if !right || old(&t) {
        return denied("that request is out of date; ask again");
    }
    t["approved"] = true.into();
    save_ticket(job, &t)?;
    Ok(json!({"approved": true}))
}

// ---- starting

/// Filament a sliced file will use, (its number, grams), from the slicer's own numbers.
fn usage(path: &Path, plate: i64) -> Result<Vec<(i64, f64)>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("that file's slice information can't be read: {e}");
    let mut z = zip::ZipArchive::new(fs::File::open(path).map_err(|e| bad(&e))?).map_err(|e| bad(&e))?;
    let f = z
        .by_name("Metadata/slice_info.config")
        .map_err(|_| "that file has not been sliced")?;
    let mut text = String::new();
    f.take(5_000_001).read_to_string(&mut text).map_err(|e| bad(&e))?;
    if text.len() > 5_000_000 {
        return Err("that file's slice information is too big to be real".into());
    }
    let doc = roxmltree::Document::parse(&text).map_err(|e| bad(&e))?;
    let plate = doc.descendants().filter(|n| n.has_tag_name("plate")).find(|p| {
        let index = p
            .descendants()
            .find(|m| m.has_tag_name("metadata") && m.attribute("key") == Some("index"));
        index.and_then(|m| m.attribute("value")).unwrap_or("1") == plate.to_string()
    });
    let plate = plate.ok_or("that file has no such sliced plate")?;
    let each = |f: roxmltree::Node| {
        let grams = f
            .attribute("used_g")
            .filter(|g| !g.is_empty())
            .map_or(Ok(0.0), str::parse);
        Some((f.attribute("id")?.parse().ok()?, grams.ok()?))
    };
    plate
        .descendants()
        .filter(|f| f.has_tag_name("filament"))
        .map(|f| each(f).ok_or_else(|| "that file's slice information is damaged".into()))
        .collect()
}

/// The name the filament records use for a slot.
fn slot_key(f: &Value) -> String {
    match int(&f["unit"]) {
        Some(247..=255) => format!("ext:{}", f["unit"]),
        _ => format!("{}:{}", f["unit"], f["slot"]),
    }
}

/// Tells the filament records which spools this print will use, before it starts, so a restart in between can't lose it.
fn count(ctx: &Ctx, printer: &Value, title: &Value, sliced: (&Path, i64), colored: &[(i64, Value)]) -> Res<()> {
    let fed = |n: i64| {
        colored
            .iter()
            .find(|(m, _)| *m == n)
            .or(colored.first())
            .map_or(String::new(), |(_, f)| slot_key(f))
    };
    let used: Vec<Value> = usage(sliced.0, sliced.1)
        .map_err(Fail::Broken)?
        .into_iter()
        .map(|(n, g)| json!({"slot": fed(n), "grams": g}))
        .collect();
    expect(ctx, printer, title, used.into())
}

/// What the next print on this printer will use, in place of what was expected before.
fn expect(ctx: &Ctx, printer: &Value, title: &Value, usage: Value) -> Res<()> {
    let ask = Map::from_iter([
        ("printer".into(), printer.clone()),
        ("title".into(), title.clone()),
        ("usage".into(), usage),
    ]);
    studio3d_settings::call(ctx, "track.expect", &ask).map(drop)
}

pub fn start(me: &Arc<Printers>, job: &Path) -> Res {
    let mut to = None;
    let done = send(me, job, &mut to);
    if let (Err(why), Some(printer)) = (&done, to) {
        journal::note("prints.unsent", &printer, why);
    }
    done
}

/// `to` is set as soon as something is on its way: what is refused before that isn't a failure.
fn send(me: &Arc<Printers>, job: &Path, to: &mut Option<String>) -> Res {
    let _sending = Sending::begin(me)?;
    let mut t = ticket(job)?;
    let sliced = job.join("print.gcode.3mf");
    if !truthy(&t["approved"]) {
        return denied("a person has not approved this print yet");
    }
    if old(&t) {
        return denied("the approval has expired; ask again");
    }
    let plate = int(&t["plate"]).unwrap_or(1);
    let sum = sha(&sliced)?;
    if t["sha256"] != sum.as_str() {
        return denied("the print file changed after it was approved; ask again");
    }
    let name = text(&t["printer"]);
    let p = me.get(&name)?;
    if !truthy(&p["allow_start"]) {
        return denied("starting prints from here is off for this printer");
    }
    let model = text(&p["model"]);
    let l = me.link(&name)?;
    // one approval, one attempt; if sending fails they can press again
    t["approved"] = false.into();
    save_ticket(job, &t)?;
    let s = ready(l.summary(), &model)?;
    let mut colored: Vec<(i64, Value)> = vec![];
    if truthy(&t["filaments"]) {
        // still true since the approval?
        for m in list(&t["filaments"]) {
            let f = choose(&s, &m["material"], &m["slot"])?;
            if f["color"] != m["color"] {
                return refuse(format!(
                    "{} holds another color now; ask again",
                    text(&f["label"]).to_lowercase()
                ));
            }
            colored.push((int(&m["filament"]).unwrap_or(1), f));
        }
    } else {
        colored.push((1, choose(&s, &t["material"], &t["slot"])?));
    }
    let ask = Map::from_iter([("job_dir".into(), json!(job))]);
    let title = studio3d_prints::call("about.read", &ask).unwrap_or_else(|| no("no name"))?["name"].clone();
    let whole = std::path::absolute(job).map_err(broke)?;
    let folder = whole.file_name().unwrap_or_default().to_string_lossy();
    let remote = format!("{folder}-{}.gcode.3mf", &sum[..8]);
    // one place for each filament in the file, also those it doesn't use
    let many = usize::try_from(int(&t["filaments_in_file"]).unwrap_or(1))
        .unwrap_or(1)
        .clamp(1, 64);
    let (mut flat, mut pairs) = (vec![-1; many], vec![json!({"ams_id": 255, "slot_id": 255}); many]);
    for (n, f) in &colored {
        let at = usize::try_from(n - 1).ok().filter(|i| *i < many);
        let at =
            at.ok_or_else(|| Fail::Value("the print file has fewer colors than its plan; get it ready again".into()))?;
        (flat[at], pairs[at]) = print_slot(f);
    }
    let built_in = s["storage"] == "built-in";
    let base = if built_in { Some("brtc://emmc/") } else { place(&model) };
    let base = base.ok_or_else(|| Fail::Denied("starting prints on this model is not supported".into()))?;
    let mut note = Noted {
        me: me.as_ref(),
        name: &name,
        what: json!({"printer": t["printer"], "job": folder, "title": title, "at": now()}),
    };
    *to = Some(name.clone());
    note.step("file")?;
    let path = sliced.to_string_lossy();
    if built_in {
        Store::open(l.printer()).and_then(|mut s| s.upload(&path, &remote))
    } else {
        ftp::upload(l.printer(), &path, &format!("/{remote}"))
    }
    .map_err(Fail::Printer)?;
    if fs::remove_file(job.join("ticket.json")).is_err() {
        // said no meanwhile, or pressed twice
        return denied("that request was canceled or already used; nothing was started");
    }
    // a fresh number, or the printer may see a repeat of the last job
    let task = (now() as i64 % 2_000_000_000).to_string();
    let how = json!({
        "param": format!("Metadata/plate_{plate}.gcode"), "url": format!("{base}{remote}"), "file": remote, "md5": "",
        "project_id": task, "profile_id": "0", "task_id": task, "subtask_id": task, "subtask_name": title,
        "bed_type": "auto", "bed_leveling": true, "auto_bed_leveling": 1, "flow_cali": false, "extrude_cali_flag": 2,
        "vibration_cali": true, "layer_inspect": false, "timelapse": false,
        "use_ams": colored.iter().any(|(_, f)| f["unit"] != 254), "ams_mapping": flat, "ams_mapping2": pairs});
    let how = how.as_object().cloned().unwrap_or_default();
    let told = |r: Res<()>| {
        // counting filament must not stop a print
        if let Err(e) = r {
            journal::note("filament.uncounted", &name, &e);
            eprintln!("filament use will not be counted: {e:?}");
        }
    };
    told(count(&me.ctx, &t["printer"], &title, (&sliced, plate), &colored));
    note.step("start")?;
    if let Err(why) = l.command("print", "project_file", &how, Duration::from_secs(30)) {
        // a clear no takes it back. Without an answer it may well be printing; no print is ever called nothing
        if !why.contains("did not confirm") {
            told(expect(&me.ctx, &t["printer"], &json!(""), json!([])));
        }
        return Err(Fail::Printer(why));
    }
    let models = objects(&sliced, plate);
    let sent = json!({"title": title, "task": task, "objects": models});
    // only leaving one of them out needs this
    if let Err(e) = me.note(MODELS, &name, || true, |_| (!models.is_empty()).then_some(sent)) {
        eprintln!("{MODELS} could not be written: {e:?}");
    }
    let labels = colored
        .iter()
        .map(|(_, f)| text(&f["label"]))
        .collect::<Vec<_>>()
        .join(" and ");
    Ok(json!({"started": title, "text": format!("{name} accepted the print, using {labels}. Watch the first layer.")}))
}
