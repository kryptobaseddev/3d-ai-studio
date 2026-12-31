//! Building a design and writing its files. Twin of `make`, `hand_over` and `folder_of` in tools/core.py.

use crate::{
    Me, broken,
    build::{Built, Said, build},
    json_of, list, origin, spaced,
};
use bambuly_engine::files as exact;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};
use studio3d_job::{keep_laid, laid_out, slugify};
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, at, repr, round, text},
};
use studio3d_tools::{
    Part,
    files::{self, Item},
};

const PRINTERS: [&str; 2] = ["h3c", "a1"];

pub struct Ask<'a> {
    pub tool: Option<&'a str>,
    pub params: &'a Obj,
    pub out: &'a Path,
    pub name: Option<&'a str>,
    /// an earlier design in `out` to adjust
    pub change: Option<&'a str>,
    /// for a screen that follows someone's hand: only the model to show, and nothing to print
    pub look: bool,
}

/// An earlier design by its name. Never leaves `out`.
pub fn folder_of(out: &Path, name: &str) -> Res<PathBuf> {
    let fine = |b: u8| b.is_ascii_alphanumeric();
    let known = name.bytes().next().is_some_and(fine) && name.bytes().all(|b| fine(b) || matches!(b, b'_' | b'-'));
    Some(out.join(name))
        .filter(|d| known && d.is_dir())
        .ok_or_else(|| Fail::NoFile(format!("there is no design called {}", repr(&name.into()))))
}

struct Mesh {
    points: Vec<[f64; 3]>,
    faces: Vec<[i64; 3]>,
}

fn meshes(parts: &[Part]) -> Vec<Mesh> {
    let one = |p: &Part| {
        let (points, faces) = p.solid.mesh();
        Mesh { points, faces }
    };
    parts.iter().map(one).collect()
}

fn items<'a>(parts: &[Part], all: &'a [Mesh]) -> Vec<Item<'a>> {
    let one = |(p, m): (&Part, &'a Mesh)| Item {
        points: &m.points,
        faces: &m.faces,
        name: p.name.clone(),
        color: p.color.clone(),
        piece: p.piece.clone(),
    };
    parts.iter().zip(all).map(one).collect()
}

fn sides<'a>(all: impl Iterator<Item = &'a Mesh>) -> [f64; 3] {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in all.flat_map(|m| &m.points) {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    [0, 1, 2].map(|i| hi[i] - lo[i])
}

fn fits(size: [f64; 3], bed: &[f64]) -> bool {
    let [x, y, z] = size;
    matches!(bed, [w, d, h] if z <= *h && (x <= *w && y <= *d || y <= *w && x <= *d))
}

pub fn make(ctx: &Ctx, me: &Me, ask: &Ask) -> Res {
    let (mut tool, mut name) = (ask.tool.map(String::from), ask.name.map(String::from));
    let mut params = ask.params.clone();
    if let Some(change) = ask.change {
        let old = json_of(&folder_of(ask.out, change)?.join("design.json"))?;
        let was = text(at(&old, "tool"));
        if let Some(t) = tool.as_ref().filter(|t| **t != was) {
            return no(format!("that design was made with {was}, not {t}"));
        }
        let mut all = at(&old, "params").as_object().cloned().unwrap_or_default();
        all.extend(params);
        params = all;
        tool = Some(was);
        name = name.or_else(|| at(&old, "name").as_str().map(String::from));
    }
    let tool = tool.unwrap_or_default();
    let (t, p, said) = build(ctx, me, &tool, &params)?;
    let place = |slug: &str| -> Res<PathBuf> {
        let folder = std::path::absolute(ask.out.join(slug)).map_err(broken)?;
        fs::create_dir_all(&folder).map_err(broken)?;
        Ok(folder)
    };
    let b = match said {
        Said::Model(b) => b,
        Said::Answer(said, photo) => {
            let mut res = json!({"tool": t.id, "params": p});
            if let (Some(res), Value::Object(said)) = (res.as_object_mut(), said) {
                res.extend(said);
            }
            if let Some(photo) = photo {
                let slug = slugify(name.as_deref().unwrap_or(&t.id));
                let folder = place(&slug)?;
                keep::write(&folder.join("photo.jpg"), photo, 0o644).map_err(broken)?;
                res["name"] = slug.into();
                res["dir"] = json!(folder);
                res["files"] = json!({"photo": "photo.jpg"});
            }
            return Ok(res);
        }
    };
    let slug = slugify(&name.unwrap_or_else(|| title(&t.id, &p)));
    let folder = place(&slug)?;
    if !ask.look {
        fs::remove_dir_all(folder.join("parts")).ok();
    }
    let (bare, show) = (meshes(&b.parts), meshes(&b.show));
    let (parts, shown) = (items(&b.parts, &bare), items(&b.show, &show));
    let shown = Some(shown).filter(|s| !s.is_empty());
    let mut made = files::write(&parts, &folder, &slug, ask.look, shown.as_deref()).map_err(Fail::Broken)?;
    if ask.look {
        if !b.exact.is_empty() {
            made["step"] = "model.step".into();
        }
    } else {
        step(&b, &folder, &slug, &mut made)?;
        let one = b.parts.iter().all(|x| x.piece == b.parts[0].piece);
        let kept = t.id == "add_to_model" && laid_out(Path::new(&text(at(&p, "model"))));
        let stl = folder.join("model.stl");
        if t.free && one && !kept {
            fs::remove_file(folder.join("model.stl.as-is")).ok();
        } else {
            keep_laid(&stl).map_err(broken)?;
        }
    }
    let size = sides(bare.iter()).map(|v| round(v, 1));
    let warnings = warn(ctx, &b, &bare, size)?;
    let part = |(x, m): (&Part, &Mesh)| {
        json!({"name": x.name, "piece": x.piece, "color": x.color,
               "size_mm": sides(std::iter::once(m)).map(|v| round(v, 1))})
    };
    let about: Vec<Value> = b.parts.iter().zip(&bare).map(part).collect();
    let mut res = json!({"tool": t.id, "name": slug, "dir": folder, "params": p, "files": made, "parts": about,
                         "size_mm": size, "notes": b.notes, "warnings": warnings});
    if b.laid && b.parts.iter().any(|x| x.color != b.parts[0].color) {
        res["prints"] = "3mf".into();
    }
    if !ask.look {
        fs::write(folder.join("design.json"), spaced(&res, "  ")?).map_err(broken)?;
    }
    Ok(res)
}

/// The exact shapes, for a design whose parts all come from the exact engine.
fn step(b: &Built, folder: &Path, slug: &str, made: &mut Value) -> Res<()> {
    let path = folder.join("model.step");
    let whole = !b.exact.is_empty() && b.exact.len() == b.moved.len();
    match whole.then(|| exact::step(&b.exact, &b.moved, slug)) {
        Some(Ok(body)) => {
            fs::write(path, body).map_err(broken)?;
            made["step"] = "model.step".into();
        }
        _ if path.exists() => fs::remove_file(path).map_err(broken)?,
        _ => {}
    }
    Ok(())
}

/// What the design says itself, and whether it fits the printers.
fn warn(ctx: &Ctx, b: &Built, bare: &[Mesh], size: [f64; 3]) -> Res<Vec<String>> {
    let mut out = b.warnings.clone();
    let mut pieces: Vec<&str> = vec![];
    for x in &b.parts {
        if !pieces.contains(&x.piece.as_str()) {
            pieces.push(&x.piece);
        }
    }
    let beds: Vec<(String, Vec<f64>)> = PRINTERS
        .iter()
        .map(|p| {
            Ok((
                studio3d_settings::tag(ctx, &(*p).into())?,
                studio3d_settings::bed(ctx, &(*p).into())?,
            ))
        })
        .collect::<Res<_>>()?;
    for k in &pieces {
        let its = b.parts.iter().zip(bare).filter(|(x, _)| x.piece == *k).map(|(_, m)| m);
        let e = sides(its);
        let fits: Vec<&str> = beds
            .iter()
            .filter(|(_, bed)| fits(e, bed))
            .map(|(tag, _)| tag.as_str())
            .collect();
        let what = if pieces.len() == 1 {
            "This".into()
        } else {
            list::capital(k)
        };
        if fits.is_empty() {
            out.push(format!(
                "{what} is {:.0} x {:.0} x {:.0} mm, too big for the plate. Use the Split a model tool on it, or make it smaller.",
                e[0], e[1], e[2]
            ));
        } else if fits.len() < beds.len() {
            out.push(format!("{what} only fits the {}.", fits.join(" and ")));
        }
    }
    if pieces.len() > 1 && out.is_empty() && !beds.iter().any(|(_, bed)| fits(size, bed)) {
        out.push("The pieces do not all fit on one plate. Print them from the separate files.".into());
    }
    Ok(out)
}

fn title(id: &str, p: &Obj) -> String {
    let words = ["name", "text", "title"].iter().filter_map(|k| at(p, k).as_str());
    let label: String = words
        .into_iter()
        .find(|w| !w.is_empty())
        .unwrap_or_default()
        .chars()
        .take(30)
        .collect();
    format!("{label} {id}")
}

/// Copies a design to the app's print screen. One that fills its own plate in several colors goes as a 3MF, which keeps them.
pub fn hand_over(folder: &Path, uploads: &Path) -> Res<String> {
    let d = json_of(&folder.join("design.json"))?;
    let ext = at(&d, "prints").as_str().unwrap_or("stl");
    let name = format!("{}.{ext}", text(at(&d, "name")));
    for end in ["", ".as-is"] {
        let (a, b) = (
            folder.join(format!("model.{ext}{end}")),
            uploads.join(format!("{name}{end}")),
        );
        if a.exists() {
            fs::copy(a, b).map_err(broken)?;
        } else if b.exists() {
            fs::remove_file(b).map_err(broken)?;
        }
    }
    origin::note(&uploads.join(&name), origin::of_folder(folder).as_ref())?;
    Ok(name)
}
