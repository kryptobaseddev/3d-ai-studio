//! What the commands do to a model file: check it, turn it, look at it, and keep it as a design with its earlier versions.

use crate::{
    place::{read, words},
    profiles::{self, slug, usual},
    slicers, step,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf, absolute},
    time::UNIX_EPOCH,
};
use studio3d_chat::shape::{load, make_solid, on_bed};
use studio3d_designs::script::{self, Made};
use studio3d_ready::{
    solid::{Ask, Solid, check},
    strength::choose,
};
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, truthy},
};
use studio3d_tools::files::{Item, color_3mf, glb, picture, stl};

const GRAY: &str = "#9aa7b2";
/// How many earlier versions of a design are kept.
const EARLIER: usize = 20;
/// Where one looks from, in degrees round and up.
const VIEWS: [(&str, (f64, f64)); 7] = [
    ("front", (-90.0, 8.0)),
    ("back", (90.0, 8.0)),
    ("right", (0.0, 8.0)),
    ("left", (180.0, 8.0)),
    ("top", (-90.0, 89.9)),
    ("bottom", (-90.0, -89.9)),
    ("iso", (-55.0, 28.0)),
];

fn said<T>(r: Result<T, String>) -> Res<T> {
    r.map_err(Fail::Runtime)
}

fn item<'a>(s: &'a Solid, name: &str, color: &str) -> Item<'a> {
    Item {
        points: &s.points,
        faces: &s.faces,
        name: name.into(),
        color: color.into(),
        piece: "main".into(),
    }
}

fn ends(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// As the kind of file its name says.
fn save(s: &Solid, to: &Path) -> Res<()> {
    let one = item(s, "model", GRAY);
    let body = match ends(to).as_str() {
        "stl" => stl(&[&one]),
        "glb" => glb(&[one]),
        "3mf" => {
            let mut b = std::io::Cursor::new(vec![]);
            said(color_3mf(&[one], "model", &mut b))?;
            b.into_inner()
        }
        "step" | "stp" => {
            let name = to.file_stem().unwrap_or_default().to_string_lossy();
            step::write(s, &name).into_bytes()
        }
        _ => return no("it can be written as .stl, .3mf, .glb or .step"),
    };
    Ok(keep::write(to, body, keep::USUAL)?)
}

// ---- checking

pub struct Look<'a> {
    pub material: &'a str,
    pub printer: Option<&'a str>,
    /// which walls and overhangs: fdm_0.4, fdm_0.2 or resin
    pub profile: Option<&'a str>,
    pub multicolor: bool,
    pub repair: bool,
    pub slice: bool,
    pub pieces: i64,
    pub with: Option<&'a str>,
}

/// The report on a shape. With `slice` it is really sliced, which says how long the print takes and what it weighs.
fn report(ctx: &Ctx, s: &mut Solid, l: &Look) -> Res<Obj> {
    let own = profiles::active(ctx).filter(|_| l.printer.is_none());
    let printer = l.printer.map_or_else(|| usual(ctx), |p| Ok(p.into()))?;
    let bed = own.as_ref().and_then(|p| p["build_volume_mm"].as_array().cloned());
    let bed = match bed {
        Some(b) => b,
        None => studio3d_settings::bed(ctx, &json!(printer))?
            .into_iter()
            .map(|x| json!(x))
            .collect(),
    };
    let profile = l
        .profile
        .or(own.as_ref().and_then(|p| p["process_profile"].as_str()))
        .unwrap_or("fdm_0.4");
    let (min_wall, overhang) = match profile {
        "fdm_0.2" => (0.4, 50.0),
        "resin" => (0.3, 45.0),
        _ => (0.8, 50.0),
    };
    let sliced = if l.slice {
        Some(
            match slicers::slice(
                ctx,
                s,
                &slicers::Ask {
                    material: l.material,
                    printer: &printer,
                    seconds: 240.0,
                    with: l.with,
                },
            ) {
                Ok(Some(got)) => {
                    let mut d = json!({"pass": got["sliced"], "method": "slice", "rationale": "really sliced, to a print file"});
                    for k in [
                        "slicer",
                        "version",
                        "printer",
                        "print_time",
                        "filament_g",
                        "gcode_lines",
                        "error",
                    ] {
                        d[k] = got[k].clone();
                    }
                    d
                }
                Ok(None) => json!({"slice_note": "there is no slicer here, so this was not sliced"}),
                Err(e) => json!({"slice_error": e.words()}),
            },
        )
    } else {
        None
    };
    let ask = Ask {
        profile: profile.into(),
        min_wall,
        overhang,
        material: l.material.into(),
        multicolor: l.multicolor,
        bed,
        repair: l.repair,
        pieces: l.pieces,
        sliced: sliced.and_then(|v| v.as_object().cloned()),
    };
    Ok(check(s, &ask))
}

/// A missing file is called by its name: what the computer says about it doesn't.
pub fn there(path: &Path) -> Res<&Path> {
    if path.is_file() {
        return Ok(path);
    }
    Err(Fail::NoFile(format!("there is no file {}", path.display())))
}

fn solid(path: &Path) -> Res<Solid> {
    load(there(path)?)
}

pub fn validate(ctx: &Ctx, path: &Path, l: &Look) -> Res {
    report(ctx, &mut solid(path)?, l).map(Value::from)
}

pub fn slice(ctx: &Ctx, path: &Path, material: &str, printer: Option<&str>, seconds: f64, with: Option<&str>) -> Res {
    let printer = printer.map_or_else(|| usual(ctx), |p| Ok(p.into()))?;
    let ask = slicers::Ask {
        material,
        printer: &printer,
        seconds,
        with,
    };
    match slicers::slice(ctx, &solid(path)?, &ask)? {
        Some(got) => Ok(got),
        None => no("there is no slicer here: install Bambu Studio, or name another slicer in STUDIO3D_SLICER"),
    }
}

// ---- turning, exporting, pictures

/// The best side to lay it on, as the app itself chooses it.
pub fn orient(ctx: &Ctx, path: &Path, to: Option<&Path>, limit: f64, printer: Option<&str>) -> Res {
    let mut s = solid(path)?;
    let printer = printer.map_or_else(|| usual(ctx), |p| Ok(p.into()))?;
    let bed = studio3d_settings::bed(ctx, &json!(printer))?;
    let bed = [0, 1, 2].map(|i| bed.get(i).copied().unwrap_or(256.0));
    let found = choose(&s.points, &s.faces, bed, None, "everyday", limit)?;
    let side = |r: &studio3d_ready::strength::Row| {
        json!({"as_it_is": r.as_is, "overhang_area_mm2": r.overhang, "on_the_plate_mm2": r.contact, "height_mm": r.height,
               "bed_fit": r.fits, "transform": r.transform})
    };
    let best = &found.rows[found.best];
    let mut out = json!({"best": side(best), "turn_it": !best.as_is, "candidates": found.rows.iter().take(6).map(side).collect::<Vec<_>>()});
    if let Some(to) = to {
        for p in &mut s.points {
            let was = *p;
            *p = [0, 1, 2].map(|i| {
                let r = &best.transform[i];
                r[0] * was[0] + r[1] * was[1] + r[2] * was[2] + r[3]
            });
        }
        save(&s, to)?;
        out["written"] = json!(to);
    }
    Ok(out)
}

pub fn to_step(path: &Path, to: Option<PathBuf>) -> Res {
    let to = to.unwrap_or_else(|| path.with_extension("step"));
    if !matches!(ends(&to).as_str(), "step" | "stp") {
        return no("--out must end in .step");
    }
    let mut s = solid(path)?;
    s.merge();
    save(&s, &to)?;
    Ok(json!({"step": to, "faces": s.faces.len(), "vertices": s.points.len(),
              "note": "a solid body with flat faces, not a design with editable steps"}))
}

pub fn render(path: &Path, to: Option<PathBuf>, views: &str, color: &str, size: usize) -> Res {
    let to = to.unwrap_or_else(|| path.with_file_name("views"));
    if !(64..=4096).contains(&size) {
        return no("--size must be between 64 and 4096");
    }
    let s = solid(path)?;
    fs::create_dir_all(&to)?;
    let mut made = Obj::new();
    for name in views.split(',').map(str::trim).filter(|v| !v.is_empty()) {
        let Some((_, view)) = VIEWS.iter().find(|(n, _)| *n == name) else {
            let all: Vec<_> = VIEWS.iter().map(|v| v.0).collect();
            return no(format!("there is no view {name:?}; there are {}", all.join(", ")));
        };
        let file = to.join(format!("view_{name}.png"));
        fs::write(&file, said(picture(&[item(&s, "model", color)], size, *view))?)?;
        made.insert(name.into(), json!(file));
    }
    Ok(json!({"engine": "rust", "views": made,
              "hint": "Read each picture and compare it with what was asked for. If it doesn't match, change the script."}))
}

// ---- designs in a folder

pub struct New<'a> {
    pub name: &'a str,
    pub prompt: &'a str,
    pub category: &'a str,
    pub style: &'a str,
    pub color: Option<&'a str>,
    pub formats: &'a str,
    pub out: &'a Path,
    /// beside the design of that name, not over it
    pub apart: bool,
    pub script: Option<&'a str>,
    pub params: Obj,
}

fn earlier(out: &Path, name: &str) -> PathBuf {
    out.join(".earlier").join(name)
}

/// The versions kept of one design, the newest last.
fn versions(dir: &Path) -> Vec<u64> {
    let names = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut all: Vec<u64> = names.filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    all.sort_unstable();
    all
}

fn copy_files(from: &Path, to: &Path) -> Res<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        if e.path().is_file() {
            fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Puts what is there now aside, so that a design made again can be gone back to.
fn put_aside(out: &Path, name: &str) -> Res<()> {
    let now = out.join(name);
    if !now.join("report.json").is_file() {
        return Ok(());
    }
    let dir = earlier(out, name);
    let all = versions(&dir);
    let next = all.last().map_or(1, |n| n + 1);
    copy_files(&now, &dir.join(next.to_string()))?;
    for old in all.iter().take((all.len() + 1).saturating_sub(EARLIER)) {
        fs::remove_dir_all(dir.join(old.to_string()))?;
    }
    Ok(())
}

pub fn history(out: &Path, name: Option<&str>, back: Option<u64>) -> Res {
    let Some(name) = name else {
        let all = fs::read_dir(out.join(".earlier")).into_iter().flatten().flatten();
        let mut names: Vec<String> = all.map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        return Ok(json!({"designs": names}));
    };
    let name = slug(name);
    let dir = earlier(out, &name);
    let all = versions(&dir);
    if let Some(n) = back {
        if !all.contains(&n) {
            return no(format!("{name} has no earlier version {n}"));
        }
        let hold = studio3d_designs::Draft::new()?; // putting today's aside may push this one out
        copy_files(&dir.join(n.to_string()), &hold.0)?;
        put_aside(out, &name)?;
        let now = out.join(&name);
        fs::create_dir_all(&now)?;
        for e in fs::read_dir(&now)?.flatten().filter(|e| e.path().is_file()) {
            fs::remove_file(e.path())?;
        }
        copy_files(&hold.0, &now)?;
        return Ok(json!({"design": name, "back_to": n, "bundle_dir": now}));
    }
    let rows: Vec<Value> = all
        .iter()
        .rev()
        .map(|n| version(&dir.join(n.to_string()), *n))
        .collect();
    Ok(json!({"design": name, "count": rows.len(), "history": rows}))
}

fn version(dir: &Path, n: u64) -> Value {
    let r = read(&dir.join("report.json")).unwrap_or_default();
    let made = fs::metadata(dir.join("report.json")).and_then(|m| m.modified()).ok();
    let made = made
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs());
    let params = read(&dir.join("params.json")).unwrap_or_default();
    json!({"version": n, "put_aside": made, "print_ready": r["print_ready"], "bbox_mm": r["metrics"]["bbox_mm"], "params": params})
}

/// Checks it and writes its files. A design of the same name is made again in place; what was there is kept aside.
fn keep_design(ctx: &Ctx, made: &mut Made, new: &New, look: &Look) -> Res {
    let r = report(ctx, &mut made.shape, look)?;
    fs::create_dir_all(new.out)?;
    let short = slug(new.name);
    let short = if new.apart {
        (2..)
            .map(|n| format!("{short}-v{n}"))
            .find(|s| !new.out.join(s).exists())
            .unwrap_or(short)
    } else {
        put_aside(new.out, &short)?;
        short
    };
    let dir = new.out.join(&short);
    fs::create_dir_all(&dir)?;
    let color = new.color.unwrap_or(GRAY);
    let items: Vec<Item> = if made.parts.is_empty() {
        vec![item(&made.shape, new.name, color)]
    } else {
        made.parts.iter().map(|(s, c, n)| item(s, n, c)).collect()
    };
    let mut files = Obj::new();
    let mut put = |kind: &str, file: &str, body: Vec<u8>| -> Res<()> {
        keep::write(&dir.join(file), body, keep::USUAL)?;
        files.insert(kind.into(), file.into());
        Ok(())
    };
    for kind in new.formats.split(',').map(|f| f.trim().to_lowercase()) {
        match kind.as_str() {
            "stl" => put("stl", "model.stl", stl(&[&item(&made.shape, "", "")]))?,
            "glb" => put("glb", "model.glb", glb(&items))?,
            "step" => put("step", "model.step", step::write(&made.shape, &short).into_bytes())?,
            "3mf" => {
                let mut b = std::io::Cursor::new(vec![]);
                said(color_3mf(&items, new.name, &mut b))?;
                put("3mf", "model.3mf", b.into_inner())?;
            }
            "" => {}
            other => {
                return no(format!(
                    "there is no format {other:?}; there are stl, 3mf, glb and step"
                ));
            }
        }
    }
    put("thumb", "thumb.png", said(picture(&items, 640, (-55.0, 22.0)))?)?;
    let pretty = |v: &Value| serde_json::to_vec_pretty(v).unwrap_or_default();
    if let Some(script) = new.script {
        put("source", "model.py", script.into())?;
        if !new.params.is_empty() {
            put("params", "params.json", pretty(&json!(new.params)))?;
        }
    }
    let palette: Vec<&String> = made.parts.iter().map(|p| &p.1).collect();
    let spec = json!({"prompt": new.prompt, "name": new.name, "category": new.category, "style": new.style, "script": new.script, "parameters": new.params,
                      "printer_profile": r["metrics"]["printer_profile"], "material": look.material, "color": new.color,
                      "multicolor": look.multicolor || !palette.is_empty(), "palette": palette, "formats": new.formats.split(',').collect::<Vec<_>>()});
    let all = json!(r);
    for (file, v) in [("spec.json", &spec), ("report.json", &all)] {
        keep::write(&dir.join(file), pretty(v), keep::USUAL)?;
    }
    if files.contains_key("stl") {
        studio3d_designs::origin::note(&dir.join("model.stl"), origin(new, look.pieces).as_ref())?;
    }
    manifest(new.out)?;
    let m = &all["metrics"];
    Ok(
        json!({"bundle_dir": dir, "print_ready": all["print_ready"], "score": all["score"], "files": files, "editable": new.script.is_some(),
              "summary": {"bbox_mm": m["bbox_mm"], "est_mass_g": m["est_mass_g_solid"], "triangles": m["triangles"], "kernel_metrics": m["kernel_metrics"],
                          "d2": all["dimensions"]["D2_slicer_pass"], "issues": all["issues"], "warnings": all["warnings"], "suggestions": all["suggestions"]}}),
    )
}

/// How it was made, so the app can open it and change it. Its numbers become settings.
fn origin(new: &New, pieces: i64) -> Option<Obj> {
    let setting = |(k, v): (&String, &Value)| {
        let n = v.as_f64()?;
        let (lo, hi) = if n == 0.0 {
            (0.0, 10.0)
        } else {
            ((n / 2.0).min(n * 2.0), (n / 2.0).max(n * 2.0))
        };
        Some(json!({"key": k, "label": k.replace('_', " "), "value": v, "min": lo, "max": hi}))
    };
    let own = new.params.iter().filter(|(k, _)| !k.starts_with('_'));
    let sliders: Vec<Value> = own.map(setting).collect::<Option<_>>()?;
    json!({"name": new.name, "script": new.script?, "sliders": sliders, "pieces": pieces})
        .as_object()
        .cloned()
}

/// Runs a script and keeps what it makes as a design.
pub fn from_script(ctx: &Ctx, new: &New, look: &Look, seconds: f64) -> Res {
    let script = new.script.unwrap_or_default();
    if script.trim().is_empty() {
        return no("there is no script: give --script, --code or send it in");
    }
    let mut made = script::run(ctx, script, &json!(new.params), seconds, 80)?;
    keep_design(ctx, &mut made, new, look)
}

pub fn run_script(ctx: &Ctx, script: &str, to: &Path, seconds: f64) -> Res {
    let s = script::run(ctx, script, &json!({}), seconds, 80)?.shape;
    save(&s, to)?;
    let (lo, hi) = s.size();
    let size = [0, 1, 2].map(|i| ((hi[i] - lo[i]) * 100.0).round() / 100.0);
    Ok(json!({"out": to, "triangles": s.faces.len(), "watertight": s.closed().0, "bbox_mm": size}))
}

/// Somebody else's model as a design of its own, mended where that is needed.
pub fn bring_in(ctx: &Ctx, path: &Path, new: &New, look: &Look, center: bool) -> Res {
    let (mut shape, mended) = if look.repair {
        make_solid(solid(path)?)?
    } else {
        (solid(path)?, None)
    };
    if center {
        on_bed(&mut shape);
    }
    let mut out = keep_design(ctx, &mut Made { shape, parts: vec![] }, new, look)?;
    out["bbox_mm"] = out["summary"]["bbox_mm"].clone();
    out["mended"] = mended.into();
    let at = absolute(words(&out["bundle_dir"]))?.join("model.stl");
    out["hint"] =
        format!("To change it, write a script that starts with load_mesh({at:?}) and run `studio3d gen-script`.")
            .into();
    Ok(out)
}

/// A list of the designs in a folder.
pub fn manifest(out: &Path) -> Res {
    let mut names: Vec<_> = fs::read_dir(out)?.flatten().map(|e| e.file_name()).collect();
    names.sort();
    let models: Vec<Value> = names
        .iter()
        .filter_map(|n| {
            let dir = out.join(n);
            let r = read(&dir.join("report.json")).ok()?;
            let s = read(&dir.join("spec.json")).unwrap_or_default();
            let files: Obj = [("stl", "model.stl"), ("3mf", "model.3mf"), ("glb", "model.glb"), ("step", "model.step"), ("thumb", "thumb.png"), ("source", "model.py"), ("params", "params.json")]
                .into_iter()
                .filter(|(_, f)| dir.join(f).is_file())
                .map(|(k, f)| (k.into(), f.into()))
                .collect();
            let m = &r["metrics"];
            Some(json!({"id": n.to_string_lossy(), "name": s["name"], "prompt": s["prompt"], "category": s["category"], "printer_profile": s["printer_profile"],
                        "editable": files.contains_key("source"), "files": files, "parameters": s["parameters"], "multicolor": truthy(&s["multicolor"]), "palette": s["palette"],
                        "print_ready": r["print_ready"], "score": r["score"], "bbox_mm": m["bbox_mm"], "bed_mm": r["dimensions"]["D3_print_geometry"]["bed_mm"],
                        "est_mass_g": m["est_mass_g_solid"], "kernel_metrics": m["kernel_metrics"], "slice": r["dimensions"]["D2_slicer_pass"], "color": s["color"]}))
        })
        .collect();
    let path = out.join("manifest.json");
    let count = models.len();
    let all = json!({"generator": "studio3d", "count": count, "models": models});
    keep::write(&path, serde_json::to_vec_pretty(&all).unwrap_or_default(), keep::USUAL)?;
    Ok(json!({"manifest": path, "count": count}))
}
