//! Plain-English goals to Bambu Studio presets. Every preset is a small overlay on a stock Bambu profile, so anything not
//! listed here keeps Bambu's own tuning.

use crate::{
    brands, measured,
    options::{self, Setup},
    orca,
    profiles::{self, Tables, first, given, named, names, own, stock},
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use studio3d_spools::{
    Ctx, Fail, Res,
    machines::machine,
    no,
    py::{Obj, at, float, or_text, repr, short, text, truthy},
};

/// What a print is for.
#[derive(Clone, Copy)]
pub struct Ask<'a> {
    pub printer: &'a Value,
    pub material: &'a Value,
    pub goal: &'a Value,
    pub brand: &'a Value,
}

fn many(v: &str, n: usize) -> Value {
    json!(vec![v; n])
}

fn count(p: &Value, k: &str) -> usize {
    p[k].as_array().map_or(1, Vec::len)
}

/// {process, filament, layer_mm, notes}: two importable Bambu presets. `changes` are single settings, see options.rs.
pub fn build(ctx: &Ctx, t: &Tables, ask: Ask, changes: &Value) -> Res<Obj> {
    let (pk, p) = t.printer(ask.printer)?;
    let mat = text(ask.material).to_uppercase();
    let (goals, materials) = (&t.print["goals"], &t.print["materials"]);
    let Some(m) = materials.get(&mat) else {
        return no(format!(
            "no tuned settings for {} yet; choose one of {}",
            repr(ask.material),
            names(materials)
        ));
    };
    let Some(g) = goals.get(or_text(ask.goal)) else {
        return no(format!(
            "unknown goal {}; choose one of {}",
            repr(ask.goal),
            names(goals)
        ));
    };
    let tag = or_text(&p["tag"]);
    let n_proc = count(p, "process_variants");
    let layer = g["layer"].as_f64().unwrap_or(0.2);

    let name = format!("Easy {} {mat} {tag}", or_text(&g["label"]));
    let mut process = object(json!({
        "from": "User", "name": name, "version": t.print["version"], "print_settings_id": name,
        "inherits": format!("{} @BBL {}", or_text(&p["layers"][layer.to_string()]), if pk == "p1s" { "X1C" } else { &tag }),
        "print_extruder_variant": p["process_variants"], "print_extruder_id": many("1", n_proc),
        "wall_loops": text(&g["walls"]), "sparse_infill_density": g["infill"],
        // grid infill crosses itself on every layer and the nozzle can catch on it
        "sparse_infill_pattern": "gyroid", "reduce_crossing_wall": "1",
    }));
    let mut speeds = if mat.starts_with("PETG") {
        object(t.print["petg_speeds"].clone())
    } else {
        Obj::new()
    };
    if let Some(slow) = g["slow_outer"].as_i64() {
        let now = at(&speeds, "outer_wall_speed").as_i64().unwrap_or(i64::MAX);
        speeds.insert("outer_wall_speed".into(), json!(slow.min(now)));
    }
    for (k, v) in speeds {
        process.insert(k, many(&text(&v), n_proc));
    }

    let brand = or_text(ask.brand);
    let maker = brands::find(ctx, &brand, &mat)?;
    // Bambu's own: its profile, untouched
    let exact = match (&maker, &ctx.bambu) {
        (None, Some(base)) => own(base, &tag, p["alias"].as_str())?
            .profile(&brand, &mat)
            .map(String::from),
        _ => None,
    };
    let maker_line = maker.as_ref().map(|m| or_text(at(m, "line")));
    let parent = m["parent"]
        .as_str()
        .or_else(|| m["parent"][pk].as_str())
        .map_or_else(|| format!("Generic {mat}"), String::from);
    let parent = maker_line
        .as_deref()
        .and_then(|l| brands::kin(t, &mat, l))
        .map_or(parent, String::from);
    let known = match (&maker, &exact) {
        (Some(m), _) => format!("{} {}", or_text(at(m, "brand")), or_text(at(m, "line"))),
        (_, Some(e)) => e.split(" @").next().unwrap_or(e).into(),
        _ => String::new(),
    };
    let base = ctx.bambu.as_deref();
    let Some(inherits) = exact.clone().or_else(|| named(base, "filament", p, &parent)) else {
        return no(format!("{} can't print {mat}", called(p)));
    };
    // on a few printers Bambu's general filaments have one column where the others have one for each kind of nozzle
    let variants = base
        .and_then(|b| stock(b, "filament", &inherits).ok())
        .map(|d| at(&d, "filament_extruder_variant").clone())
        .filter(Value::is_array)
        .unwrap_or_else(|| p["filament_variants"].clone());
    let n_fil = variants.as_array().map_or(1, Vec::len);
    let fname = format!("Easy {} {tag}", if known.is_empty() { &mat } else { &known });
    let mut filament = object(json!({
        "from": "User", "name": fname, "version": t.print["version"], "filament_settings_id": [fname],
        "inherits": inherits,
        "filament_extruder_variant": variants,
    }));
    if exact.is_none() {
        let tuned = m.get(pk).unwrap_or(&m[or_text(&p["like"])]);
        for (k, v) in tuned.as_object().into_iter().flatten() {
            filament.insert(k.clone(), v.as_str().map_or_else(|| v.clone(), |v| many(v, n_fil)));
        }
    }

    let mut notes = vec![or_text(&g["why"])];
    let mut notes_of = vec![];
    if let Some(f) = &maker {
        let said = Match {
            t,
            pk,
            like: p["like"].as_str().unwrap_or(pk),
            mat: &mat,
            layer,
            n_fil,
        }
        .maker(f, &process, &mut filament, changes);
        notes.push(said);
        if brands::gritty(t, maker_line.as_deref().unwrap_or("")) {
            notes.push(
                "The particles in this filament can wear out or clog a small nozzle. Use a hardened one, 0.4 mm or wider.".into(),
            );
        }
    } else if exact.is_some() {
        notes.push(format!("Uses Bambu's own settings for {known}."));
    } else if !brand.is_empty() {
        notes.push(format!(
            "No special settings for {brand} {mat}, so this uses the general {mat} ones."
        ));
    }
    notes.extend(given(&m["note"]).map(text));
    let d = brands::dry(maker.as_ref(), &m["dry"]);
    if truthy(&d) {
        let slots: Vec<String> = p["dry_slots"].as_array().into_iter().flatten().map(text).collect();
        let place = match slots.is_empty() {
            true => String::new(),
            false => format!(" Slots {} can dry it in the printer.", slots.join(" and ")),
        };
        let (c, hours) = (text(&d["temp_c"]), text(&d["hours"]));
        notes.push(format!(
            "Dry {mat} at {c}°C for {hours} hours first. Damp filament strings whatever the settings.{place}"
        ));
    }
    let name = if known.is_empty() { &brand } else { &known };
    let measured = measured::of(ctx, pk, &mat, name)?;
    for kind in ["process", "filament"] {
        let to = if kind == "process" { &mut process } else { &mut filament };
        let variants = if kind == "process" {
            "print_extruder_variant"
        } else {
            "filament_extruder_variant"
        };
        let n = count(&json!(to), variants);
        let from = base
            .and_then(|b| stock(b, kind, &text(at(to, "inherits"))).ok())
            .unwrap_or_default();
        for (k, v) in measured.get(kind).and_then(Value::as_object).into_iter().flatten() {
            let mut v = v.clone();
            // a goal that goes slower for its looks still does
            if let (true, Some(slow), Some(can)) = (k == "outer_wall_speed", g["slow_outer"].as_f64(), float(&v)) {
                v = json!(short(slow.min(can)));
            }
            let usual = from
                .get(k)
                .filter(|s| s.is_array())
                .cloned()
                .unwrap_or_else(|| t.all[kind][k]["stock"][or_text(&p["like"])].clone());
            to.insert(k.clone(), options::shaped(&usual, &v, n));
            notes_of.push(format!(
                "{} {}",
                options::name_of(t, kind, k),
                options::say(t, kind, k, &v)
            ));
        }
    }
    if !notes_of.is_empty() {
        notes.push(format!("From your test prints: {}.", notes_of.join(", ")));
    }
    let mut preset = object(
        json!({"material": mat, "process": process, "filament": filament, "layer_mm": g["layer"],
                                   "notes": [], "known": given(&json!(known)), "measured": measured, "dry": d}),
    );
    if changes.as_object().is_some_and(|c| c.values().any(truthy)) {
        let got = options::apply(&Setup::new(ctx, t, ask)?, &mut preset, changes)?;
        let said: Vec<String> = got["said"].as_array().into_iter().flatten().map(text).collect();
        if !said.is_empty() {
            preset.insert("changed".into(), got["changes"].clone());
            notes.push(format!("Your settings: {}.", said.join("; ")));
            notes.extend(got["warnings"].as_array().into_iter().flatten().map(text));
            for (part, key) in [("process", "print_settings_id"), ("filament", "filament_settings_id")] {
                let name = format!("{} changed", text(&preset[part]["name"]));
                preset[part][key] = if part == "filament" { json!([name]) } else { json!(name) };
                preset[part]["name"] = json!(name);
            }
        }
    }
    preset.insert("notes".into(), json!(notes));
    Ok(preset)
}

/// What people call the printer.
fn called(p: &Value) -> String {
    let tag = or_text(&p["tag"]);
    machine(&tag).map_or(tag, |m| format!("The {}", m.name))
}

fn object(v: Value) -> Obj {
    match v {
        Value::Object(o) => o,
        _ => Obj::new(),
    }
}

struct Match<'a> {
    t: &'a Tables,
    pk: &'a str,
    /// the printer whose numbers hold for this one too
    like: &'a str,
    mat: &'a str,
    layer: f64,
    n_fil: usize,
}

impl Match<'_> {
    /// Put a maker's numbers into the filament, at the speed this print really reaches. Returns what to tell the person.
    fn maker(&self, f: &Obj, process: &Obj, filament: &mut Obj, changes: &Value) -> String {
        let (t, mat, n) = (self.t, self.mat, self.n_fil);
        let (brand, line) = (or_text(at(f, "brand")), or_text(at(f, "line")));
        let flows = t.print["flow"].as_array().into_iter().flatten();
        let special = flows
            .into_iter()
            .find(|x| x["brand"] == brand.as_str() && x["line"] == line.as_str());
        let flow = special.map_or(&Value::Null, |x| x.get(self.pk).unwrap_or(&x[self.like]));
        for (k, v) in flow.as_object().into_iter().flatten() {
            filament.insert(k.clone(), many(&text(v), n));
        }
        let stock = &t.print["stock_flow"][mat];
        let stock = stock.get(self.pk).or(stock.get(self.like)).unwrap_or(stock);
        let mut most = float(&flow["filament_max_volumetric_speed"])
            .or(stock.as_f64())
            .unwrap_or(12.0);
        if let Some(other) = brands::kin(t, mat, &line) {
            most = if other.contains("Silk") { 7.5 } else { 18.0 };
        }
        let asked = given(&changes["process"]["inner_wall_speed"]).or(given(at(process, "inner_wall_speed")));
        let asked = asked.and_then(|v| float(first(v))).unwrap_or(300.0);
        // a wide, thick line can't go faster than the filament melts
        let speed = asked.min(most / (0.45 * self.layer));
        let usual = match mat {
            "PETG" => 245.0,
            "ABS" => 270.0,
            "ASA" => 260.0,
            "PETG-CF" => 255.0,
            _ => 220.0,
        };
        let steps = f["nozzle"].as_array().map_or(&[][..], |s| s);
        let c = brands::nozzle_c(steps, speed, usual);
        let (lo, hi) = brands::range(steps);
        let start = if hi.as_f64() < Some((c + 5) as f64) {
            text(&hi)
        } else {
            (c + 5).to_string()
        };
        filament.insert("filament_vendor".into(), json!([brand]));
        filament.insert("nozzle_temperature".into(), many(&c.to_string(), n));
        filament.insert("nozzle_temperature_initial_layer".into(), many(&start, n));
        filament.insert("nozzle_temperature_range_low".into(), json!([text(&lo)]));
        filament.insert("nozzle_temperature_range_high".into(), json!([text(&hi)]));
        let mut said = format!("Set for {brand} {line}: nozzle {c}°C");
        if truthy(at(f, "bed_c")) {
            let usual = match mat {
                _ if special.is_some() => 60,
                "PLA" | "PLA-CF" => 55,
                "PETG" | "PETG-CF" => 70,
                _ => 95,
            };
            let (usual, lo, hi) = (json!(usual), &f["bed_c"][0], &f["bed_c"][1]);
            let bed = if lo.as_f64() > usual.as_f64() { lo } else { &usual };
            let bed = text(if hi.as_f64() < bed.as_f64() { hi } else { bed });
            filament.insert("textured_plate_temp".into(), json!([bed]));
            filament.insert("textured_plate_temp_initial_layer".into(), json!([bed]));
            said += &format!(", plate {bed}°C");
        }
        if truthy(&steps[0]["speed"]) {
            said += &format!(", for walls at about {speed:.0} mm/s");
        }
        said + "."
    }
}

// ---- full profiles for slicing without a window (the slicer's command line does not resolve "inherits")

fn base(ctx: &Ctx) -> Res<&Path> {
    ctx.bambu.as_deref().ok_or_else(|| {
        Fail::NoFile("Bambu Studio's profiles were not found; install Bambu Studio or set STUDIO3D_BBL_PROFILES".into())
    })
}

/// A stock profile with one of our presets on top, as the slicer wants it.
fn full(base: &Path, kind: &str, from: &Value, over: &Value) -> Res<Obj> {
    let mut d = (*stock(base, kind, &text(from))?).clone();
    for (k, v) in over.as_object().into_iter().flatten() {
        if !["inherits", "include", "from", "version"].contains(&k.as_str()) {
            d.insert(k.clone(), v.clone());
        }
    }
    d.insert("from".into(), json!("system"));
    d.insert("type".into(), json!(kind));
    Ok(d)
}

fn write(out: &Value, name: &str, d: Obj) -> Res {
    let path = Path::new(&text(out)).join(format!("{name}.json"));
    fs::write(&path, Value::from(d).to_string()).map_err(|e| Fail::Broken(format!("{}: {e}", path.display())))?;
    Ok(json!(path))
}

/// Write full machine, process and filament files for the slicer. Gives back where each one is.
/// `orca`: in the words of OrcaSlicer, instead of Bambu Studio's.
pub fn write_slicer_profiles(ctx: &Ctx, t: &Tables, printer: &Value, preset: &Value, out: &Value, orca: bool) -> Res {
    let base = base(ctx)?;
    let (_, p) = t.printer(printer)?;
    let mut paths = Obj::new();
    for kind in ["machine", "process", "filament"] {
        let from = if kind == "machine" {
            &p["machine"]
        } else {
            &preset[kind]["inherits"]
        };
        let mut d = full(base, kind, from, &preset[kind])?;
        if kind == "process" {
            // without this the slicer assumes the Cool Plate: PETG is refused and PLA gets a 35 C bed
            d.insert("curr_bed_type".into(), t.print["plate"].clone());
        }
        if orca {
            d = orca::words(&t.orca, kind, d);
        }
        paths.insert(kind.into(), write(out, kind, d)?);
    }
    Ok(paths.into())
}

/// One full filament file for each color, in the order of the colors.
pub fn write_filaments(ctx: &Ctx, t: &Tables, presets: &Value, colors: &Value, out: &Value, orca: bool) -> Res {
    let base = base(ctx)?;
    let (presets, colors) = (
        presets.as_array().map_or(&[][..], |a| a),
        colors.as_array().map_or(&[][..], |a| a),
    );
    if presets.len() != colors.len() {
        return no("each color needs its own filament");
    }
    let mut paths = vec![];
    for (i, (preset, color)) in presets.iter().zip(colors).enumerate() {
        let mut d = full(base, "filament", &preset["filament"]["inherits"], &preset["filament"])?;
        d.insert("filament_colour".into(), json!([color]));
        if orca {
            d = orca::words(&t.orca, "filament", d);
        }
        paths.push(write(out, &format!("filament-{}", i + 1), d)?);
    }
    Ok(json!(paths))
}

/// Bambu's short code for the printer model, such as N10.
pub fn model_id(ctx: &Ctx, t: &Tables, printer: &Value) -> Res {
    let Some(base) = &ctx.bambu else { return Ok(Value::Null) };
    let machine = text(&t.printer(printer)?.1["machine"]);
    let name = machine.split(" 0.").next().unwrap_or(&machine);
    Ok(profiles::read(&base.join("machine").join(format!("{name}.json")))?["model_id"].clone())
}

/// The gap a fin leaves under the part: two layers for PETG, which welds to a closer support, one for the rest.
pub fn gap_for(layer: f64, material: &str) -> String {
    let layers = if material.to_uppercase().starts_with("PETG") {
        2.0
    } else {
        1.0
    };
    short((layer * layers).clamp(0.2, 0.6))
}
