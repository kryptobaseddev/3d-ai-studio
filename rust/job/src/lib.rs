//! One call: any model file to a print that is turned, supported, tuned, checked, sliced and written down as plan.json.
//!
//! Twin of `prepare` and `prepare_plate` in harness/studio3d/easy/pipeline.py. Nothing is ever sent to a printer here.

mod colored;
mod folder;
mod single;
mod stand;
mod tune;

use serde_json::{Value, json};
use std::{path::PathBuf, time::Instant};
use studio3d_ready::{orca, slice::Kind, solid};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, or_text, text, truthy},
};

pub use folder::{keep_laid, laid_out, slugify};
pub use single::{lines_of, load, pose};

/// What was asked, by Python's names. Beside those of `prepare`: `wants`, the single settings a design asks for; `own`, the
/// rules the person wrote down; and where the fin engine is: `node`, `script`, `names`.
pub struct Ask<'a> {
    pub ctx: &'a Ctx,
    pub path: PathBuf,
    pub out: PathBuf,
    a: Obj,
    /// a line for the activity log, about the slicing
    log: Option<Value>,
}

/// Runs one of these by its Python name. The answer: {plan, log} or {kind, why, log}.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let colored = match name {
        "pipeline.prepare" => false,
        "pipeline.prepare_plate" => true,
        "pipeline.pose" => return Some(pose_of(a)),
        _ => return None,
    };
    let mut ask = Ask {
        ctx,
        path: text(at(a, "path")).into(),
        out: text(at(a, "out")).into(),
        a: a.clone(),
        log: None,
    };
    let made = if colored {
        colored::prepare(&mut ask)
    } else {
        single::prepare(&mut ask)
    };
    Some(Ok(match made {
        Ok(plan) => json!({"plan": plan, "log": ask.log}),
        Err(e) => {
            let (kind, why) = said(e);
            json!({"kind": kind, "why": why, "log": ask.log})
        }
    }))
}

fn pose_of(a: &Obj) -> Res {
    let s = studio3d_ready::open::open(text(at(a, "path")).as_ref()).map_err(Fail::Value)?;
    Ok(pose(&s).into())
}

fn said(e: Fail) -> (&'static str, String) {
    let kind = studio3d_spools::journal::kind(&e);
    match e {
        Fail::Value(w)
        | Fail::Missing(w)
        | Fail::NoFile(w)
        | Fail::Runtime(w)
        | Fail::Printer(w)
        | Fail::Denied(w)
        | Fail::Broken(w) => (kind, w),
    }
}

pub(crate) fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

impl Ask<'_> {
    pub(crate) fn get(&self, k: &str) -> &Value {
        at(&self.a, k)
    }

    pub(crate) fn yes(&self, k: &str) -> bool {
        truthy(self.get(k))
    }

    /// Settings kept under a name; anything given here goes on top.
    fn recall(&mut self) -> Res<()> {
        if !self.yes("saved") {
            return Ok(());
        }
        let name = self.get("saved").clone();
        let kept = self.settings("options.recall", json!({"name": name}))?;
        let tag = self.printer()?.0;
        if text(&kept["printer"]).to_lowercase() != tag.to_lowercase()
            || text(&kept["material"]) != text(self.get("material")).to_uppercase()
        {
            return no(format!(
                "{} was saved for {} on the {}",
                studio3d_spools::py::repr(&name),
                text(&kept["material"]),
                text(&kept["printer"])
            ));
        }
        let mut changes = Obj::new();
        for kind in ["process", "filament", "fins"] {
            changes.insert(kind.into(), both(&kept["changes"][kind], &self.get("changes")[kind]));
        }
        if !self.yes("brand") {
            self.a.insert("brand".into(), kept["brand"].clone());
        }
        self.a.insert("goal".into(), kept["goal"].clone());
        self.a.insert("changes".into(), changes.into());
        Ok(())
    }

    /// The settings a ready-made design asks for, under whatever the person chose.
    fn designed_for(&mut self) {
        if self.get("into").as_str().is_none_or(str::is_empty) && self.yes("wants") {
            let mut changes = self.get("changes").as_object().cloned().unwrap_or_default();
            let process = both(self.get("wants"), at(&changes, "process"));
            changes.insert("process".into(), process);
            self.a.insert("changes".into(), changes.into());
        }
    }

    pub(crate) fn settings(&self, name: &str, a: Value) -> Res {
        studio3d_settings::call(self.ctx, name, a.as_object().unwrap_or(&Obj::new()))
    }

    /// Its short name and how much room it has.
    fn printer(&self) -> Res<(String, [f64; 3])> {
        let bed = studio3d_settings::bed(self.ctx, self.get("printer"))?;
        let bed = bed
            .first_chunk()
            .copied()
            .ok_or_else(|| Fail::Broken("no plate size".into()))?;
        Ok((studio3d_settings::tag(self.ctx, self.get("printer"))?, bed))
    }

    fn preset(&self, material: &Value, brand: &Value, changes: &Value) -> Res<Obj> {
        let asked = json!({"printer_key": self.get("printer"), "material": material, "goal": self.get("goal"), "brand": brand, "changes": changes});
        match self.settings("settings.build", asked)? {
            Value::Object(o) => Ok(o),
            _ => Err(Fail::Broken("no settings".into())),
        }
    }

    /// Whether the person or the design chose to have the printer's own supports, or not to.
    pub(crate) fn supports_chosen(&self, preset: &Obj) -> bool {
        let has = |v: &Value| v["process"].get("enable_support").is_some();
        has(&json!({"process": at(preset, "process")})) || has(self.get("changes"))
    }

    /// Whether the design or the person wants none. It lasts when the print is made again: a plan leaves out a setting that is
    /// the usual one, so its list of changes alone would forget it and supports would come on by themselves.
    fn no_supports(&self, was: &Obj) -> bool {
        match self.get("changes")["process"].get("enable_support") {
            Some(v) if !v.is_null() => text(v) == "0",
            _ => truthy(&at(was, "asked")["no_supports"]) || self.get("wants")["enable_support"] == "0",
        }
    }

    /// Who slices it. A print made again keeps its slicer. With what a person should know about that.
    fn slicer(&self, was: &Obj, changes: &Value) -> Res<(Kind, Vec<String>)> {
        let before = &at(was, "asked")["slicer"];
        let (kind, note) = orca::choose(self.ctx, self.get("slicer"), before, self.get("printer"))?;
        let mut notes: Vec<String> = note.into_iter().collect();
        if kind == Kind::Orca {
            let lost = studio3d_settings::not_in_orca(self.ctx, changes)?;
            if !lost.is_empty() {
                notes.push(format!(
                    "OrcaSlicer doesn't have these settings, so they do nothing: {}.",
                    lost.join(", ")
                ));
            }
        }
        Ok((kind, notes))
    }

    /// The rules a person turned off.
    fn skipped(&self, was: &Obj) -> Vec<Value> {
        let own = self.get("skip");
        let from = if own.is_null() { &at(was, "asked")["skip"] } else { own };
        from.as_array().cloned().unwrap_or_default()
    }

    fn skipping(&self, asked: &mut Obj, was: &Obj, advice: &Value) {
        let off = match advice["skip"].as_array() {
            Some(a) => a.clone(),
            None => self.skipped(was),
        };
        if !off.is_empty() {
            asked.insert("skip".into(), off.into());
        }
    }

    /// Slices, and keeps a line for the activity log.
    fn sliced(&mut self, with: Kind, go: impl FnOnce(&Self) -> Res) -> Res<Obj> {
        if self.get("do_slice") == &json!(false) {
            return Ok(object(json!({"sliced": false, "reason": "skipped"})));
        }
        let began = Instant::now();
        let made = go(self);
        let seconds = began.elapsed().as_secs_f64();
        let mut made = match made {
            Ok(v) => object(v),
            Err(e) => {
                self.log =
                    Some(json!(["slicing.failed", {"seconds": seconds, "error": studio3d_spools::journal::kind(&e)}]));
                return Err(e);
            }
        };
        let exit = made.shift_remove("exit");
        self.log = Some(if truthy(at(&made, "sliced")) {
            json!(["slicing.finished", {"seconds": seconds}])
        } else if with.exe(self.ctx).is_none() {
            json!(["slicing.missing", {}])
        } else {
            json!(["slicing.failed", {"seconds": seconds, "exit": exit}])
        });
        Ok(made)
    }

    fn check(&self, s: &solid::Solid, material: &str, bed: &[f64; 3], pieces: usize) -> Obj {
        let ask = solid::Ask {
            profile: "fdm_0.4".into(),
            min_wall: 0.8,
            overhang: 50.0,
            material: material.into(),
            multicolor: false,
            bed: bed.iter().map(|b| json!(b)).collect(),
            repair: true,
            pieces: pieces.max(1) as i64,
            sliced: None,
        };
        solid::check(&mut s.clone(), &ask)
    }
}

pub(crate) fn object(v: Value) -> Obj {
    match v {
        Value::Object(o) => o,
        _ => Obj::new(),
    }
}

/// `{**a, **b}`
pub(crate) fn both(a: &Value, b: &Value) -> Value {
    let mut out = a.as_object().cloned().unwrap_or_default();
    out.extend(b.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())));
    out.into()
}

/// The list of notes of a preset, or of anything else that has one.
pub(crate) fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(or_text).collect()
}

pub(crate) fn sides(s: &solid::Solid) -> [f64; 3] {
    let (lo, hi) = s.size();
    [0, 1, 2].map(|a| hi[a] - lo[a])
}
