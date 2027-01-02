//! Starting a plate, putting models on it, and finding places and colors for them.

use crate::{
    broken,
    files::{self, tidy_name},
    pages,
    paint::{self, Mesh, ONE, code, short},
    place::{self, V},
    shape::{New, object},
    store::{Color, Desk, GAP, MOST, MOST_COLORS, Object, Plate, Printer, hold, made, new_id},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    f64::consts::FRAC_PI_2,
    path::{Path, PathBuf},
};
use studio3d_job::slugify;
use studio3d_printers::saved::Printers;
use studio3d_prints::{about, json_file};
use studio3d_spools::{
    Res, no,
    py::{Obj, or_text, repr, round, truthy},
};

const PLAIN: &str = "#ff6b35";

/// "#rrggbb" in small letters, when it starts like that.
pub fn hex(c: &str) -> Option<String> {
    let it = c.get(..7)?;
    let ok = it.starts_with('#') && it[1..].bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| it.to_lowercase())
}

fn away(a: &str, b: &str) -> f64 {
    let rgb = |c: &str| [1, 3, 5].map(|i| f64::from(u8::from_str_radix(&c[i..i + 2], 16).unwrap_or(0)));
    let (a, b) = (rgb(a), rgb(b));
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

impl Color {
    fn plain(color: &str, material: &str) -> Self {
        Self {
            color: color.into(),
            material: material.into(),
            filament: None,
            slot: None,
            label: None,
        }
    }

    fn in_slot(s: &Value) -> Self {
        let word = |k: &str| s[k].as_str().filter(|w| !w.is_empty()).map(String::from);
        Self {
            color: hex(&or_text(&s["color"])).unwrap_or_else(|| PLAIN.into()),
            material: word("material").unwrap_or_else(|| "PLA".into()).to_uppercase(),
            filament: word("filament").or_else(|| s["name"].as_str().map(String::from)),
            slot: Some(["unit", "slot"].map(|k| s[k].as_i64().unwrap_or(0))),
            label: s["label"].as_str().map(String::from),
        }
    }
}

/// The filament in the printer now, or nothing when it doesn't answer.
pub fn loaded(desk: &Desk, name: Option<&str>) -> Vec<Value> {
    let Some(name) = name.filter(|n| !n.is_empty()) else {
        return vec![];
    };
    let Ok(mut s) = Printers::of(desk.ctx).summary(name) else {
        return vec![];
    };
    let Value::Array(all) = s["filaments"].take() else {
        return vec![];
    };
    let there = |s: &Value| truthy(&s["loaded"]) && truthy(&s["color"]);
    all.into_iter().filter(there).collect()
}

/// The number of a color on this plate, added if it is new. `want` is a number, a slot [unit, slot] or "#rrggbb".
/// `near` takes a loaded filament that looks alike instead of a color nobody has.
pub fn color(p: &mut Plate, want: &Value, have: &[Value], near: bool) -> Res<usize> {
    if want.is_i64() || want.is_u64() {
        let n = want.as_u64().unwrap_or(0) as usize;
        if !(1..=p.colors.len()).contains(&n) {
            return no(format!("there is no color {want} on this plate"));
        }
        return Ok(n);
    }
    let new = if let Some([unit, slot]) = want.as_array().map(Vec::as_slice) {
        match have.iter().find(|s| s["unit"] == *unit && s["slot"] == *slot) {
            Some(s) => Color::in_slot(s),
            None => return no(format!("nothing is loaded in slot {}", repr(want))),
        }
    } else {
        let Some(c) = want.as_str().and_then(hex) else {
            return no("a color is \"#rrggbb\", a loaded slot [unit, slot], or its number on the plate");
        };
        if let Some(i) = p.colors.iter().position(|x| x.color == c) {
            return Ok(i + 1);
        }
        let off = |s: &Value| away(&hex(&or_text(&s["color"])).unwrap_or_else(|| "#000000".into()), &c);
        let best = have.iter().min_by(|a, b| off(a).total_cmp(&off(b)));
        match best.filter(|s| off(s) < if near { 70.0 } else { 12.0 }) {
            Some(s) => Color::in_slot(s),
            None => {
                let first = p.colors.first().map(|c| c.material.as_str()).filter(|m| !m.is_empty());
                Color::plain(&c, first.unwrap_or("PLA"))
            }
        }
    };
    let same = |x: &Color| x.color == new.color && x.slot == new.slot;
    if let Some(i) = p.colors.iter().position(same) {
        return Ok(i + 1);
    }
    if p.colors.len() >= MOST_COLORS {
        return no(format!("a plate can have {MOST_COLORS} colors"));
    }
    p.colors.push(new);
    Ok(p.colors.len())
}

/// A new plate, with a model on it. A print that was made from a plate, or opened on one before, opens that plate again.
pub fn start(desk: &Desk, source: Option<&str>, printer: &str, name: Option<&str>) -> Res<Plate> {
    if let Some(job) = source.and_then(|s| s.strip_prefix("print:"))
        && let Some(was) = of_job(desk, job).or_else(|| before(desk, job))
    {
        return Ok(was);
    }
    let all = Printers::of(desk.ctx)
        .call("list_printers", &Obj::new())
        .unwrap_or(Ok(json!([])))?;
    let mine = |s: &&Value| {
        let [name, model] = ["name", "model"].map(|k| s[k].as_str().unwrap_or_default());
        [name, model, &model.to_lowercase()].contains(&printer)
    };
    let saved = all.as_array().into_iter().flatten().find(mine);
    let kind = saved.map_or_else(|| json!(printer), |s| s["model"].clone());
    let bed = studio3d_settings::bed(desk.ctx, &kind)?;
    let whole = |x: &f64| {
        if x.fract() == 0.0 {
            Some((*x as i64).into())
        } else {
            serde_json::Number::from_f64(*x)
        }
    };
    let bed: Option<Vec<_>> = bed.iter().map(whole).collect();
    let bed = bed
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| broken("no plate size"))?;
    let mut p = Plate {
        id: String::new(),
        name: String::new(),
        printer: Printer {
            model: studio3d_settings::tag(desk.ctx, &kind)?,
            name: saved.and_then(|s| s["name"].as_str()).map(String::from),
            bed,
        },
        colors: vec![],
        objects: vec![],
        job: None,
        from: source.map(String::from),
        rev: 0,
        changed: 0.0,
        project: None,
        page: None,
    };
    let mut name = name.map(String::from);
    let _one = hold();
    let mut which = vec![];
    if let Some(source) = source {
        let have = loaded(desk, p.printer.name.as_deref());
        which = add(desk, &mut p, source, &have)?;
        if p.objects.len() > 1 && name.is_none() {
            // several pieces: call it after the whole, not after the first
            name = locate(desk, source)?[2].as_str().map(String::from);
        }
    }
    let name = name.or_else(|| p.objects.first().map(|o| o.name.clone()));
    p.name = tidy_name(&name.unwrap_or_default());
    if p.name.is_empty() {
        p.name = "New plate".into();
    }
    let short: String = slugify(&p.name).chars().take(50).collect();
    p.id = format!("{short}-{}", &new_id()[..6]);
    for o in pages::apart(desk, &mut p, &which)? {
        desk.save(o)?;
    }
    desk.save(p)
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

fn of_job(desk: &Desk, job: &str) -> Option<Plate> {
    let d = json_file(&desk.out.join(last(job)).join("from-plate.json"))?;
    desk.load(d.get("plate")?.as_str()?).ok()
}

/// The newest plate started from this print, unless the print was made again since.
fn before(desk: &Desk, job: &str) -> Option<Plate> {
    let print = made(&desk.out.join(last(job)).join("print.stl"))?;
    let source = format!("print:{job}");
    let every = desk.every();
    let newer = every
        .iter()
        .filter(|p| p["changed"].as_f64().is_some_and(|t| t > print));
    newer
        .filter_map(|p| desk.load(p["id"].as_str()?).ok())
        .find(|p| p.from.as_ref() == Some(&source))
}

/// [how it was made, its file, its name]
pub fn locate(desk: &Desk, source: &str) -> Res<[Value; 3]> {
    match studio3d_designs::locate(&desk.out, source)? {
        Value::Array(a) => a.try_into().map_err(|_| broken("no model")),
        _ => Err(broken("no model")),
    }
}

/// What a source holds, in the colors it was made in when those are known.
fn objects(desk: &Desk, source: &str) -> Res<(Vec<files::Thing>, String)> {
    let [made, path, name] = locate(desk, source)?;
    let path = PathBuf::from(or_text(&path));
    let mut name = or_text(&name);
    let mut beside = vec![];
    if path.file_name().is_some_and(|n| n == "model.stl") {
        beside.extend(["model.3mf", "color.3mf"].map(|n| path.with_file_name(n)));
    }
    let job = source.strip_prefix("print:");
    let plan = job.and_then(|j| desk.plan(j));
    if let Some(job) = job {
        let d = desk.out.join(job);
        beside.push(d.join("plate.3mf"));
        if let Some(plan) = &plan {
            let own = or_text(&about::read(&d, plan)["name"]);
            if !own.is_empty() {
                name = own;
            }
        }
    }
    let got = match beside.iter().find(|b| b.is_file()) {
        Some(b) if job.is_some() && b.ends_with("plate.3mf") => {
            files::read_3mf(b, plan.as_ref().and_then(files::job_colors))?
        }
        Some(b) => files::read(b)?,
        None => match files::of_design(desk.ctx, &desk.me, &made)? {
            Some(got) => got,
            None => files::read(Path::new(&path))?,
        },
    };
    Ok((got, name))
}

/// The settings of its own a model came with, without the ones that don't fit this printer or are not known here.
fn known(desk: &Desk, p: &Plate, color: usize, own: &Obj) -> Obj {
    let fits = |(k, v): (&String, &Value)| {
        let one = Obj::from_iter([(k.clone(), v.clone())]);
        for_one(desk, p, color, &one).ok()
    };
    own.iter().filter_map(fits).flatten().collect()
}

/// Settings for one model, checked for this plate's printer and the model's filament.
pub fn for_one(desk: &Desk, p: &Plate, color: usize, own: &Obj) -> Res<Obj> {
    if own.is_empty() {
        return Ok(Obj::new());
    }
    let c = p.colors.get(color.saturating_sub(1));
    let setup = json!({"printer": p.printer.model.to_lowercase(), "material": c.map_or("PLA", |c| &c.material), "goal": "everyday",
                       "brand": c.and_then(|c| c.filament.as_ref())});
    let ask = Obj::from_iter([("s".into(), setup), ("process".into(), own.clone().into())]);
    match studio3d_settings::call(desk.ctx, "options.for_one", &ask)? {
        Value::Object(o) => Ok(o),
        _ => Err(broken("no settings")),
    }
}

/// The settings a ready-made design asks for.
pub fn asked_by(desk: &Desk, source: &str) -> Res<Obj> {
    let [made, _, _] = locate(desk, source)?;
    let tool = studio3d_designs::tool(desk.ctx, made["design"]["tool"].as_str().unwrap_or_default())?;
    let tool = tool.filter(|_| desk.ctx.bambu.is_some());
    Ok(tool.map(|t| t.print_with.clone()).unwrap_or_default())
}

/// Puts a model on the plate; the new objects are the last ones. Gives back which plate of its file each stood on.
pub fn add(desk: &Desk, p: &mut Plate, source: &str, have: &[Value]) -> Res<Vec<usize>> {
    let (got, name) = objects(desk, source)?;
    if p.objects.len() + got.len() > MOST {
        return no(format!("a plate can hold {MOST} objects"));
    }
    // a plate started from a design has what it asks for on the whole plate; beside other models it keeps that to itself
    let asks = match p.from.as_deref() {
        Some(from) if from == source => Obj::new(),
        _ => asked_by(desk, source).unwrap_or_default(),
    };
    let many = got.len();
    let which = got.iter().map(|g| g.plate).collect();
    let mut new = vec![];
    for (i, g) in got.into_iter().enumerate() {
        let mut parts = vec![];
        for q in g.parts {
            let own = q.color.as_deref().filter(|c| !c.is_empty());
            let number = match own {
                Some(c) => color(p, &json!(c), have, true)?,
                None if !p.colors.is_empty() => 1,
                None => {
                    let first = have.first().map(|s| json!([s["unit"], s["slot"]]));
                    color(p, &first.unwrap_or_else(|| json!(PLAIN)), have, false)?
                }
            };
            let mut paint = q.paint;
            if !paint.is_empty() {
                // numbered by that file's filaments; here by this plate's
                let mut brush = Mesh::of(&q.v, &q.f).painter(ONE, &paint)?;
                let mut to: Vec<u8> = (0..=255).collect();
                for (n, area) in brush.areas().into_iter().enumerate().skip(1) {
                    if area > 0.0 {
                        let there = g.palette.get(n - 1).filter(|c| hex(c).is_some());
                        to[n] = match there {
                            Some(c) => color(p, &json!(c), have, true)?,
                            None => number,
                        } as u8;
                    }
                }
                brush.swap(&to);
                paint = brush.save();
            } else if !q.shown.is_empty() {
                let base = own.and_then(hex);
                let mut codes = vec![];
                for c in q.shown.iter() {
                    let other = c.as_deref().filter(|c| !c.is_empty() && hex(c) != base);
                    codes.push(match other {
                        Some(c) => code(color(p, &json!(c), have, true)?),
                        None => String::new(),
                    });
                }
                paint = short(codes);
            }
            parts.push(New {
                name: q.name,
                v: q.v,
                f: q.f,
                color: number,
                paint,
                marks: q.marks,
            });
        }
        let mut n = [&g.name, &name]
            .map(|n| tidy_name(n))
            .into_iter()
            .find(|n| !n.is_empty());
        let n = n.get_or_insert_with(|| "Model".into());
        let n = if many == 1 || !g.name.is_empty() {
            n.clone()
        } else {
            format!("{n} {}", i + 1)
        };
        let mut o = object(desk, &n, &parts)?;
        let mut own = asks.clone();
        own.extend(g.settings);
        o.settings = known(desk, p, o.parts.first().map_or(1, |q| q.color), &own);
        new.push(o);
    }
    let mut ends = place::ends([]);
    for o in &new {
        ends = place::over(ends, desk.around(o)?);
    }
    let (bed, mid) = (p.printer.flat(), place::middle(&ends));
    for o in &mut new {
        o.at = [0, 1].map(|k| round(o.at[k] + (bed[k] / 2.0 - mid[k]), 3));
    }
    let free = |all: &[Object]| all.iter().map(|o| o.id.clone()).collect::<HashSet<_>>();
    let new_ids = free(&new);
    p.objects.extend(new);
    if !desk.clashes(p)?.is_empty() {
        // laid out for another plate, or something stands there
        arrange(desk, p, &new_ids, GAP)?;
    }
    Ok(which)
}

/// Finds places for these, around the others. Returns the ones that found none; those stay where they were.
pub fn arrange(desk: &Desk, p: &mut Plate, free: &HashSet<String>, gap: f64) -> Res<HashSet<String>> {
    let mut lost = HashSet::new();
    if free.is_empty() {
        return Ok(lost);
    }
    let got = paint::arrange(p.printer.flat(), gap, &desk.things(&p.objects, free)?);
    for (o, m) in p.objects.iter_mut().zip(got) {
        if !free.contains(&o.id) {
            continue;
        }
        let Some((x, y, quarter)) = m else {
            lost.insert(o.id.clone());
            continue;
        };
        if quarter {
            let up: V = [0.0, 0.0, 1.0];
            o.turn = place::quat(&place::then(&place::about(&up, FRAC_PI_2), &o.turned()));
        }
        o.at = [f64::from(x), f64::from(y)];
    }
    Ok(lost)
}
