//! Any model file, a plain goal, a print-ready job, and a person's yes before it prints.

use super::{all_in, knowledge::keys, told, with_picture, word};
use crate::{
    Desk, Heads, Reply, Request, Said,
    agents::{Call, Out},
    each, ending, file_name, gone, json_file, kind_of, need, runtime, some,
    work::{self, holding},
    yes,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use studio3d_chat::{line::Turn, shop, tools::brief};
use studio3d_designs::origin;
use studio3d_maker::{engines, orca};
use studio3d_models::place::opener;
use studio3d_prints::{EXTS, about, designs, edit, hide, listed, picked};
use studio3d_ready::{given, program as run, slice};
use studio3d_shape::fins;
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, float, int, or_text, text, truthy},
};

const JOB_FILES: [&str; 9] = [
    "print.stl",
    "part.stl",
    "fins.stl",
    "print.glb",
    "plate.3mf",
    "print.gcode.3mf",
    "bambu-settings.zip",
    "preview.png",
    "camera.jpg",
];
/// All of the advice at once.
const ALL: &str = "*";

// ---- the slicer, and handing a job to another program on this computer

/// Bambu Studio, and OrcaSlicer beside it for the printers it works with.
fn slicer(ctx: &Ctx) -> Res {
    let studio = slice::studio(ctx);
    Ok(
        json!({"ready": studio.is_some(), "where": if crate::serve::in_container() { "container" } else { "computer" },
              "version": studio.and_then(|p| slice::version(&p)), "orcaslicer": orca::status(ctx)?}),
    )
}

/// The slicers print_prepare can use now, and for which printers.
fn slicers(ctx: &Ctx) -> Res {
    let s = slicer(ctx)?;
    let o = &s["orcaslicer"];
    let orca = match (o["ready"] == true, o["possible"] == true) {
        (true, _) => json!({"version": o["version"], "printers": o["printers"]}),
        (_, true) => json!("a person can set it up in Settings, under AI and tools"),
        _ => json!(false),
    };
    let studio = if s["ready"] == true {
        json!({"version": s["version"], "printers": "all"})
    } else {
        json!(false)
    };
    Ok(json!({"bambustudio": studio, "orcaslicer": orca}))
}

fn can_open(ctx: &Ctx) -> bool {
    opener().is_some() && slice::studio(ctx).is_some()
}

fn can_connect() -> bool {
    let own = env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    let is = |n: String| {
        n.strip_prefix("Bambu")
            .is_some_and(|n| n.contains("Connect") && n.ends_with(".app"))
    };
    opener().is_some()
        && ["/Applications".into()]
            .into_iter()
            .chain(own)
            .flat_map(fs::read_dir)
            .flatten()
            .flatten()
            .any(|e| is(e.file_name().to_string_lossy().into_owned()))
}

fn opened(args: &[&str], path: &Path) -> Value {
    let (code, said) = run::run(Command::new("open").args(args), 30.0);
    let mut out = json!({"opened": code == 0, "path": path});
    if code != 0 {
        out["reason"] = run::tail(&said, 300).into();
    }
    out
}

/// Hands the job to Bambu Studio. The person checks it and presses Print there.
fn open_in_studio(job: &Path) -> Res {
    let there = ["print.gcode.3mf", "print.stl"]
        .iter()
        .map(|n| job.join(n))
        .find(|p| p.exists());
    let Some(path) = there else {
        return gone("prepare the model first");
    };
    if opener().is_none() {
        return Ok(json!({"opened": false, "path": path, "reason": "open this file in Bambu Studio yourself"}));
    }
    Ok(opened(&["-a", "BambuStudio", &path.to_string_lossy()], &path))
}

/// Hands a sliced job to Bambu Connect, Bambu's own sender. The person picks the printer and presses Send there, so the printer can
/// stay in cloud mode. Link format: wiki.bambulab.com/en/software/bambu-connect
fn open_in_connect(job: &Path) -> Res {
    let path = job.join("print.gcode.3mf");
    if !path.exists() {
        return gone("this job has not been sliced yet");
    }
    if !can_connect() {
        return runtime("Bambu Connect is not installed on the computer running this app");
    }
    let q = |s: &str| studio3d_find::sites::quote(s, "");
    let url = format!(
        "bambu-connect://import-file?path={}&name={}&version=1.0.0",
        q(&path.to_string_lossy()),
        q(&file_name(job))
    );
    Ok(opened(&[&url], &path))
}

// ---- the list of prints

fn home(desk: &Desk) -> Res {
    let ctx = desk.ctx();
    let here = desk.may("admin"); // these open a window on the computer running the app
    let goals = studio3d_settings::choices(ctx, "goals")?;
    let goals: Obj = goals
        .into_iter()
        .map(|(k, g)| (k, json!({"label": g["label"], "about": g["about"]})))
        .collect();
    let mut materials = keys(ctx, "materials")?;
    materials.sort();
    let models: Vec<Value> = studio3d_settings::choices(ctx, "printers")?
        .into_iter()
        .map(|(_, p)| p["tag"].clone())
        .collect();
    let recent = desk.ask("sources.recent_downloads", json!({"folder": desk.downloads()}))?;
    let recent: Vec<Value> = each(&recent).map(|d| json!({"name": d["name"]})).collect();
    Ok(json!({
        "goals": goals, "brands": ["Bambu Lab", "ELEGOO", "SUNLU"], "materials": materials, "models": models,
        "printers": desk.ask("printer.list_printers", json!({}))?, "slicer": slicer(ctx)?,
        "can_open_studio": here && can_open(ctx), "can_open_connect": here && can_connect(), "downloads": recent}))
}

fn jobs(desk: &Desk) -> Res<Vec<Value>> {
    let me = desk.me()?;
    let custom = |made: Option<Obj>| origin::adjustable(desk.ctx(), &me, made);
    listed(&desk.prints(), &custom)
}

fn delete(desk: &Desk, d: &Obj) -> Res {
    let prints = desk.prints();
    let all = picked(&prints, d)?;
    let roots = designs::roots(&prints);
    let ours =
        |p: &PathBuf| p.join("plan.json").is_file() || p.parent().is_some_and(|d| roots.iter().take(2).any(|r| r == d));
    if !all.iter().all(ours) {
        return no("one of these was made outside the app, so the app won't delete it. Hide it instead");
    }
    let mut turn = None;
    for _ in 0..50 {
        turn = Turn::now(studio3d_chat::line::WORK);
        if turn.is_some() {
            break;
        }
        crate::rest(0.1);
    }
    if turn.is_none() {
        return no("the app is getting a print ready. Try again when it is done");
    }
    let sources: BTreeSet<String> = all
        .iter()
        .filter_map(|p| some(&json_file(&p.join("plan.json"))?, "source").map(String::from))
        .collect();
    for p in &all {
        fs::remove_dir_all(p)?;
    }
    let used: BTreeSet<String> = jobs(desk)?.iter().map(|j| or_text(&j["source"])).collect();
    for name in sources.difference(&used) {
        drop_upload(desk, name);
    }
    Ok(json!({"deleted": all.len()}))
}

/// The app's own copy of the model, once no print uses it. One a chat made stays, because the chat still offers it.
fn drop_upload(desk: &Desk, name: &str) {
    let word = Value::from(name).to_string();
    let chats = fs::read_dir(desk.maker()).into_iter().flatten().flatten();
    for c in chats {
        // a file that can't be read might name it
        let log = c.path().join("events.jsonl");
        if log.is_file() && !fs::read(&log).is_ok_and(|b| !String::from_utf8_lossy(&b).contains(&word)) {
            return;
        }
    }
    let base = file_name(name);
    for p in [
        desk.uploads.join(&base),
        desk.uploads.join(format!("{base}.as-is")),
        desk.out.join("_find/sources").join(format!("{base}.json")),
    ] {
        fs::remove_file(p).ok();
    }
}

fn file(r: &Request) -> Reply {
    let parts: Vec<&str> = r.path.split('/').collect();
    let ["", "files", job, name] = parts[..] else {
        return crate::not_found();
    };
    let there = r.desk.job_dir(job).map(|d| d.join(name)).ok();
    match there.filter(|p| JOB_FILES.contains(&name) && p.is_file()) {
        Some(p) => {
            let show = matches!(ending(name).as_str(), ".png" | ".jpg") || r.query.contains_key("view");
            let h = Heads::of(kind_of(name));
            Reply::File(p, if show { h } else { h.save(format!("{job}-{name}")) })
        }
        None => crate::not_found(),
    }
}

fn upload(r: &Request) -> Res {
    let name = r.file();
    let name = name.trim_start_matches('.');
    if !EXTS.iter().any(|e| name.to_lowercase().ends_with(e)) {
        return no(format!("use one of {}", EXTS.join(", ")));
    }
    let to = r.desk.uploads.join(name);
    fs::write(&to, &r.body)?;
    Ok(json!({"upload": name, "sliced": name.to_lowercase().ends_with(".3mf") && given::is(&to)}))
}

// ---- getting one ready

fn prepare(desk: &Desk, mut d: Value) -> Res {
    let id = take(&mut d, "work");
    let has = |d: &Value, k: &str| truthy(&d[k]);
    if has(&d, "download") && !has(&d, "job") && !has(&d, "upload") {
        let all = desk.ask("sources.recent_downloads", json!({"folder": desk.downloads()}))?;
        let Some(hit) = each(&all).find(|x| x["name"] == d["download"]) else {
            return no("pick a model first");
        };
        let from = PathBuf::from(or_text(&hit["path"]));
        fs::copy(&from, desk.uploads.join(file_name(&from)))?; // kept, so settings can be changed later
        d["upload"] = file_name(&from).into();
    }
    work::work(desk, id.as_deref(), d)
}

fn take(d: &mut Value, k: &str) -> Option<String> {
    let v = d.as_object_mut()?.shift_remove(k)?;
    truthy(&v).then(|| text(&v))
}

/// A file that is sliced already goes to My prints as it is. With several plates and none chosen, the answer is their numbers.
fn keep_sliced(desk: &Desk, path: &Path, d: &Value) -> Res {
    let _turn = desk.turn();
    desk.keep_sliced(json!({"path": path, "name": d["name"], "plate": d["plate"]}))
}

/// The page names a file; only uploads and finished jobs are ever read.
fn make_ready(desk: &Desk, d: &Value) -> Res {
    let (path, into) = if let Some(job) = some(d, "job") {
        (shop::source_of(&desk.job_dir(job)?, &desk.uploads)?, d["job"].clone())
    } else if let Some(name) = some(d, "upload") {
        (desk.upload_path(name)?, Value::Null)
    } else {
        return no("pick a model first");
    };
    let skip = &d["skip"];
    let names = |v: &Vec<Value>| v.len() <= 100 && v.iter().all(Value::is_string);
    if !skip.is_null() && !skip.as_array().is_some_and(names) {
        return no("skip is a list of rule names");
    }
    let [printer, material, goal] = [need(d, "printer")?, need(d, "material")?, need(d, "goal")?];
    let _turn = holding(desk);
    desk.prepare(
        json!({"path": path, "printer": printer, "material": material, "goal": goal, "pull": d["pull"], "fins": yes(d, "fins", true),
               "brand": d["brand"], "changes": d["changes"], "saved": d["saved"], "into": into, "own_fins": d["own_fins"],
               "one_color": truthy(&d["one_color"]), "skip": skip, "slicer": d["slicer"]}),
    )
}

/// Turns one of the settings picked for a print off or back on, or takes up an idea. Makes the print again, with everything else as it was.
fn tune(desk: &Desk, d: &Value) -> Res {
    let job = text(need(d, "job")?);
    let (plan, rule) = (desk.plan(&job)?, need(d, "rule")?);
    let (a, advice) = (&plan["asked"], &plan["advice"]);
    let mut skip: Vec<Value> = each(&a["skip"]).cloned().collect();
    let mut changes = if plan["changes"].is_object() {
        plan["changes"].clone()
    } else {
        json!({})
    };
    let of = |k: &str| each(&advice[k]).find(|x| x["id"] == *rule);
    let idea = of("ideas");
    if rule != ALL && idea.is_none() && of("used").is_none() && of("off").is_none() {
        return no("this print has no such advice");
    }
    if d["on"] == false {
        if !skip.contains(rule) {
            skip.push(rule.clone());
        }
    } else if let Some(idea) = idea {
        for (kind, new) in idea["set"].as_object().into_iter().flatten() {
            for (k, v) in new.as_object().into_iter().flatten() {
                changes[kind][k] = v.clone();
            }
        }
    } else {
        skip.retain(|x| x != rule);
    }
    let path = shop::source_of(&desk.job_dir(&job)?, &desk.uploads)?;
    let _turn = holding(desk);
    if truthy(&a["filaments"]) {
        return desk.prepare_plate(
            json!({"path": path, "filaments": a["filaments"], "printer": plan["printer"], "goal": plan["goal"], "into": job,
                   "changes": changes, "arrange": truthy(&a["arrange"]), "skip": skip}),
        );
    }
    desk.prepare(
        json!({"path": path, "printer": plan["printer"], "material": plan["material"], "goal": plan["goal"], "pull": a["pull"],
               "fins": yes(a, "fins", true), "brand": a["brand"], "orient": yes(a, "orient", true), "changes": changes, "into": job,
               "one_color": true, "skip": skip}),
    )
}

/// Work is taken up by what it asked for, also after it was cut off.
pub fn again(desk: &Desk, d: &Value) -> Res {
    if d.get("rule").is_some() {
        tune(desk, d)
    } else {
        make_ready(desk, d)
    }
}

/// What fins at these lines would look like. Changes nothing.
fn try_fins(desk: &Desk, d: &Value) -> Res {
    let job = text(need(d, "job")?);
    let (plan, part) = (desk.plan(&job)?, desk.job_dir(&job)?.join("part.stl"));
    if !part.is_file() {
        return no("this print was made before fins could be placed. Get it ready again first");
    }
    let lines = studio3d_job::lines_of(need(d, "lines")?)?;
    let preset = desk.ask(
        "settings.build",
        json!({"printer_key": plan["printer"], "material": plan["material"], "goal": plan["goal"], "brand": plan["asked"]["brand"],
               "changes": plan["changes"]}),
    )?;
    let Some(node) = crate::serve::program("node") else {
        return no("placing fins by hand needs Node on the computer that runs this app");
    };
    let (script, names) = desk.fins();
    let engine = fins::Engine {
        node: &node,
        script: &script,
        names: &names,
        layer: float(&preset["layer_mm"]).unwrap_or(0.2),
        material: &or_text(&plan["material"]),
        choices: &preset["fins"].as_object().cloned().unwrap_or_default(),
    };
    let drawn = fins::draw(&part, &lines, &engine).map_err(Fail::Value)?;
    Ok(json!({"fins": drawn}))
}

/// Makes the job again with these fins, and with or without the automatic ones.
fn place_fins(desk: &Desk, d: &Value) -> Res {
    let job = text(need(d, "job")?);
    let (plan, lines) = (desk.plan(&job)?, studio3d_job::lines_of(need(d, "lines")?)?);
    let a = &plan["asked"];
    let path = shop::source_of(&desk.job_dir(&job)?, &desk.uploads)?;
    let _turn = desk.turn();
    desk.prepare(
        json!({"path": path, "printer": plan["printer"], "material": plan["material"], "goal": plan["goal"], "pull": a["pull"],
               "fins": yes(d, "automatic", yes(a, "fins", true)), "brand": a["brand"], "orient": yes(a, "orient", true),
               "changes": plan["changes"], "into": job, "own_fins": lines}),
    )
}

// ---- a person's yes

fn waiting(desk: &Desk, job: &Path) -> Res {
    desk.ask("printer.waiting", json!({"job_dir": job}))
}

fn ask_start(desk: &Desk, printer: &Value, job: &Path, slot: &Value, slots: &Value) -> Res {
    desk.ask(
        "printer.request_start",
        json!({"name": printer, "job_dir": job, "slot": slot, "slots": slots}),
    )
}

/// The yes and the start, in one place: from the page, or for an agent whose person flipped its switch for prints.
fn start(desk: &Desk, job: &Path, ticket: &Value) -> Res {
    let asked = waiting(desk, job)?;
    desk.ask("printer.approve", json!({"job_dir": job, "ticket_id": ticket}))?;
    if let Some(printer) = some(&asked, "printer") {
        // who starts it, for the notice when it ends
        let plan = studio3d_prints::json_file(&job.join("plan.json")).unwrap_or_default();
        let title = at(&about::read(job, &plan), "name").clone();
        told(
            desk,
            "notices.started",
            json!({"printer": printer, "title": title, "home": desk.home, "job": file_name(job)}),
        );
    }
    let done = desk.ask("printer.start", json!({"job_dir": job}))?;
    super::calibrate::started(desk, &file_name(job));
    Ok(done)
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private {
        return None;
    }
    let desk = &r.desk;
    if asked.starts_with("GET /files/") {
        return Some(Ok(file(r)));
    }
    if asked == "GET /api/upload" {
        let there = desk.upload_path(r.q("name"));
        return Some(there.map(|p| Reply::File(p, Heads::of("application/octet-stream"))));
    }
    let sent = |go: &dyn Fn(&Value) -> Res| r.json().and_then(|d| go(&d));
    let object = |go: &dyn Fn(&Obj) -> Res| r.json().and_then(|d| go(d.as_object().unwrap_or(&Obj::new())));
    let folder = |d: &Value| desk.job_dir(&text(need(d, "job")?));
    let done = match asked {
        "GET /api/home" => home(desk),
        "GET /api/jobs" => jobs(desk).map(|all| json!({"jobs": all})),
        "POST /api/job/edit" => object(&|d| edit(&desk.prints(), d)),
        "POST /api/jobs/hide" => object(&|d| hide(&desk.prints(), d)),
        "POST /api/jobs/delete" => object(&|d| delete(desk, d)),
        "GET /api/slicer" => slicer(desk.ctx()),
        "POST /api/slicer/orcaslicer" => sent(&|d| {
            if d["on"] == true {
                orca::set_up(desk.ctx(), false)
            } else {
                orca::remove(desk.ctx())
            }
        }),
        "POST /api/upload" => upload(r),
        "POST /api/prepare" => r.json().and_then(|d| prepare(desk, d)),
        "POST /api/prints/sliced" => sent(&|d| {
            let plan = keep_sliced(desk, &desk.upload_path(&text(need(d, "upload")?))?, d)?;
            Ok(json!({"job": plan["job"], "plates": plan["plates"]}))
        }),
        "GET /api/prepare" => work::how(&desk.out, r.q("work")),
        "POST /api/prints/tune" => r.json().and_then(|mut d| {
            need(&d, "rule")?;
            let id = take(&mut d, "work");
            work::work(desk, id.as_deref(), d)
        }),
        "POST /api/fins/try" => sent(&|d| try_fins(desk, d)),
        "POST /api/fins/place" => sent(&|d| place_fins(desk, d)),
        "POST /api/open" => sent(&|d| open_in_studio(&folder(d)?)),
        "POST /api/open-connect" => sent(&|d| open_in_connect(&folder(d)?)),
        "POST /api/print/request" => sent(&|d| ask_start(desk, need(d, "name")?, &folder(d)?, &d["slot"], &d["slots"])),
        "POST /api/print/approve" => sent(&|d| start(desk, &folder(d)?, need(d, "ticket")?)),
        "POST /api/print/refuse" => sent(&|d| {
            desk.ask("printer.refuse", json!({"job_dir": folder(d)?}))?;
            Ok(json!({"refused": true}))
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}

// ---- for agents

const BRIEF: [&str; 16] = [
    "job",
    "name",
    "note",
    "printer",
    "material",
    "goal",
    "changes",
    "size_mm",
    "slice",
    "colors",
    "color_cost",
    "issues",
    "warnings",
    "waiting",
    "made",
    "hidden",
];

fn few(j: &Value, keys: &[&str]) -> Value {
    Value::Object(keys.iter().map(|k| ((*k).into(), j[*k].clone())).collect())
}

fn overview(c: &Call) -> Res {
    let (desk, ctx) = (&c.desk, c.desk.ctx());
    let all = jobs(desk)?;
    let waits: Vec<Value> = all
        .iter()
        .filter(|j| truthy(&j["waiting"]))
        .map(|j| {
            let mut out = json!({"job": j["job"]});
            for (k, v) in j["waiting"].as_object().into_iter().flatten() {
                out[k] = v.clone();
            }
            out
        })
        .collect();
    let mut connected: Obj = desk
        .ask("keys.status", json!({}))?
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.clone(), v["connected"].clone()))
        .collect();
    connected.insert(
        "thingiverse".into(),
        studio3d_maker::keys::get(ctx, "thingiverse")?
            .is_some_and(|k| !k.is_empty())
            .into(),
    );
    let blender = engines::status(ctx);
    let blender = if blender["ready"] == true {
        json!("ready")
    } else if blender["possible"] == true {
        json!("the first use asks the person to set it up")
    } else {
        json!(false)
    };
    let here = desk.may("admin");
    let open: Vec<&str> = [("studio", here && can_open(ctx)), ("connect", here && can_connect())]
        .into_iter()
        .filter_map(|(n, can)| can.then_some(n))
        .collect();
    let known = studio3d_spools::known::known(ctx, "lines")?;
    let lines = |b: &str| {
        let own = each(&known).filter(|x| or_text(&x["brand"]).eq_ignore_ascii_case(b));
        own.map(|x| x["line"].clone()).collect::<Vec<_>>()
    };
    let choices = |which: &str, k: &str| -> Res<Obj> {
        let all = studio3d_settings::choices(ctx, which)?;
        Ok(all.into_iter().map(|(name, v)| (name, v[k].clone())).collect())
    };
    let recent: Vec<Value> = all
        .iter()
        .take(5)
        .map(|j| few(j, &["job", "name", "printer", "material", "goal"]))
        .collect();
    Ok(json!({
        "printers": shop::my_printers(&desk.work()?)?["printers"],
        "recent_prints": recent,
        "waiting_for_the_person": {"prints": waits, "questions": studio3d_maker::asks::pending(&desk.maker())?, "answer_at": c.page("/")},
        "connected": connected,
        "shape_model_engines": {"sculta": true, "blender": blender},
        "can_slice": slice::studio(ctx).is_some(),
        "slicers": slicers(ctx)?,
        "can_open": open,
        "choices": {"goal": choices("goals", "about")?, "brands_with_own_settings": {"ELEGOO": lines("ELEGOO"), "SUNLU": lines("SUNLU")},
                    "plate_mm": choices("printers", "bed")?}}))
}

fn prepare_for(c: &Call, a: &Obj) -> Res<Out> {
    let (desk, get) = (&c.desk, |k: &str| at(a, k));
    if get("file").is_null() == get("project").is_null() {
        return no("give either file or project");
    }
    let mut name = get("name").clone();
    let path = if truthy(get("project")) {
        let (path, label) = super::maker::project_model(c, &text(get("project")))?;
        if !truthy(&name) {
            name = label.into();
        }
        path
    } else {
        c.file(&word(a, "file", ""))?
    };
    let goal = word(a, "goal", "everyday");
    let plan = {
        let _turn = desk.turn();
        if truthy(get("filaments")) {
            desk.prepare_plate(
                json!({"path": path, "filaments": get("filaments"), "printer": get("printer"), "goal": goal, "name": name,
                       "changes": get("changes"), "arrange": true, "skip": get("skip"), "slicer": get("slicer")}),
            )?
        } else {
            desk.prepare(
                json!({"path": path, "printer": get("printer"), "material": get("material"), "goal": goal, "pull": get("pull"),
                       "fins": yes(&a.clone().into(), "fins", true), "brand": get("brand"), "changes": get("changes"), "saved": get("saved"),
                       "name": name, "skip": get("skip"), "slicer": get("slicer")}),
            )?
        }
    };
    show(c, &plan)
}

/// A print as an agent gets it: with links to its files, its page and a picture.
pub fn show(c: &Call, plan: &Value) -> Res<Out> {
    let job = or_text(&plan["job"]);
    let d = c.desk.job_dir(&job)?;
    let mut out = plan.clone();
    if let Some(o) = out.as_object_mut() {
        for k in ["dir", "files", "advice"] {
            o.shift_remove(k);
        }
    }
    if let Some(advice) = brief(&plan["advice"]) {
        out["advice"] = advice;
    }
    let files = plan["files"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| *k != "preview");
    let files: Vec<_> = files
        .map(|(k, v)| (k.as_str(), d.join(or_text(v)), format!("{job}-{}", or_text(v))))
        .collect();
    out["links"] = c.links(&files);
    out["page"] = c.page(&format!("/prints/{job}")).into();
    with_picture(&out, Some(&d.join("preview.png")))
}

fn list(c: &Call, a: &Obj) -> Res {
    let words = word(a, "search", "").replace('-', " ");
    let limit = int(at(a, "limit")).unwrap_or(20).max(0) as usize;
    let mut all = jobs(&c.desk)?;
    all.retain(|j| {
        let said = format!("{} {} {}", or_text(&j["job"]), or_text(&j["name"]), or_text(&j["note"]));
        all_in(&words, &said.replace('-', " "))
    });
    let shown: Vec<Value> = all.iter().take(limit).map(|j| few(j, &BRIEF)).collect();
    Ok(json!({"jobs": shown, "more": all.len().saturating_sub(limit)}))
}

fn one(c: &Call, job: &str) -> Res<Out> {
    let d = c.desk.job_dir(job)?;
    let mut plan = c.desk.plan(job)?;
    let said = about::read(&d, plan.as_object().unwrap_or(&Obj::new()));
    for (k, v) in said {
        plan[k] = v;
    }
    plan["waiting"] = waiting(&c.desk, &d)?;
    show(c, &plan)
}

fn request(c: &Call, a: &Obj) -> Res {
    let (desk, unit, slot) = (&c.desk, at(a, "unit"), at(a, "slot"));
    if unit.is_null() != slot.is_null() {
        return no("give unit and slot together");
    }
    let (job, printer) = (word(a, "job", ""), at(a, "printer"));
    let d = desk.job_dir(&job)?;
    // moves made somewhere else can do anything the printer can, heat included, so a person looks at them first
    let given = truthy(&desk.plan(&job)?["ready_sliced"]);
    let alone = c.may("prints") && !given;
    if alone && !truthy(at(a, "plate_is_ready")) {
        return no(
            "printing on an old print, or with no build plate on the bed, can damage the printer. Look with printer_camera or \
                   ask the person, then pass plate_is_ready",
        );
    }
    let from = if slot.is_null() {
        Value::Null
    } else {
        json!([unit, slot])
    };
    let r = ask_start(desk, printer, &d, &from, at(a, "slots"))?;
    let filament = if truthy(&r["filaments"]) {
        &r["filaments"]
    } else {
        &r["filament"]
    };
    if alone {
        let mut done = start(desk, &d, &r["ticket"])?;
        c.did(format!("Started {job} on {}", or_text(printer)));
        done["filament"] = filament.clone();
        done["next"] = "Watch the first layers with printer_status and printer_camera; pause if it goes wrong.".into();
        return Ok(done);
    }
    told(
        desk,
        "notices.asks",
        json!({"still": {"folder": d, "ticket": r["ticket"]}, "printer": printer, "home": desk.home, "job": job, "chat": null, "ask": null,
               "paid": false, "looking": 25}),
    );
    let mut out = json!({"filament": filament});
    if truthy(&r["warning"]) {
        out["warning"] = r["warning"].clone();
    }
    out["status"] = "Waiting. The person presses Print in the app; nothing starts until they do.".into();
    out["press_at"] = c.page(&format!("/prints/{job}")).into();
    Ok(out)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let desk = &c.desk;
    let given = || Value::from(a.clone());
    let shown = |plan: Res| plan.and_then(|p| show(c, &p));
    let done = match name {
        "overview" => overview(c),
        "print_sliced" => {
            return Some(c.file(&word(a, "file", "")).and_then(|p| {
                let plan = keep_sliced(desk, &p, &given())?;
                if plan["job"].is_null() {
                    return no(format!(
                        "this file has several plates: {}. Say which one with `plate`",
                        plan["plates"]
                    ));
                }
                show(c, &plan)
            }));
        }
        "print_prepare" => return Some(prepare_for(c, a)),
        "fins_place" if truthy(at(a, "only_try")) => try_fins(desk, &given()).map(|mut r| {
            for w in r["fins"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .filter_map(Value::as_object_mut)
            {
                w.shift_remove("triangles");
            }
            r
        }),
        "fins_place" => {
            let mut d = given();
            if d["automatic"].is_null()
                && let Some(d) = d.as_object_mut()
            {
                d.shift_remove("automatic");
            }
            return Some(shown(place_fins(desk, &d)));
        }
        "print_tune" => return Some(shown(tune(desk, &given()))),
        "prints_list" => list(c, a),
        "print_get" => return Some(one(c, &word(a, "job", ""))),
        "print_request" => request(c, a),
        "print_withdraw" => desk.job_dir(&word(a, "job", "")).and_then(|d| {
            let was = waiting(desk, &d)?;
            desk.ask("printer.refuse", json!({"job_dir": d}))?;
            Ok(json!({"withdrawn": truthy(&was)}))
        }),
        "print_edit" => edit(&desk.prints(), a),
        "prints_hide" => {
            let mut d = a.clone();
            d.entry("on").or_insert(true.into());
            hide(&desk.prints(), &d)
        }
        "prints_delete" => delete(desk, a),
        "print_open" => desk.job_dir(&word(a, "job", "")).and_then(|d| {
            let mut r = if word(a, "app", "studio") == "connect" {
                open_in_connect(&d)?
            } else {
                open_in_studio(&d)?
            };
            if let Some(r) = r.as_object_mut() {
                r.shift_remove("path");
            }
            Ok(r)
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}
