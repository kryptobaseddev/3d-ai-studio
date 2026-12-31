//! Settings fitted to one part. Twin of `tune` in harness/studio3d/know.py.

use crate::Ask;
use serde_json::{Value, json};
use std::path::Path;
use studio3d_spools::py::{Obj, at, or_text, truthy};

const SLICER: [&str; 2] = ["process", "filament"];

fn names(changes: &Value) -> Vec<String> {
    let mut all: Vec<String> = SLICER
        .iter()
        .flat_map(|kind| changes[*kind].as_object().into_iter().flatten().map(|(k, _)| k.clone()))
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Fits a preset to the part in this file, in place. What a person or a design chose is left alone. Gives back what was done and why.
pub fn tune(ask: &Ask, preset: &mut Obj, file: &Path, brand: &Value, skip: &[Value], braced: bool) -> Option<Value> {
    ask.ctx.bambu.as_ref()?; // without Bambu Studio's own list no single setting can be changed
    let chosen = names(ask.get("changes"));
    let kept = names(at(preset, "changed"));
    let dropped: Vec<&String> = chosen.iter().filter(|k| !kept.contains(k)).collect();
    // again without their own rules, should one of those no longer fit
    for own in [ask.get("own"), &Value::Null] {
        let supports = or_text(&at(preset, "process")["enable_support"]) == "1";
        let a = json!({"file": file, "printer": ask.get("printer"), "material": at(preset, "material"), "goal": ask.get("goal"), "brand": brand,
            "supports": supports, "braced": braced, "chosen": chosen, "dropped": dropped, "skip": skip, "own": own});
        let Some(Ok(got)) = studio3d_know::call(ask.ctx, "know.advise", a.as_object()?) else {
            continue;
        };
        if !truthy(&got["set"]) {
            return Some(got);
        }
        let Ok(done) = ask.preset(at(preset, "material"), brand, &got["set"]) else {
            continue;
        };
        for (kind, d) in got["set"].as_object().into_iter().flatten() {
            let Some(to) = preset.get_mut(kind).and_then(Value::as_object_mut) else {
                continue;
            };
            for k in d.as_object().into_iter().flatten().map(|(k, _)| k) {
                if let Some(v) = at(&done, kind).get(k) {
                    to.insert(k.clone(), v.clone());
                }
            }
        }
        return Some(got);
    }
    None
}
