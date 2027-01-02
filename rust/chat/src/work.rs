//! One chat's folder of versions: v1, v2 and so on, each a model with its files, its check and how it was made.

use crate::{
    call,
    line::{Line, Turn, WORK},
    shape,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};
use studio3d_designs::{Me, list, origin};
use studio3d_job::{keep_laid, laid_out, slugify};
use studio3d_maker::asks;
use studio3d_ready::solid::Solid;
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, ascii_json, at, or_text, text, truthy},
};

/// Whose chat it is and where its things are, as the app says with every call.
#[derive(Clone)]
pub struct Desk {
    pub ctx: Ctx,
    /// {root, chat, out, me, home, fins}
    pub said: Value,
    pub root: PathBuf,
    pub chat: String,
    pub out: PathBuf,
}

pub struct Work {
    pub desk: Desk,
    pub ctx: Ctx,
    pub me: Me,
    pub dir: PathBuf,
    pub line: Arc<Line>,
    /// while a person moves a setting: the version they started from
    pub hand: Cell<Option<i64>>,
}

/// What goes with a new version, beside its shape.
#[derive(Default)]
pub struct Kept {
    pub name: String,
    pub how: &'static str,
    pub pieces: i64,
    pub notes: Vec<Option<String>>,
    pub script: Option<String>,
    pub sliders: Value,
    /// ready-made files to use in place of the plain ones, such as those with colors
    pub files: Vec<(&'static str, PathBuf)>,
    pub start: Option<PathBuf>,
    pub more: Obj,
}

pub fn is_chat(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 48 && id.bytes().next().is_some_and(plain) && id.bytes().all(|b| plain(b) || b == b'-')
}

/// A name as it is kept: one line, and not too long.
fn short(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").chars().take(60).collect()
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// `json.dumps(v, sort_keys=True)`
pub fn dumps(v: &Value) -> String {
    match v {
        Value::Array(all) => format!("[{}]", all.iter().map(dumps).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let mut all: Vec<_> = o.iter().collect();
            all.sort_by_key(|(k, _)| *k);
            let one = |(k, v): (&String, &Value)| format!("{}: {}", ascii_json(&json!(k)), dumps(v));
            format!("{{{}}}", all.into_iter().map(one).collect::<Vec<_>>().join(", "))
        }
        v => ascii_json(v),
    }
}

/// What exactly a question is about.
pub fn digest(parts: &Value) -> String {
    hex(&Sha256::digest(dumps(parts)))
}

pub fn picture(path: &Path) -> Res {
    let png = path.extension().is_some_and(|e| e == "png");
    let kind = if png { "image/png" } else { "image/jpeg" };
    Ok(
        json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": STANDARD.encode(fs::read(path)?)}}),
    )
}

pub fn words(v: &Value) -> Value {
    json!({"type": "text", "text": v.to_string()})
}

impl Desk {
    pub fn new(ctx: &Ctx, said: &Value) -> Res<Self> {
        let chat = or_text(&said["chat"]);
        if !is_chat(&chat) {
            return no("unknown chat");
        }
        let path = |k: &str| std::path::absolute(or_text(&said[k])).map_err(shape::broken);
        Ok(Self {
            ctx: ctx.clone(),
            said: said.clone(),
            root: path("root")?,
            out: path("out")?,
            chat,
        })
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.chat)
    }
}

impl Work {
    /// For what is no chat: its folder isn't made.
    pub fn with(desk: &Desk) -> Res<Self> {
        Self::at(desk, Arc::default())
    }

    pub fn new(desk: &Desk, line: Arc<Line>) -> Res<Self> {
        fs::create_dir_all(desk.dir())?;
        Self::at(desk, line)
    }

    fn at(desk: &Desk, line: Arc<Line>) -> Res<Self> {
        let me = match desk.said["me"].as_array().map(Vec::as_slice) {
            Some([id, name]) => Me {
                id: or_text(id),
                name: or_text(name),
            },
            _ => studio3d_designs::first(&desk.ctx)?,
        };
        let dir = desk.dir();
        Ok(Self {
            ctx: desk.ctx.clone(),
            desk: desk.clone(),
            me,
            dir,
            line,
            hand: Cell::new(None),
        })
    }

    pub fn out(&self) -> &Path {
        &self.desk.out
    }

    pub fn emit(&self, e: Value) {
        self.line.emit(e);
    }

    pub fn doing(&self, text: impl Into<String>) {
        self.emit(json!({"type": "working", "text": text.into()}));
    }

    /// Another part of the app, by its name, for this person.
    pub fn ask(&self, name: &str, args: Value) -> Res {
        let mut a = match args {
            Value::Object(a) => a,
            _ => Obj::new(),
        };
        a.insert("me".into(), self.desk.said["me"].clone());
        call(&self.ctx, name, &a)
    }

    // ---- versions

    pub fn versions(&self) -> Vec<i64> {
        let each = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let mut all: Vec<i64> = each
            .filter_map(|e| {
                let n = e.file_name().to_str()?.strip_prefix('v')?.parse().ok()?;
                e.path().join("info.json").exists().then_some(n)
            })
            .collect();
        all.sort_unstable();
        all
    }

    pub fn info(&self, version: Option<i64>) -> Res {
        let all = self.versions();
        let Some(last) = all.last() else {
            return no("there is no model yet");
        };
        let v = version.unwrap_or(*last);
        if !all.contains(&v) {
            return no(format!("there is no version {v}"));
        }
        let body = fs::read(self.dir.join(format!("v{v}/info.json")))?;
        serde_json::from_slice(&body).map_err(shape::broken)
    }

    pub fn folder(&self, info: &Value) -> PathBuf {
        self.dir.join(format!("v{}", text(&info["version"])))
    }

    pub fn path(&self, info: &Value) -> PathBuf {
        self.folder(info).join("model.stl")
    }

    pub fn keep(&self, mut s: Solid, k: Kept) -> Res {
        let v = self.versions().last().map_or(1, |v| v + 1);
        let folder = self.dir.join(format!("v{v}"));
        let mut before = if v > 1 { self.info(None)? } else { Value::Null };
        let was = before["opened"].take();
        shape::save(&self.ctx, &mut s, &folder)?;
        for (n, from) in &k.files {
            fs::copy(from, folder.join(n))?;
        }
        if let Some(start) = &k.start {
            fs::copy(start, folder.join("start.stl"))?;
        }
        if let Some(script) = &k.script {
            fs::write(folder.join("script.py"), script)?;
        }
        let check = shape::check(&s, &self.biggest_bed()?, "PLA", k.pieces)?;
        let mut more = k.more;
        if !more.contains_key("opened") && truthy(&was) {
            more.insert("opened".into(), was); // which print or design this chat is working on
        }
        if let Some(from) = self.hand.get() {
            more.insert("by_hand".into(), from.into());
        }
        let mut name = short(&k.name);
        let given = before["given"].take();
        if truthy(&given) && (name == text(&given) || name == text(&before["name"])) {
            name = text(&before["name"]); // it was given another name, and whoever builds on may still use the old one
            more.insert("given".into(), given);
        }
        let notes: Vec<String> = k.notes.into_iter().flatten().filter(|n| !n.is_empty()).collect();
        let sliders = if k.sliders.is_null() { json!([]) } else { k.sliders };
        let mut info = json!({"version": v, "name": name, "how": k.how, "pieces": k.pieces, "notes": notes, "sliders": sliders, "check": check});
        if let Some(i) = info.as_object_mut() {
            i.extend(more);
        }
        let body = serde_json::to_string_pretty(&info).map_err(shape::broken)?;
        keep::write(&folder.join("info.json"), body, keep::USUAL)?;
        let mut card = self.card(&info)?;
        card["type"] = "model".into();
        self.emit(card);
        Ok(info)
    }

    /// Gives the model another name. Its next versions keep it, also when they come with the name it had.
    pub fn call_it(&self, name: &str) -> Res {
        let name = short(name);
        if name.is_empty() {
            return no("give it a name");
        }
        let mut info = self.info(None)?;
        if info["name"] != *name {
            if !truthy(&info["given"]) {
                info["given"] = info["name"].take();
            }
            info["name"] = name.into();
            let body = serde_json::to_string_pretty(&info).map_err(shape::broken)?;
            keep::write(&self.folder(&info).join("info.json"), body, keep::USUAL)?;
        }
        Ok(info)
    }

    fn biggest_bed(&self) -> Res {
        let tables = self.tables()?;
        let size = |b: &Value| {
            b.as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .product::<f64>()
        };
        let beds = tables["printers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, p)| &p["bed"]);
        Ok(beds
            .max_by(|a, b| size(a).total_cmp(&size(b)))
            .cloned()
            .unwrap_or_default())
    }

    /// The printers, goals and materials there are.
    pub fn tables(&self) -> Res {
        let body = fs::read(self.ctx.data.join("data/print_tables.json"))?;
        serde_json::from_slice(&body).map_err(shape::broken)
    }

    /// A version as the page shows it. `upload` is only there once it has passed the print check.
    pub fn card(&self, info: &Value) -> Res {
        let c = &info["check"];
        let f = |n: &str| {
            format!(
                "/api/maker/file?chat={}&name=v{}/{n}",
                self.desk.chat,
                text(&info["version"])
            )
        };
        let said = [&c["problems"], &c["warnings"]]
            .into_iter()
            .flat_map(|l| l.as_array().into_iter().flatten())
            .map(|p| {
                let p = text(p);
                p.split_once(": ").map_or(p.clone(), |(_, why)| why.into())
            });
        let checks: Vec<String> = said
            .chain(info["notes"].as_array().into_iter().flatten().map(text))
            .collect();
        let ready = c["ready"] == true;
        Ok(json!({
            "version": info["version"], "name": info["name"], "preview": f("preview.png"), "stl": f("model.stl"), "glb": f("model.glb"),
            "color_3mf": several(info).then(|| f("color.3mf")), "size_mm": c["size_mm"], "ready": c["ready"], "checks": checks,
            "upload": if ready { Some(self.upload(info)?) } else { None }, "by_hand": info["by_hand"],
            "adjustable": self.adjustable(info)?, "params": self.params(info)?,
        }))
    }

    pub fn adjustable(&self, info: &Value) -> Res {
        let made = origin::of_folder(&self.folder(info));
        let why = origin::why_not(&self.ctx, &self.me, made.as_ref(), &or_text(&info["how"]))?;
        Ok(json!({"yes": why.is_none(), "why": why}))
    }

    /// Every setting a person can change on this version, with its value now.
    pub fn params(&self, info: &Value) -> Res<Vec<Value>> {
        let d = &info["design"];
        if !truthy(d) {
            let mut all = as_params(&info["sliders"]);
            for p in &mut all {
                let v = at(p, "default").clone();
                p.insert("value".into(), v);
            }
            return Ok(all.into_iter().map(Value::from).collect());
        }
        let id = text(&d["tool"]);
        let all = list::every(&self.ctx, &self.me)?;
        let Some(t) = all.into_iter().find(|t| t.id == id) else {
            return Ok(vec![]);
        };
        let mut out = vec![];
        for p in t.params.iter().filter(|p| list::files_of(p).is_none()) {
            let mut p = p.clone();
            p.shift_remove("filled");
            let v = d["params"][list::name_of(&p)].clone();
            p.insert("value".into(), v);
            out.push(p.into());
        }
        Ok(out)
    }

    /// Hands the model to the app's shared print screen, with its colors if it has several. Gives back its name there.
    pub fn upload(&self, info: &Value) -> Res<String> {
        let d = self.out().join("_uploads");
        fs::create_dir_all(&d)?;
        let (own, colored) = (self.path(info), self.folder(info).join("color.3mf"));
        let short: String = self.desk.chat.chars().take(6).collect();
        let name = format!("{}-{short}-v{}", slugify(&text(&info["name"])), text(&info["version"]));
        let many = several(info) && studio3d_ready::plate::several(&colored.to_string_lossy()).is_some();
        let (from, name) = if many {
            (colored, name + ".3mf")
        } else {
            (own.clone(), name + ".stl")
        };
        let to = d.join(&name);
        fs::copy(from, &to)?;
        if laid_out(&own) {
            keep_laid(&to)?;
        }
        origin::note(&to, origin::of_folder(&self.folder(info)).as_ref())?;
        Ok(name)
    }

    /// What Claude gets to see of a version: its facts and its pictures.
    pub fn show(&self, info: &Value, more: Obj) -> Res<Vec<Value>> {
        let mut seen = info.as_object().cloned().unwrap_or_default();
        for k in ["sliders", "design", "given"] {
            seen.shift_remove(k);
        }
        seen.insert("file".into(), json!(self.path(info)));
        seen.extend(more);
        let folder = self.folder(info);
        let mut out = vec![words(&seen.into()), picture(&folder.join("views.png"))?];
        if several(info) {
            out.push(picture(&folder.join("preview.png"))?); // the four views have no colors
        }
        Ok(out)
    }

    /// Keeps a picture with the chat. Gives back its address, the same one for the same picture.
    pub fn seen(&self, data: &[u8], ext: &str) -> Res<String> {
        let name = format!("seen/{}.{ext}", &hex(&Sha256::digest(data))[..40]);
        let path = self.dir.join(&name);
        fs::create_dir_all(self.dir.join("seen"))?;
        if !path.exists() {
            fs::write(&path, data)?;
        }
        Ok(format!("/api/maker/file?chat={}&name={name}", self.desk.chat))
    }

    // ---- asking the person

    /// Comes back only when the person said yes. In a chat this waits; an agent gets the question to pass on.
    pub fn yes(&self, text: &str, what: &str, cost: Option<&str>, once: bool, show: Obj) -> Res<()> {
        if let Some(cost) = cost {
            self.line.need("credits")?;
            if self.line.may_spend(cost) {
                return Ok(());
            }
        }
        let (root, chat) = (&self.desk.root, &self.desk.chat);
        loop {
            let r = asks::claim(root, chat, text, what, &json!(cost), once)?;
            if !r["yes"].is_null() {
                return Ok(());
            }
            let q = &r["ask"];
            let id = or_text(&q["id"]);
            if r["new"] == true {
                self.told(
                    json!({"root": root, "ask": id}),
                    json!({"ask": id, "paid": cost.is_some()}),
                );
            }
            if !self.line.wait {
                self.line.ask(q.clone());
                return Err(Fail::Denied(text.into()));
            }
            let mut card = json!({"type": "ask", "ask": id, "text": text, "cost": cost});
            if let Some(c) = card.as_object_mut() {
                c.extend(show.clone());
            }
            self.emit(card);
            let state = loop {
                let state = asks::state(root, &id)?;
                if state != "waiting" {
                    break or_text(&state);
                }
                if self.line.stopped() {
                    asks::answer(root, &id, false, true).ok(); // whoever stopped it may have withdrawn it already
                    break "no".into();
                }
                thread::sleep(Duration::from_millis(200));
            };
            self.emit(json!({"type": "answered", "ask": id, "yes": state == "yes"}));
            if state != "yes" {
                return Err(Fail::Denied(if state == "expired" {
                    "The question expired without an answer.".into()
                } else {
                    "The person said no. Don't ask again; suggest another way.".into()
                }));
            }
        }
    }

    /// Something waits for the person: their phone may say so. That it can't is no reason to stop.
    pub fn told(&self, still: Value, more: Value) {
        let mut a = json!({"still": still, "printer": null, "home": self.desk.said["home"], "job": null, "chat": self.desk.chat,
                           "ask": null, "paid": false, "looking": 25});
        if let (Some(a), Some(more)) = (a.as_object_mut(), more.as_object()) {
            a.extend(more.clone());
        }
        if let Err(e) = self.ask("notices.asks", a) {
            eprintln!("a notice was not kept: {}", e.words());
        }
    }

    // ---- getting it ready

    /// Runs the job that makes a print ready, as `prepare` or `prepare_plate`. Never prints.
    pub fn job(&self, name: &str, a: Value) -> Res {
        let _turn = Turn::of(WORK);
        self.job_now(name, a)
    }

    /// The same, for whoever has the turn already.
    pub fn job_now(&self, name: &str, mut a: Value) -> Res {
        let path = PathBuf::from(or_text(&a["path"]));
        a["out"] = json!(self.out());
        for (k, v) in [
            ("name", Value::Null),
            ("own_fins", Value::Null),
            ("orient", true.into()),
            ("do_slice", true.into()),
        ] {
            if a.get(k).is_none() {
                a[k] = v;
            }
        }
        let design = studio3d_prints::origin::of(&path).map(|m| text(&at(&m, "design")["tool"]));
        let design = design.map(|t| list::tool(&self.ctx, &t)).transpose()?.flatten();
        a["wants"] = match design.filter(|t| !t.print_with.is_empty() && self.ctx.bambu.is_some()) {
            Some(t) => t.print_with.clone().into(),
            None => json!({}),
        };
        a["own"] = self.own_rules();
        for k in ["node", "script", "names"] {
            a[k] = self.desk.said["fins"][k].clone();
        }
        let mut got = self.ask(name, a)?;
        if let Some([code, said]) = got["log"].as_array().map(Vec::as_slice) {
            studio3d_spools::journal::line(&or_text(code), said);
        }
        if got["plan"].is_object() {
            return Ok(got["plan"].take());
        }
        let why = or_text(&got["why"]);
        Err(match got["kind"].as_str() {
            Some("value") => Fail::Value(why),
            Some("missing") => Fail::Missing(why),
            Some("no file") => Fail::NoFile(why),
            Some("runtime") => Fail::Runtime(why),
            Some("printer") => Fail::Printer(why),
            Some("denied") => Fail::Denied(why),
            _ => Fail::Broken(why),
        })
    }

    /// The rules this person or their agent wrote down.
    fn own_rules(&self) -> Value {
        let home = self.desk.said["home"]
            .as_str()
            .filter(|h| !h.is_empty())
            .unwrap_or("main");
        let file = self.ctx.config.join("knowledge/people").join(format!("{home}.json"));
        let kept = fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let mut rules = kept.map(|mut k| k["rules"].take()).unwrap_or_default();
        for r in rules.as_array_mut().into_iter().flatten() {
            r["apply"] = true.into();
            r["mine"] = true.into();
        }
        if rules.is_array() { rules } else { json!([]) }
    }
}

pub fn several(info: &Value) -> bool {
    info["colors"].as_i64().unwrap_or(1) > 1
}

/// A choice as the form shows it: "single_color" is called "Single color".
fn named(c: &Value) -> Value {
    if c.is_object() {
        return c.clone();
    }
    let value = text(c);
    let mut words = value.replace('_', " ");
    if let Some(first) = words.chars().next() {
        words.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
    }
    json!({"value": value, "label": words})
}

/// A script's settings the way the design tools describe theirs, so one form shows both.
pub fn as_params(sliders: &Value) -> Vec<Obj> {
    let one = |s: &Value| {
        let kind = s["type"].as_str().unwrap_or("number");
        let mut p = json!({"name": s["key"], "label": s["label"], "type": kind, "default": s["value"], "advanced": truthy(&s["advanced"])});
        if ["number", "integer"].contains(&kind) {
            let (lo, hi) = (
                s["min"].as_f64().unwrap_or_default(),
                s["max"].as_f64().unwrap_or_default(),
            );
            p["min"] = s["min"].clone();
            p["max"] = s["max"].clone();
            // a whole number without a unit counts something, like pens; anything else is a size
            let usual = if kind == "integer" { "" } else { "mm" };
            p["unit"] = s.get("unit").cloned().unwrap_or_else(|| usual.into());
            p["step"] = if kind == "integer" || hi - lo >= 20.0 {
                json!(1)
            } else {
                json!(0.1)
            };
        }
        if kind == "choice" {
            // Claude gives plain words; the form wants each with the name it shows
            let all = s["choices"].as_array().into_iter().flatten();
            p["choices"] = all.map(named).collect();
        }
        match p {
            Value::Object(p) => p,
            _ => Obj::new(),
        }
    };
    sliders.as_array().into_iter().flatten().map(one).collect()
}

/// One setting's new value, or a sentence about what is wrong with it.
pub fn read(s: &Value, v: &Value) -> Res {
    let kind = s["type"].as_str().unwrap_or("number");
    if ["number", "integer"].contains(&kind) && !v.is_number() {
        return no(format!("{} needs a number", text(&s["label"])));
    }
    let p = as_params(&json!([s])).remove(0);
    list::value(&list::setting(&p.into())?, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_has_a_name_to_show_and_a_count_has_no_unit() {
        let p = as_params(&json!([
            {"key": "latch", "label": "Latch", "type": "choice", "value": "two_clips", "choices": ["two_clips", "PLA hook"]},
            {"key": "pens", "label": "Number of pens", "type": "integer", "value": 2, "min": 1, "max": 6},
            {"key": "width", "label": "Width", "value": 20, "min": 10, "max": 40},
        ]));
        assert_eq!(
            p[0]["choices"],
            json!([{"value": "two_clips", "label": "Two clips"}, {"value": "PLA hook", "label": "PLA hook"}])
        );
        assert_eq!((&p[1]["unit"], &p[2]["unit"]), (&json!(""), &json!("mm")));
    }
}
