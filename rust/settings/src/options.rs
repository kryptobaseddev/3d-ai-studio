//! Every print and filament setting Bambu Studio has: read them, check a change, save a set by name.
//!
//! A change is {"process": {key: value}, "filament": {key: value}, "fins": {key: value}} on top of a goal. Nothing here edits
//! a Bambu profile, so "back to normal" is always just leaving the change out. Settings that run code or describe hardware
//! are not in the list and are refused. "fins" are the snap-off fins' own settings: they shape the model and never reach
//! the slicer.

use crate::{
    build::{Ask, build, gap_for},
    profiles::{Tables, first, given, stock},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc};
use studio3d_spools::{
    Ctx, Fail, Res, keep,
    machines::machine,
    no,
    py::{Obj, at, or_text, repr, round, short, text, truthy},
};

const SLICER: [&str; 2] = ["process", "filament"];
const KINDS: [&str; 3] = ["process", "filament", "fins"];

/// One printer, material and goal, with Bambu's stock values under it.
pub struct Setup<'a> {
    t: &'a Tables,
    printer: &'a Value,
    tag: String,
    material: String,
    usual: Obj,
    machine: Arc<Obj>,
    process: Arc<Obj>,
    filament: Arc<Obj>,
}

/// How a number reads, with or without a percent sign.
fn num(v: &Value) -> Option<f64> {
    if v.is_null() {
        None
    } else {
        text(v).trim_end_matches('%').trim().parse().ok()
    }
}

impl<'a> Setup<'a> {
    pub fn new(ctx: &Ctx, t: &'a Tables, ask: Ask) -> Res<Self> {
        let Some(base) = &ctx.bambu else {
            return Err(Fail::NoFile(
                "Changing single settings needs Bambu Studio on the computer that runs this app.".into(),
            ));
        };
        let (_, printer) = t.printer(ask.printer)?;
        let usual = build(ctx, t, ask, &Value::Null)?;
        let parent = |k: &str| stock(base, k, &text(&usual[k]["inherits"]));
        Ok(Self {
            t,
            printer,
            tag: or_text(&printer["tag"]),
            material: text(ask.material).to_uppercase(),
            machine: stock(base, "machine", &text(&printer["machine"]))?,
            process: parent("process")?,
            filament: parent("filament")?,
            usual,
        })
    }

    fn stock(&self, kind: &str) -> &Obj {
        if kind == "process" {
            &self.process
        } else {
            &self.filament
        }
    }

    fn shipped(&self, kind: &str, key: &str) -> &Value {
        let stock = &self.t.all[kind][key]["stock"];
        // Bambu's defaults were read from files made for these two; the others share them
        stock
            .get(self.tag.to_lowercase())
            .unwrap_or(&stock[self.printer["like"].as_str().unwrap_or_default()])
    }

    /// What a setting is now, with our tuning.
    fn usual(&self, kind: &str, key: &str) -> Value {
        if kind == "fins" && key == "fin_gap" {
            return json!(gap_for(self.usual["layer_mm"].as_f64().unwrap_or(0.2), &self.material));
        }
        let v = &self.usual.get(kind).unwrap_or(&Value::Null)[key];
        if v.is_null() {
            self.bambu(kind, key)
        } else {
            self.settle(kind, key, v)
        }
    }

    /// What a setting is as Bambu ships it.
    fn bambu(&self, kind: &str, key: &str) -> Value {
        if kind == "fins" {
            return self.t.all[kind][key]["stock"].clone();
        }
        let v = at(self.stock(kind), key);
        self.settle(kind, key, if v.is_null() { self.shipped(kind, key) } else { v })
    }

    fn settle(&self, kind: &str, key: &str, v: &Value) -> Value {
        let mut v = first(v);
        if v == "nil" {
            // the filament leaves this to the printer
            v = first(at(
                &self.machine,
                self.t.all[kind][key]["printer_key"].as_str().unwrap_or(key),
            ));
            if !truthy(v) {
                return Value::Null;
            }
        }
        if v == "" || v.as_array().is_some_and(Vec::is_empty) {
            Value::Null
        } else {
            v.clone()
        }
    }

    fn machine_most(&self, k: &str) -> Res<f64> {
        num(first(at(&self.machine, k)))
            .map_or_else(|| Err(Fail::Broken(format!("the printer's profile has no {k}"))), Ok)
    }

    fn limits(&self, kind: &str, key: &str) -> Res<(f64, f64)> {
        let e = &self.t.all[kind][key];
        let (lo, hi) = (e["min"].as_f64(), e["max"].as_f64());
        if kind == "fins" {
            return Ok((lo.unwrap_or(0.0), hi.unwrap_or(0.0)));
        }
        let stock = num(&self.bambu(kind, key));
        if key == "layer_height" {
            return Ok((
                self.machine_most("min_layer_height")?,
                self.machine_most("max_layer_height")?,
            ));
        }
        if key.starts_with("nozzle_temperature") {
            let end = |k: &str| num(first(at(&self.filament, k)));
            let (lo, hi) = (
                end("nozzle_temperature_range_low"),
                end("nozzle_temperature_range_high"),
            );
            return lo
                .zip(hi)
                .ok_or_else(|| Fail::Broken("the filament's profile has no temperature range".into()));
        }
        if key.contains("plate_temp") {
            let most = machine(&self.tag).map_or(80.0, |m| m.bed_max as f64);
            return Ok(stock
                .filter(|s| *s != 0.0)
                .map_or((0.0, 0.0), |s| ((s - 15.0).max(0.0), (s + 15.0).min(most))));
        }
        if key == "chamber_temperatures" {
            let warm = text(at(&self.machine, "support_chamber_temp_control")) == "1";
            let most = self.t.print["chamber"][&self.material].as_f64().unwrap_or(65.0);
            return Ok((0.0, if warm { most } else { 0.0 }));
        }
        if key == "filament_max_volumetric_speed" {
            return Ok((0.5, round(stock.unwrap_or(0.0) * 1.5, 1)));
        }
        let ours = &self.t.print["limits"][key];
        if let (Some(lo), Some(hi)) = (ours[0].as_f64(), ours[1].as_f64()) {
            return Ok((lo, hi));
        }
        if key.ends_with("line_width") && !key.contains("tower") {
            return Ok((0.3, 0.8));
        }
        let unit = or_text(&e["unit"]);
        let (mut lo, mut hi) = (lo, hi);
        if unit.contains("mm/s²") {
            lo = Some(if stock == Some(0.0) { 0.0 } else { 100.0 });
            hi = Some(self.machine_most("machine_max_acceleration_extruding")?);
        } else if unit.contains("mm/s") && !unit.contains("mm³") {
            lo = Some(if stock == Some(0.0) || key.contains("overhang") {
                0.0
            } else {
                1.0
            });
            let most = self.machine_most("machine_max_speed_x")?;
            // moving can be faster than printing
            hi = Some(if key.starts_with("travel") {
                most
            } else {
                most.min(600.0)
            });
        }
        let hi = hi.filter(|_| unit != "layers").unwrap_or(match unit.as_str() {
            "%" => 200.0,
            "°" => 360.0,
            "layers" => 1000.0,
            "°C" => 300.0,
            _ => 400.0,
        });
        Ok((lo.unwrap_or(-hi), hi.max(stock.unwrap_or(0.0))))
    }

    fn choices(&self, kind: &str, key: &str) -> Vec<Value> {
        let mut c = self.t.all[kind][key]["choices"].as_array().cloned().unwrap_or_default();
        let now = self.bambu(kind, key);
        if !now.is_null() && !c.contains(&now) {
            c.push(now);
        }
        c
    }
}

fn find<'a>(t: &'a Tables, kind: &str, key: &str) -> Res<&'a Value> {
    if let Some(e) = t.all[kind].get(key) {
        return Ok(e);
    }
    let key_said = repr(&json!(key));
    no(match KINDS.iter().find(|k| t.all[**k].get(key).is_some()) {
        Some(other) => format!("{key_said} is a {other} setting"),
        None => format!("there is no changeable setting called {key_said}"),
    })
}

pub fn name_of(t: &Tables, kind: &str, key: &str) -> String {
    or_text(given(&t.print["easy"][kind][key][0]).unwrap_or(&t.all[kind][key]["label"]))
}

/// One value in Bambu's own spelling, or a reason a person can read.
fn clean(s: &Setup, kind: &str, key: &str, v: &Value) -> Res<String> {
    let e = find(s.t, kind, key)?;
    let (name, form, unit) = (name_of(s.t, kind, key), or_text(&e["type"]), or_text(&e["unit"]));
    if form == "yes_no" {
        let is = |n: f64, words: [&str; 4]| {
            v.as_bool().map(|b| f64::from(u8::from(b))).or(v.as_f64()) == Some(n)
                || v.as_str().is_some_and(|v| words.contains(&v))
        };
        return match (
            is(1.0, ["1", "true", "yes", "on"]),
            is(0.0, ["0", "false", "no", "off"]),
        ) {
            (true, _) => Ok("1".into()),
            (_, true) => Ok("0".into()),
            _ => no(format!("{name} is yes or no")),
        };
    }
    if form == "choice" {
        let c = s.choices(kind, key);
        let all: Vec<String> = c.iter().map(text).collect();
        return if c.contains(v) {
            Ok(text(v))
        } else {
            no(format!("{name} is one of: {}", all.join(", ")))
        };
    }
    let Some(n) = num(v).filter(|n| n.is_finite() && !v.is_boolean()) else {
        return no(format!("{name} must be a number"));
    };
    let share = text(v).trim().ends_with('%');
    if share && form == "number" {
        let unit = if unit.is_empty() { "plain numbers" } else { &unit };
        return no(format!("{name} is in {unit}, not a percentage"));
    }
    let (lo, hi) = if share && form == "number_or_percent" {
        (0.0, 200.0)
    } else {
        s.limits(kind, key)?
    };
    if !(lo..=hi).contains(&n) {
        let on = format!("for {} on the {}", s.material, s.tag);
        if lo == hi {
            return no(format!("{name} can't be changed {on}"));
        }
        let unit = match share || form == "percent" {
            true => "%".into(),
            false if unit.is_empty() || unit.contains("or") => String::new(),
            false => format!(" {unit}"),
        };
        return no(format!("{name} must be from {} to {}{unit} {on}", short(lo), short(hi)));
    }
    if truthy(&e["whole"]) && n.fract() != 0.0 {
        return no(format!("{name} must be a whole number"));
    }
    let stock = s.bambu(kind, key);
    let percent = share || (form == "percent" && (!truthy(&stock) || text(&stock).ends_with('%')));
    Ok(short(n) + if percent { "%" } else { "" })
}

/// Settings that hold for the whole print, whichever model they are for: how it travels, its first layer, the tower.
fn whole_print(key: &str) -> bool {
    const STARTS: [&str; 10] = [
        "accel_to_decel_",
        "avoid_crossing_",
        "enable_tower_",
        "initial_layer_",
        "max_volumetric_",
        "prime_tower_",
        "skirt_",
        "spiral_mode",
        "travel_",
        "reduce_",
    ];
    const ONES: [&str; 13] = [
        "default_acceleration",
        "draft_shield",
        "enable_arc_fitting",
        "enable_mixed_color_sublayer",
        "enable_order_independent_overlap_carving",
        "enable_prime_tower",
        "is_infill_first",
        "max_travel_detour_distance",
        "resolution",
        "standby_temperature_delta",
        "top_z_overrides_xy_distance",
        "wipe_tower_no_sparse_layers",
        "z_direction_outwall_speed_continuous",
    ];
    let starts = key != "initial_layer_flow_ratio" && STARTS.iter().any(|s| key.starts_with(s));
    starts || ONES.contains(&key) || key.ends_with("_acceleration") || key.ends_with("_jerk")
}

/// Settings for one model on a plate, ready for the slicer. One that is the usual value is kept: the rest of the plate may
/// have another.
pub fn layers(s: &Setup) -> Res {
    let (lo, hi) = s.limits("process", "layer_height")?;
    Ok(json!([lo, hi]))
}

pub fn for_one(s: &Setup, process: &Value) -> Res<Obj> {
    let mut out = Obj::new();
    for (key, v) in process.as_object().into_iter().flatten() {
        let new = clean(s, "process", key, v)?;
        if whole_print(key) {
            return no(format!(
                "{} holds for the whole print, not for one model",
                name_of(s.t, "process", key)
            ));
        }
        out.insert(key.clone(), json!(new));
    }
    Ok(out)
}

/// The same values as they were given, each in Bambu's spelling and within its limits, also those that are usual already.
pub fn cleaned(s: &Setup, changes: &Value) -> Res {
    let mut out = json!({});
    for kind in SLICER {
        for (key, v) in changes[kind].as_object().into_iter().flatten() {
            out[kind][key] = json!(clean(s, kind, key, v)?);
        }
    }
    Ok(out)
}

/// A value as Bambu's profile has it: alone, or once for each kind of nozzle.
pub fn shaped(stock: &Value, v: &Value, n: usize) -> Value {
    match stock.as_array().map(Vec::len) {
        None | Some(0) => v.clone(),
        Some(len) => json!(vec![v; if len == n { n } else { 1 }]),
    }
}

struct Checked {
    changes: Obj,
    said: Vec<String>,
}

fn look(s: &Setup, changes: &Value) -> Res<Checked> {
    let mut out = Checked {
        changes: KINDS.iter().map(|k| ((*k).into(), json!({}))).collect(),
        said: vec![],
    };
    if truthy(changes) && !changes.is_object() {
        return no("changes look like {'process': {…}, 'filament': {…}, 'fins': {…}}");
    }
    for (kind, part) in changes.as_object().into_iter().flatten() {
        let Some(part) = part.as_object().filter(|_| KINDS.contains(&kind.as_str())) else {
            let kind = repr(&json!(kind));
            return no(format!(
                "changes look like {{'process': {{…}}, 'filament': {{…}}, 'fins': {{…}}}}, not {kind}"
            ));
        };
        for (key, v) in part {
            let new = clean(s, kind, key, v)?;
            let old = s.usual(kind, key);
            let (o, n) = (text(&old), json!(new));
            let even = num(&n).is_some() && num(&n) == num(&old) && new.ends_with('%') == o.ends_with('%');
            if !old.is_null() && (new == o || even) {
                continue; // already so
            }
            out.said.push(format!(
                "{}: {} to {}",
                name_of(s.t, kind, key),
                say(s.t, kind, key, &old),
                say(s.t, kind, key, &n)
            ));
            out.changes[kind][key] = n;
        }
    }
    Ok(out)
}

/// {changes, said, warnings}: values ready for the slicer, what changed in words, and what to watch for.
pub fn check(s: &Setup, changes: &Value) -> Res {
    let c = look(s, changes)?;
    let warnings = warnings(s, &c.changes);
    Ok(json!({"changes": c.changes, "said": c.said, "warnings": warnings}))
}

pub fn say(t: &Tables, kind: &str, key: &str, v: &Value) -> String {
    let e = &t.all[kind][key];
    if v.is_null() {
        return "automatic".into();
    }
    let v = text(v);
    if e["type"] == "yes_no" {
        return if v == "1" { "on" } else { "off" }.into();
    }
    let unit = or_text(&e["unit"]);
    if e["type"] == "choice" || v.ends_with('%') || unit.is_empty() || unit.contains(" or ") {
        return v;
    }
    format!(
        "{v}{}{unit}",
        if ["%", "°"].contains(&unit.as_str()) { "" } else { " " }
    )
}

fn warnings(s: &Setup, c: &Obj) -> Vec<String> {
    let now = |kind: &str, key: &str| c[kind].get(key).cloned().unwrap_or_else(|| s.usual(kind, key));
    let n = |kind: &str, key: &str| num(&now(kind, key)).unwrap_or(0.0);
    let set = |kind: &str, key: &str| c[kind].get(key).is_some();
    let (p, f) = ("process", "filament");
    let mut out: Vec<String> = vec![];
    let (height, melt) = (n(p, "layer_height"), n(f, "filament_max_volumetric_speed"));
    for key in [
        "outer_wall_speed",
        "inner_wall_speed",
        "sparse_infill_speed",
        "top_surface_speed",
    ] {
        let width = key.replace("speed", "line_width");
        let width = Some(n(p, &width)).filter(|w| *w != 0.0).unwrap_or(0.42);
        if set(p, key) && n(p, key) * height * width > melt * 1.02 {
            let real = melt / height / width;
            out.push(format!(
                "{} will stay near {real:.0} mm/s, because this filament can't melt faster.",
                name_of(s.t, p, key)
            ));
        }
    }
    let mut warn = |when: bool, what: &str| {
        if when {
            out.push(what.into());
        }
    };
    let vase = now(p, "spiral_mode") == "1";
    let walls = n(p, "wall_loops");
    warn(
        vase && (walls != 1.0 || n(p, "sparse_infill_density") != 0.0 || n(p, "top_shell_layers") != 0.0),
        "Vase needs 1 wall, 0% infill and 0 top layers.",
    );
    warn(
        walls < 2.0 && set(p, "wall_loops") && !vase,
        "One wall is weak and may show the infill.",
    );
    warn(
        n(p, "sparse_infill_density") > 50.0 && set(p, "sparse_infill_density"),
        "Infill above 50% mostly adds time. More walls make a stronger part.",
    );
    let fan = if set(f, "fan_max_speed") {
        n(f, "fan_max_speed")
    } else {
        0.0
    };
    let petg = s.material.starts_with("PETG");
    warn(
        petg && fan > 70.0,
        "That much fan makes PETG layers hold together less well.",
    );
    warn(
        ["ABS", "ASA"].contains(&s.material.as_str()) && fan > 60.0,
        &format!("That much fan can make {} crack.", s.material),
    );
    let pull = "filament_retraction_length";
    warn(
        n(f, pull) > 1.2 && set(f, pull),
        "Pulling back more than 1.2 mm can clog this kind of nozzle.",
    );
    let gap = "support_top_z_distance";
    warn(
        set(p, gap) && n(p, gap) < height * 0.75,
        "Supports this close may weld to the part.",
    );
    warn(
        set("fins", "fin_gap") && petg && n("fins", "fin_gap") < 0.3,
        "PETG fins this close may weld to the part.",
    );
    let braces = c["fins"]
        .as_object()
        .is_some_and(|f| f.keys().any(|k| k.starts_with("fin_brace_")));
    warn(
        now("fins", "fin_braces") != "1" && braces,
        "Turn on Braces for tall parts, or the other brace settings do nothing.",
    );
    warn(
        now("fins", "fin_teeth") != "1" && set("fins", "fin_grip"),
        "Grip needs Teeth.",
    );
    let least = "slow_down_layer_time";
    warn(
        set(f, least) && n(f, least) < 4.0,
        "Tiny layers may not have time to set.",
    );
    out
}

/// Which settings to list.
pub struct Want<'a> {
    pub every: bool,
    pub search: &'a str,
    pub kind: Option<&'a str>,
    /// only those that one model on a plate can have for itself
    pub each: bool,
}

/// Settings with their value now, the usual value, Bambu's, and how far they may go.
pub fn listing(s: &Setup, changes: &Value, want: Want) -> Res<Vec<Value>> {
    let c = look(s, changes)?.changes;
    let search = want.search.to_lowercase();
    let words: Vec<&str> = search.split_whitespace().collect();
    let kinds = match want.kind {
        None if want.each => &KINDS[..1],
        None => &KINDS[..],
        Some(k) => match KINDS.iter().position(|x| *x == k) {
            Some(i) => &KINDS[i..=i],
            None => return no(format!("settings are {}, not {}", KINDS.join(" or "), repr(&json!(k)))),
        },
    };
    let mut rows = vec![];
    for k in kinds.iter().copied() {
        let all = want.every || !words.is_empty() || (want.kind == Some("fins"));
        let from = if all { &s.t.all[k] } else { &s.t.print["easy"][k] };
        for key in from.as_object().into_iter().flatten().map(|x| x.0) {
            if want.each && whole_print(key) {
                continue;
            }
            let e = find(s.t, k, key)?;
            let easy = s.t.print["easy"][k].get(key).map(|x| &x[1]);
            let (name, label) = (name_of(s.t, k, key), or_text(&e["label"]));
            if !words.is_empty() {
                let about = easy.map(text).unwrap_or_default();
                let hay = format!("{name} {label} {key} {} {about}", or_text(&e["group"]))
                    .to_lowercase()
                    .replace('_', " ");
                if !words.iter().all(|w| hay.contains(w)) {
                    continue;
                }
            }
            let (usual, set) = (s.usual(k, key), c[k].get(key));
            let mut r = json!({"kind": k, "key": key, "name": name, "group": e["group"], "type": e["type"],
                               "value": set.unwrap_or(&usual), "usual": usual, "bambu": s.bambu(k, key), "changed": set.is_some(),
                               "easy": easy.is_some(), "expert": e["level"] == 3});
            if let Some(help) = easy.or(given(&e["help"])) {
                r["help"] = help.clone();
            }
            if name != label {
                r["bambu_name"] = json!(label);
            }
            if truthy(&e["unit"]) {
                r["unit"] = e["unit"].clone();
            }
            if e["type"] == "choice" {
                r["choices"] = json!(s.choices(k, key));
            } else if e["type"] != "yes_no" {
                let (lo, hi) = s.limits(k, key)?;
                if lo == hi {
                    continue; // not a thing on this printer or for this filament
                }
                r["min"] = json!(lo);
                r["max"] = json!(hi);
                r["whole"] = json!(truthy(&e["whole"]));
            }
            rows.push(r);
        }
    }
    Ok(rows)
}

/// Put checked changes into a preset. Returns check()'s answer.
pub fn apply(s: &Setup, preset: &mut Obj, changes: &Value) -> Res {
    let got = check(s, changes)?;
    preset.insert("fins".into(), got["changes"]["fins"].clone());
    for kind in SLICER {
        let variants = ["print", "filament"][usize::from(kind == "filament")];
        let n = preset[kind][format!("{variants}_extruder_variant")]
            .as_array()
            .map_or(1, Vec::len);
        for (key, v) in got["changes"][kind].as_object().into_iter().flatten() {
            let stock = s.stock(kind).get(key).unwrap_or(s.shipped(kind, key));
            preset[kind][key] = shaped(stock, v, n);
        }
    }
    if let Some(h) = num(&got["changes"]["process"]["layer_height"]) {
        preset.insert("layer_mm".into(), json!(h));
    }
    Ok(got)
}

// ---- sets saved by name

fn path(ctx: &Ctx) -> PathBuf {
    ctx.config.join("print-settings.json")
}

pub fn saved(ctx: &Ctx) -> Res<Obj> {
    match fs::read(path(ctx)) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| {
            Fail::Value(format!(
                "the file with your saved settings can't be read ({e}): {}",
                path(ctx).display()
            ))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Obj::new()),
        Err(e) => Err(Fail::Broken(e.to_string())),
    }
}

fn write(ctx: &Ctx, d: Obj) -> Res<()> {
    let raw = serde_json::to_vec_pretty(&d).map_err(|e| Fail::Broken(e.to_string()))?;
    fs::create_dir_all(&ctx.config)
        .and_then(|()| keep::write(&path(ctx), raw, keep::USUAL))
        .map_err(|e| Fail::Broken(format!("your settings could not be saved: {e}")))
}

fn unknown<T>(name: &Value) -> Res<T> {
    no(format!("no saved settings called {}", repr(name)))
}

fn before(d: &Value) -> Vec<Value> {
    d["before"].as_array().cloned().unwrap_or_default()
}

fn without_before(d: &Value) -> Obj {
    let mut d = d.as_object().cloned().unwrap_or_default();
    d.shift_remove("before");
    d
}

/// Save or replace a set. The five versions before are kept for undo.
pub fn save(ctx: &Ctx, t: &Tables, name: &Value, ask: Ask, changes: &Value) -> Res {
    let name: String = text(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    if name.is_empty() {
        return no("give these settings a name");
    }
    let s = Setup::new(ctx, t, ask)?;
    let got = check(&s, changes)?;
    let mut d = saved(ctx)?;
    let at = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs_f64();
    let now = json!({"printer": s.tag, "material": s.material, "goal": ask.goal, "brand": given(ask.brand), "changes": got["changes"],
                     "saved": at});
    let earlier = match d.get(&name) {
        Some(old) => [vec![without_before(old).into()], before(old)].concat(),
        None => vec![],
    };
    let (mut kept, had) = (now.clone(), !earlier.is_empty());
    kept["before"] = json!(earlier.into_iter().take(5).collect::<Vec<_>>());
    d.insert(name.clone(), kept);
    write(ctx, d)?;
    let mut out = Obj::from_iter([("name".into(), json!(name))]);
    out.extend(now.as_object().cloned().unwrap_or_default());
    out.extend([
        ("said".into(), got["said"].clone()),
        ("warnings".into(), got["warnings"].clone()),
        ("can_undo".into(), json!(had)),
    ]);
    Ok(out.into())
}

pub fn undo(ctx: &Ctx, name: &Value) -> Res {
    let mut d = saved(ctx)?;
    let key = text(name);
    let mut rest = d.get(&key).map(before).unwrap_or_default();
    if rest.is_empty() {
        return no(format!("there is no earlier version of {}", repr(name)));
    }
    let first = rest.remove(0);
    let more = !rest.is_empty();
    let mut kept = first.clone();
    kept["before"] = json!(rest);
    d.insert(key, kept);
    write(ctx, d)?;
    let mut out = Obj::from_iter([("name".into(), name.clone())]);
    out.extend(first.as_object().cloned().unwrap_or_default());
    out.insert("can_undo".into(), json!(more));
    Ok(out.into())
}

pub fn forget(ctx: &Ctx, name: &Value) -> Res<()> {
    let mut d = saved(ctx)?;
    if d.shift_remove(&text(name)).is_none() {
        return unknown(name);
    }
    write(ctx, d)
}

pub fn recall(ctx: &Ctx, name: &Value) -> Res {
    match saved(ctx)?.get(&text(name)) {
        Some(d) => Ok(without_before(d).into()),
        None => unknown(name),
    }
}
