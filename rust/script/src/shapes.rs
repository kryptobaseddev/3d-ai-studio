//! The geometry behind words.py: `_geo(name, …)`. Shapes are kept here, and a script only holds their numbers. Round shapes have
//! the same corners as in the Python version, so a saved model keeps its form.

use serde_json::{Value, json};
use std::{cell::OnceCell, f64::consts::TAU, fs, path::PathBuf, rc::Rc};
use studio3d_ready::{
    hull::{cross, dot, less},
    open::open,
    solid::{Face, Solid},
    wrap::wrap,
};
use studio3d_shape::kernel::{Body, fill};
use studio3d_tools::{kit::C, text};

type V = [f64; 3];
/// What went wrong, for the script's author.
pub type Said<T> = Result<T, String>;

/// Smaller than this and a face is a line.
const FLAT: f64 = 1e-8;
/// More is a mistake in a script, and would take the computer's memory.
const MOST: usize = 4_000_000;

/// A shape in either form. The other one is made when it is needed.
#[derive(Default)]
struct Shape {
    solid: OnceCell<Solid>,
    body: OnceCell<Option<Body>>,
}

impl Shape {
    fn of(s: Solid) -> Self {
        let new = Self::default();
        let _ = new.solid.set(s);
        new
    }

    fn joined(b: Body) -> Self {
        let new = Self::default();
        let _ = new.body.set(Some(b));
        new
    }

    fn solid(&self) -> &Solid {
        self.solid.get_or_init(|| {
            let made = self.body.get().and_then(Option::as_ref).map(Body::solid);
            made.unwrap_or_else(|| Solid {
                points: vec![],
                faces: vec![],
            })
        })
    }

    fn body(&self) -> Option<&Body> {
        self.body.get_or_init(|| Body::of(self.solid())).as_ref()
    }
}

#[derive(Default)]
pub struct Shapes {
    all: Vec<Rc<Shape>>,
    /// the lettering of scripts, and the app's own styles
    pub fonts: [PathBuf; 2],
}

/// Reads what a script gave, in order.
struct Given<'a>(&'a [Value]);

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_bool().map(f64::from))
}

fn items(v: &Value) -> Said<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or_else(|| "expected a list".into())
}

impl<'a> Given<'a> {
    fn at(&self, i: usize) -> Said<&'a Value> {
        self.0.get(i).ok_or_else(|| "something is missing".into())
    }

    fn number(&self, i: usize) -> Said<f64> {
        let v = self.at(i)?;
        number(v).ok_or_else(|| format!("expected a number, got {v}"))
    }

    fn count(&self, i: usize, least: usize) -> Said<usize> {
        let n = self.number(i)?.round();
        if n < least as f64 || n > 100_000.0 {
            return Err(format!("{n} is not a number of steps that works; use {least} or more"));
        }
        Ok(n as usize)
    }

    fn text(&self, i: usize) -> Said<&'a str> {
        self.at(i)?.as_str().ok_or_else(|| "expected words".into())
    }

    fn list(&self, i: usize) -> Said<&'a [Value]> {
        items(self.at(i)?)
    }

    fn points<const N: usize>(&self, i: usize) -> Said<Vec<[f64; N]>> {
        points(self.list(i)?)
    }
}

fn points<const N: usize>(all: &[Value]) -> Said<Vec<[f64; N]>> {
    let one = |p: &Value| {
        let p: Option<Vec<f64>> = p.as_array()?.iter().map(number).collect();
        p?.try_into().ok()
    };
    let all: Option<_> = all.iter().map(one).collect();
    all.ok_or_else(|| format!("expected points with {N} numbers each"))
}

fn area(s: &Solid, f: &Face) -> f64 {
    let [a, b, c] = s.corners(f);
    let n = cross(&less(b, a), &less(c, a));
    dot(&n, &n).sqrt() / 2.0
}

/// The right way out.
fn outward(mut s: Solid) -> Solid {
    if s.volume() < 0.0 {
        s.faces.iter_mut().for_each(|f| f.reverse());
    }
    s
}

impl Shapes {
    pub fn new(fonts: [PathBuf; 2]) -> Self {
        Self { all: vec![], fonts }
    }

    pub fn solid(&self, h: i64) -> Said<&Solid> {
        Ok(self.shape(h)?.solid())
    }

    fn shape(&self, h: i64) -> Said<&Rc<Shape>> {
        let at = usize::try_from(h).ok().and_then(|h| self.all.get(h));
        at.ok_or_else(|| "there is no such shape".into())
    }

    fn keep(&mut self, s: Shape) -> Said<Value> {
        self.all.push(Rc::new(s));
        Ok(json!(self.all.len() as i64 - 1))
    }

    fn put(&mut self, s: Solid) -> Said<Value> {
        if s.faces.len() > MOST {
            return Err("that shape has too many faces; use fewer sections".into());
        }
        self.keep(Shape::of(s))
    }

    fn named(&self, g: &Given, i: usize) -> Said<Rc<Shape>> {
        let h = g.at(i)?.as_i64().ok_or("expected a shape")?;
        self.shape(h).cloned()
    }

    fn several(&self, g: &Given, i: usize) -> Said<Vec<Rc<Shape>>> {
        let all = g.list(i)?;
        if all.is_empty() {
            return Err("there are no shapes to work with".into());
        }
        let one = |v: &Value| self.shape(v.as_i64().ok_or("expected a shape")?).cloned();
        all.iter().map(one).collect()
    }

    pub fn answer(&mut self, given: &[Value]) -> Said<Value> {
        let g = Given(given);
        let name = g.text(0)?;
        match name {
            "box" => {
                let half = [g.number(1)? / 2.0, g.number(2)? / 2.0, g.number(3)? / 2.0];
                self.put(cuboid(half))
            }
            "ball" => {
                let fine = g.count(2, 0)?;
                if fine > 7 {
                    return Err("subdivisions can be 7 at most".into());
                }
                self.put(ball(g.number(1)?, fine))
            }
            "spin" => self.put(spin(g.points(1)?, g.number(2)?, g.count(3, 3)?)?),
            "push" => {
                let flat = C::even_odd(&[g.points(1)?]);
                self.push(&flat, g.number(2)?)
            }
            "text" => {
                let (words, size) = (g.text(1)?, g.number(2)?);
                let flat = self.lettering(words, size, g.text(4)?)?;
                self.push(&flat, g.number(3)?)
            }
            "twist" => {
                let (ring, tall, turns, layers) = (g.points::<2>(1)?, g.number(2)?, g.number(3)?, g.count(4, 1)?);
                let rings = (0..=layers).map(|i| {
                    let t = i as f64 / layers as f64;
                    let (s, c) = (turns * TAU * t).sin_cos();
                    ring.iter()
                        .map(|[x, y]| [x * c - y * s, x * s + y * c, tall * t])
                        .collect()
                });
                self.put(skin(&rings.collect::<Vec<_>>())?)
            }
            "skin" => {
                let rings: Said<Vec<_>> = g.list(1)?.iter().map(|r| points(items(r)?)).collect();
                self.put(skin(&rings?)?)
            }
            "load" => {
                let mut s = open(g.text(1)?.as_ref()).map_err(|e| e.to_string())?;
                s.merge();
                if g.at(2)? == true && !s.closed().0 {
                    s.repair();
                }
                self.put(outward(s))
            }
            "move" => {
                let m: Option<Vec<f64>> = g.list(2)?.iter().map(number).collect();
                let m: [f64; 12] = m.and_then(|m| m.try_into().ok()).ok_or("expected numbers to move by")?;
                let s = moved(self.named(&g, 1)?.solid(), &m);
                self.put(s)
            }
            "join" | "cut" | "share" => {
                let all = self.several(&g, 1)?;
                if let [one] = &all[..] {
                    self.all.push(one.clone());
                    return Ok(json!(self.all.len() as i64 - 1));
                }
                // what is empty has nothing to add or to take away
                let empty = |s: &Rc<Shape>| s.solid.get().is_some_and(|s| s.faces.is_empty());
                if empty(&all[0]) && name != "join" || name == "share" && all.iter().any(empty) {
                    return self.put(Solid {
                        points: vec![],
                        faces: vec![],
                    });
                }
                let some: Vec<&Rc<Shape>> = all.iter().filter(|s| !empty(s)).collect();
                let bodies: Option<Vec<&Body>> = some.iter().map(|s| s.body()).collect();
                let bodies = bodies.ok_or("one of these shapes is not closed, so it can't be joined or cut")?;
                let made = match (name, &bodies[..]) {
                    (_, []) => {
                        return self.put(Solid {
                            points: vec![],
                            faces: vec![],
                        });
                    }
                    ("join", all) => Body::union(all),
                    ("cut", [first]) => Body::union(&[*first]),
                    ("cut", [first, rest @ ..]) => first.without(&Body::union(rest)),
                    (_, [first, rest @ ..]) => rest.iter().fold(Body::union(&[*first]), |a, b| a.shared(b)),
                };
                self.keep(Shape::joined(made))
            }
            "hull" => {
                let all = self.several(&g, 1)?;
                let points: Vec<V> = all.iter().flat_map(|s| s.solid().points.iter().copied()).collect();
                let (points, faces) = wrap(&points).ok_or("hull needs points that don't all lie on one flat")?;
                self.put(Solid {
                    points,
                    faces: faces.iter().map(|f| f.map(|i| i as i64)).collect(),
                })
            }
            "facts" => {
                let shape = self.named(&g, 1)?;
                let s = shape.solid();
                if s.faces.is_empty() {
                    return Err("this shape is empty: nothing is left of it, or the parts don't touch".into());
                }
                let (lo, hi) = s.size();
                let (mut all, mut mid) = (0.0, [0.0; 3]);
                for f in &s.faces {
                    let a = area(s, f);
                    let c = s.corners(f);
                    all += a;
                    for i in 0..3 {
                        mid[i] += a * (c[0][i] + c[1][i] + c[2][i]) / 3.0;
                    }
                }
                let (closed, wound) = s.closed();
                Ok(json!([lo, hi, s.volume(), closed && wound, mid.map(|x| x / all), all]))
            }
            "mesh" => {
                let shape = self.named(&g, 1)?;
                let s = shape.solid();
                Ok(json!([s.points, s.faces]))
            }
            "overlap" => {
                let (a, b) = (self.named(&g, 1)?, self.named(&g, 2)?);
                let both = a.body().zip(b.body()).map(|(a, b)| a.shared(b).volume().abs());
                Ok(json!(both.unwrap_or(0.0)))
            }
            _ => Err(format!("there is no '{name}'")),
        }
    }

    fn push(&mut self, flat: &C, tall: f64) -> Said<Value> {
        if flat.is_empty() {
            return Err("that outline has no area".into());
        }
        let (points, faces) = flat.ext(tall).mesh();
        self.put(Solid { points, faces })
    }

    fn lettering(&self, words: &str, size: f64, font: &str) -> Said<C> {
        let [plain, styles] = &self.fonts;
        let ours = !font.is_empty() && font.bytes().all(|b| b.is_ascii_lowercase());
        let ours = ours
            .then(|| fs::read(styles.join(font).with_extension("ttf")).ok())
            .flatten();
        let font = ours
            .or_else(|| fs::read(plain).ok())
            .ok_or("text(): the lettering is missing")?;
        let mut all = C::none();
        for (i, l) in words.split('\n').enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            all = all + text::plain(&font, l, size)?.at(0.0, -1.2 * size * i as f64);
        }
        if all.is_empty() {
            return Err("text(): type some letters or numbers first".into());
        }
        Ok(all)
    }
}

fn cuboid([x, y, z]: V) -> Solid {
    let at = |i: usize| [[-x, x][i >> 2], [-y, y][i >> 1 & 1], [-z, z][i & 1]];
    let faces = [
        [1, 3, 0],
        [4, 1, 0],
        [0, 3, 2],
        [2, 4, 0],
        [1, 7, 3],
        [5, 1, 4],
        [5, 7, 1],
        [3, 7, 2],
        [6, 4, 2],
        [2, 7, 6],
        [6, 5, 4],
        [7, 5, 6],
    ];
    Solid {
        points: (0..8).map(at).collect(),
        faces: faces.into(),
    }
}

/// A ball from twenty triangles, each cut in four as often as asked.
fn ball(r: f64, fine: usize) -> Solid {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    #[rustfmt::skip]
    let points = [
        [-1.0, t, 0.0], [1.0, t, 0.0], [-1.0, -t, 0.0], [1.0, -t, 0.0], [0.0, -1.0, t], [0.0, 1.0, t],
        [0.0, -1.0, -t], [0.0, 1.0, -t], [t, 0.0, -1.0], [t, 0.0, 1.0], [-t, 0.0, -1.0], [-t, 0.0, 1.0],
    ];
    #[rustfmt::skip]
    let faces = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    let on = |p: V| {
        let k = r / dot(&p, &p).sqrt();
        p.map(|x| x * k)
    };
    let mut s = Solid {
        points: points.map(on).into(),
        faces: faces.into(),
    };
    for _ in 0..fine {
        let mut half = std::collections::HashMap::new();
        let mut faces = Vec::with_capacity(s.faces.len() * 4);
        for &[a, b, c] in &s.faces.clone() {
            let mut mid = |a: i64, b: i64| {
                *half.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (p, q) = (s.points[a as usize], s.points[b as usize]);
                    s.points.push(on([0, 1, 2].map(|i| (p[i] + q[i]) / 2.0)));
                    s.points.len() as i64 - 1
                })
            };
            let (x, y, z) = (mid(a, b), mid(b, c), mid(c, a));
            faces.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]);
        }
        s.faces = faces;
    }
    s
}

/// An outline (how far out, how high) turned around the z axis.
fn spin(mut line: Vec<[f64; 2]>, degrees: f64, sections: usize) -> Said<Solid> {
    if line.len() < 3 {
        return Err("an outline to turn needs 3 points or more".into());
    }
    if line.iter().any(|p| p[0] < -1e-9) {
        return Err(
            "an outline to turn has to stay on one side of the middle: its first numbers can't be below 0".into(),
        );
    }
    let degrees = degrees.clamp(-360.0, 360.0);
    if degrees == 0.0 {
        return Err("turn it by more than 0 degrees".into());
    }
    let whole = degrees.abs() > 360.0 - 1e-8;
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    let (first, last) = (line[0], line[line.len() - 1]);
    if near(first, last) {
        line.pop();
    }
    let on_axis = |p: [f64; 2]| p[0].abs() < 1e-9;
    // from the last point back to the first, unless that runs along the middle
    let per = line.len();
    let sides: Vec<(usize, usize)> = (0..per)
        .map(|i| (i, (i + 1) % per))
        .filter(|(a, b)| !(on_axis(line[*a]) && on_axis(line[*b])))
        .collect();
    let slices = if whole { sections } else { sections + 1 };
    let mut points = Vec::with_capacity(per * slices);
    for i in 0..slices {
        let (s, c) = (degrees.to_radians() * i as f64 / sections as f64).sin_cos();
        points.extend(line.iter().map(|[r, h]| [r * c, r * s, *h]));
    }
    let mut out = Solid { points, faces: vec![] };
    for i in 0..sections {
        let (here, next) = (i * per, (i + 1) % slices * per);
        for (a, b) in &sides {
            let (a0, b0, a1, b1) = (here + a, here + b, next + a, next + b);
            let two = [[a0, a1, b0], [b0, a1, b1]].map(|f| f.map(|i| i as i64));
            out.faces
                .extend(two.into_iter().filter(|f| area_at(&out.points, f) > FLAT));
        }
    }
    if !whole {
        let end = (slices - 1) * per;
        for f in fill(&line).ok_or("that outline crosses itself")? {
            let f = f.map(|i| i as i64);
            // a cap has to turn against the sides it meets
            let ccw = turns_left(&line);
            let front = if ccw { [f[0], f[1], f[2]] } else { [f[2], f[1], f[0]] };
            out.faces.push(front);
            out.faces.push([front[2], front[1], front[0]].map(|i| i + end as i64));
        }
    }
    out.merge();
    out.wind();
    Ok(outward(out))
}

fn turns_left(line: &[[f64; 2]]) -> bool {
    let next = line.iter().cycle().skip(1);
    line.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        > 0.0
}

fn area_at(points: &[V], f: &Face) -> f64 {
    let [a, b, c] = f.map(|i| &points[i as usize]);
    let n = cross(&less(b, a), &less(c, a));
    dot(&n, &n).sqrt() / 2.0
}

/// Rings with as many points each, one above the other, with a skin around them. The ends are closed from their middle.
fn skin(rings: &[Vec<V>]) -> Said<Solid> {
    let n = rings.first().map_or(0, Vec::len);
    if rings.len() < 2 || n < 3 {
        return Err("that needs 2 outlines or more, with 3 points or more each".into());
    }
    if rings.len().saturating_mul(n) > MOST / 2 {
        return Err("that shape has too many faces; use fewer points or layers".into());
    }
    let mut points = rings.concat();
    let mut faces = vec![];
    let last = rings.len() - 1;
    for i in 0..last {
        for j in 0..n {
            let k = (j + 1) % n;
            let (a, b, c, d) = (i * n + j, i * n + k, (i + 1) * n + j, (i + 1) * n + k);
            faces.extend([[a, b, d], [a, d, c]]);
        }
    }
    for (ring, up) in [(0, false), (last, true)] {
        let mid = [0, 1, 2].map(|a| rings[ring].iter().map(|p| p[a]).sum::<f64>() / n as f64);
        let c = points.len();
        points.push(mid);
        for j in 0..n {
            let (a, b) = (ring * n + j, ring * n + (j + 1) % n);
            faces.push(if up { [c, a, b] } else { [b, a, c] });
        }
    }
    let mut s = Solid {
        points,
        faces: faces.into_iter().map(|f| f.map(|i| i as i64)).collect(),
    };
    s.merge();
    Ok(outward(s))
}

fn moved(s: &Solid, m: &[f64; 12]) -> Solid {
    let row = |p: &V, i: usize| m[i] * p[0] + m[i + 1] * p[1] + m[i + 2] * p[2] + m[i + 3];
    let turns = [[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]];
    let mirrored = dot(&turns[0], &cross(&turns[1], &turns[2])) < 0.0;
    let mut out = Solid {
        points: s.points.iter().map(|p| [row(p, 0), row(p, 4), row(p, 8)]).collect(),
        faces: s.faces.clone(),
    };
    if mirrored {
        out.faces.iter_mut().for_each(|f| f.reverse());
    }
    out
}
