//! Snap-off fins for a whole plate: under each thing that needs them, in its own filament.

use crate::{
    Ask,
    colored::{around, moved},
    object,
};
use serde_json::Value;
use std::{path::PathBuf, slice::from_ref};
use studio3d_ready::{plate::Plate, solid::Solid};
use studio3d_shape::{fins, together};
use studio3d_spools::py::{Obj, at, or_text};

#[derive(Default)]
pub struct Finned {
    /// something hangs over, and has fins or supports now
    pub done: bool,
    pub count: i64,
    pub braces: i64,
    pub notes: Vec<String>,
}

/// How near fins may come to what stands beside them, in mm.
const NEAR: f64 = 0.5;

/// A thing they can't hold, or that has no room for them, gets Bambu's supports instead.
pub fn stand_fins(ask: &Ask, plate: &mut Plate, parts: &[Solid], by: [f64; 3], bed: &[f64; 3], preset: &Obj) -> Finned {
    let mut out = Finned::default();
    let paths = ["node", "script", "names"].map(|k| PathBuf::from(or_text(ask.get(k))));
    if paths.iter().any(|p| p.as_os_str().is_empty()) {
        return out;
    }
    let mut choices = object(at(preset, "fins").clone());
    choices.insert("fin_screw_holes".into(), "0".into()); // the painted parts stay as they are
    let material = or_text(at(preset, "material"));
    let usual = at(preset, "layer_mm").as_f64().unwrap_or(0.2);
    plate.settings.resize_with(plate.groups.len(), Obj::new);
    let mut taken: Vec<_> = plate.groups.iter().map(|g| around(&parts[g.clone()])).collect();
    let apart = |(lo, hi): &([f64; 3], [f64; 3]), (a, b): &([f64; 3], [f64; 3])| {
        (0..2).any(|k| hi[k] + NEAR < a[k] || b[k] + NEAR < lo[k])
    };
    let mut without = 0;
    for i in 0..plate.groups.len() {
        if plate.settings[i].contains_key("enable_support") {
            out.done = true;
            continue; // chosen for it, or painted on it
        }
        let own = parts[plate.groups[i].clone()].iter();
        let one = together(
            &own.map(|s| moved(&s.points, &s.faces, [0.0, 0.0, by[2]]))
                .collect::<Vec<_>>(),
        );
        let one = fins::joined(&one).unwrap_or(one);
        if fins::overhang(&one) <= 20.0 {
            continue;
        }
        out.done = true;
        let layer = plate.settings[i]
            .get("layer_height")
            .and_then(|v| or_text(v).parse().ok());
        let engine = fins::Engine {
            node: &paths[0],
            script: &paths[1],
            names: &paths[2],
            layer: layer.unwrap_or(usual),
            material: &material,
            choices: &choices,
        };
        let made = fins::best(&one, &engine);
        if let Err(fins::Fail::Engine(why)) = &made {
            eprintln!("the fin engine gave no answer: {why}");
        }
        let stand = || {
            let m = made.ok()?;
            let n = |k: &str| m.facts[k].as_i64().unwrap_or(0);
            if m.walls.is_none() && m.left_out > 0 {
                return Some((0, 0)); // only narrow holes, which bridge
            }
            let w = m.walls.filter(|_| m.facts["covered"].as_f64().unwrap_or(0.0) >= 0.5)?;
            let w = moved(&w.points, &w.faces, [0.0, 0.0, -by[2]]);
            let ends = around(from_ref(&w));
            let on = (0..2).all(|k| ends.0[k] + by[k] >= 0.0 && ends.1[k] + by[k] <= bed[k]);
            let free = on && taken.iter().enumerate().all(|(j, t)| j == i || apart(&ends, t));
            (free && plate.stand(i, w, false)).then(|| {
                let t = &mut taken[i];
                *t = (
                    [0, 1, 2].map(|k| t.0[k].min(ends.0[k])),
                    [0, 1, 2].map(|k| t.1[k].max(ends.1[k])),
                );
                (n("fins"), n("braces"))
            })
        };
        if let Some((fins, braces)) = stand() {
            out.count += fins;
            out.braces += braces;
        } else {
            without += 1;
            plate.settings[i].insert("enable_support".into(), Value::from("1"));
        }
    }
    if out.count > 0 {
        let s = if out.count == 1 { "" } else { "s" };
        out.notes.push(format!(
            "Added {} snap-off fin{s}. Break them off by hand after printing.",
            out.count
        ));
    }
    if without > 0 {
        let who = match (without, plate.groups.len()) {
            (_, 1) => "The model gets".into(),
            (1, _) => "One model gets".into(),
            (n, _) => format!("{n} models get"),
        };
        out.notes.push(format!(
            "{who} Bambu's own supports, because fins don't fit there or can't hold enough."
        ));
    }
    out
}
