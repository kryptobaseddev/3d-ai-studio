//! Words, pictures and logos on a model that is already finished.
//!
//! An item's place is a point on the surface and the direction the surface faces there, both measured on the model
//! standing in the middle of the plate. The drawing is bent round the surface, see lay.rs.

use crate::{
    Build, Model, P, Part, Said,
    areas::{Grid, drop_specks, gray, subject, trace},
    kit::{C, M, between, join, join_flat, steps},
    lay,
    photo::Photo,
    space::{V, add, cross, dot, len, sub, times, unit},
    svg, text,
};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{path::Path, sync::Mutex, time::SystemTime};

/// How far raised items reach into the model, so they are one piece with it.
const HOLD: f64 = 0.6;
const FACING: f64 = 0.05;

/// The model in the middle of the plate, with what placing needs worked out once.
pub struct Ground {
    solid: M,
    points: Vec<V>,
    faces: Vec<[i64; 3]>,
    /// which way each triangle faces, twice its area, and its middle
    tris: Vec<(V, f64, V)>,
    size: V,
}

impl Ground {
    pub fn new(solid: &M) -> Self {
        let solid = solid.center();
        let (points, faces) = solid.mesh();
        let one = |f: &[i64; 3]| {
            let [a, b, c] = f.map(|i| points[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let area = len(n);
            (
                times(n, 1.0 / area.max(1e-300)),
                area,
                times(add(a, add(b, c)), 1.0 / 3.0),
            )
        };
        Self {
            tris: faces.iter().map(one).collect(),
            size: solid.size(),
            solid,
            points,
            faces,
        }
    }

    /// Where one line crosses the surface: how far along it, and the triangle.
    fn along(&self, o: V, d: V) -> Vec<(f64, usize)> {
        let one = |(i, f): (usize, &[i64; 3])| {
            let [a, b, c] = f.map(|i| self.points[i as usize]);
            let (e1, e2, s) = (sub(b, a), sub(c, a), sub(o, a));
            let p = cross(d, e2);
            let k = dot(e1, p);
            if k.abs() < 1e-14 {
                return None;
            }
            let q = cross(s, e1);
            let (u, w) = (dot(s, p) / k, dot(d, q) / k);
            (u >= -1e-9 && w >= -1e-9 && u + w <= 1.0 + 1e-9).then(|| (dot(e2, q) / k, i))
        };
        self.faces
            .par_iter()
            .enumerate()
            .with_min_len(4096)
            .filter_map(one)
            .collect()
    }

    /// The way the surface faces round a point, evened out over a patch, so a small bump doesn't tilt a whole word.
    fn facing(&self, at: V, out: V, radius: f64) -> V {
        let near = self
            .tris
            .iter()
            .filter(|(n, _, mid)| len(sub(*mid, at)) < radius && dot(*n, out) > 0.5);
        let mut total = near.fold([0.0; 3], |sum, (n, area, _)| add(sum, times(*n, *area)));
        let hits = self
            .along(at, out)
            .into_iter()
            .filter(|(_, i)| dot(self.tris[*i].0, out) > FACING);
        if let Some((_, i)) = hits.min_by(|a, b| a.0.abs().total_cmp(&b.0.abs())) {
            let (n, area, _) = self.tris[i];
            total = add(total, times(n, area.min(radius * radius * 4.0)));
        }
        if len(total) > 1e-9 { unit(total) } else { out }
    }

    fn on_side(&self, side: &str, across: f64, up: f64) -> Said<(V, V)> {
        let [r, u, out] = crate::change::turn_to(side);
        let o = add([0.0, 0.0, self.size[2] / 2.0], add(times(r, across), times(u, up)));
        let hits = self
            .along(o, out)
            .into_iter()
            .filter(|(_, i)| dot(self.tris[*i].0, out) > FACING);
        let (h, i) = hits
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
            .ok_or_else(|| format!("there is no model at that place on the {side}; move it back towards the middle"))?;
        let n = self.tris[i].0;
        Ok((add(o, times(out, h)), if dot(n, out) > 0.5 { n } else { out }))
    }
}

/// Right, up and out for a drawing on a surface that faces `out`. Up is up on walls, and away from you on flat tops.
fn frame(out: V, turn: f64) -> [V; 3] {
    let n = unit(out);
    let u = if n[2].abs() > 0.95 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let u = unit(sub(u, times(n, dot(u, n))));
    let r = cross(u, n);
    let (s, c) = turn.to_radians().sin_cos();
    [add(times(r, c), times(u, s)), sub(times(u, c), times(r, s)), n]
}

/// Pictures read lately, so that moving one doesn't read it again: the file, when it was written, how it is read.
type Key = (String, Option<SystemTime>, String);
static TRACED: Mutex<Vec<(Key, C)>> = Mutex::new(vec![]);
static LIGHT: Mutex<Vec<(Key, Lit)>> = Mutex::new(vec![]);
type Lit = (Grid<f64>, f64);

fn kept<T: Clone>(all: &Mutex<Vec<(Key, T)>>, path: &str, how: String, make: impl FnOnce() -> Said<T>) -> Said<T> {
    let written = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let key = (path.to_string(), written, how);
    let lock = || all.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, v)) = lock().iter().find(|(k, _)| *k == key) {
        return Ok(v.clone());
    }
    let v = make()?;
    let mut all = lock();
    if all.len() >= 12 {
        all.remove(0);
    }
    all.push((key, v.clone()));
    Ok(v)
}

/// A picture's outline, 100 mm wide.
fn traced(path: &str, look: &str, invert: bool) -> Said<C> {
    kept(&TRACED, path, format!("{look} {invert}"), || {
        let c = if path.to_lowercase().ends_with(".svg") {
            join_flat(svg::outlines(path)?.into_iter().map(|(_, c)| c))
        } else {
            let mask = if look == "shape" {
                subject(&Photo::open(path, 700)?)?
            } else {
                gray(path, 700)?.0.map(|v| v < 0.5)
            };
            let k = 100.0 / mask.wide as f64;
            let mask = if invert { mask.map(|on| !on) } else { mask };
            drop_specks(&trace(&mask, k), 0.15)
        };
        if c.is_empty() {
            return Err("nothing in that picture stands out; try another look".into());
        }
        Ok(c.fit(100.0))
    })
}

/// How high each dot of a relief is, 0 to 1, and how high the picture is for its width.
fn light(path: &str, invert: bool, most: usize) -> Said<Lit> {
    kept(&LIGHT, path, format!("{invert} {most}"), || {
        let (mut z, aspect) = gray(path, most)?;
        for (z, d) in z.v.iter_mut().zip(&Photo::open(path, most)?.dots) {
            *z = if invert { 1.0 - *z } else { *z } * f64::from(d[3]) / 255.0;
        }
        Ok((z.soft(0.7), aspect))
    })
}

/// Mostly strokes that a 0.4 mm nozzle can't draw.
fn thin(c: &C) -> bool {
    let inner = c.grow(-0.2);
    let left = if inner.is_empty() { 0.0 } else { inner.grow(0.2).area() };
    c.area() > 0.0 && left < 0.6 * c.area()
}

fn three(v: &Value) -> V {
    [0, 1, 2].map(|k| v[k].as_f64().unwrap_or(0.0))
}

/// One item in its place.
struct Laid<'a> {
    item: &'a Value,
    at: V,
    /// right, up and out
    frame: [V; 3],
    size: (f64, f64),
    outline: Vec<V>,
    solid: M,
    warnings: Vec<&'static str>,
}

impl<'a> Laid<'a> {
    fn new(m: &Ground, x: &'a Value, fonts: &Path, quick: bool) -> Said<Self> {
        let (n, s) = (
            |k: &str| x[k].as_f64().unwrap_or(0.0),
            |k: &str| x[k].as_str().unwrap_or_default(),
        );
        let (at, out) = if x["at"].is_array() {
            (three(&x["at"]), unit(three(&x["out"])))
        } else {
            m.on_side(s("side"), n("across"), n("up"))?
        };
        let mut warnings = vec![];
        let (size, picture, invert) = (n("size"), s("picture"), x["invert"] == true);
        let relief = s("look") == "relief";
        let lit = if relief {
            Some(light(picture, invert, if quick { 90 } else { 260 })?)
        } else {
            None
        };
        let flat = if relief {
            C::none()
        } else if picture.is_empty() {
            let any = f64::INFINITY;
            text::text(fonts, s("text"), 10.0, s("font"), any, any)?.scale(size / 10.0, size / 10.0)
        } else {
            let k = size / 100.0;
            traced(picture, s("look"), invert)?.scale(k, k).simplify(0.02)
        };
        let (w, h) = lit
            .as_ref()
            .map_or_else(|| flat.size(), |(_, aspect)| (size, size * aspect));
        if !relief && thin(&flat) {
            warnings.push("Some strokes are too thin to print. Make it bigger or pick a bolder font.");
        }
        let frame = frame(m.facing(at, out, (w.min(h) / 3.0).max(1.0)), n("turn"));
        let [_, up, out] = frame;
        let (d, style) = (n("depth"), s("style"));

        // its frame on the surface, and how much model there is below
        let (a, b) = (steps(-1.0, 1.0, 25), steps(-1.0, 1.0, 9));
        let mut spots: Vec<[f64; 2]> = a.iter().map(|x| [*x, -1.0]).collect();
        spots.extend(b[1..].iter().map(|y| [1.0, *y]));
        spots.extend(a[1..].iter().map(|x| [-x, 1.0]));
        spots.extend(b[1..].iter().map(|y| [-1.0, -y]));
        let edge = spots.len();
        for x in steps(-0.9, 0.9, 13) {
            spots.extend(steps(-0.9, 0.9, 7).iter().map(|y| [x, *y]));
        }
        let spots: Vec<V> = spots.iter().map(|q| [q[0] * w / 2.0, q[1] * h / 2.0, 0.15]).collect();
        let bend = |points: &[V]| lay::lay(&m.points, &m.faces, at, out, up, points);
        let (mut place, hit, thick) = bend(&spots);
        let mut deep: Vec<f64> = (edge..spots.len()).filter(|i| hit[*i]).map(|i| thick[i]).collect();
        if deep.is_empty() {
            return Err("this is not on the model; move it back".into());
        }
        deep.sort_by(f64::total_cmp);
        let room = deep[deep.len() / 20]; // a few places at an edge don't count
        if style != "raised" && d > room - 0.4 {
            warnings.push(if d >= room {
                "This goes all the way through the model."
            } else {
                "Very little is left behind this. Make it less deep."
            });
        }
        let hold = HOLD.min(room / 2.0);
        let (lo, hi) = match style {
            "cut" | "level" => (-d, 0.5),
            _ => (-hold, d),
        };
        let solid = if let Some((z, _)) = &lit {
            // black disappears just under the surface
            let (ys, xs) = (steps(h / 2.0, -h / 2.0, z.high), steps(-w / 2.0, w / 2.0, z.wide));
            let sheet = |f: &dyn Fn(f64) -> f64| -> Vec<Vec<V>> {
                let row = |(row, y): (&[f64], &f64)| row.iter().zip(&xs).map(|(z, x)| [*x, *y, f(*z)]).collect();
                z.rows().zip(&ys).map(row).collect()
            };
            let low = -hold * 0.4;
            if style == "raised" {
                between(&sheet(&|z| (low + (d - low) * z).max(low)), &sheet(&|_| lo), false)?
            } else {
                between(&sheet(&|_| hi), &sheet(&|z| 0.2 - (d + 0.2) * (1.0 - z)), false)?
            }
        } else {
            flat.ext_at(hi - lo, lo)
        };
        let off = place.iter().map(|p| dot(sub(*p, at), out));
        let (low, high) = off.fold((f64::MAX, f64::MIN), |(a, b), z| (a.min(z), b.max(z)));
        let even = hit.iter().all(|h| *h) && high - low < 0.02;
        let fine = if relief || even {
            f64::INFINITY
        } else {
            (w.max(h) / if quick { 60.0 } else { 160.0 }).max(if quick { 0.8 } else { 0.5 })
        };
        let mut missed = 0.0;
        let solid = solid.warp_all(fine, |v| {
            let (p, hit, _) = bend(v);
            missed = hit.iter().filter(|h| !**h).count() as f64 / hit.len().max(1) as f64;
            p
        });
        if missed > 0.03 {
            warnings.push("Part of this hangs past the edge of the model.");
        }
        place.truncate(edge);
        Ok(Self {
            item: x,
            at,
            frame,
            size: (w, h),
            outline: place,
            solid,
            warnings,
        })
    }

    fn style(&self) -> &str {
        self.item["style"].as_str().unwrap_or("raised")
    }

    fn color(&self) -> &str {
        self.item["color"].as_str().unwrap_or_default()
    }

    /// What it is called in a list.
    fn name(&self, or: &str) -> String {
        let text = self.item["text"].as_str().filter(|t| !t.is_empty()).unwrap_or(or);
        text.replace('|', " ").chars().take(24).collect()
    }
}

/// The model less what is cut out and what is level with it, and the pieces to put on or in it with their place in `laid`.
fn joined(m: &Ground, laid: &[Laid]) -> (M, Vec<(M, usize)>) {
    let all = |style: &str| join(laid.iter().filter(|q| q.style() == style).map(|q| q.solid.clone()));
    let left = m.solid.clone() - all("cut");
    let (mut pieces, mut taken) = (vec![], M::none());
    // where two overlap, the later one is on top
    for (i, q) in laid.iter().enumerate().rev().filter(|(_, q)| q.style() != "cut") {
        let s = if q.style() == "level" {
            q.solid.clone() ^ left.clone()
        } else {
            q.solid.clone() - m.solid.clone()
        };
        let s = s - taken.clone();
        taken = taken + q.solid.clone();
        if !s.is_empty() {
            pieces.push((s, i));
        }
    }
    pieces.reverse();
    (left - all("level"), pieces)
}

fn ground(m: &Model) -> &Ground {
    m.ground.get_or_init(|| Ground::new(&m.solid))
}

/// The model in the middle of the plate, standing on it, which is where the places of words and pictures are measured.
pub fn centered(m: &Model) -> (&[V], &[[i64; 3]], V) {
    let g = ground(m);
    (&g.points, &g.faces, g.size)
}

pub fn add_to_model(p: &P) -> Said<Build> {
    let model = p.model.ok_or("choose a model first")?;
    let m = ground(model);
    let fonts = p.data.join("fonts");
    let items = p
        .given
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut laid = vec![];
    for (i, x) in items.iter().enumerate() {
        laid.push(Laid::new(m, x, &fonts, false).map_err(|e| format!("Item {}: {e}", i + 1))?);
    }
    let base = p.s("base_color");
    let (left, pieces) = joined(m, &laid);
    let (same, other): (Vec<_>, Vec<_>) = pieces.into_iter().partition(|(_, i)| laid[*i].color() == base);
    let left = if same.is_empty() {
        left
    } else {
        join([left].into_iter().chain(same.into_iter().map(|s| s.0)))
    };
    let mut parts = vec![Part::new("model", left, base, "main")];
    let mut used: Vec<String> = vec![];
    for (s, i) in other {
        let name = laid[i].name("picture");
        used.push(name.clone());
        let n = used.iter().filter(|u| **u == name).count();
        let name = if n == 1 { name } else { format!("{name} {n}") };
        parts.push(Part::new(name, s, laid[i].color(), "main"));
    }
    let warnings = laid
        .iter()
        .flat_map(|q| q.warnings.iter().map(|w| format!("{}: {w}", q.name("Picture"))));
    Ok(Build {
        notes: model.notes.clone(),
        warnings: warnings.collect(),
        ..Build::of(parts)
    })
}

fn round(v: f64, digits: i32) -> f64 {
    let k = 10_f64.powi(digits);
    (v * k).round_ties_even() / k
}

type Shape = (String, (Vec<V>, Vec<[i64; 3]>));

/// What the editor draws: every item where it lies, and the cut model unless something is being `moving`. A mistake in
/// one item doesn't hide the others; an item that is only a text is a mistake found earlier.
pub fn look(model: &Model, items: &[Value], fonts: &Path, moving: bool) -> (Vec<Value>, Vec<Shape>) {
    let m = ground(model);
    let (mut told, mut laid, mut which) = (vec![], vec![], vec![]);
    for (i, x) in items.iter().enumerate() {
        let q = match x.as_str() {
            Some(e) => Err(e.to_string()),
            None => Laid::new(m, x, fonts, true),
        };
        match q {
            Err(e) => told.push(json!({"error": e})),
            Ok(q) => {
                let rows = |v: &[V], digits: i32| -> Vec<V> { v.iter().map(|p| p.map(|x| round(x, digits))).collect() };
                told.push(json!({
                    "at": q.at.map(|x| round(x, 3)), "frame": rows(&q.frame, 5), "outline": rows(&q.outline, 2),
                    "size_mm": [round(q.size.0, 1), round(q.size.1, 1)], "warnings": q.warnings,
                }));
                laid.push(q);
                which.push(i);
            }
        }
    }
    let mut shapes: Vec<Shape> = vec![];
    let name = |i: usize| format!("item-{}", which[i]);
    for (i, q) in laid.iter().enumerate() {
        if moving || q.style() == "raised" {
            shapes.push((name(i), q.solid.mesh()));
        } else if q.style() == "cut" {
            // what a cut takes away, so its walls and floor can be shown darker
            shapes.push((name(i), (q.solid.clone() ^ m.solid.clone()).mesh()));
        }
    }
    if !moving && laid.iter().any(|q| q.style() != "raised") {
        let (left, pieces) = joined(m, &laid);
        shapes.push(("model".into(), left.mesh()));
        let level = pieces.into_iter().filter(|(_, i)| laid[*i].style() == "level");
        shapes.extend(level.map(|(s, i)| (name(i), s.mesh())));
    }
    shapes.retain(|s| !s.1.1.is_empty());
    (told, shapes)
}
