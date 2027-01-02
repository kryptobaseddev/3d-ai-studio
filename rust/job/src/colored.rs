//! A colored 3MF: the parts stay as they lie, each color with its own filament.

use crate::{
    Ask, brim, broken,
    folder::{Folder, item},
    object, sides,
    single::changed,
    stand::{Finned, stand_fins},
    strings,
    tune::tune,
};
use serde_json::{Value, json};
use std::fs;
use studio3d_ready::{
    colors,
    layers::{self, Heights},
    plate::{self, Plate},
    slice::{self, Colored, Job},
    solid::Solid,
    steps::{Step, Turn},
};
use studio3d_shape::{fins, only, together};
use studio3d_spools::{
    Res, no,
    py::{Obj, at, int, or_text, round, text, truthy},
};
use studio3d_tools::files;

/// an AMS 3H holds nine spools
const MOST: usize = 9;

/// Plastics that stick to each other.
fn family(material: &str) -> &str {
    match material {
        "PLA" | "PLA-CF" => "PLA",
        "PETG" | "PETG-CF" => "PETG",
        "ABS" | "ASA" => "ABS",
        other => other,
    }
}

/// [{color, material, filament, slot}] as they were given, made tidy.
fn filaments(given: &Value, used: &[usize]) -> Res<Vec<Value>> {
    let Some(given) = given.as_array().filter(|g| (1..=MOST).contains(&g.len())) else {
        return no(format!("use 1 to {MOST} colors"));
    };
    let most = used.last().copied().unwrap_or(0);
    if most > given.len() {
        return no(format!(
            "the model uses {most} colors, but only {} filaments were given",
            given.len()
        ));
    }
    let mut kept = vec![];
    for f in given {
        let name = &f["filament"];
        let slot = match f["slot"].as_array() {
            None => Value::Null,
            Some(s) if s.len() == 2 => s.iter().map(|x| json!(int(x))).collect(),
            Some(_) => return no("a slot is its unit and its slot number"),
        };
        kept.push(
            json!({"color": colors::clean(&f["color"])?, "material": or_text(&f["material"]).to_uppercase(),
            "filament": if truthy(name) { name.clone() } else { Value::Null }, "slot": slot}),
        );
    }
    Ok(kept)
}

/// The parts in one color each, for a picture or a colored model.
fn by_color(plate: &Plate, by: [f64; 3]) -> Vec<(i64, Solid)> {
    let mut all: Vec<i64> = plate.parts.iter().flat_map(|p| p.which.iter().copied()).collect();
    all.sort_unstable();
    all.dedup();
    let whole: Vec<Solid> = plate.parts.iter().map(|p| moved(&p.points, &p.faces, by)).collect();
    let of = |n: i64| {
        let bits = plate.parts.iter().zip(&whole).filter_map(|(p, s)| {
            let faces: Vec<usize> = (0..p.which.len()).filter(|i| p.which[*i] == n).collect();
            (!faces.is_empty()).then(|| only(s, &faces))
        });
        together(&bits.collect::<Vec<_>>())
    };
    all.into_iter().map(|n| (n, of(n))).collect()
}

pub fn moved(points: &[[f64; 3]], faces: &[[i64; 3]], by: [f64; 3]) -> Solid {
    Solid {
        points: points.iter().map(|p| [0, 1, 2].map(|i| p[i] + by[i])).collect(),
        faces: faces.to_vec(),
    }
}

/// What holds for all colors once, and the rest with the color it is about.
fn notes_by_color(used: &[usize], presets: &[Obj]) -> Vec<String> {
    let every: Vec<Vec<String>> = used.iter().map(|n| strings(at(&presets[n - 1], "notes"))).collect();
    let mut out: Vec<String> = every[0]
        .iter()
        .filter(|x| every.iter().all(|e| e.contains(x)))
        .cloned()
        .collect();
    let shared = out.clone();
    for (i, e) in every.iter().enumerate() {
        out.extend(
            e.iter()
                .filter(|x| !shared.contains(x))
                .map(|x| format!("Color {}: {x}", i + 1)),
        );
    }
    out
}

/// What goes to the slicer for each thing on the plate: its own settings, and supports where a person painted them.
fn settings_of_each(ask: &Ask, own: &Value, count: usize, everywhere: bool, filament: &Value) -> Res<Vec<Obj>> {
    let Some(own) = own.as_array().filter(|o| o.len() == count) else {
        return Ok(vec![]); // it is another file now
    };
    let setup = json!({"printer": ask.get("printer"), "material": filament["material"], "goal": ask.get("goal"), "brand": filament["filament"]});
    let one = |o: &Value| {
        let mut all = Obj::new();
        if truthy(&o["process"]) {
            all = object(ask.settings("options.for_one", json!({"s": setup, "process": o["process"]}))?);
        }
        if truthy(&o["supports"]) && !all.contains_key("enable_support") {
            all.insert("enable_support".into(), "1".into());
            if !everywhere && !all.contains_key("support_type") {
                all.insert("support_type".into(), "tree(manual)".into());
            }
        }
        Ok(all)
    };
    own.iter().map(one).collect()
}

/// How thick the layers of each thing are at each height, where they follow its shape.
#[allow(clippy::too_many_arguments)]
fn heights(
    ask: &Ask,
    own: &Value,
    plate: &Plate,
    parts: &[Solid],
    preset: &Obj,
    filament: &Value,
    same: bool,
    low: f64,
) -> Res<Vec<Heights>> {
    let Some(own) = own.as_array().filter(|o| o.len() == plate.groups.len()) else {
        return Ok(vec![]);
    };
    let how: Vec<Option<&str>> = own.iter().map(|o| o["layers"].as_str()).collect();
    let Some(any) = how.iter().flatten().next() else {
        return Ok(vec![]);
    };
    let setup = json!({"printer": ask.get("printer"), "material": filament["material"], "goal": ask.get("goal"), "brand": filament["filament"]});
    let ends = ask.settings("options.layers", json!({"s": setup}))?;
    let ends = [0, 1].map(|i| ends[i].as_f64().unwrap_or(0.2));
    let number = |v: &Value| text(v).parse::<f64>().ok().filter(|n| *n > 0.0);
    let usual = preset["layer_mm"].as_f64().unwrap_or(0.2);
    let first = number(
        at(preset, "process")
            .get("initial_layer_print_height")
            .unwrap_or(&Value::Null),
    )
    .unwrap_or(0.2);
    let stands = |g: &std::ops::Range<usize>| -> Vec<Solid> {
        parts[g.clone()]
            .iter()
            .map(|s| moved(&s.points, &s.faces, [0.0, 0.0, -low]))
            .collect()
    };
    if same {
        // the tower grows with them, so there can be only one way
        let all = layers::follow(&stands(&(0..parts.len())), any, usual, first, ends);
        let high = |g| around(&stands(g)).1[2];
        return Ok(plate.groups.iter().map(|g| layers::up_to(&all, high(g))).collect());
    }
    let each = plate
        .groups
        .iter()
        .zip(&how)
        .enumerate()
        .map(|(i, (g, how))| match how {
            Some(how) => {
                let usual = plate
                    .settings
                    .get(i)
                    .and_then(|o| number(o.get("layer_height")?))
                    .unwrap_or(usual);
                layers::follow(&stands(g), how, usual, first, ends)
            }
            None => vec![],
        });
    Ok(each.collect())
}

/// What a test print changes on its way up: `[{"from": mm, "heat": °C}]` or `"advance"`, each within what the filament allows.
fn steps(ask: &Ask, given: &Value, filament: &Value) -> Res<Vec<Step>> {
    let setup = json!({"printer": ask.get("printer"), "material": filament["material"], "goal": ask.get("goal"), "brand": filament["filament"]});
    let mut out = vec![];
    for s in given.as_array().into_iter().flatten() {
        let (key, turn) = match (s["heat"].as_i64(), s["advance"].as_f64()) {
            (Some(c), None) => (json!({"nozzle_temperature": c}), Turn::Heat(c)),
            (None, Some(k)) => (json!({"pressure_advance": k}), Turn::Advance(k)),
            _ => return no("a step changes the heat or the flow dynamics"),
        };
        ask.settings("options.check", json!({"s": setup, "changes": {"filament": key}}))?;
        let Some(from) = s["from"].as_f64().filter(|z| (0.0..1000.0).contains(z)) else {
            return no("a step starts at a height");
        };
        out.push(Step { from, turn });
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    Ok(out)
}

pub fn prepare(ask: &mut Ask) -> Res<Obj> {
    ask.designed_for();
    ready(ask)
}

/// The same, with the changes as they are.
pub fn ready(ask: &mut Ask) -> Res<Obj> {
    let (tag, bed) = ask.printer()?;
    let mut plate = Plate::read(&ask.path)?;
    if plate.plates > 1 {
        return no("that file has more than one plate. Save the one you want on its own first");
    }
    let used: Vec<usize> = plate.used.iter().map(|n| *n as usize).collect();
    let kept = filaments(ask.get("filaments"), &used)?;
    let mut kinds: Vec<String> = used.iter().map(|n| text(&kept[n - 1]["material"])).collect();
    kinds.sort();
    kinds.dedup();
    if kinds.iter().any(|k| family(k) != family(&kinds[0])) {
        let all = kinds.join(" and ");
        return no(format!(
            "{all} don't stick to each other and need different heat. Use one material for all colors"
        ));
    }
    let build = |f: &Value| ask.preset(&f["material"], &f["filament"], ask.get("changes"));
    let mut presets = kept.iter().map(build).collect::<Res<Vec<Obj>>>()?;
    let arrange = ask.yes("arrange");
    let parts: Vec<Solid> = plate
        .parts
        .iter()
        .map(|p| moved(&p.points, &p.faces, [0.0; 3]))
        .collect();
    let (lo, hi) = together(&parts).size();
    let by = if arrange {
        [
            bed[0] / 2.0 - (lo[0] + hi[0]) / 2.0,
            bed[1] / 2.0 - (lo[1] + hi[1]) / 2.0,
            -lo[2],
        ]
    } else {
        [0.0; 3]
    };
    let (lo, hi) = ([0, 1, 2].map(|i| lo[i] + by[i]), [0, 1, 2].map(|i| hi[i] + by[i]));
    if lo[0] < -0.01 || lo[1] < -0.01 || (0..3).any(|i| hi[i] > bed[i] + 0.01) {
        let why = if arrange {
            "the parts don't fit on this printer's plate"
        } else {
            "a part hangs over the edge of the plate"
        };
        return no(why);
    }
    if lo[2].abs() > 0.05 {
        return no("the parts must stand on the plate");
    }

    let dir = Folder::of(ask)?;
    let (with, said) = ask.slicer(&dir.was, &changed(&presets[used[0] - 1]))?;
    let bare = ask.no_supports(&dir.was);
    let own = match ask.get("objects") {
        Value::Null => at(&dir.was, "asked")["objects"].clone(),
        own => own.clone(),
    };
    let by_height = match ask.get("by_height") {
        Value::Null => at(&dir.was, "asked")["by_height"].clone(),
        new => new.clone(),
    };
    let steps = steps(ask, &by_height, &kept[used[0] - 1])?;
    let everywhere = or_text(&presets[used[0] - 1]["process"]["enable_support"]) == "1";
    plate.settings = settings_of_each(ask, &own, plate.groups.len(), everywhere, &kept[used[0] - 1])?;
    let mut finned = Finned::default();
    if ask.yes("fins") && !bare && !ask.supports_chosen(&presets[used[0] - 1]) {
        finned = stand_fins(ask, &mut plate, &parts, by, &bed, &presets[used[0] - 1]);
    }
    let places = |plate: &Plate| -> Vec<Vec<f64>> {
        (plate.groups.iter().enumerate())
            .map(|(i, g)| {
                let (mut lo, mut hi) = around(&parts[g.clone()]);
                for f in plate.fins.iter().filter(|f| f.under == i) {
                    let (a, b) = around(std::slice::from_ref(&f.solid));
                    (lo, hi) = ([0, 1, 2].map(|k| lo[k].min(a[k])), [0, 1, 2].map(|k| hi[k].max(b[k])));
                }
                vec![lo[0] + by[0], lo[1] + by[1], hi[0] + by[0], hi[1] + by[1]]
            })
            .collect()
    };
    let free = |boxes: &Vec<Vec<f64>>| -> Res<Option<[f64; 2]>> {
        for size in [46.0, 36.0] {
            if let Some(at) = colors::room(boxes, &bed, &[size, size], 6.0)? {
                return Ok(Some(at));
            }
        }
        Ok(None)
    };
    let mut boxes = places(&plate);
    let mut spot = None;
    if used.len() > 1 {
        spot = free(&boxes)?;
        if spot.is_none() {
            let why = "there is no room left for the small tower that keeps the colors clean. It needs a free spot of about 4 x 4 cm";
            return no(why);
        }
    }
    dir.start(&ask.path, &["print.gcode.3mf", "ticket.json", "fins.stl", "part.stl"])?;
    let main = used[0] - 1;
    // a letter standing on its tag hangs over nothing
    let mesh = moved(&together(&parts).points, &together(&parts).faces, by);
    let need = fins::overhang(fins::joined(&mesh).as_ref().unwrap_or(&mesh));
    let mut notes = said;
    notes.extend(finned.notes.iter().cloned());
    if need > 20.0 && !finned.done && !bare && !ask.supports_chosen(&presets[main]) {
        presets[main]["process"]["enable_support"] = "1".into();
        notes.push("Some of it hangs in the air, so Bambu's own supports are on.".to_string());
    }
    if plate
        .settings
        .iter()
        .any(|o| o.get("support_type").is_some_and(|t| t == "tree(manual)"))
    {
        notes.push("Where you painted supports on a model, it gets them only there.".to_string());
    }
    if used.len() > 1 {
        let height = |o: &Obj| o.get("layer_height").map(text);
        let usual = presets[main]["layer_mm"].as_f64().map(studio3d_spools::py::short);
        if plate.settings.iter().filter_map(height).any(|h| Some(h) != usual) {
            return no(
                "with several colors, every model needs the same layer height. Put it back to usual for each model",
            );
        }
    }
    plate.heights = heights(
        ask,
        &own,
        &plate,
        &parts,
        &presets[main],
        &kept[main],
        used.len() > 1,
        lo[2] - by[2],
    )?;
    if plate.heights.iter().any(|h| !h.is_empty()) {
        notes.push("Layer heights follow the shape.".to_string());
        if used.len() > 1 {
            notes.push("With several colors every model gets the same heights, because of the tower that keeps the colors clean.".to_string());
        }
    }
    if with == slice::Kind::Orca {
        let mut lost = vec![];
        for o in &mut plate.settings {
            lost.extend(studio3d_settings::not_in_orca(ask.ctx, &json!({"process": o}))?);
            *o = studio3d_settings::one_in_orca(ask.ctx, std::mem::take(o))?;
        }
        lost.sort();
        lost.dedup();
        if !lost.is_empty() {
            notes.push(format!(
                "OrcaSlicer doesn't have these settings of single models: {}.",
                lost.join(", ")
            ));
        }
    }
    let whole = |plate: &Plate| {
        let mut all = vec![moved(&mesh.points, &mesh.faces, [0.0; 3])];
        all.extend(plate.fins.iter().map(|f| moved(&f.solid.points, &f.solid.faces, by)));
        together(&all)
    };
    dir.stl("print.stl", &whole(&plate))?;
    let brand = &kept[main]["filament"];
    let advice = tune(
        ask,
        &mut presets[main],
        &dir.file("print.stl"),
        brand,
        &ask.skipped(&dir.was),
        false,
    )
    .unwrap_or_default();
    let (fins, own_settings) = (plate.fins.len(), plate.settings.clone());
    if brim::stand(&mut plate, &parts, by, &bed, &presets[main]) > 0 {
        let now = places(&plate);
        let at = if used.len() > 1 { free(&now)? } else { None };
        if used.len() > 1 && at.is_none() {
            // the tower needs the room more
            plate.fins.truncate(fins);
            plate.settings = own_settings;
        } else {
            (boxes, spot) = (now, at);
            notes.push(brim::NOTE.to_string());
            dir.stl("print.stl", &whole(&plate))?;
        }
    }
    plate.write(&dir.file("plate.3mf"), by, false)?;
    let split = by_color(&plate, [0.0; 3]);
    let hue = |n: usize| text(&kept[n - 1]["color"]);
    let shown: Vec<_> = split
        .iter()
        .map(|(n, s)| item(s, &format!("Color {n}"), &hue(*n as usize)))
        .chain(
            plate
                .fins
                .iter()
                .map(|f| item(&f.solid, if f.brim { plate::BRIM } else { plate::FINS }, "#9aa2ae")),
        )
        .collect();
    fs::write(dir.file("print.glb"), files::glb(&shown)).map_err(broken)?;
    let mut made = object(
        json!({"model": "print.stl", "colored": "print.glb", "plate": "plate.3mf", "settings": "bambu-settings.zip"}),
    );
    if !arrange {
        notes.insert(0, "Kept the way you laid it out.".to_string());
    }
    dir.bundle(
        "bambu-settings.zip",
        &used.iter().map(|n| &presets[n - 1]).collect::<Vec<_>>(),
    )?;
    // a missing picture must not fail the job
    match files::picture(&shown, 720, (-62.0, 38.0))
        .and_then(|png| fs::write(dir.file("preview.png"), png).map_err(|e| e.to_string()))
    {
        Ok(()) => drop(made.insert("preview".into(), "preview.png".into())),
        Err(why) => notes.push(format!("No preview picture ({why}).")),
    }
    let (first, all) = (Value::from(presets[main].clone()), json!(presets));
    let hues: Value = kept.iter().map(|f| f["color"].clone()).collect();
    let mut sliced = ask.sliced(with, |a| {
        let job = Job {
            ctx: a.ctx,
            dir: &dir.dir,
            printer: a.get("printer"),
            seconds: 300.0,
            with,
        };
        slice::colored(
            &job,
            &Colored {
                main: &first,
                presets: &all,
                hues: &hues,
                boxes,
                spot,
                own: &plate.settings,
                steps: &steps,
            },
        )
    })?;
    let [tower, cost, grams] = ["tower", "cost", "grams"].map(|k| sliced.shift_remove(k).unwrap_or_default());
    if truthy(at(&sliced, "sliced")) {
        made.insert("sliced".into(), "print.gcode.3mf".into());
    }
    let main = &presets[main];
    let report = ask.check(&mesh, &text(at(main, "material")), &bed, mesh.pieces());
    let mut wanted = object(
        json!({"brand": brand, "fins": ask.yes("fins"), "pull": null, "orient": false, "filaments": kept, "arrange": arrange}),
    );
    if truthy(&own) {
        wanted.insert("objects".into(), own);
    }
    if truthy(&by_height) {
        wanted.insert("by_height".into(), by_height);
    }
    if with == slice::Kind::Orca {
        wanted.insert("slicer".into(), with.key().into());
    }
    if bare {
        wanted.insert("no_supports".into(), true.into());
    }
    ask.skipping(&mut wanted, &dir.was, &advice);
    let color = |n: &usize| {
        let f = &kept[n - 1];
        json!({"filament": n, "color": f["color"], "material": f["material"], "slot": f["slot"], "tuned_for": at(&presets[n - 1], "known"),
            "grams": grams.get(n.to_string())})
    };
    notes.extend(notes_by_color(&used, &presets));
    let plan = object(json!({
        "job": dir.slug, "dir": dir.dir, "source": dir.first, "name": dir.said, "printer": tag, "asked": wanted,
        "material": at(main, "material"), "goal": ask.get("goal"), "changes": changed(main), "tuned_for": at(main, "known"),
        "size_mm": sides(&mesh).map(|x| round(x, 1)), "orientation": {"as_is": true}, "fins": fins_of(&finned), "slice": sliced, "files": made,
        "advice": advice, "colors": used.iter().map(color).collect::<Vec<_>>(), "filaments_in_file": kept.len(), "tower": tower,
        "color_cost": cost, "settings": {"process": main["process"]["name"], "filament": main["filament"]["name"]},
        "notes": notes, "issues": at(&report, "issues"), "warnings": at(&report, "warnings"),
    }));
    dir.finish(&ask.path, &plan)?;
    Ok(plan)
}

/// Corners no triangle uses count, too.
pub fn around(parts: &[Solid]) -> ([f64; 3], [f64; 3]) {
    parts
        .iter()
        .flat_map(|s| &s.points)
        .fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
            ([0, 1, 2].map(|i| lo[i].min(p[i])), [0, 1, 2].map(|i| hi[i].max(p[i])))
        })
}

fn fins_of(f: &Finned) -> Value {
    match f.braces {
        0 => json!({"fins": f.count}),
        n => json!({"fins": f.count, "braces": n}),
    }
}
