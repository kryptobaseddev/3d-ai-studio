//! Changing the shapes themselves: cutting, taking apart, joining, and a model that comes back changed.

use crate::{
    broken,
    paint::{Mesh, ONE, Old, codes, short, take, turned_over},
    place::{self, V},
    store::{Desk, MARKS, Object, Part, new_id},
};
use std::collections::HashMap;
use studio3d_ready::solid::{Sets, Solid};
use studio3d_spools::{Fail, Res, no, py::round};
use studio3d_tools::{Joint, M, halves, loose_peg};

/// A part that isn't kept yet.
#[derive(Clone)]
pub struct New {
    pub name: String,
    pub v: Vec<V>,
    pub f: Vec<[u32; 3]>,
    pub color: usize,
    pub paint: String,
    /// where supports and the seam go
    pub marks: [String; 2],
}

impl New {
    pub fn mesh(&self) -> Mesh {
        Mesh::of(&self.v, &self.f)
    }

    fn of(m: &M, name: &str, color: usize) -> Self {
        let (v, f) = m.mesh();
        Self {
            name: name.into(),
            v,
            f: f.iter().map(|f| f.map(|i| i as u32)).collect(),
            color,
            paint: String::new(),
            marks: Default::default(),
        }
    }

    pub fn old(&self) -> Old {
        Old {
            mesh: self.mesh(),
            size: ONE,
            paint: self.paint.clone(),
            color: None,
        }
    }

    fn marked(&self, k: usize) -> Option<Old> {
        let paint = self.marks[k].clone();
        (!paint.is_empty()).then(|| Old { paint, ..self.old() })
    }
}

pub fn named(name: String) -> String {
    name.chars().take(60).collect()
}

/// An object around its own middle.
pub fn object(desk: &Desk, name: &str, parts: &[New]) -> Res<Object> {
    let mid = place::middle(&place::ends(parts.iter().flat_map(|q| &q.v)));
    let one = |q: &New| {
        let v: Vec<V> = q.v.iter().map(|p| [0, 1, 2].map(|k| p[k] - mid[k])).collect();
        Ok(Part {
            name: q.name.clone(),
            shape: desk.keep_shape(&Mesh::of(&v, &q.f))?,
            color: q.color,
            paint: desk.keep_paint(&q.paint)?,
            supports: desk.keep_paint(&q.marks[0])?,
            seam: desk.keep_paint(&q.marks[1])?,
        })
    };
    Ok(Object {
        id: new_id(),
        name: name.into(),
        at: [round(mid[0], 3), round(mid[1], 3)],
        turn: [0.0, 0.0, 0.0, 1.0],
        size: ONE,
        parts: parts.iter().map(one).collect::<Res<_>>()?,
        upload: None,
        locked: false,
        settings: Default::default(),
        layers: None,
    })
}

/// Its parts as they stand on the plate, for work on the shape itself. Mirrored ones are proper shapes again.
pub fn world(desk: &Desk, o: &Object) -> Res<Vec<New>> {
    let m = desk.matrix(o)?;
    parts_as(desk, o, |p| place::put(&m, p))
}

/// The parts of an object with every corner moved, and the right way out.
pub fn parts_as(desk: &Desk, o: &Object, to: impl Fn(&V) -> V) -> Res<Vec<New>> {
    let one = |q: &Part| {
        let (mesh, mut paint) = (desk.mesh(q)?, desk.paint(q)?);
        let v: Vec<V> = mesh.points().map(|p| to(&p)).collect();
        let mut f = mesh.f.clone();
        let mut marks = [desk.paint_in(&q.supports)?, desk.paint_in(&q.seam)?];
        if o.mirrored() {
            for m in &mut marks {
                *m = turned_over(&v, &f, std::mem::take(m))?.1;
            }
            (f, paint) = turned_over(&v, &f, paint)?;
        }
        Ok(New {
            name: q.name.clone(),
            v,
            f,
            color: q.color,
            paint,
            marks,
        })
    };
    o.parts.iter().map(one).collect()
}

fn solid(q: &New) -> Res<M> {
    let mut s = Solid {
        points: q.v.clone(),
        faces: q.f.iter().map(|f| f.map(i64::from)).collect(),
    };
    s.merge();
    let faces = s.faces.iter().map(|f| f.map(|i| i as u64)).collect();
    M::from_mesh(&s.points, faces)
        .map_err(|_| Fail::Value("this model is not a closed shape, so it can't be cut. Repair it first".into()))
}

/// Where supports and the seam go, wherever that surface is still there.
fn remark(q: &mut New, old: &[New]) -> Res<()> {
    for k in 0..MARKS.len() {
        let marked: Vec<Old> = old.iter().filter_map(|w| w.marked(k)).collect();
        if !marked.is_empty() {
            q.marks[k] = take(&q.mesh(), &marked)?;
        }
    }
    Ok(())
}

/// An object from changed shapes, with the old paint where that surface is still there.
fn again(desk: &Desk, name: String, mut new: Vec<New>, old: &[New]) -> Res<Object> {
    for q in &mut new {
        let painted: Vec<Old> = old
            .iter()
            .filter(|w| !w.paint.is_empty() && w.color == q.color)
            .map(New::old)
            .collect();
        if !painted.is_empty() {
            q.paint = take(&q.mesh(), &painted)?;
        }
        remark(q, old)?;
    }
    object(desk, &named(name), &new)
}

/// how wide loose pegs are, in mm
pub const PEG: f64 = 5.0;

pub struct Cut<'a> {
    pub axis: usize,
    /// where, on the plate
    pub at: f64,
    pub keep: &'a str,
    pub joint: Joint,
}

pub fn cut(desk: &Desk, o: &Object, how: &Cut) -> Res<Vec<Object>> {
    let old = world(desk, o)?;
    let solids = old.iter().map(solid).collect::<Res<Vec<_>>>()?;
    let made = halves(solids, how.axis, how.at, how.joint).map_err(Fail::Value)?;
    let words = [["left", "right"], ["front", "back"], ["bottom", "top"]][how.axis];
    let mut new = vec![];
    for (side, half, word) in [("low", &made.low, words[0]), ("high", &made.high, words[1])] {
        if how.keep != "both" && how.keep != side {
            continue;
        }
        let there = half.iter().zip(&old).filter(|(s, _)| !s.is_empty());
        let parts: Vec<New> = there.map(|(s, w)| New::of(s, &w.name, w.color)).collect();
        if !parts.is_empty() {
            let mut half = again(desk, format!("{}, {word}", o.name), parts, &old)?;
            (half.settings, half.layers) = (o.settings.clone(), o.layers.clone());
            new.push(half);
        }
    }
    let first = o.parts.first().map_or(1, |q| q.color);
    for i in 1..=made.pegs {
        new.push(object(
            desk,
            &format!("Peg {i}"),
            &[New::of(&loose_peg(PEG), "", first)],
        )?);
    }
    Ok(new)
}

/// Loose pieces of one model become objects of their own.
pub fn split(desk: &Desk, o: &Object) -> Res<Vec<Object>> {
    let mut pieces = vec![];
    for q in world(desk, o)? {
        let all = codes(&q.paint, q.f.len())?;
        let marks = [codes(&q.marks[0], q.f.len())?, codes(&q.marks[1], q.f.len())?];
        // corners in the same place are one; they are numbered from left to right, and so are the pieces
        let near: Vec<V> =
            q.v.iter()
                .map(|p| p.map(|x| (x * 1e4).round_ties_even() / 1e4 + 0.0))
                .collect();
        let mut order: Vec<usize> = (0..near.len()).collect();
        let by = |a: &V, b: &V| {
            a[0].total_cmp(&b[0])
                .then(a[1].total_cmp(&b[1]))
                .then(a[2].total_cmp(&b[2]))
        };
        order.sort_by(|a, b| by(&near[*a], &near[*b]));
        let mut same = vec![0; near.len()];
        let mut n = 0;
        for w in 0..order.len() {
            if w > 0 && by(&near[order[w - 1]], &near[order[w]]).is_ne() {
                n += 1;
            }
            same[order[w]] = n;
        }
        let mut sets = Sets((0..=n).collect());
        for f in &q.f {
            let [a, b, c] = f.map(|i| same[i as usize]);
            sets.join(a, b);
            sets.join(b, c);
        }
        let mut groups: Vec<(usize, Vec<usize>)> = vec![];
        let mut known: HashMap<usize, usize> = HashMap::new();
        for (i, f) in q.f.iter().enumerate() {
            let piece = sets.find(same[f[0] as usize]);
            let at = *known.entry(piece).or_insert_with(|| {
                groups.push((piece, vec![]));
                groups.len() - 1
            });
            groups[at].1.push(i);
        }
        groups.sort_by_key(|(piece, _)| *piece);
        for (_, faces) in groups {
            let mut used: Vec<u32> = faces.iter().flat_map(|i| q.f[*i]).collect();
            used.sort_unstable();
            used.dedup();
            let to = |i: u32| used.binary_search(&i).unwrap_or(0) as u32;
            pieces.push(New {
                name: q.name.clone(),
                v: used.iter().map(|i| q.v[*i as usize]).collect(),
                f: faces.iter().map(|i| q.f[*i].map(to)).collect(),
                color: q.color,
                paint: short(faces.iter().map(|i| all[*i])),
                marks: [0, 1].map(|k: usize| short(faces.iter().map(|i| marks[k][*i]))),
            });
        }
    }
    if pieces.len() < 2 {
        return no(format!("{} is one piece", o.name));
    }
    if pieces.len() > 60 {
        return no(format!(
            "{} has {} loose pieces, too many to split",
            o.name,
            pieces.len()
        ));
    }
    let one = |(i, q)| {
        let mut n = object(desk, &named(format!("{} {}", o.name, i + 1)), std::slice::from_ref(q))?;
        (n.settings, n.layers) = (o.settings.clone(), o.layers.clone());
        Ok(n)
    };
    pieces.iter().enumerate().map(one).collect()
}

/// A changed model in the place of an object, with the colors it had. `new` has its colors already; the first part is the
/// object as it was, with something on it.
pub fn swap(desk: &Desk, o: &Object, mut new: Vec<New>) -> Res<Object> {
    let old = parts_as(desk, o, |p| [0, 1, 2].map(|k| p[k] * o.size[k]))?;
    let was = place::ends(old.iter().flat_map(|q| &q.v));
    let first = new.first().ok_or_else(|| broken("no model came back"))?;
    let now = place::ends(&first.v);
    let long = |e: &place::Ends, k: usize| e.1[k] - e.0[k];
    let same = (0..3).all(|k| (long(&now, k) - long(&was, k)).abs() < 0.05);
    let (a, b) = (place::middle(&was), place::middle(&now));
    for p in new.iter_mut().flat_map(|q| &mut q.v) {
        *p = [0, 1, 2].map(|k| p[k] + (a[k] - b[k]));
    }
    if same && (old.len() > 1 || !old[0].paint.is_empty()) {
        // colors and paint it had, as paint on the joined shape
        let base = new[0].color;
        let each = |q: &New| Old {
            color: (q.color != base).then_some(q.color),
            ..q.old()
        };
        new[0].paint = take(&new[0].mesh(), &old.iter().map(each).collect::<Vec<_>>())?;
    }
    if same {
        remark(&mut new[0], &old)?;
    }
    let mut n = object(desk, &o.name, &new)?;
    (n.settings, n.layers) = (o.settings.clone(), o.layers.clone());
    (n.id, n.turn) = (o.id.clone(), o.turn);
    // its middle can be elsewhere now; the old part should not move
    let mid = place::middle(&place::ends(new.iter().flat_map(|q| &q.v)));
    let off = place::times(&o.turned(), &[0, 1, 2].map(|k| mid[k] - a[k]));
    n.at = [0, 1].map(|k| round(o.at[k] + off[k], 3));
    Ok(n)
}
