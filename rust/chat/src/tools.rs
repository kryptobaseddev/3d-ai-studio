//! Making and changing the model of a chat: scripts, settings, files, sculptures and pictures.

use crate::{
    attach, data, fits, shape, shop,
    work::{Kept, Work, digest, hex, picture, read, words},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use studio3d_designs::{list, origin, script};
use studio3d_job::{keep_laid, laid_out, slugify};
use studio3d_maker::{costs, engines, extras, keys, meshy};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, or_text, repr, text, truthy},
};

const GONE: &str = "The template it was made with is no longer here, so its settings can't be opened.";
/// what Blender finds in the exchange folder
const CURRENT: &str = "current-model.stl";

/// What a tool answers with: words and pictures, as Claude takes them.
pub type Blocks = Vec<Value>;

pub fn runtime<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

fn object(v: Value) -> Obj {
    match v {
        Value::Object(o) => o,
        _ => Obj::new(),
    }
}

/// Puts more facts into the words an answer starts with. Nulls are left out.
fn add(blocks: &mut Blocks, more: Value) -> Res<()> {
    let first = blocks
        .first_mut()
        .ok_or_else(|| Fail::Broken("an empty answer".into()))?;
    let mut said: Value = serde_json::from_str(first["text"].as_str().unwrap_or_default()).map_err(shape::broken)?;
    for (k, v) in object(more) {
        if !v.is_null() {
            said[k] = v;
        }
    }
    *first = words(&said);
    Ok(())
}

fn note_in(path: &Path, line: &str) -> Res<()> {
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    Ok(f.write_all(format!("{line}\n").as_bytes())?)
}

fn is_id(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The settings a script comes with, each value read as its kind says.
fn dials(given: &Value) -> Res {
    let mut all = given.as_array().cloned().unwrap_or_default();
    for s in &mut all {
        s["value"] = read(s, &s["value"].clone())?;
    }
    let mut names: Vec<String> = all.iter().map(|s| text(&s["key"])).collect();
    names.sort_unstable();
    names.dedup();
    if names.len() < all.len() {
        return no("two settings have the same key");
    }
    Ok(all.into())
}

/// A script and what it needs to run again.
struct Script {
    script: String,
    sliders: Value,
    pieces: i64,
    engine: Option<String>,
    start: Option<PathBuf>,
}

impl Script {
    fn of(made: &Obj) -> Self {
        let word = |k: &str| Some(or_text(at(made, k))).filter(|w| !w.is_empty());
        Self {
            script: word("script").unwrap_or_default(),
            sliders: at(made, "sliders").clone(),
            pieces: at(made, "pieces").as_i64().unwrap_or(1),
            engine: word("engine"),
            start: word("start").map(PathBuf::from),
        }
    }
}

pub fn guide(work: &Work, engine: &str, topic: Option<&str>) -> Res<String> {
    let d = data::chat(&work.ctx)?;
    let said = |k: &str| or_text(&d["guides"][k]);
    if engine == "sculta" {
        let more = engines::guide(&work.ctx, topic.unwrap_or("short"))?;
        return Ok(if topic.is_some() {
            or_text(&more)
        } else {
            said("sculta") + &or_text(&more)
        });
    }
    Ok(if engines::ready(&work.ctx, "blender") {
        said("blender")
    } else {
        "Blender isn't set up yet. Your first shape_model call with it asks the person, and then the app sets it up by itself.\n\n".to_string()
            + &said("blender")
    })
}

impl Work {
    /// Runs one tool for Claude or another agent.
    pub fn run(&self, name: &str, a: &Value) -> Res<Blocks> {
        let d = data::chat(&self.ctx)?;
        let Some(t) = d["tools"].as_array().into_iter().flatten().find(|t| t["name"] == name) else {
            return no(format!("no tool called {name}"));
        };
        fits::fits(a, &t["input_schema"])?;
        if let Some(right) = shop::needs(name, a) {
            self.line.need(right)?;
        }
        let number = |k: &str| a[k].as_f64();
        let said = |k: &str| a[k].as_str();
        let one = |v: Value| Ok(vec![words(&v)]);
        match name {
            "build_model" => self.build(a),
            "shape_model" => self.freeform(a),
            "modelling_guide" => Ok(vec![
                json!({"type": "text", "text": guide(self, &or_text(&a["engine"]), said("topic"))?}),
            ]),
            "set_sliders" => self.show(&self.adjust(&object(a["values"].clone()))?, Obj::new()),
            "name_model" => one(json!({"name": self.call_it(&or_text(&a["name"]))?["name"]})),
            "open_model" => self.look_at(said("source")),
            "measure_model" => {
                let now = self.info(None)?;
                let sizes = studio3d_shape::sizes(&shape::load(&self.path(&now))?, number("slice_at_mm"))
                    .map_err(Fail::Value)?;
                let mut out = json!({"version": now["version"]});
                object(sizes).into_iter().for_each(|(k, v)| out[k] = v);
                one(out)
            }
            "compare_model" => {
                let now = self.info(None)?;
                if a["version"] == now["version"] {
                    return no("that is the current model; give an earlier version");
                }
                let was = shape::load(&self.path(&self.info(a["version"].as_i64())?))?;
                one(studio3d_shape::compare(&was, &shape::load(&self.path(&now))?).map_err(Fail::Value)?)
            }
            "joint_test" => one(studio3d_joints::sizes(&object(a.clone())).map_err(Fail::Value)?),
            "swing_test" | "bend_test" => {
                let (s, a) = (shape::load(&self.path(&self.info(None)?))?, object(a.clone()));
                let said = if name == "swing_test" {
                    studio3d_joints::swing_in(&s, None, &a)
                } else {
                    studio3d_joints::bend(&s, &a)
                };
                one(said.map_err(Fail::Value)?)
            }
            "use_file" => self.use_file(&or_text(&a["file"]), number("longest_mm"), said("inside")),
            "sculpt" => self.sculpt(
                number("longest_mm").unwrap_or_default(),
                said("attachment"),
                said("words"),
                said("task"),
            ),
            "make_picture" => self.make_picture(&or_text(&a["words"]), said("start"), said("task")),
            "resize_model" => {
                let now = self.info(None)?;
                let mut s = shape::load(&self.path(&now))?;
                shape::resize(&mut s, number("longest_mm").unwrap_or_default())?;
                let k = Kept {
                    name: text(&now["name"]),
                    how: "resized",
                    pieces: now["pieces"].as_i64().unwrap_or(1),
                    ..Kept::default()
                };
                self.show(&self.keep(s, k)?, Obj::new())
            }
            "look_up" => one(json!({"rules": self.ask("kb.search", json!({"query": a["question"], "k": 4}))?})),
            "extra_tools" => one(self.extra_tools(&or_text(&a["service"]))?),
            "use_extra" => self.use_extra(&or_text(&a["service"]), &or_text(&a["tool"]), &a["inputs"]),
            "get_ready_to_print" => one(self.get_ready(a)?),
            _ => shop::run(self, name, a),
        }
    }

    fn build(&self, a: &Value) -> Res<Blocks> {
        let name = or_text(&a["name"]);
        self.doing(format!("Building {name}"));
        let made = Script {
            script: or_text(&a["script"]),
            sliders: dials(&a["sliders"])?,
            pieces: a["pieces"].as_i64().unwrap_or(1),
            engine: None,
            start: None,
        };
        self.show(&self.of_script(made, name, "script", Obj::new())?, Obj::new())
    }

    /// Runs a script in the engine it was written for, and keeps what it made.
    fn of_script(&self, made: Script, name: String, how: &'static str, mut more: Obj) -> Res {
        let each = made.sliders.as_array().into_iter().flatten();
        let params = Value::Object(each.map(|s| (text(&s["key"]), s["value"].clone())).collect());
        let (s, note) = if let Some(engine) = &made.engine {
            let into = Folder::new()?;
            let job = engines::Job::new(&made.script, &params, made.start.as_deref(), 240.0);
            let got = engines::run(&self.ctx, engine, job, &into.0)?;
            let said = or_text(&got["said"]);
            let files = got["files"].as_array().into_iter().flatten();
            let mut parts = vec![];
            for f in files {
                let p = studio3d_ready::open::open(&into.0.join(or_text(f))).map_err(Fail::Value)?;
                if !p.faces.is_empty() {
                    parts.push(p);
                }
            }
            if parts.is_empty() {
                let brief: String = said.chars().take(500).collect();
                let said = if said.is_empty() {
                    String::new()
                } else {
                    format!(". It printed: {brief}")
                };
                return no(format!("the script ran but left no solid to print{said}"));
            }
            more.insert("engine".into(), engine.clone().into());
            let printed: String = said.trim().chars().take(3000).collect();
            if !printed.is_empty() {
                more.insert("printed".into(), printed.into());
            }
            studio3d_shape::join(parts).map_err(Fail::Value)?
        } else {
            (script::run(&self.ctx, &made.script, &params, 90.0, 80)?.shape, None)
        };
        let start = if made.engine.is_some() { made.start } else { None };
        self.keep(
            s,
            Kept {
                name,
                how,
                pieces: made.pieces,
                notes: vec![note],
                script: Some(made.script),
                sliders: made.sliders,
                start,
                more,
                ..Kept::default()
            },
        )
    }

    fn freeform(&self, a: &Value) -> Res<Blocks> {
        let (engine, name) = (or_text(&a["engine"]), or_text(&a["name"]));
        let called = if engine == "blender" { "Blender" } else { "Sculta" };
        self.doing(format!("Shaping {name} in {called}"));
        let d = data::chat(&self.ctx)?;
        let build = d["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|t| t["name"] == "build_model");
        if let (Some(t), true) = (build, a["sliders"].is_array()) {
            fits::fits(&a["sliders"], &t["input_schema"]["properties"]["sliders"])?;
        }
        let sliders = dials(&a["sliders"])?;
        if engine == "blender"
            && !engines::ready(&self.ctx, "blender")
            && engines::status(&self.ctx)["possible"] == true
        {
            self.line.need("admin")?;
            self.yes(
                "Set up Blender on the computer running this app? It downloads about 430 MB and takes 1 GB. It works by itself, with no window.",
                "set up blender",
                None,
                true,
                Obj::new(),
            )?;
            self.doing("Setting up Blender. This takes a few minutes");
            engines::set_up(&self.ctx, true);
            if !engines::ready(&self.ctx, "blender") {
                let why = or_text(&engines::status(&self.ctx)["text"]);
                return runtime(if why.is_empty() {
                    "Blender couldn't be set up".into()
                } else {
                    why
                });
            }
            self.doing(format!("Shaping {name} in Blender"));
        }
        let start = if a["change_current"] == true {
            Some(self.path(&self.info(None)?))
        } else {
            None
        };
        let made = Script {
            script: or_text(&a["script"]),
            sliders,
            pieces: a["pieces"].as_i64().unwrap_or(1),
            engine: Some(engine),
            start,
        };
        self.show(&self.of_script(made, name, "script", Obj::new())?, Obj::new())
    }

    /// New values for the settings of the current model.
    pub fn adjust(&self, values: &Obj) -> Res {
        let now = self.info(None)?;
        let mut known: Vec<String> = self.params(&now)?.iter().map(|p| text(&p["name"])).collect();
        known.sort_unstable();
        if known.is_empty() {
            let why = or_text(&self.adjustable(&now)?["why"]);
            return no(if why.is_empty() {
                "this model has no settings".into()
            } else {
                why
            });
        }
        let mut extra: Vec<&String> = values.keys().filter(|k| !known.contains(k)).collect();
        extra.sort_unstable();
        if let Some(k) = extra.first() {
            return no(format!(
                "there is no setting called {}; there are {}",
                repr(&k.as_str().into()),
                known.join(", ")
            ));
        }
        let name = text(&now["name"]);
        if truthy(&now["design"]) {
            let mut params = object(now["design"]["params"].clone());
            params.extend(values.clone());
            return self.make(&text(&now["design"]["tool"]), &params, Some(&name), Obj::new());
        }
        let mut sliders = now["sliders"].clone();
        for s in sliders.as_array_mut().into_iter().flatten() {
            if let Some(v) = values.get(&text(&s["key"])) {
                s["value"] = read(s, v)?;
            }
        }
        let mut made = Script::of(&origin::of_folder(&self.folder(&now)).unwrap_or_default());
        made.sliders = sliders;
        made.pieces = now["pieces"].as_i64().unwrap_or(1);
        self.of_script(made, name, "sliders", Obj::new())
    }

    /// The person moved a setting. While they keep moving, only the newest two of these versions are kept. `by_hand` is the version
    /// they started from.
    pub fn by_hand(&self, values: &Obj) -> Res {
        let before = self.info(None)?;
        let was = before["by_hand"].as_i64().filter(|v| *v > 0);
        self.hand.set(was.or(before["version"].as_i64()));
        let made = self.adjust(values);
        self.hand.set(None);
        let info = made?;
        if was.is_some() {
            let now = before["version"].as_i64().unwrap_or_default();
            if let Some(old) = self.versions().into_iter().rfind(|v| *v < now)
                && truthy(&self.info(Some(old))?["by_hand"])
            {
                fs::remove_dir_all(self.dir.join(format!("v{old}"))).ok(); // one too many does no harm
            }
        }
        Ok(info)
    }

    /// Makes a ready-made design the current model. One that gives an answer gives just that.
    pub fn make(&self, tool: &str, params: &Obj, name: Option<&str>, more: Obj) -> Res {
        let out = self.dir.join("design");
        fs::remove_dir_all(&out).ok(); // there may be none
        let r = {
            let _turn = crate::line::Turn::of(crate::line::WORK);
            let ask = studio3d_designs::make::Ask {
                tool: Some(tool),
                params,
                out: &out,
                name: None,
                change: None,
                look: false,
            };
            studio3d_designs::make::make(&self.ctx, &self.me, &ask)?
        };
        let files = &r["files"];
        let Some(stl) = files["stl"].as_str() else {
            let mut r = object(r);
            for k in ["dir", "params", "files"] {
                r.shift_remove(k);
            }
            return Ok(r.into());
        };
        let folder = PathBuf::from(or_text(&r["dir"]));
        let made = folder.join(stl);
        let s = shape::load(&made)?;
        let parts = r["parts"].as_array().cloned().unwrap_or_default();
        let mut colors: Vec<String> = parts.iter().map(|p| text(&p["color"])).collect();
        colors.sort_unstable();
        colors.dedup();
        let notes = [&r["notes"], &r["warnings"]]
            .into_iter()
            .flat_map(|l| l.as_array().into_iter().flatten());
        let t = list::made_with(&self.ctx, &self.me, tool, params)?;
        // the few Claude hears about each time
        let few = t.params.iter().filter_map(|p| {
            let v = &r["params"][list::name_of(p)];
            let plain = ["number", "integer"].contains(&list::kind_of(p)) && !truthy(at(p, "advanced")) && !truthy(at(p, "show_if"));
            (plain && !at(p, "min").is_null() && !at(p, "max").is_null() && !v.is_null()).then(|| {
                json!({"key": p["name"], "label": at(p, "label"), "value": v, "min": p["min"], "max": p["max"], "unit": or_text(at(p, "unit"))})
            })
        });
        let sliders: Vec<Value> = few.take(6).collect();
        let short = |p: &Value| json!({"name": p["name"], "color": p["color"], "size_mm": p["size_mm"]});
        let mut all = json!({"design": {"tool": tool, "params": r["params"]}, "colors": colors.len(),
                             "parts": parts.iter().take(12).map(short).collect::<Vec<_>>()});
        object(more.into()).into_iter().for_each(|(k, v)| all[k] = v);
        let ready = [("model.glb", "glb"), ("preview.png", "preview"), ("color.3mf", "3mf")];
        let ready = ready.into_iter().filter(|(n, _)| *n != "color.3mf" || colors.len() > 1);
        let info = self.keep(
            s.clone(),
            Kept {
                name: name.map_or_else(|| text(&r["name"]).replace('-', " "), String::from),
                how: "design",
                pieces: s.pieces().max(1) as i64,
                notes: notes.map(|n| Some(text(n))).collect(),
                sliders: sliders.into(),
                files: ready
                    .filter_map(|(n, k)| Some((n, folder.join(files[k].as_str()?))))
                    .collect(),
                more: object(all),
                ..Kept::default()
            },
        )?;
        if laid_out(&made) {
            keep_laid(&self.path(&info))?;
        }
        Ok(info)
    }

    fn import(&self, path: &Path, name: &str, how: &'static str, longest: Option<f64>, fuse: bool) -> Res<Blocks> {
        let mut s = shape::load(path)?;
        if let Some(mm) = longest.filter(|mm| *mm != 0.0) {
            shape::resize(&mut s, mm)?;
        }
        let (mut s, first) = shape::make_solid(s)?;
        let mut notes = vec![first];
        if fuse {
            let (one, note) = shape::one_piece(s)?;
            s = one;
            notes.push(note);
        }
        let pieces = if fuse { 1 } else { s.pieces().max(1) as i64 };
        if shape::extents(&s).iter().all(|x| *x < 5.0) {
            notes.push(Some(
                "This is tiny. It was probably saved in meters or inches: ask how big it should be, then resize."
                    .into(),
            ));
        }
        let k = Kept {
            name: name.into(),
            how,
            pieces,
            notes,
            ..Kept::default()
        };
        self.show(&self.keep(s, k)?, Obj::new())
    }

    /// Brings in something the person already has. Its settings or script come along if it has them.
    pub fn open(&self, source: &str, params: &Obj) -> Res {
        let mut opened = json!({"from": source});
        let (kind, name) = source.split_once(':').unwrap_or((source, ""));
        let mut how = "file";
        let (made, path, name) = match kind {
            "version" => {
                let Ok(v) = name.parse::<i64>() else {
                    return no("give the number of the version");
                };
                let mut old = self.info(Some(v))?;
                opened = old["opened"].take();
                how = match old["how"].as_str() {
                    Some("script") => "script",
                    Some("sliders") => "sliders",
                    Some("design") => "design",
                    Some("meshy") => "meshy",
                    Some("resized") => "resized",
                    _ => "file",
                };
                (
                    origin::of_folder(&self.folder(&old)),
                    Some(self.path(&old)),
                    Some(text(&old["name"])),
                )
            }
            "template" => {
                let t = list::get(&self.ctx, &self.me, name)?;
                let made = json!({"design": {"tool": t.id, "params": params}});
                (Some(object(made)), None, None)
            }
            _ => match origin::locate(self.out(), source) {
                Ok(mut got) => {
                    let made = got[0].take();
                    (
                        made.is_object().then(|| object(made)),
                        Some(PathBuf::from(or_text(&got[1]))),
                        Some(text(&got[2])),
                    )
                }
                // a page showing a design's form calls it design:ID too
                Err(Fail::NoFile(why)) => {
                    if kind != "design" || !list::every(&self.ctx, &self.me)?.iter().any(|t| t.id == name) {
                        return Err(Fail::NoFile(why));
                    }
                    return self.open(&format!("template:{name}"), params);
                }
                Err(e) => return Err(e),
            },
        };
        let mut more = Obj::new();
        more.insert("opened".into(), opened);
        let word = |k: &str| made.as_ref().map(|m| at(m, k)).filter(|v| truthy(v));
        if let Some(d) = word("design")
            && origin::why_not(&self.ctx, &self.me, made.as_ref(), "file")?.is_none()
        {
            let mut all = object(d["params"].clone());
            all.extend(params.clone());
            let r = self.make(&text(&d["tool"]), &all, name.as_deref(), more)?;
            if r["version"].is_null() {
                return no("that one gives an answer, not a model");
            }
            return Ok(r);
        }
        if let (Some(m), true) = (&made, word("script").is_some())
            && word("start").is_none_or(|s| Path::new(&text(s)).exists())
        {
            return self.of_script(Script::of(m), name.unwrap_or_default(), "script", more);
        }
        let path = path.unwrap_or_default();
        let (s, note) = shape::make_solid(shape::load(&path)?)?;
        let k = Kept {
            name: name.unwrap_or_default(),
            how,
            pieces: s.pieces().max(1) as i64,
            notes: vec![note, made.is_some().then(|| GONE.into())],
            more,
            ..Kept::default()
        };
        let info = self.keep(s, k)?;
        if laid_out(&path) {
            keep_laid(&self.path(&info))?;
        }
        Ok(info)
    }

    fn look_at(&self, source: Option<&str>) -> Res<Blocks> {
        let info = match source.filter(|s| !s.is_empty()) {
            Some(s) => {
                self.doing("Opening the model");
                self.open(s, &Obj::new())?
            }
            None => self.info(None)?,
        };
        let mut r = self.show(&info, Obj::new())?;
        let can = self.adjustable(&info)?;
        const KEEP: [&str; 9] = [
            "name", "label", "type", "value", "min", "max", "unit", "choices", "help",
        ];
        let few = |p: &Value| {
            let some = KEEP.iter().filter(|k| !p[**k].is_null() && p[**k] != "");
            Value::Object(some.map(|k| ((*k).into(), p[*k].clone())).collect())
        };
        let mut more = json!({"adjustable": can["yes"], "why": can["why"], "settings": self.params(&info)?.iter().map(few).collect::<Vec<_>>()});
        let script = self.folder(&info).join("script.py");
        if truthy(&info["design"]) {
            let id = repr(&info["design"]["tool"]);
            more["change_with"] = format!("use_design with id {id} and only the settings that change").into();
        } else if script.is_file() {
            let with = if truthy(&info["engine"]) {
                "shape_model"
            } else {
                "build_model"
            };
            more["change_with"] =
                format!("set_sliders for its settings, or {with} with a changed copy of the script").into();
            more["script"] = fs::read_to_string(script)?.into();
        }
        add(&mut r, more)?;
        Ok(r)
    }

    fn use_file(&self, file: &str, longest: Option<f64>, inside: Option<&str>) -> Res<Blocks> {
        self.doing("Opening the 3D file");
        let name = Path::new(file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let path = if is_id(file) {
            let path = attach::find(&self.desk.root, file, inside)?;
            if path.parent() == Some(&self.out().join("_uploads")) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                return self.use_upload(&name, longest);
            }
            path
        } else {
            let path = self.dir.join("blender").join(&name);
            if !path.is_file() {
                return no(format!(
                    "no file called {name} was exported into {}",
                    self.blender_folder()?.display()
                ));
            }
            path
        };
        self.import(&path, &stem(&name), "file", longest, false)
    }

    /// A model that was added or found, as the current one, with whose it is.
    pub fn use_upload(&self, name: &str, longest: Option<f64>) -> Res<Blocks> {
        let path = self.out().join("_uploads").join(name);
        let mut r = self.import(&path, &stem(name), "file", longest, false)?;
        let credit = studio3d_find::attach::credit(self.out(), name);
        let credit = if truthy(&credit) { credit } else { Value::Null };
        add(
            &mut r,
            json!({"source": format!("file:{name}"), "credit": credit, "original": studio3d_find::attach::about_3mf(&path)}),
        )?;
        Ok(r)
    }

    // ---- Meshy

    fn credits(&self, n: i64) -> String {
        let left = meshy::balance(&self.ctx);
        format!(
            "{n} Meshy credits{}",
            if left.is_null() {
                String::new()
            } else {
                format!(" of the {} you have", text(&left))
            }
        )
    }

    /// Writes down what was just started at Meshy.
    fn spent(&self, what: &str, about: &str, task: Option<&str>, n: f64, sure: bool) {
        let mark = fs::read(self.dir.join("agent.json")).ok();
        let mark: Value = mark.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let (chat, agent) = (&*self.desk.chat, mark["agent"].as_str());
        costs::credits(
            &self.ctx,
            &costs::Use {
                what,
                chat,
                about,
                agent,
            },
            task,
            n,
            sure,
        );
    }

    /// The pictures made in this chat.
    fn pictures(&self) -> Vec<String> {
        let all = fs::read_to_string(self.dir.join("pictures.txt")).unwrap_or_default();
        all.split_whitespace().map(String::from).collect()
    }

    fn with_picture(&self, id: Option<&str>) -> Obj {
        id.map_or_else(Obj::new, |id| {
            object(json!({"picture": format!("/api/maker/file?attachment={id}")}))
        })
    }

    fn sculpt(&self, longest: f64, photo: Option<&str>, said: Option<&str>, task: Option<&str>) -> Res<Blocks> {
        if !(1.0..=2000.0).contains(&longest) {
            return no("the longest side must be between 1 and 2000 mm");
        }
        if keys::get(&self.ctx, "meshy")?.is_none() {
            return runtime(
                "Meshy isn't connected. Offer a simpler version built with a script, or tell the person that Meshy can be added in settings (it needs a paid Meshy plan).",
            );
        }
        let photo = photo.filter(|p| !p.is_empty());
        let said = said.filter(|w| !w.trim().is_empty());
        let task = if let Some(t) = task.filter(|t| !t.is_empty()) {
            t.to_string()
        } else {
            let file = photo.map(|p| attach::find(&self.desk.root, p, None)).transpose()?;
            let what = match (&file, said) {
                (Some(f), _) if f.extension().is_none_or(|e| e != "jpg") => {
                    return no("that attachment is a 3D file; use use_file");
                }
                (Some(f), _) => digest(&json!(["sculpt", hex(&Sha256::digest(fs::read(f)?))])),
                (None, Some(w)) => digest(&json!(["sculpt", w])),
                (None, None) => return no("give a photo or words"),
            };
            let ours = photo.is_some_and(|p| self.pictures().iter().any(|x| x == p));
            let text = match (ours, photo) {
                (true, _) => "Turn this picture into a 3D shape with Meshy?",
                (_, Some(_)) => "Make this shape with Meshy? Your photo is sent to Meshy.",
                _ => "Make this shape with Meshy?",
            };
            self.yes(
                text,
                &what,
                Some(&self.credits(data::cost(&self.ctx, "sculpt")?)),
                true,
                self.with_picture(photo),
            )?;
            self.doing("Meshy is sculpting. This takes a few minutes");
            let _paying = meshy::Paying::start()?;
            let file = file.map(|f| f.to_string_lossy().into_owned());
            let task = or_text(&meshy::start(&self.ctx, file.as_deref(), said)?);
            self.emit(json!({"type": "task", "task": task})); // kept, so a restart can't lose what was paid for
            note_in(&self.dir.join("meshy-tasks.txt"), &task)?;
            self.spent(
                "shape",
                said.unwrap_or_default(),
                Some(&task),
                data::cost(&self.ctx, "sculpt")? as f64,
                false,
            );
            task
        };
        let last = Cell::new(-25);
        let progress = |p: i64| {
            if p >= last.get() + 25 {
                last.set(p);
                self.doing(format!("Meshy is sculpting: {p}% done"));
            }
        };
        let plain: String = task
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let glb = self.dir.join(format!("meshy-{plain}.glb"));
        meshy::wait(&self.ctx, &task, &glb, &progress, &|| self.line.stopped()).map_err(|e| with_task(e, &task))?;
        self.doing("Making the shape solid enough to print");
        let name: String = said.unwrap_or("sculpture").chars().take(40).collect();
        self.import(&glb, &name, "meshy", Some(longest), true)
    }

    fn make_picture(&self, said: &str, start: Option<&str>, task: Option<&str>) -> Res<Blocks> {
        if keys::get(&self.ctx, "meshy")?.is_none() {
            return runtime(
                "Meshy isn't connected, and pictures are made there. Describe the idea in words, or build a simple version right away. The person can add Meshy in settings.",
            );
        }
        if said.trim().is_empty() {
            return no("say what the picture should show");
        }
        let brief: String = said.chars().take(200).collect();
        let task = if let Some(t) = task.filter(|t| !t.is_empty()) {
            t.to_string()
        } else {
            let start = start.filter(|s| !s.is_empty());
            let first = start.map(|s| attach::find(&self.desk.root, s, None)).transpose()?;
            if first.as_ref().is_some_and(|f| f.extension().is_none_or(|e| e != "jpg")) {
                return no("that is a 3D file, not a picture");
            }
            let theirs = start.is_some_and(|s| !self.pictures().iter().any(|x| x == s));
            let text = format!(
                "{} with Meshy? {brief}{}",
                if first.is_some() {
                    "Change this picture"
                } else {
                    "Make a picture"
                },
                if theirs { " Your photo is sent to Meshy." } else { "" }
            );
            let cost = self.credits(data::cost(&self.ctx, "picture")?);
            self.yes(
                &text,
                &digest(&json!(["picture", said, start])),
                Some(&cost),
                true,
                self.with_picture(start),
            )?;
            self.doing("Making the picture");
            let _paying = meshy::Paying::start()?;
            let first = first.map(|f| f.to_string_lossy().into_owned());
            let task = or_text(&meshy::start_picture(&self.ctx, said, first.as_deref())?);
            self.emit(json!({"type": "task", "task": task}));
            self.spent(
                "picture",
                &brief,
                Some(&task),
                data::cost(&self.ctx, "picture")? as f64,
                false,
            );
            task
        };
        let got = meshy::wait_picture(&self.ctx, &task, &|| self.line.stopped()).map_err(|e| with_task(e, &task))?;
        let id = or_text(&attach::photo(&self.desk.root, "picture.png", &got)?["attachment"]);
        note_in(&self.dir.join("pictures.txt"), &id)?;
        self.emit(json!({"type": "picture", "url": format!("/api/maker/file?attachment={id}"), "text": brief}));
        Ok(vec![
            words(&json!({"picture": id, "shown_to_the_person": true})),
            picture(&attach::find(&self.desk.root, &id, None)?)?,
        ])
    }

    // ---- the person's own Blender, and Meshy's other tools

    /// This chat's exchange folder, as Blender sees it (it may be outside our container).
    fn blender_folder(&self) -> Res<PathBuf> {
        let d = self.dir.join("blender");
        fs::create_dir_all(&d)?;
        let host = std::env::var("STUDIO3D_BLENDER_SHARED").unwrap_or_default();
        Ok(if host.is_empty() {
            d
        } else {
            Path::new(&host).join(&self.desk.chat).join("blender")
        })
    }

    /// Puts the current model where Blender can open it.
    fn share(&self) -> Res<Option<String>> {
        if self.versions().is_empty() {
            return Ok(None);
        }
        let there = self.blender_folder()?;
        fs::copy(self.path(&self.info(None)?), self.dir.join("blender").join(CURRENT))?;
        Ok(Some(format!("{}/{CURRENT}", there.display())))
    }

    fn extra_tools(&self, service: &str) -> Res {
        let mut r = json!({"tools": extras::list_tools(&self.ctx, service)?});
        if service == "blender" {
            let mut how = format!(
                "Export the finished part as STL, in millimeters, into {} and then call use_file with its name. Work in a new collection and leave the person's own objects alone.",
                self.blender_folder()?.display()
            );
            if let Some(now) = self.share()? {
                how += &format!(
                    " The current model, from a script or Meshy, is {now}, in millimeters and rewritten before every call: import it to change it, and export under another name."
                );
            }
            r["how"] = how.into();
        }
        Ok(r)
    }

    fn use_extra(&self, service: &str, tool: &str, inputs: &Value) -> Res<Blocks> {
        if !extras::allowed(service, tool) {
            return no(format!("{tool} isn't available here"));
        }
        let title = if service == "meshy" { "Meshy" } else { "Blender" };
        if keys::status(&self.ctx)?[service]["connected"] != true {
            return runtime(format!(
                "{title} isn't connected. The person can turn it on in settings."
            ));
        }
        let paid = extras::cost(service, tool).filter(|_| !extras::free(service, tool));
        if service == "blender" {
            self.line.need("admin")?;
            let text = "Let the assistant work in your open Blender file? Save your work first.";
            self.yes(text, "blender", None, false, Obj::new())?;
            self.share()?;
        } else if let Some(cost) = paid {
            let cut = |s: String, n: usize| s.chars().take(n).collect::<String>();
            let each = inputs.as_object().into_iter().flatten();
            let brief: Vec<String> = each.map(|(k, v)| format!("{k}: {}", cut(text(v), 60))).collect();
            self.yes(
                &format!(
                    "Use Meshy's {}? ({})",
                    tool.replace('_', " "),
                    cut(brief.join(", "), 300)
                ),
                &digest(&json!(["extra", tool, inputs])),
                Some(&format!("{cost} Meshy credits")),
                true,
                Obj::new(),
            )?;
        }
        self.doing(format!("Working in {title}"));
        let _paying = paid.map(|_| meshy::Paying::start()).transpose()?;
        let had = paid.and_then(|_| meshy::balance(&self.ctx).as_f64());
        let got = extras::call(&self.ctx, service, tool, inputs);
        if let Some(cost) = paid {
            // these tools don't say what they took, so the balance does, unless something else was paid for meanwhile
            let most = extras::most(cost);
            let took = had.zip(meshy::balance(&self.ctx).as_f64()).map(|(a, b)| a - b);
            match took.filter(|n| *n > 0.0 && (*n <= most || cost.ends_with("more"))) {
                Some(n) => self.spent(tool, "", None, n, true),
                None if got.is_ok() => self.spent(tool, "", None, most, false),
                None => {}
            }
        }
        let got = got?;
        Ok(match got {
            Value::Array(all) => all,
            one => vec![words(&one)],
        })
    }

    // ---- getting it ready

    fn get_ready(&self, a: &Value) -> Res {
        let now = self.info(None)?;
        let c = self.fit_to_print(&now, &a["printer"], &a["material"])?;
        self.doing("Getting it ready to print");
        let short: String = self.desk.chat.chars().take(6).collect();
        let name = text(&now["name"]);
        let mut ask = json!({"path": self.copy(&now)?, "into": format!("{}-{short}", slugify(&name)), "fins": a.get("fins").unwrap_or(&json!(true)),
                             "one_color": a.get("one_color").unwrap_or(&json!(false)), "skip": null});
        for k in [
            "printer", "material", "goal", "pull", "brand", "changes", "saved", "slicer",
        ] {
            ask[k] = a[k].clone();
        }
        let plan = self.job("pipeline.prepare", ask)?;
        let dir = PathBuf::from(or_text(&plan["dir"]));
        if !dir.join("about.json").exists() {
            studio3d_prints::about::write(&dir, &name.into(), &Value::Null)?; // a person's own name for it stays
        }
        self.made_ready(
            &plan,
            Some(c),
            json!({"version": now["version"], "upload": self.upload(&now)?}),
        )
    }

    /// The version's file as the rest of the app knows it, so the print can be changed later from any page.
    pub fn copy(&self, info: &Value) -> Res<PathBuf> {
        Ok(self.out().join("_uploads").join(self.upload(info)?))
    }

    pub fn made_ready(&self, plan: &Value, check: Option<Value>, more: Value) -> Res {
        let mut card = json!({"type": "job", "job": plan["job"], "printer": plan["printer"], "material": plan["material"], "goal": plan["goal"]});
        object(more).into_iter().for_each(|(k, v)| card[k] = v);
        self.emit(card);
        let mut out = Obj::new();
        for k in [
            "job", "printer", "material", "goal", "changes", "size_mm", "notes", "issues", "warnings", "slice",
        ] {
            out.insert(k.into(), plan[k].clone());
        }
        for k in ["colors", "color_cost"] {
            if truthy(&plan[k]) {
                out.insert(k.into(), plan[k].clone());
            }
        }
        if let Some(d) = brief(&plan["advice"]) {
            out.insert("advice".into(), d);
        }
        if let Some(c) = check {
            out.insert("check".into(), c);
        }
        Ok(out.into())
    }

    pub fn fit_to_print(&self, now: &Value, printer: &Value, material: &Value) -> Res {
        let bed = studio3d_settings::bed(&self.ctx, printer)?;
        let pieces = now["pieces"].as_i64().unwrap_or(1);
        let c = shape::check(&shape::load(&self.path(now))?, &bed.into(), &or_text(material), pieces)?;
        if c["ready"] != true {
            let problems: Vec<String> = c["problems"].as_array().into_iter().flatten().map(text).collect();
            if problems.iter().any(|p| p.contains("build volume")) {
                let tag = studio3d_settings::tag(&self.ctx, printer)?;
                return no(format!(
                    "It doesn't fit the {tag}: {} mm. Resize or split it.",
                    text(&c["size_mm"])
                ));
            }
            let why: Vec<&str> = problems
                .iter()
                .map(|p| p.split_once(": ").map_or(&**p, |(_, w)| w))
                .collect();
            let why: String = why.join("; ").chars().take(400).collect();
            self.yes(
                &format!("This model failed the print check: {why}. Get it ready anyway?"),
                &digest(&json!(["print anyway", now["version"], printer])),
                None,
                true,
                Obj::new(),
            )?;
        }
        Ok(c)
    }
}

/// What an agent needs of a plan's advice.
pub fn brief(advice: &Value) -> Option<Value> {
    if !truthy(advice) {
        return None;
    }
    let few = |k: &str, more: &[&str]| -> Vec<Value> {
        let keys: Vec<&str> = ["id", "name", "say", "why", "set"]
            .iter()
            .chain(more)
            .copied()
            .collect();
        let one = |x: &Value| Value::Object(keys.iter().map(|k| ((*k).into(), x[*k].clone())).collect());
        advice[k].as_array().into_iter().flatten().map(one).collect()
    };
    let off = advice["off"].as_array().into_iter().flatten();
    let off: Vec<&Value> = off.map(|x| &x["id"]).collect();
    let mut d = object(
        json!({"picked_for_this_model": few("used", &[]), "turned_off": off, "ideas_to_offer": few("ideas", &["sure"])}),
    );
    d.retain(|_, v| truthy(v));
    Some(d.into())
}

fn with_task(e: Fail, task: &str) -> Fail {
    match e {
        Fail::Runtime(why) => Fail::Runtime(format!("{why} (task {task})")),
        e => e,
    }
}

pub fn stem(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s.into(),
        _ => name.into(),
    }
}

/// A folder that is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Res<Self> {
        let d = std::env::temp_dir().join(format!("studio3d_{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&d)?;
        Ok(Self(d))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok(); // the system clears what stays
    }
}
