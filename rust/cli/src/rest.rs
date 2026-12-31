//! The commands that are a whole part of the app each: printing, filament, finding models, design tools, templates, the chat's tools,
//! and the app itself. The work is done by the same functions the app calls.

use crate::place::{program, read, words};
use clap::{Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf, absolute},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use studio3d_chat::{call, shop};
use studio3d_designs::{Draft, list::GROUPS};
use studio3d_find::Place;
use studio3d_printers::saved::Printers;
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, or_text, truthy},
};

const MODELS: [&str; 5] = ["stl", "3mf", "obj", "ply", "glb"];

#[derive(Subcommand)]
pub enum Part {
    /// What filament you own, where it is, how much is left
    Spools {
        /// list, sync, add, adopt, update, place, take-out, weigh, use, use-file, dried, archive, restore, get, tag, address, print-used, find
        action: String,
        /// name=value, such as material=PETG color=#ffffff count=6
        values: Vec<String>,
        /// The same as one JSON object
        #[arg(long)]
        json: Option<String>,
    },
    /// Search model sites and bring a model in
    Find {
        action: FindDo,
        /// '{"query": "phone stand"}', '{"link": "https://…"}', '{"model": "123", "file": "456"}' or '{"download": "a.3mf"}'
        #[arg(long, default_value = "{}")]
        json: String,
        #[arg(long, default_value = "output/easy")]
        out: PathBuf,
    },
    /// Ready-made designs: signs, boxes, charms, threads, jigsaws and more
    Tools(Tools),
    /// Templates you make, bring in and share. save reads JSON from the input
    Templates {
        action: TemplatesDo,
        /// A file to add, ids to share, or the id to delete
        #[arg(default_value = "")]
        target: String,
        /// The folder for file names without one
        #[arg(long)]
        uploads: Option<PathBuf>,
    },
    /// The chat's tools. use reads the tool's inputs as JSON
    Maker {
        action: MakerDo,
        /// A tool's name, or the file to attach
        target: Option<String>,
        /// Keeps the versions of one model together
        #[arg(long, default_value = "shared")]
        project: String,
        #[arg(long, default_value = "output/easy")]
        out: PathBuf,
    },
    /// Get a model ready to print, and look after the printers
    Easy(Box<Easy>),
}

#[derive(Clone, Copy, ValueEnum)]
pub enum FindDo {
    Search,
    Show,
    Downloads,
    Import,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TemplatesDo {
    List,
    Guide,
    Save,
    Add,
    Share,
    Delete,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum MakerDo {
    Status,
    Tools,
    Attach,
    Use,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ToolsDo {
    List,
    Show,
    Make,
}

#[derive(Args)]
pub struct Tools {
    action: ToolsDo,
    /// Words to search for, or a tool's id
    target: Option<String>,
    /// Only one kind of tool
    #[arg(long)]
    group: Option<String>,
    /// Its settings as JSON, or - to read them from the input
    #[arg(long, default_value = "{}")]
    params: String,
    #[arg(long)]
    name: Option<String>,
    /// An earlier design to change; give only what changes
    #[arg(long)]
    change: Option<String>,
    #[arg(long, default_value = "output/tools")]
    out: PathBuf,
    /// The folder for file names without one
    #[arg(long)]
    uploads: Option<PathBuf>,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum EasyDo {
    Prepare,
    Settings,
    Serve,
    Downloads,
    Open,
    Printers,
    Status,
    Filaments,
    Camera,
    Pause,
    Resume,
    Cancel,
    Speed,
    Light,
    Dry,
    Discover,
    SetFilament,
    RequestPrint,
}

#[derive(Args)]
pub struct Easy {
    pub action: EasyDo,
    /// A model file, words to search for, a job's folder or a printer's name
    target: Option<String>,
    /// h3c or a1; for request-print the saved printer's name
    #[arg(long, default_value = "h3c")]
    printer: String,
    #[arg(long, default_value = "PLA")]
    material: String,
    /// The filament in words, brand first: "SUNLU PETG"
    #[arg(long)]
    brand: Option<String>,
    #[arg(long, default_value = "everyday", value_parser = ["everyday", "strong", "fast", "pretty"])]
    goal: String,
    /// Where the main force pulls, on the model as it is in its file: 1,0,0
    #[arg(long, allow_hyphen_values = true, value_delimiter = ',')]
    pull: Option<Vec<f64>>,
    /// Change one print or filament setting; repeat for more
    #[arg(long, value_name = "NAME=VALUE")]
    set: Vec<String>,
    /// Settings saved under this name
    #[arg(long)]
    saved: Option<String>,
    /// settings: all of them, not only the everyday ones
    #[arg(long)]
    every: bool,
    #[arg(long)]
    no_fins: bool,
    #[arg(long)]
    no_orient: bool,
    #[arg(long)]
    no_slice: bool,
    /// speed: silent, standard, sport, ludicrous; light: on, off; dry: PETG, stop; set-filament: #rrggbb
    #[arg(long)]
    value: Option<String>,
    /// A slot as unit,slot from `easy filaments`: 0,2
    #[arg(long, value_delimiter = ',')]
    slot: Option<Vec<i64>>,
    #[arg(long)]
    name: Option<String>,
    /// Where to save a camera picture
    #[arg(long)]
    save: Option<PathBuf>,
    #[arg(long, default_value_t = 8765)]
    port: u16,
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    #[arg(long, default_value = "output/easy")]
    out: PathBuf,
}

/// Calls one of the app's functions with these arguments.
fn ask(ctx: &Ctx, name: &str, a: Value) -> Res {
    match a {
        Value::Object(a) => call(ctx, name, &a),
        _ => call(ctx, name, &Obj::new()),
    }
}

fn input() -> Res<String> {
    let mut s = String::new();
    std::io::stdin().read_to_string(&mut s)?;
    Ok(s)
}

fn object(s: &str) -> Res<Obj> {
    serde_json::from_str(s).or_else(|e| no(format!("that isn't one JSON object: {e}")))
}

fn out(p: &Path) -> Res<PathBuf> {
    Ok(absolute(p)?)
}

/// A file name without a folder is one that was sent to the app.
fn there(v: &str, uploads: Option<&Path>) -> Option<PathBuf> {
    let alone = Path::new(v).file_name().is_some_and(|n| n == v) && !Path::new(v).exists();
    uploads.filter(|_| alone && !v.is_empty()).map(|u| u.join(v))
}

pub fn run(ctx: &Ctx, part: &Part) -> Res {
    match part {
        Part::Spools { action, values, json } => spools(ctx, action, values, json.as_deref()),
        Part::Find { action, json, out } => find(ctx, *action, &object(json)?.into(), out),
        Part::Tools(t) => tools(ctx, t),
        Part::Templates {
            action,
            target,
            uploads,
        } => templates(ctx, *action, target, uploads.as_deref()),
        Part::Maker {
            action,
            target,
            project,
            out,
        } => maker(ctx, *action, target.as_deref(), project, out),
        Part::Easy(e) => {
            let r = easy(ctx, e);
            ask(ctx, "printer.close_all", json!({})).ok();
            r
        }
    }
}

// ---- filament

fn spools(ctx: &Ctx, action: &str, values: &[String], more: Option<&str>) -> Res {
    let mut d = object(more.unwrap_or("{}"))?;
    for pair in values {
        let Some((k, v)) = pair.split_once('=') else {
            return no(format!("write {pair:?} as name=value"));
        };
        let v = if v.starts_with('{') {
            object(v)?.into()
        } else {
            v.into()
        };
        d.insert(k.into(), v);
    }
    match action {
        "sync" => {
            let r = sync(ctx, d.get("printer").and_then(Value::as_str));
            ask(ctx, "printer.close_all", json!({})).ok();
            r
        }
        "use-file" => use_file(ctx, &d),
        _ => studio3d_spools::web(ctx, action, &d)
            .unwrap_or_else(|| no(format!("unknown action {action:?}; --help lists them"))),
    }
}

/// What the printer says is in it, kept.
fn sync(ctx: &Ctx, printer: Option<&str>) -> Res {
    let saved = Printers::of(ctx);
    let one = |name: &str| {
        let link = saved.link(name)?;
        ask(
            ctx,
            "track._look",
            json!({"name": name, "raw": link.raw(), "now": link.summary(), "away": 180}),
        )?;
        ask(ctx, "store.sync", json!({"printer": name, "report": link.raw()}))
    };
    if let Some(name) = printer {
        return one(name);
    }
    let (mut done, mut wrong) = (vec![], vec![]);
    for p in ask(ctx, "printer.list_printers", json!({}))?
        .as_array()
        .into_iter()
        .flatten()
    {
        match one(words(&p["name"])) {
            Ok(v) => done.push(v),
            Err(e) => wrong.push(json!({"printer": p["name"], "problem": e.words()})),
        }
    }
    Ok(json!({"refreshed": done, "problems": wrong}))
}

/// Takes what a finished print used from the spools that fed it.
fn use_file(ctx: &Ctx, d: &Obj) -> Res {
    let get = |k: &str| d.get(k).cloned().unwrap_or_default();
    let file = PathBuf::from(or_text(&get("file")));
    let number = |k: &str, usual: f64| match get(k) {
        Value::Null => Ok(usual),
        v => or_text(&v)
            .parse::<f64>()
            .or_else(|_| no(format!("{k} is not a number"))),
    };
    let plate = number("plate", 1.0)? as i64;
    let used = studio3d_ready::slice::usage(&file, plate)?;
    let slots = get("slots");
    let mut usage = vec![];
    for u in &used {
        let slot = &slots[or_text(&u["filament"])];
        if slot.is_null() {
            return no(format!(
                "say which slot fed filament {}: slots={{\"1\": \"0:2\"}}",
                u["filament"]
            ));
        }
        usage.push(json!({"slot": slot, "grams": u["grams"]}));
    }
    let job = match get("job") {
        Value::Null => file.file_name().unwrap_or_default().to_string_lossy().into(),
        v => v,
    };
    let done = number("done", 1.0)?;
    ask(
        ctx,
        "store.use_slots",
        json!({"printer": get("printer"), "job": job, "usage": usage, "done": done}),
    )
}

// ---- finding models

fn find(ctx: &Ctx, action: FindDo, d: &Value, to: &Path) -> Res {
    let downloads = d["downloads"].as_str().map(PathBuf::from);
    let to = out(to)?;
    let place = Place::new(&to, downloads);
    let recent = || ask(ctx, "inbox.recent", json!({"downloads": place.downloads}));
    let with_path = |mut r: Value| {
        if let Some(name) = r["upload"].as_str() {
            r["path"] = json!(place.uploads.join(name));
        }
        r
    };
    match action {
        FindDo::Search => {
            let mut r = studio3d_find::run(ctx, &place, "search", d)?;
            if r["results"].is_array() {
                r["downloads"] = recent()?;
            }
            Ok(r)
        }
        FindDo::Show => studio3d_find::run(ctx, &place, "show", d),
        FindDo::Downloads => recent(),
        FindDo::Import if d["download"].is_string() => {
            let at = json!({"uploads": place.uploads, "added": place.added, "notes": place.notes, "downloads": place.downloads});
            ask(
                ctx,
                "api.use",
                json!({"place": at, "where": "downloads", "file": d["download"], "inside": d["inside"], "page": ""}),
            )
            .map(with_path)
        }
        FindDo::Import => studio3d_find::run(ctx, &place, "import", d).map(with_path),
    }
}

// ---- design tools

fn tools(ctx: &Ctx, t: &Tools) -> Res {
    let target = t.target.as_deref().unwrap_or_default();
    let one = |id: &str| {
        let me = studio3d_designs::first(ctx)?;
        studio3d_designs::list::get(ctx, &me, id)
    };
    match t.action {
        ToolsDo::List => {
            let groups: Obj = GROUPS.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
            Ok(json!({"tools": ask(ctx, "core.find", json!({"query": target, "group": t.group}))?, "groups": groups}))
        }
        ToolsDo::Show => one(target).map(|t| t.public()),
        ToolsDo::Make => {
            let raw = if t.params == "-" { input()? } else { t.params.clone() };
            let mut params = object(&raw)?;
            if t.target.is_some() || t.change.is_none() {
                for p in &one(target)?.params {
                    if studio3d_designs::list::files_of(p).is_some()
                        && let Some(v) = params.get_mut(studio3d_designs::list::name_of(p))
                        && let Some(at) = v.as_str().and_then(|v| there(v, t.uploads.as_deref()))
                    {
                        *v = json!(at);
                    }
                }
            }
            ask(
                ctx,
                "core.make",
                json!({"tool_id": t.target, "params": params, "out": t.out, "name": t.name, "change": t.change, "look": false}),
            )
        }
    }
}

// ---- templates

fn templates(ctx: &Ctx, action: TemplatesDo, target: &str, uploads: Option<&Path>) -> Res {
    let me = studio3d_designs::first(ctx)?;
    match action {
        TemplatesDo::Guide => Ok(json!({"guide": fs::read_to_string(ctx.data.join("templates/GUIDE.md"))?})),
        TemplatesDo::List => {
            let all = studio3d_designs::templates::tools(ctx, &me)?;
            let all = all
                .iter()
                .map(|t| studio3d_designs::templates::details(ctx, &me, &t.id));
            Ok(json!({"templates": all.collect::<Res<Vec<_>>>()?}))
        }
        TemplatesDo::Save => {
            let given = object(&input()?)?;
            let take = [
                "name", "base", "values", "ask", "recipe", "params", "group", "blurb", "keywords", "change",
            ];
            let mut d: Obj = given
                .into_iter()
                .filter(|(k, v)| take.contains(&k.as_str()) && !v.is_null())
                .collect();
            for (_, v) in d.get_mut("values").and_then(Value::as_object_mut).into_iter().flatten() {
                if let Some(at) = v.as_str().and_then(|v| there(v, uploads)).filter(|p| p.is_file()) {
                    *v = json!(at);
                }
            }
            for k in ["blurb", "keywords"] {
                d.entry(k).or_insert_with(|| "".into());
            }
            let mut r = ask(ctx, "templates.save", d.into())?;
            let at = ask(ctx, "templates.folder", json!({"tid": r["id"]}))?;
            let picture = Path::new(words(&at[0])).join("picture.webp");
            r["picture"] = json!(picture.is_file().then_some(picture));
            Ok(r)
        }
        TemplatesDo::Add => {
            let path = absolute(target)?;
            let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if MODELS.contains(&ext.as_str()) {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let made = ask(
                    ctx,
                    "templates.save",
                    json!({"name": name, "base": "any_model", "values": {"model": path}, "ask": ["tall", "copies"], "blurb": "", "keywords": ""}),
                )?;
                return Ok(json!({"added": [made]}));
            }
            if !path.is_file() {
                return no(format!("there is no file {target}"));
            }
            ask(
                ctx,
                "templates._unpacked",
                json!({"path": path, "who": null, "name": "", "shared": false}),
            )
        }
        TemplatesDo::Share => {
            let ids: Vec<&str> = target.split(',').filter(|x| !x.is_empty()).collect();
            let d = Draft::new()?;
            let name = ask(
                ctx,
                "templates._packed",
                json!({"ids": ids, "all_mine": false, "to": d.join("shared")}),
            )?;
            let to = absolute(Path::new(words(&name)).file_name().unwrap_or_default())?;
            fs::copy(d.join("shared"), &to)?;
            Ok(json!({"file": to}))
        }
        TemplatesDo::Delete => {
            studio3d_designs::templates::delete(ctx, &me, target)?;
            Ok(json!({"deleted": target}))
        }
    }
}

// ---- the chat's tools

fn desk(ctx: &Ctx, to: &Path, project: &str) -> Res {
    let to = out(to)?;
    let fins = json!({"node": program(&["node"]), "script": ctx.data.join("easy/vendor/support-fins.mjs"), "names": ctx.data.join("data/fin_settings.json")});
    Ok(json!({"root": to.join("_maker"), "chat": project, "out": to, "home": "main", "fins": fins}))
}

fn maker(ctx: &Ctx, action: MakerDo, target: Option<&str>, project: &str, to: &Path) -> Res {
    let target = target.unwrap_or_default();
    match action {
        MakerDo::Status => Ok(json!({"extras": ask(ctx, "keys.status", json!({}))?})),
        MakerDo::Tools => {
            let mut all = read(&ctx.data.join("maker/chat.json"))?["tools"].take();
            if let Some(a) = all.as_array_mut() {
                a.retain(|t| !shop::NAMES.contains(&words(&t["name"]))); // those have tools of their own for agents
            }
            Ok(json!({"tools": all}))
        }
        MakerDo::Attach => {
            let path = absolute(target)?;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            ask(
                ctx,
                "chat.attach",
                json!({"root": out(to)?.join("_maker"), "name": name, "path": path}),
            )
        }
        MakerDo::Use => {
            let known = read(&ctx.data.join("maker/chat.json"))?["tools"].take();
            let known = known.as_array().into_iter().flatten().any(|t| t["name"] == target);
            if !known || shop::NAMES.contains(&target) {
                return no(format!("no tool called {target:?}"));
            }
            let raw = input()?;
            let inputs = object(if raw.trim().is_empty() { "{}" } else { &raw })?;
            let may = json!([
                "admin", "prints", "filament", "settings", "share", "agents", "chat", "credits"
            ]);
            // it can't spend: a paid step answers with what the person has to agree to in the app
            let id = ask(
                ctx,
                "chat.start",
                json!({"desk": desk(ctx, to, project)?, "wait": false, "tool": target, "inputs": inputs, "may": may, "spend": false}),
            )?;
            let r = loop {
                let e = ask(
                    ctx,
                    "chat.next",
                    json!({"id": id, "seconds": 1, "stopped": false, "may": may, "spend": false}),
                )?;
                if e["type"] == "result" {
                    break e;
                }
            };
            if let Some(q) = r["ask"].as_object() {
                let cost = q.get("cost").filter(|c| truthy(c)).map_or("free".into(), or_text);
                return no(format!(
                    "The person has to say yes first, on the app's own page: {} ({cost}). Once they have, call this again with the same inputs.",
                    or_text(&q["text"])
                ));
            }
            if r["kind"].is_string() {
                return Err(Fail::Runtime(or_text(&r["why"])));
            }
            Ok(json!({"content": r["value"]}))
        }
    }
}

// ---- printing

/// outer_wall_speed=60: each name belongs to the print, to the filament or to the fins.
fn changes(ctx: &Ctx, given: &[String]) -> Res {
    let known = read(&ctx.data.join("data/bambu_settings.json"))?;
    let fins = read(&ctx.data.join("data/fin_settings.json"))?;
    let mut out = json!({"process": {}, "filament": {}, "fins": {}});
    for pair in given {
        let found = pair.split_once('=').and_then(|(k, v)| {
            let of = [
                ("process", &known["process"]),
                ("filament", &known["filament"]),
                ("fins", &fins),
            ];
            of.into_iter()
                .find(|(_, all)| all.get(k).is_some())
                .map(|(kind, _)| (kind, k, v))
        });
        let Some((kind, k, v)) = found else {
            return no(format!("{pair:?}: use name=value, with a name from `easy settings`"));
        };
        out[kind][k] = v.into();
    }
    Ok(out)
}

fn easy(ctx: &Ctx, e: &Easy) -> Res {
    let target = || match &e.target {
        Some(t) => Ok(t.as_str()),
        None => no("which one? Name it after the action"),
    };
    let control = |what: &str| {
        ask(
            ctx,
            "printer.control",
            json!({"name": target()?, "action": what, "value": e.value}),
        )
    };
    let look = |what: &str| {
        ask(
            ctx,
            "printer.read",
            json!({"name": target()?, "what": what, "save_path": e.save}),
        )
    };
    match e.action {
        EasyDo::Prepare => {
            let mut a = json!({"path": absolute(target()?)?, "printer": e.printer, "material": e.material, "goal": e.goal, "pull": e.pull, "fins": !e.no_fins,
                               "orient": !e.no_orient, "name": e.name, "do_slice": !e.no_slice, "brand": e.brand, "changes": changes(ctx, &e.set)?, "saved": e.saved});
            for k in ["into", "own_fins", "skip"] {
                a[k] = Value::Null;
            }
            a["one_color"] = false.into();
            ask(
                ctx,
                "chat.prepare",
                json!({"desk": desk(ctx, &e.out, "commands")?, "ask": a}),
            )
        }
        EasyDo::Settings => {
            let s = json!({"printer": e.printer, "material": e.material, "goal": e.goal, "brand": e.brand});
            let changes = changes(ctx, &e.set)?;
            let mut r = ask(ctx, "options.check", json!({"s": s, "changes": changes}))?;
            r["settings"] = ask(
                ctx,
                "options.listing",
                json!({"s": s, "changes": changes, "every": e.every, "search": e.target}),
            )?;
            Ok(r)
        }
        EasyDo::Downloads => {
            Ok(json!({"downloads": ask(ctx, "sources.recent_downloads", json!({"folder": e.target}))?}))
        }
        EasyDo::Open => open(Path::new(target()?)),
        EasyDo::Printers => Ok(json!({"printers": ask(ctx, "printer.list_printers", json!({}))?})),
        EasyDo::Status => look("status"),
        EasyDo::Filaments => look("filaments"),
        EasyDo::Camera => look("camera"),
        EasyDo::Pause => control("pause"),
        EasyDo::Resume => control("resume"),
        EasyDo::Cancel => control("cancel"),
        EasyDo::Speed => control("speed"),
        EasyDo::Light => control("light"),
        EasyDo::Dry => control("dry"),
        EasyDo::Discover => {
            let found = match &e.target {
                Some(host) => json!([ask(ctx, "discover.at", json!({"host": host}))?]),
                None => ask(ctx, "discover.find", json!({"timeout": 6}))?,
            };
            Ok(json!({"printers": found}))
        }
        EasyDo::SetFilament => {
            let Some([unit, slot]) = e.slot.as_deref() else {
                return no("give --slot as unit,slot, for example 0,2");
            };
            let color = e.value.as_deref().unwrap_or_default();
            ask(
                ctx,
                "printer.set_filament",
                json!({"name": target()?, "unit": unit, "slot": slot, "material": e.material, "color": color}),
            )
        }
        EasyDo::RequestPrint => ask(
            ctx,
            "printer.request_start",
            json!({"name": e.printer, "job_dir": absolute(target()?)?, "slot": e.slot, "slots": null}),
        ),
        EasyDo::Serve => no("use `studio3d app serve`"),
    }
}

/// Hands a print to Bambu Studio's own window, where the person looks at it and prints.
fn open(dir: &Path) -> Res {
    let Some(path) = ["print.gcode.3mf", "print.stl"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
    else {
        return no("prepare the model first");
    };
    let Some(open) = program(&["open"]) else {
        return Ok(json!({"opened": false, "path": path, "reason": "open this file in Bambu Studio yourself"}));
    };
    let r = Command::new(open).args(["-a", "BambuStudio"]).arg(&path).output()?;
    let mut said = json!({"opened": r.status.success(), "path": path});
    if !r.status.success() {
        said["reason"] = String::from_utf8_lossy(&r.stderr).trim().into();
    }
    Ok(said)
}

// ---- the app itself

/// Forgets who may sign in. Printers, prints and keys stay.
pub fn reset(ctx: &Ctx) -> Res {
    for end in ["", "-wal", "-shm"] {
        match fs::remove_file(ctx.config.join(format!("accounts.db{end}"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(json!({"next": "restart the app, then create your account again. Printers, prints and keys are kept"}))
}

/// A link with which the first account chooses a new password.
pub fn password(ctx: &Ctx, port: u16) -> Res {
    let mut b = [0u8; 24];
    fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    let code: String = b.iter().map(|b| format!("{b:02x}")).collect();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let kept = json!({"code": code, "until": now + 3600});
    keep::write(&ctx.config.join("owner-link"), kept.to_string(), keep::PRIVATE)?;
    let base = env::var("STUDIO3D_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .unwrap_or(format!("http://localhost:{port}"));
    Ok(
        json!({"open": format!("{}/welcome#join=main.{code}", base.trim_end_matches('/')),
              "next": "open this within an hour to choose a new password for the first account"}),
    )
}
