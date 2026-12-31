//! From a tool and its settings to solids on the plate. Twin of `run`, `build` and `lay_out` in tools/core.py and of
//! `build` in templates/recipe.py.

use crate::{
    Me,
    list::{self, Kind, Tool, kind_of, name_of},
    script,
};
use bambuly_engine::{
    Limit, TOO_MUCH,
    files::{self, Made},
    sums,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};
use studio3d_ready::solid::{Edges, Sets, Solid};
use studio3d_shape::fins;
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, repr, text, truthy},
};
use studio3d_tools::{self as tools, M, Model, Part, rows};

/// Triangles stay within this many mm of the true shape.
const FINE: f64 = 0.01;
const SECONDS: f64 = 20.0;
const MOST_TRIANGLES: usize = 400_000;
/// The most triangles a person's own model may have to be changed.
const MOST_OPENED: usize = 600_000;

pub struct Built {
    pub parts: Vec<Part>,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
    pub laid: bool,
    pub show: Vec<Part>,
    /// the exact shapes, for the STEP file
    pub exact: Vec<Made>,
    /// how far each part went to its place on the plate
    pub moved: Vec<[f64; 3]>,
}

pub enum Said {
    Model(Built),
    /// lines to show, and a photo
    Answer(Value, Option<Vec<u8>>),
}

/// A tool, its settings and what it makes, laid out on the plate.
pub fn build(ctx: &Ctx, me: &Me, id: &str, given: &Obj) -> Res<(Arc<Tool>, Obj, Said)> {
    let t = list::made_with(ctx, me, id, given)?;
    let p = list::values(&t, given)?;
    let mut said = run(ctx, &t, &p)?;
    if let Said::Model(b) = &mut said {
        b.settle("those settings leave nothing to print; try a bigger size", true)?;
    }
    Ok((t, p, said))
}

impl Built {
    /// Leaves out what is empty and puts the rest in its place.
    pub fn settle(&mut self, nothing: &str, may_be_laid: bool) -> Res<()> {
        self.parts.retain(|p| p.solid.triangles() > 0);
        if self.parts.is_empty() {
            return no(nothing);
        }
        let boxes: Vec<_> = self.parts.iter().map(|p| (p.piece.clone(), p.solid.bounds())).collect();
        self.moved = rows::lay_out(&boxes, self.laid && may_be_laid);
        for (p, to) in self.parts.iter_mut().zip(&self.moved) {
            p.solid = p.solid.at(to[0], to[1], to[2]);
        }
        Ok(())
    }
}

/// What a tool makes of settings that were read already.
pub fn run(ctx: &Ctx, t: &Tool, p: &Obj) -> Res<Said> {
    match &t.kind {
        Kind::Script(text) => scripted(ctx, text, p).map(Said::Model),
        Kind::Recipe(r) => recipe(ctx, r, p).map(Said::Model),
        Kind::Saved(base, files) => {
            let mut p = p.clone();
            for (k, path) in files
                .iter()
                .filter(|(k, _)| !truthy(at(&p, k)))
                .cloned()
                .collect::<Vec<_>>()
            {
                p.insert(k, path.to_string_lossy().into());
            }
            run(ctx, base, &p)
        }
        Kind::Built => {
            let data = ctx.data.join("tools").join("data");
            // splitting colors reads the file itself, for its paint
            let opened =
                t.id != "split_colors" && t.params.iter().any(|q| kind_of(q) == "model" && name_of(q) == "model");
            let model = opened.then(|| open(Path::new(&text(at(p, "model"))))).transpose()?;
            let all = tools::P {
                given: p,
                data: &data,
                model: model.as_deref(),
            };
            if t.answers {
                let (said, photo) = tools::answer(&t.id, &all).map_err(Fail::Value)?;
                return Ok(Said::Answer(said, photo));
            }
            let b = tools::build(&t.id, &all).map_err(Fail::Value)?;
            Ok(Said::Model(plain(b)))
        }
    }
}

fn scripted(ctx: &Ctx, text: &str, p: &Obj) -> Res<Built> {
    let shape = script::run(ctx, text, &Value::Object(p.clone()), 90.0, 80).map_err(|e| {
        let last: String = e
            .words()
            .trim()
            .lines()
            .last()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect();
        Fail::Value(format!("those settings don't work together: {last}"))
    })?;
    let shape = shape.shape;
    let faces = shape.faces.iter().map(|f| f.map(|i| i as u64)).collect();
    let solid = M::from_mesh(&shape.points, faces).map_err(Fail::Value)?;
    let mut b = tools::Build::default();
    let n = shape.pieces();
    if n > 1 {
        b.notes
            .push(format!("Has {n} separate pieces, laid out as they were designed."));
    }
    b.parts.push(Part {
        name: "model".into(),
        solid,
        color: "#3a86ff".into(),
        piece: "main".into(),
    });
    Ok(plain(b))
}

fn plain(b: tools::Build) -> Built {
    Built {
        parts: b.parts,
        notes: b.notes,
        warnings: b.warnings,
        laid: b.laid,
        show: b.show,
        exact: vec![],
        moved: vec![],
    }
}

// ---- recipes

fn names(p: &Obj) -> Res<sums::Names> {
    let one = |(k, v): (&String, &Value)| {
        let v = match v {
            Value::Bool(b) => sums::Val::Bool(*b),
            Value::Number(n) => sums::Val::Num(n.as_f64().unwrap_or_default()),
            Value::String(s) => sums::Val::Text(s.clone()),
            Value::Null => sums::Val::Text(String::new()),
            _ => return no(format!("{k} is not a word or a number")),
        };
        Ok((k.clone(), v))
    };
    p.iter().map(one).collect()
}

/// By the exact engine. What it can't make is made by the older one, which works in triangles from the start.
fn recipe(ctx: &Ctx, r: &Value, p: &Obj) -> Res<Built> {
    let fonts = ctx.data.join("tools").join("data").join("fonts");
    let why = match exact(r, names(p)?, &fonts) {
        Ok(b) => return Ok(b),
        Err(why) => why,
    };
    if ONLY_EXACT.iter().any(|op| uses(r, op)) {
        return no(why);
    }
    tools::older::build(r, names(p)?, &fonts)
        .map(plain)
        .map_err(Fail::Value)
}

/// The shapes the older engine doesn't know (EXACT_ONLY in templates/recipe.py).
const ONLY_EXACT: [&str; 3] = ["round", "bevel", "hollow"];

fn uses(x: &Value, op: &str) -> bool {
    match x {
        Value::Object(d) => at(d, "op") == op || d.values().any(|v| uses(v, op)),
        Value::Array(a) => a.iter().any(|v| uses(v, op)),
        _ => false,
    }
}

fn exact(r: &Value, names: sums::Names, fonts: &Path) -> Result<Built, String> {
    let limit = Limit::seconds(SECONDS);
    let d = bambuly_engine::build(r, names, &limit.ctx, fonts)?;
    let mut left = MOST_TRIANGLES;
    let mut parts = vec![];
    for p in &d.parts {
        let late = |e: String| if limit.ctx.is_canceled() { TOO_MUCH.into() } else { e };
        let t = files::triangles(&limit.ctx, &p.solid, FINE).map_err(late)?;
        let less = left.checked_sub(t.faces.len());
        left = less.ok_or("those settings make this template too detailed; use fewer or bigger parts")?;
        let faces = t.faces.iter().map(|f| f.map(|i| i as u64)).collect();
        parts.push(Part {
            name: p.name.chars().take(80).collect(),
            solid: M::from_mesh(&t.points, faces)?,
            color: p.color.to_lowercase(),
            piece: p.piece.chars().take(80).collect(),
        });
    }
    Ok(Built {
        parts,
        notes: d.notes,
        warnings: d.warnings,
        laid: false,
        show: vec![],
        exact: d.parts,
        moved: vec![],
    })
}

// ---- a person's own model

type Opened = (String, SystemTime, Arc<Model>);

/// A model opened for the tools that change one. The last few are kept, because the editors ask again and again.
pub fn open(path: &Path) -> Res<Arc<Model>> {
    static KEPT: Mutex<Vec<Opened>> = Mutex::new(vec![]);
    let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let name = path.to_string_lossy().into_owned();
    let gone = |_| Fail::NoFile(format!("there is no file {}", repr(&name.as_str().into())));
    let when = std::fs::metadata(path).and_then(|m| m.modified()).map_err(gone)?;
    if let Some((.., m)) = kept().iter().find(|(n, w, _)| *n == name && *w == when) {
        return Ok(m.clone());
    }
    let (s, notes) = studio3d_job::load(path)?;
    let m = Arc::new(closed(&s, notes)?);
    let mut all = kept();
    all.retain(|(n, ..)| *n != name);
    if all.len() >= 3 {
        all.remove(0);
    }
    all.push((name, when, m.clone()));
    Ok(m)
}

fn commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// As one closed solid, whatever it takes.
fn closed(s: &Solid, mut notes: Vec<String>) -> Res<Model> {
    if s.faces.len() > MOST_OPENED {
        return no(format!(
            "that model has {} triangles; simplify it below {} first",
            commas(s.faces.len()),
            commas(MOST_OPENED)
        ));
    }
    let solid = |s: &Solid| M::from_mesh(&s.points, s.faces.iter().map(|f| f.map(|i| i as u64)).collect());
    let whole = match solid(s) {
        Ok(m) => m,
        Err(_) => {
            let (lo, hi) = s.size();
            let m = tools::join(bodies(s).iter().filter_map(|b| solid(b).ok()));
            let near = m.size().iter().enumerate().all(|(i, x)| {
                let real = hi[i] - lo[i];
                (x - real).abs() <= 1e-8 + 0.02 * real
            });
            if m.triangles() > 0 && near {
                m
            } else {
                notes.push(
                    "The model's surface was broken, so it was rebuilt. Very fine details may look softer.".into(),
                );
                crate::again::remade(s).map_err(Fail::Value)?
            }
        }
    };
    Ok(Model::from_solid(whole, notes))
}

/// The loose bodies of a shape whose surface is closed, or can be on its own.
fn bodies(s: &Solid) -> Vec<Solid> {
    let mut sets = Sets((0..s.faces.len()).collect());
    for (a, b) in Edges::of(&s.faces).pairs() {
        sets.join(a / 3, b / 3);
    }
    let mut all: BTreeMap<usize, Vec<_>> = BTreeMap::new();
    for (i, f) in s.faces.iter().enumerate() {
        all.entry(sets.find(i)).or_default().push(*f);
    }
    let one = |faces: Vec<[i64; 3]>| {
        let mut to = HashMap::new();
        let mut points = vec![];
        let mut place = |i: i64| {
            *to.entry(i).or_insert_with(|| {
                points.push(s.points[i as usize]);
                points.len() as i64 - 1
            })
        };
        let faces = faces.into_iter().map(|f| f.map(&mut place)).collect();
        Solid { points, faces }
    };
    let mended = |mut b: Solid| {
        if !b.closed().0 {
            fins::heal(&mut b);
        }
        b.closed().0.then_some(b)
    };
    all.into_values().map(one).filter_map(mended).collect()
}
