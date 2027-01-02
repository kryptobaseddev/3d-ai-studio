//! A model in one color.

use crate::{
    Ask, brim, broken, colored,
    folder::{Folder, asked, item, laid_out},
    object, sides, strings,
    tune::tune,
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::path::{Path, PathBuf};
use studio3d_ready::{open, plate, slice, solid::Solid, strength};
use studio3d_shape::{fins, together};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, or_text, round, short, text, truthy},
};
use studio3d_tools::files;

const MOST_OWN: usize = 60;
/// This much, in mm², may hang over without the printer's own supports.
const LITTLE: f64 = 10.0;
type Line = [[f64; 3]; 2];

/// The shape in a file, mended where it has holes, and what a person should know about it.
pub fn load(path: &Path) -> Res<(Solid, Vec<String>)> {
    let mut s = open::open(path).map_err(Fail::Value)?;
    let mut notes = vec![];
    if !s.closed().0 {
        fins::heal(&mut s);
        notes.push(if s.closed().0 {
            "The model had holes, which were repaired.".into()
        } else {
            "The model has holes that could not be repaired. It may still slice, but check the preview.".into()
        });
    }
    if sides(&s).into_iter().fold(0.0, f64::max) < 1.0 {
        notes
            .push("This model is under 1 mm across. It was probably saved in meters or inches; scale it first.".into());
    }
    Ok((s, notes))
}

/// The same for the same part lying the same way, so placed fins are only used where they were placed.
pub fn pose(s: &Solid) -> String {
    let middles: Vec<[f64; 3]> = (s.faces.iter().map(|f| s.corners(f)))
        .map(|[a, b, c]| [0, 1, 2].map(|i| (a[i] + b[i] + c[i]) / 3.0))
        .collect();
    let mut each = [0, 1, 2].map(|i| middles.iter().map(|m| m[i]).collect::<Vec<f64>>());
    each.iter_mut().for_each(|c| c.sort_unstable_by(f64::total_cmp));
    let mut sum = Sha256::new();
    for i in 0..middles.len() {
        for c in &each {
            sum.update((((c[i] * 10.0).round_ties_even() / 10.0) as f32).to_le_bytes());
        }
    }
    sum.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Fins a person placed: pairs of points on the underside, in mm, with the part as it lies on the plate.
pub fn lines_of(given: &Value) -> Res<Vec<Line>> {
    let Some(all) = given.as_array().filter(|a| a.len() <= MOST_OWN) else {
        return no(format!("place up to {MOST_OWN} fins"));
    };
    let Ok(lines) = serde_json::from_value::<Vec<Line>>(json!(all)) else {
        return no("a fin is two points, each x, y and z");
    };
    if lines
        .iter()
        .flatten()
        .flatten()
        .any(|x| !x.is_finite() || x.abs() > 1000.0)
    {
        return no("a fin's points must be on the plate");
    }
    Ok(lines.iter().map(|l| l.map(|p| p.map(|x| round(x, 3)))).collect())
}

fn many(n: i64) -> &'static str {
    if n > 1 { "s" } else { "" }
}

/// Lays the part the best way, and says so.
fn lay(ask: &Ask, s: &mut Solid, orient: bool, bed: [f64; 3], notes: &mut Vec<String>) -> Res {
    if !orient {
        let (lo, hi) = s.size();
        let to = [-(lo[0] + hi[0]) / 2.0, -(lo[1] + hi[1]) / 2.0, -lo[2]];
        s.points.iter_mut().for_each(|p| (0..3).for_each(|i| p[i] += to[i]));
        if sides(s).iter().zip(bed).any(|(e, b)| *e > b) {
            return no("the part is too big for this printer");
        }
        return Ok(json!({"as_is": true}));
    }
    let pull = match ask.get("pull") {
        Value::Null => None,
        v => match serde_json::from_value::<[f64; 3]>(v.clone()) {
            Ok(p) => Some(p),
            Err(_) => return no("pull must be a non-zero [x, y, z] direction"),
        },
    };
    let c = strength::choose(&s.points, &s.faces, bed, pull, &or_text(ask.get("goal")), 50.0)?;
    let (o, b) = (&c.rows[c.best], &c.rows[0]);
    let m = &o.transform;
    for p in &mut s.points {
        *p = [0, 1, 2].map(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3]);
    }
    notes.push(if o.as_is {
        "The model was already facing the best way.".into()
    } else {
        format!(
            "Turned the model: overhangs went from {} to {} mm².",
            short(b.overhang),
            short(o.overhang)
        )
    });
    if c.pull.is_some() {
        let how = match o.across {
            a if a < 0.35 => "along the layers, which is the strong way",
            a if a < 0.8 => "partly across the layers, which is weaker",
            _ => "across the layers, which is the weak way; tell me where the force goes, or split the part",
        };
        notes.push(format!("The main pull ({}) runs {how}.", c.source));
    }
    Ok(
        json!({"score": o.score, "fits": o.fits, "overhang_mm2": o.overhang, "contact_mm2": o.contact, "height_mm": o.height,
        "across_layers": o.across, "as_is": o.as_is, "pull": c.pull.map(|p| p.map(|x| round(x, 3))), "pull_source": c.source,
        "before": {"overhang_mm2": b.overhang, "height_mm": b.height, "across_layers": b.across}, "tried": c.rows.len()}),
    )
}

/// The part with its fins: what is known about them, the part when it was changed, and the fins.
struct Held {
    facts: Obj,
    part: Option<Solid>,
    walls: Option<Solid>,
}

/// Adds the fins that fit by themselves. Where they hold too little, the printer's own supports come on instead.
fn hold(ask: &Ask, s: &Solid, preset: &mut Obj, engine: &fins::Engine, bare: bool, notes: &mut Vec<String>) -> Held {
    let (mut facts, mut part, mut walls) = (Obj::new(), None, None);
    let mut own_supports = None;
    match fins::best(s, engine) {
        Ok(made) => {
            facts = object(made.facts);
            let bare = at(&facts, "uncovered_mm2").as_f64().unwrap_or(0.0);
            if at(&facts, "covered").as_f64().unwrap_or(1.0) < 0.5 && bare > LITTLE {
                own_supports = Some(
                    "Fins can't hold most of this overhang, so Bambu's own supports are on. Pull them off after printing.",
                );
            }
            (part, walls) = (made.part, made.walls);
        }
        Err(fins::Fail::No(why)) => {
            notes.push(format!("No fins added: {why}."));
            facts.extend(object(json!({"fins": 0, "warnings": [why]})));
            return Held { facts, part, walls };
        }
        Err(fins::Fail::Engine(why)) => {
            eprintln!("the fin engine gave no answer: {why}");
            facts.extend(object(json!({"fins": 0, "warnings": ["Fins could not be added this time. Turn on supports if parts of it hang in the air."]})));
            if fins::overhang(s) > 20.0 {
                own_supports = Some(
                    "Fins could not be added this time, so Bambu's own supports are on. Pull them off after printing.",
                );
            }
        }
    }
    if let Some(why) = own_supports.filter(|_| !bare && !ask.supports_chosen(preset)) {
        walls = None;
        // the part that is saved keeps its stepped screw holes, but what is printed is the plain one
        facts.insert("fins".into(), 0.into());
        facts.insert("teeth".into(), 0.into());
        facts.insert("warnings".into(), json!([why]));
        facts.insert("plain".into(), true.into());
        preset["process"]["enable_support"] = "1".into();
    }
    let n = |k: &str| at(&facts, k).as_i64().unwrap_or(0);
    let (fin, braces) = (n("fins"), n("braces"));
    if fin > 0 {
        let share = at(&facts, "covered").as_f64().unwrap_or(0.0) * 100.0;
        notes.push(format!(
            "Added {fin} snap-off fin{} covering {share:.0}% of the overhang. Leave slicer supports off unless a warning says otherwise.",
            many(fin)
        ));
    }
    if braces > 0 {
        notes.push(format!(
            "Added {braces} snap-off brace{} to keep it from wobbling.",
            many(braces)
        ));
    }
    if n("screw_holes") > 0 {
        notes.push("Added two thin steps inside each sunk screw hole, so it prints cleanly without a fin.".into());
    }
    notes.extend(strings(at(&facts, "warnings")));
    Held { facts, part, walls }
}

/// Puts the fins a person placed under the part. Gives back their shapes.
fn placed(
    dir: &Folder,
    lines: &[Line],
    engine: &fins::Engine,
    facts: &mut Obj,
    notes: &mut Vec<String>,
) -> Res<Vec<Solid>> {
    let drawn = fins::draw(&dir.file("part.stl"), lines, engine).map_err(Fail::Value)?;
    let solid = |w: &Value| -> Option<Solid> {
        let at: Vec<f64> = w["triangles"].as_array()?.iter().flat_map(flat).collect();
        let points = at.as_chunks::<3>().0.to_vec();
        let faces = (0..points.len() as i64 / 3)
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect();
        let mut s = Solid { points, faces };
        s.merge();
        Some(s)
    };
    let good: Vec<Solid> = drawn.iter().filter_map(solid).collect();
    let n = good.len() as i64;
    if n > 0 {
        notes.push(format!("Added the {n} fin{} you placed.", many(n)));
    }
    let lost = drawn.len() - good.len();
    if lost > 0 {
        let mut all = strings(at(facts, "warnings"));
        all.push(format!(
            "{lost} of the fins you placed no longer fit and were left out."
        ));
        facts.insert("warnings".into(), all.into());
    }
    let fin = at(facts, "fins").as_i64().unwrap_or(0) + n;
    facts.insert("own".into(), n.into());
    facts.insert("fins".into(), fin.into());
    Ok(good)
}

/// The print with its peel-off brim, in a file of its own because the brim needs other settings than the part.
const BRIMMED: &str = "print-brim.3mf";

/// Writes that file when the settings ask for an outer brim. Gives back the brim, with the model around the middle of the plate.
fn brimmed(dir: &Folder, model: &Solid, bed: &[f64; 3], preset: &Obj) -> Res<Option<Solid>> {
    // Bambu's own settings leave it out when the slicer may choose.
    if !matches!(
        at(preset, "process")["brim_type"].as_str(),
        None | Some("" | "outer_only" | "auto_brim")
    ) {
        return Ok(None);
    }
    let (path, by) = (dir.file(BRIMMED), [bed[0] / 2.0, bed[1] / 2.0, 0.0]);
    let file = std::fs::File::create(&path).map_err(broken)?;
    files::color_3mf(&[item(model, "", "")], &dir.said, file).map_err(Fail::Broken)?;
    let mut plate = plate::Plate::read(&path)?;
    if brim::stand(&mut plate, std::slice::from_ref(model), by, bed, preset) == 0 {
        std::fs::remove_file(&path).map_err(broken)?;
        return Ok(None); // the slicer's own, then
    }
    plate.write(&path, by, false)?;
    Ok(plate.fins.pop().map(|f| f.solid))
}

fn flat(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(a) => a.iter().flat_map(flat).collect(),
        v => v.as_f64().into_iter().collect(),
    }
}

pub fn prepare(ask: &mut Ask) -> Res<Obj> {
    ask.recall()?;
    ask.designed_for();
    if !ask.yes("one_color")
        && let Some(has) = plate::several(&ask.path.to_string_lossy()).filter(|h| !h.is_empty())
    {
        let again = filaments_again(ask, &has);
        ask.a.insert("filaments".into(), again);
        ask.a.insert("arrange".into(), true.into());
        return colored::ready(ask);
    }
    let (tag, bed) = ask.printer()?;
    let mut preset = ask.preset(ask.get("material"), ask.get("brand"), ask.get("changes"))?;
    let (mut mesh, mut notes) = load(&ask.path)?;
    if let Some(one) = fins::joined(&mesh) {
        mesh = one;
    }
    let laid = laid_out(&ask.path);
    if laid {
        notes.push("Kept the way it was designed to print.".into());
    }
    let dir = Folder::of(ask)?;
    let (with, said) = ask.slicer(&dir.was, &changed(&preset))?;
    notes.extend(said);
    let bare = ask.no_supports(&dir.was);
    dir.start(
        &ask.path,
        &[
            "print.gcode.3mf",
            "ticket.json",
            "fins.stl",
            "print.glb",
            "plate.3mf",
            BRIMMED,
        ],
    )?;
    let how = lay(ask, &mut mesh, ask.yes("orient") && !laid, bed, &mut notes)?;

    let paths = ["node", "script", "names"].map(|k| PathBuf::from(text(ask.get(k))));
    let choices = object(at(&preset, "fins").clone());
    let material = or_text(at(&preset, "material"));
    let engine = fins::Engine {
        node: &paths[0],
        script: &paths[1],
        names: &paths[2],
        layer: at(&preset, "layer_mm").as_f64().unwrap_or(0.2),
        material: &material,
        choices: &choices,
    };
    let mut held = Held {
        facts: object(json!({"fins": 0})),
        part: None,
        walls: None,
    };
    if ask.yes("fins") && !laid {
        held = hold(ask, &mesh, &mut preset, &engine, bare, &mut notes);
    }
    let Held { mut facts, part, walls } = held;
    let plain = facts.shift_remove("plain").is_some();
    let stands = pose(&mesh);
    let before = at(&dir.was, "asked");
    let (own, stood) = match ask.get("own_fins") {
        Value::Null if truthy(&before["own_fins"]) => (&before["own_fins"], before["pose"].as_str()),
        Value::Null => (&json!([]), None),
        v => (v, None),
    };
    let mut own = lines_of(own)?;
    if !own.is_empty() && stood.is_some_and(|s| !s.is_empty() && s != stands) {
        own.clear();
        notes
            .push("The fins you placed were left out, because the part now lies differently. Place them again.".into());
    }
    dir.stl("part.stl", part.as_ref().unwrap_or(&mesh))?;
    if let Some(w) = &walls {
        dir.stl("fins.stl", w)?; // the automatic ones, to show beside the part
    }
    facts.insert("file".into(), walls.is_some().into());
    let braced = truthy(at(&facts, "braces"));
    let advice = tune(
        ask,
        &mut preset,
        &dir.file("part.stl"),
        ask.get("brand"),
        &ask.skipped(&dir.was),
        braced,
    )
    .unwrap_or_default();
    let first = part.filter(|_| !plain).unwrap_or_else(|| mesh.clone());
    let mut model = vec![first];
    model.extend(walls);
    if !own.is_empty() {
        model.extend(placed(&dir, &own, &engine, &mut facts, &mut notes)?);
    }
    let model = together(&model);
    if sides(&model).iter().zip(bed).any(|(e, b)| *e > b) {
        return no("the part with its fins is too big for this printer");
    }
    let edge = brimmed(&dir, &model, &bed, &preset)?;
    let to_slice = dir.file(if edge.is_some() { BRIMMED } else { "print.stl" });
    if edge.is_some() {
        notes.push(brim::NOTE.into());
    }
    let model = edge.map_or_else(|| model.clone(), |e| together(&[model.clone(), e]));
    let named = text(ask.get("material")).to_uppercase();
    let report = ask.check(&mesh, &named, &bed, mesh.pieces());
    dir.stl("print.stl", &model)?;
    dir.bundle("bambu-settings.zip", &[&preset])?;
    let mut made = object(json!({"model": "print.stl", "settings": "bambu-settings.zip"}));
    // a missing picture must not fail the job
    match files::preview(&model.points, &model.faces, 720)
        .and_then(|png| std::fs::write(dir.file("preview.png"), png).map_err(|e| e.to_string()))
    {
        Ok(()) => drop(made.insert("preview".into(), "preview.png".into())),
        Err(why) => notes.push(format!("No preview picture ({why}).")),
    }
    let settings = Value::from(preset.clone());
    let sliced = ask.sliced(with, |a| {
        slice::one(
            &slice::Job {
                ctx: a.ctx,
                dir: &dir.dir,
                printer: a.get("printer"),
                seconds: 300.0,
                with,
            },
            &to_slice,
            &settings,
        )
    })?;
    if truthy(at(&sliced, "sliced")) {
        made.insert("sliced".into(), "print.gcode.3mf".into());
    }
    let pull = ask.get("pull");
    let mut wanted =
        object(json!({"brand": ask.get("brand"), "fins": ask.get("fins"), "pull": pull, "orient": ask.get("orient")}));
    if with == slice::Kind::Orca {
        wanted.insert("slicer".into(), with.key().into());
    }
    if bare {
        wanted.insert("no_supports".into(), true.into());
    }
    if !own.is_empty() {
        wanted.insert("own_fins".into(), json!(own));
        wanted.insert("pose".into(), stands.into());
    }
    ask.skipping(&mut wanted, &dir.was, &advice);
    notes.extend(strings(at(&preset, "notes")));
    let mut warnings = strings(at(&report, "warnings"));
    warnings.extend(strings(at(&facts, "warnings")));
    let plan = object(json!({
        "job": dir.slug, "dir": dir.dir, "source": dir.first, "name": dir.said, "printer": tag, "asked": wanted,
        "material": named, "goal": ask.get("goal"), "changes": changed(&preset), "tuned_for": at(&preset, "known"),
        "size_mm": sides(&mesh).map(|x| round(x, 1)), "orientation": how, "fins": facts, "slice": sliced, "files": made,
        "advice": advice, "settings": {"process": preset["process"]["name"], "filament": preset["filament"]["name"]},
        "notes": notes, "issues": at(&report, "issues"), "warnings": warnings,
    }));
    dir.finish(&ask.path, &plan)?;
    Ok(plan)
}

pub fn changed(preset: &Obj) -> Value {
    let c = at(preset, "changed");
    if truthy(c) { c.clone() } else { json!({}) }
}

/// A print made again keeps the filament and slot of each color, unless the material is another one.
fn filaments_again(ask: &Ask, has: &[String]) -> Value {
    let was = asked(&ask.out, &or_text(ask.get("into")));
    let was = at(&was, "filaments");
    let same = was.as_array().is_some_and(|w| w.len() == has.len());
    if same && was[0]["material"] == text(ask.get("material")).to_uppercase() {
        return was.clone();
    }
    let new =
        |c: &String| json!({"color": c, "material": ask.get("material"), "filament": ask.get("brand"), "slot": null});
    has.iter().map(new).collect()
}
