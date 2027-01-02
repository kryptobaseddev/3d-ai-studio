//! Tools that change a model a person already has.

use crate::{
    Build, P, Part, Said,
    inside::shrink,
    kit::{C, M, ball, bore, bx, circle, cone, cone_of, cyl, join, join_flat, poly, rect, soft, steps},
    painted, play, short,
    space::{self, V, dot},
    svg,
};
use rayon::prelude::*;
use std::{
    collections::HashMap,
    f64::consts::{PI, TAU},
};

/// Room on each printer's plate, in mm.
const BEDS: [(&str, V); 10] = [
    ("h3c", [330.0, 320.0, 325.0]),
    ("a1", [256.0, 256.0, 256.0]),
    ("a1m", [180.0, 180.0, 180.0]),
    ("a2l", [330.0, 320.0, 325.0]),
    ("p1p", [256.0, 256.0, 250.0]),
    ("p1s", [256.0, 256.0, 250.0]),
    ("p2s", [256.0, 256.0, 256.0]),
    ("x1c", [256.0, 256.0, 250.0]),
    ("h2s", [340.0, 320.0, 340.0]),
    ("p3c", [256.0, 256.0, 260.0]),
];

/// Which way right, up and out are for a picture on a side of the model.
pub fn turn_to(side: &str) -> [V; 3] {
    match side {
        "back" => [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
        "left" => [[0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]],
        "right" => [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        "top" => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        "bottom" => [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
        _ => [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
    }
}

/// The model, centered, and what there is to say about it.
fn opened(p: &P) -> Said<(M, Vec<String>)> {
    let m = p.model.ok_or("choose a model first")?;
    Ok((m.solid.center(), m.notes.clone()))
}

/// The model resized to the height in `tall`; 0 keeps it.
fn resized(p: &P) -> Said<(M, Vec<String>)> {
    let (s, notes) = opened(p)?;
    let k = p.n("tall") / s.size()[2];
    Ok((if p.n("tall") > 0.0 { s.scale(k, k, k) } else { s }, notes))
}

fn built(parts: Vec<Part>, notes: Vec<String>) -> Build {
    Build {
        notes,
        ..Build::of(parts)
    }
}

/// How high a surface is over each point, looking down on it.
fn heights(points: &[V], faces: &[[i64; 3]], at: &[[f64; 2]]) -> Vec<Option<f64>> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let n = ((faces.len() as f64 / 2.0).sqrt() as usize).clamp(1, 512);
    let cell =
        |k: usize, v: f64| ((v - lo[k]) / (hi[k] - lo[k]).max(1e-9) * n as f64).clamp(0.0, n as f64 - 1.0) as usize;
    let mut boxes: Vec<Vec<u32>> = vec![vec![]; n * n];
    for (i, f) in faces.iter().enumerate() {
        let t = f.map(|i| points[i as usize]);
        let span = |k: usize| {
            let v = t.map(|p| p[k]);
            let low = v.iter().copied().fold(f64::MAX, f64::min);
            cell(k, low)..=cell(k, v.iter().copied().fold(f64::MIN, f64::max))
        };
        for x in span(0) {
            for y in span(1) {
                boxes[x * n + y].push(i as u32);
            }
        }
    }
    let one = |q: &[f64; 2]| {
        if (0..2).any(|k| q[k] < lo[k] || q[k] > hi[k]) {
            return None;
        }
        let near = boxes[cell(0, q[0]) * n + cell(1, q[1])].iter();
        near.filter_map(|i| {
            let [a, b, c] = faces[*i as usize].map(|i| points[i as usize]);
            let side = |a: V, b: V| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            let (u, v, w) = (side(b, c), side(c, a), side(a, b));
            let all = u + v + w;
            let within = (u >= 0.0 && v >= 0.0 && w >= 0.0) || (u <= 0.0 && v <= 0.0 && w <= 0.0);
            (within && all.abs() > 1e-12).then(|| (u * a[2] + v * b[2] + w * c[2]) / all)
        })
        .reduce(f64::max)
    };
    at.par_iter().map(one).collect()
}

/// A flat drawing draped over one side of a model, from `low` to `high` mm off its surface, and how much of it missed.
fn lay_on(solid: &M, flat: &C, side: &str, at: (f64, f64), (low, high): (f64, f64)) -> (M, f64) {
    let r = turn_to(side);
    let b = solid.bounds();
    let mid = [0, 1, 2].map(|k| (b[k] + b[k + 3]) / 2.0);
    let (v, f) = solid.mesh();
    let v: Vec<V> = v.iter().map(|p| r.map(|to| dot(space::sub(*p, mid), to))).collect();
    let (w, h) = flat.size();
    let mut miss = 0.0;
    let slab = flat.at(at.0, at.1).ext_at(high - low, low);
    let laid = slab.warp_all((w.max(h) / 120.0).max(0.8), |ink| {
        let mut seen = HashMap::new();
        let mut spots: Vec<[f64; 2]> = vec![];
        let which: Vec<usize> = ink
            .iter()
            .map(|p| {
                let k = [p[0], p[1]].map(|v| (v * 1e5).round_ties_even() as i64);
                *seen.entry(k).or_insert_with(|| {
                    spots.push(k.map(|v| v as f64 / 1e5));
                    spots.len() - 1
                })
            })
            .collect();
        let z = heights(&v, &f, &spots);
        let known: Vec<usize> = (0..z.len()).filter(|i| z[*i].is_some()).collect();
        miss = 1.0 - known.len() as f64 / z.len().max(1) as f64;
        if known.is_empty() {
            return ink.to_vec();
        }
        let near = |i: usize| {
            let far = |j: usize| (spots[i][0] - spots[j][0]).powi(2) + (spots[i][1] - spots[j][1]).powi(2);
            let j = known.iter().min_by(|a, b| far(**a).total_cmp(&far(**b)));
            j.and_then(|j| z[*j]).unwrap_or(0.0)
        };
        let z: Vec<f64> = (0..z.len())
            .into_par_iter()
            .map(|i| z[i].unwrap_or_else(|| near(i)))
            .collect();
        let one = |(p, i): (&V, &usize)| {
            let up = p[2] + z[*i];
            [0, 1, 2].map(|k| mid[k] + p[0] * r[0][k] + p[1] * r[1][k] + up * r[2][k])
        };
        ink.iter().zip(&which).map(one).collect()
    });
    (laid, miss)
}

pub fn add_text(p: &P) -> Said<Build> {
    let (s, notes) = opened(p)?;
    let art = if p.s("logo").is_empty() {
        p.text(p.s("text"), 20.0, f64::INFINITY, f64::INFINITY)?
    } else {
        join_flat(svg::outlines(p.s("logo"))?.into_iter().map(|(_, c)| c))
    };
    let art = art.fit(p.n("size")).turn(p.n("turn"));
    let d = p.n("depth");
    let reach = match p.s("style") {
        "cut" => (-d, 2.0),
        "flush" => (-d, 0.5),
        _ => (-0.6, d),
    };
    let (ink, miss) = lay_on(&s, &art, p.s("side"), (p.n("across"), p.n("up")), reach);
    if miss > 0.98 {
        return Err("the lettering misses the model completely; move it back toward the middle".into());
    }
    let (base, color) = (p.s("base_color"), p.s("ink_color"));
    let one = |name: &str, s: M, color: &str| Part::new(name, s, color, "main");
    let parts = match p.s("style") {
        "cut" => vec![one("model", s - ink, base)],
        "flush" => {
            let ink = ink ^ s.clone();
            vec![one("model", s - ink.clone(), base), one("lettering", ink, color)]
        }
        _ => vec![one("model", s.clone(), base), one("lettering", ink - s, color)],
    };
    Ok(built(parts, notes).warn(
        miss > 0.03,
        format!(
            "About {:.0}% of the lettering hangs past the edge of the model. Make it smaller or move it.",
            miss * 100.0
        ),
    ))
}

/// The way the surface faces at each corner: its triangles, each counting for its angle there.
fn facing(points: &[V], faces: &[[i64; 3]]) -> Vec<V> {
    let mut out = vec![[0.0; 3]; points.len()];
    for f in faces {
        let t = f.map(|i| points[i as usize]);
        let n = space::cross(space::sub(t[1], t[0]), space::sub(t[2], t[0]));
        if space::len(n) < 1e-12 {
            continue;
        }
        let n = space::unit(n);
        for k in 0..3 {
            let (a, b) = (space::sub(t[(k + 1) % 3], t[k]), space::sub(t[(k + 2) % 3], t[k]));
            let angle = (dot(a, b) / space::len(a) / space::len(b)).clamp(-1.0, 1.0).acos();
            let to = &mut out[f[k] as usize];
            *to = space::add(*to, space::times(n, angle));
        }
    }
    out.iter()
        .map(|n| {
            if space::len(*n) > 1e-12 {
                space::unit(*n)
            } else {
                [0.0; 3]
            }
        })
        .collect()
}

pub fn add_texture(p: &P) -> Said<Build> {
    let (s, mut notes) = opened(p)?;
    let (high, k, depth) = (s.size()[2], p.n("scale"), p.n("depth"));
    let fine = (k / 9.0).max(0.35).max((s.area() / 260_000.0).sqrt());
    if fine > k / 3.0 {
        return Err("that pattern is too fine for a model this big; use a bigger pattern size".into());
    }
    let (v, f) = s.finer(fine).mesh();
    let n = facing(&v, &f);
    let (from, to, sides) = (p.n("keep_bottom"), p.n("keep_top"), p.on("sides_only"));
    let sign = if p.s("way") == "out" { 1.0 } else { -1.0 };
    let edge = fine.max(0.3);
    let one = |(v, n): (&V, &V)| {
        // each point's place along its main direction, blended at corners
        let w = n.map(|x| x.abs().powi(4));
        let all: f64 = w.iter().sum();
        let on = |a: f64, b: f64| pattern(p.s("texture"), a / k, b / k);
        let h = (w[0] * on(v[1], v[2]) + w[1] * on(v[0], v[2]) + w[2] * on(v[0], v[1])) / all;
        let mut ramp = ((v[2] - from) / edge).clamp(0.0, 1.0)
            * ((high - to - v[2]) / edge + if to > 0.0 { 0.0 } else { 1.0 }).clamp(0.0, 1.0);
        if sides {
            ramp *= ((0.95 - n[2].abs()) / 0.15).clamp(0.0, 1.0);
        }
        if n[2] < -0.95 && v[2] < 0.05 {
            ramp = 0.0;
        }
        let by = if all > 0.0 { h * ramp * depth * sign } else { 0.0 };
        let to = space::add(*v, space::times(*n, by));
        [to[0], to[1], to[2].max(0.0)]
    };
    let moved: Vec<V> = v.par_iter().zip(&n).map(one).collect();
    let faces = f.iter().map(|f| f.map(|i| i as u64)).collect();
    notes.push("Slice with 0.12 to 0.16 mm layers to see the pattern well.".into());
    let part = Part::new("model", M::from_mesh(&moved, faces)?, p.s("base_color"), "main");
    Ok(built(vec![part], notes).warn(
        fine > k / 6.0,
        "The pattern is slightly coarse because the model is big.",
    ))
}

/// How high a pattern is at a place, 0 to 1. It repeats about every 1.
fn pattern(kind: &str, a: f64, b: f64) -> f64 {
    let part = |x: f64| x.rem_euclid(1.0);
    let tri = |x: f64| 1.0 - (part(x) * 2.0 - 1.0).abs();
    let odd = |x: f64| x.floor().rem_euclid(2.0);
    match kind {
        "hexagons" => {
            let (x, r) = (a, (b / 0.866).floor());
            let mut best = 9.0_f64;
            for dy in [-1.0, 0.0, 1.0] {
                for dx in [-1.0, 0.0, 1.0] {
                    let cy = r + dy + 0.5;
                    let cx = x.floor() + dx + 0.5 + 0.5 * cy.trunc().rem_euclid(2.0);
                    let (qx, qy) = ((x - cx).abs(), (b / 0.866 - cy).abs() * 0.866);
                    best = best.min(qx.max(qx * 0.5 + qy * 0.866));
                }
            }
            ((0.5 - best) / 0.12).clamp(0.0, 1.0)
        }
        "diamonds" => tri(a + b * 0.5).min(tri(a - b * 0.5)),
        "waves" => 0.5 + 0.5 * (TAU * (b + 0.25 * (TAU * a / 2.0).sin())).sin(),
        "knit" => {
            let row = (TAU * (b * 1.3 + (part(a) - 0.5).abs() * 1.2)).sin() * 0.5 + 0.5;
            row.clamp(0.0, 1.0) * (tri(a * 2.0) * 3.0).clamp(0.0, 1.0)
        }
        "bumps" => {
            let q = odd(b) * 0.5;
            let far = (part(a + q) - 0.5).powi(2) + (part(b) - 0.5).powi(2);
            (1.0 - far / 0.16).clamp(0.0, 1.0).sqrt()
        }
        "bricks" => {
            let (x, y) = (part(a + 0.5 * odd(b * 1.6)), part(b * 1.6));
            (x.min(1.0 - x) / 0.06).min(y.min(1.0 - y) / 0.1).clamp(0.0, 1.0)
        }
        "wood" => 0.5 + 0.5 * (TAU * (a * 1.5 + 0.35 * (b * 0.9).sin() + 0.15 * (b * 2.3 + a).sin())).sin(),
        "stone" => {
            let one = |(i, amp): (f64, f64)| {
                let q = 1.7_f64.powf(i);
                amp * (TAU * q * (a * 0.8 + 0.3 * b) + 1.3 * i + 1.7 * (b * q * 2.1).sin()).sin()
                    * (TAU * q * (b * 0.7 - 0.2 * a) + 2.0 * i).sin()
            };
            0.5 + 0.5 * [(0.0, 0.5), (1.0, 0.3), (2.0, 0.2)].map(one).iter().sum::<f64>()
        }
        _ => (PI * a).sin().abs(),
    }
}

/// Its outline in the plane across an axis, in the other two directions.
fn slice_at(s: &M, axis: usize, x: f64) -> C {
    match axis {
        0 => s
            .moved(&[[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0; 3]])
            .slice(x),
        1 => s
            .moved(&[[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0; 3]])
            .slice(-x),
        _ => s.slice(x),
    }
}

/// The biggest one; of equals the first.
fn biggest(all: Vec<C>) -> Option<C> {
    all.into_iter().reduce(|a, b| if b.area() > a.area() { b } else { a })
}

/// Places inside an outline with room for a peg.
fn peg_spots(c: &C, d: f64) -> Vec<[f64; 2]> {
    let mut rooms = if c.is_empty() {
        vec![]
    } else {
        c.grow(-(d / 2.0 + 1.6)).pieces()
    };
    rooms.sort_by(|a, b| b.area().total_cmp(&a.area()));
    let mut out = vec![];
    for q in rooms.iter().take(4) {
        let [x0, y0, x1, y1] = q.bounds();
        let (w, h) = (x1 - x0, y1 - y0);
        let tries: &[f64] = if w.max(h) > d * 3.0 { &[0.25, 0.75] } else { &[0.5] };
        for f in tries {
            let line = if w >= h {
                rect(0.2, 9999.0, 0.0).at(x0 + w * f, 0.0)
            } else {
                rect(9999.0, 0.2, 0.0).at(0.0, y0 + h * f)
            };
            if let Some(b) = biggest((q.clone() ^ line).pieces()) {
                let b = b.bounds();
                out.push([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
            }
        }
    }
    out
}

/// What was behind a cut and what was in front of it, one for each solid that was cut.
pub struct Halves {
    pub low: Vec<M>,
    pub high: Vec<M>,
    pub pegs: usize,
}

/// What holds the two halves of a cut together.
#[derive(Clone, Copy, PartialEq)]
pub enum Joint {
    Flat,
    /// loose pegs of this width, and a hole for half of each in both halves
    Pegs(f64),
    /// pins on the lower half that click into the upper one
    Snap,
    /// a tongue on the lower half that the upper one slides over
    Dovetail,
}

/// Cuts the parts of one object in two across an axis. The axis points from the low half to the high one.
pub fn halves(solids: Vec<M>, axis: usize, at: f64, joint: Joint) -> Said<Halves> {
    let face = || join_flat(solids.iter().map(|s| slice_at(s, axis, at)));
    let side = |way: f64, from: &[M]| -> Vec<M> {
        let mut front = [0.0; 3];
        front[axis] = way;
        from.iter().map(|s| s.trim(front, way * at)).collect()
    };
    let (mut pegs, mut add, mut gone) = (0, None, None);
    match joint {
        Joint::Flat => {}
        Joint::Pegs(d) => {
            let spots = peg_spots(&face(), d);
            if spots.is_empty() {
                return Err("the cut face is too thin for pegs. Cut without them".into());
            }
            pegs = spots.len();
            let holes = join(spots.into_iter().map(|q| peg_hole(d, 0.25, axis, at, q)));
            let solids: Vec<M> = solids.iter().map(|s| s.clone() - holes.clone()).collect();
            return Ok(Halves {
                low: side(-1.0, &solids),
                high: side(1.0, &solids),
                pegs,
            });
        }
        Joint::Snap => {
            let face = face();
            let rest = far(&solids, axis) - at;
            let Some((d, spots)) = [8.0, 6.0, 5.0]
                .into_iter()
                .filter(|d| rest > d * SNAP_LONG + 2.0)
                .map(|d| (d, peg_spots(&face, d)))
                .find(|(_, s)| !s.is_empty())
            else {
                return Err(
                    "there is no room for snap pins at this cut. They need about 9 mm across and 11 mm above it".into(),
                );
            };
            // the gap in a pin lies flat, so that fins reach both its sides when the half is printed as it was cut
            let turn = if axis == 1 { 90.0 } else { 0.0 };
            let put = |m: M| join(spots.iter().map(|q| upright(&m.turn(0.0, 0.0, turn), axis, at, *q)));
            add = Some(put(snap_pin(d, 0.0)));
            gone = Some(put(snap_pin(d, 0.15)));
        }
        Joint::Dovetail => {
            let [x0, y0, x1, y1] = face().bounds();
            // across the longer side, so that it slides the short way
            let (wide, along) = if x1 - x0 >= y1 - y0 {
                ((x0, x1), 1)
            } else {
                ((y0, y1), 0)
            };
            let (w, rest) = (wide.1 - wide.0, far(&solids, axis) - at);
            let deep = (w * 0.2).clamp(2.0, 10.0).min(rest * 0.5);
            if w < 10.0 || deep < 1.5 {
                return Err(
                    "the cut face is too small for a dovetail. It needs about 10 mm across and 3 mm above it".into(),
                );
            }
            let mid = f64::midpoint(wide.0, wide.1);
            let tongue = |fit: f64| dovetail(w * 0.3, deep, fit, axis, along, at, mid);
            add = Some(tongue(0.0));
            gone = Some(tongue(0.12));
        }
    }
    let (mut low, mut high) = (side(-1.0, &solids), side(1.0, &solids));
    if let (Some(add), Some(gone)) = (add, gone) {
        if joint == Joint::Snap {
            // the pins grow out of the thickest part there, whatever it was cut from
            let deepest = |q: &M| (q.clone() ^ add.clone()).volume();
            let best = (0..solids.len()).max_by(|a, b| deepest(&solids[*a]).total_cmp(&deepest(&solids[*b])));
            if let Some(b) = best {
                low[b] = join([low[b].clone(), add]);
            }
        } else {
            for (l, s) in low.iter_mut().zip(&solids) {
                *l = join([l.clone(), s.clone() ^ add.clone()]);
            }
        }
        high = high.into_iter().map(|h| h - gone.clone()).collect();
    }
    Ok(Halves { low, high, pegs })
}

/// How far the solids reach along an axis.
fn far(solids: &[M], axis: usize) -> f64 {
    let ends = solids.iter().filter(|s| !s.is_empty()).map(|s| s.bounds()[axis + 3]);
    ends.fold(f64::NEG_INFINITY, f64::max)
}

/// Something that stands on the cut, turned the way the axis points.
fn upright(m: &M, axis: usize, at: f64, q: [f64; 2]) -> M {
    let [j, k] = [[1, 2], [0, 2], [0, 1]][axis];
    let mut c = [0.0; 3];
    (c[axis], c[j], c[k]) = (at, q[0], q[1]);
    let [a, e] = [[0.0, 90.0], [-90.0, 0.0], [0.0, 0.0]][axis];
    m.turn(a, e, 0.0).at(c[0], c[1], c[2])
}

/// How long a snap pin is, for each mm of its width.
const SNAP_LONG: f64 = 1.3;

/// A split pin with a soft ridge near its end, or with `fit` the hole it clicks into. It starts a little inside the lower half.
fn snap_pin(d: f64, fit: f64) -> M {
    let (r, long) = (d / 2.0 + fit, d * SNAP_LONG + fit);
    let (ridge, mid) = (d * 0.06, d * SNAP_LONG * 0.7);
    let root = if fit > 0.0 { 0.0 } else { -0.4 };
    let end = if fit > 0.0 { r } else { r - d * 0.14 };
    let outline = [
        (0.0, root),
        (r, root),
        (r, mid - d * 0.14),
        (r + ridge, mid - fit),
        (r + ridge, mid + fit),
        (r, mid + d * 0.14),
        (end, long),
        (0.0, long),
    ];
    let pin = poly(&outline).revolve(360.0);
    if fit > 0.0 {
        return pin;
    }
    // the gap lets the two sides bend toward each other
    let low = long * 0.2;
    pin - bx(d * 0.26, d * 2.0, long, 0.0).up(low)
}

/// A tongue that is wider at its end, lying across the cut.
fn dovetail(neck: f64, deep: f64, fit: f64, axis: usize, along: usize, at: f64, mid: f64) -> M {
    let flare = deep * 0.45;
    let (n, t, top) = (neck / 2.0 + fit, neck / 2.0 + flare + fit, deep + fit);
    let [j, k] = [[1, 2], [0, 2], [0, 1]][axis];
    let (across, slide) = if along == 1 { (j, k) } else { (k, j) };
    let mut all = vec![];
    for (half, up) in [(n, 0.0), (t, top)] {
        for x in [-half, half] {
            for y in [-5000.0, 5000.0] {
                let mut p = [0.0; 3];
                (p[axis], p[across], p[slide]) = (at + up, mid + x, y);
                all.push(p);
            }
        }
    }
    M::hull_points(&all)
}

/// Room for half a peg on both sides of a cut.
fn peg_hole(peg: f64, fit: f64, axis: usize, at: f64, q: [f64; 2]) -> M {
    let (d, long) = (peg + fit, peg * 2.4 + 1.0);
    let [j, k] = [[1, 2], [0, 2], [0, 1]][axis];
    let mut c = [0.0; 3];
    (c[axis], c[j], c[k]) = (at, q[0], q[1]);
    let [a, e] = [[0.0, 90.0], [90.0, 0.0], [0.0, 0.0]][axis];
    let hole = cone_of(d, long, d, 40).up(-long / 2.0);
    hole.turn(a, e, 0.0).at(c[0], c[1], c[2])
}

/// A loose peg for those holes, lying ready to print.
pub fn loose_peg(d: f64) -> M {
    soft(&circle(d), d * 2.4, 0.6, true)
}

pub fn split_model(p: &P) -> Said<Build> {
    let (mut s, mut notes) = opened(p)?;
    let base = p.s("base_color");
    if p.n("tall") > 0.0 {
        let k = p.n("tall") / s.size()[2];
        s = s.scale(k, k, k);
        notes.push(format!("Resized to {:.0}% of the original.", k * 100.0));
    }
    let dims = s.size();
    let counts = if p.s("how") == "fit" {
        let bed = BEDS.iter().find(|b| b.0 == p.s("printer")).ok_or("choose a printer")?.1;
        let counts = [0, 1, 2].map(|k| (dims[k] / (bed[k] - 12.0)).ceil() as usize);
        if counts == [1, 1, 1] {
            notes.push("It already fits, so it was not cut.".into());
            return Ok(built(vec![Part::new("model", s, base, "main")], notes));
        }
        counts
    } else {
        [p.whole("across"), p.whole("deep"), p.whole("high")]
    };
    let many: usize = counts.iter().product();
    if many > 80 {
        return Err(format!(
            "that would make {many} pieces; make the model smaller or use fewer cuts"
        ));
    }
    let b = s.bounds();
    let step = [0, 1, 2].map(|k| dims[k] / counts[k] as f64);
    let peg = p.n("peg");
    let mut holes = vec![];
    for axis in 0..3 {
        for i in (1..counts[axis]).filter(|_| peg > 0.0) {
            let x = b[axis] + dims[axis] * i as f64 / counts[axis] as f64;
            let face = slice_at(&s, axis, x);
            let [j, k] = [[1, 2], [0, 2], [0, 1]][axis];
            for u in 0..counts[j] {
                for w in 0..counts[k] {
                    let mid = [(j, u), (k, w)].map(|(k, i)| b[k] + step[k] * (i as f64 + 0.5));
                    let cell = face.clone() ^ rect(step[j], step[k], 0.0).at(mid[0], mid[1]);
                    for q in peg_spots(&cell, peg) {
                        holes.push(peg_hole(peg, p.n("fit"), axis, x, q));
                    }
                }
            }
        }
    }
    let pegs = holes.len();
    let mut pieces = vec![([0; 3], if pegs > 0 { s - join(holes) } else { s })];
    for axis in 0..3 {
        let mut next = vec![];
        for (key, q) in &pieces {
            for i in 0..counts[axis] {
                let mut r = q.clone();
                let mut front = [0.0; 3];
                let at = |i: usize| b[axis] + dims[axis] * i as f64 / counts[axis] as f64;
                if i > 0 {
                    front[axis] = 1.0;
                    r = r.trim(front, at(i));
                }
                if i + 1 < counts[axis] {
                    front[axis] = -1.0;
                    r = r.trim(front, -at(i + 1));
                }
                if !r.is_empty() {
                    let mut key = *key;
                    key[axis] = i;
                    next.push((key, r));
                }
            }
        }
        pieces = next;
    }
    pieces.sort_by_key(|(k, _)| [k[2], k[1], k[0]]);
    let mut parts = vec![];
    for (key, q) in pieces {
        let named: Vec<String> = (0..3)
            .filter(|k| counts[*k] > 1)
            .map(|k| format!("{}{}", ["x", "y", "z"][k], key[k] + 1))
            .collect();
        let name = if named.is_empty() {
            "model".into()
        } else {
            named.join(" ")
        };
        parts.push(Part::new(format!("piece {name}"), q, base, format!("piece {name}")));
    }
    if pegs > 0 {
        let one = loose_peg(peg);
        parts.extend((1..=pegs).map(|i| Part::new("peg", one.clone(), base, format!("peg {i}"))));
        notes.push(format!("Glue the {pegs} pegs into the holes to line the pieces up."));
    } else if peg > 0.0 {
        notes.push("The cut faces are too thin for pegs, so there are none.".into());
    }
    notes.push("x counts from left to right, y from front to back and z from the bottom up.".into());
    Ok(built(parts, notes))
}

pub fn hollow_model(p: &P) -> Said<Build> {
    let (s, mut notes) = opened(p)?;
    let room = shrink(&s, p.n("wall"), None)?;
    if room.is_empty() {
        return Err("there is no space inside at that wall thickness; use a thinner wall".into());
    }
    let before = s.volume();
    let b = room.bounds();
    let mut out = s - room.clone();
    match p.s("opening") {
        "bottom" => {
            let z = b[2] + ((b[5] - b[2]) * 0.03).max(1.0);
            out = out - room.slice(z).ext_at(z + 1.01, -1.0);
        }
        "holes" => {
            let mut spots = peg_spots(&room.slice(b[2] + 1.0), p.n("hole"));
            if spots.is_empty() {
                spots.push([(b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0]);
            }
            let hole = |q: &[f64; 2]| cyl(p.n("hole"), b[2] + 4.0).at(q[0], q[1], -1.0);
            out = out - join(spots.iter().take(2).map(hole));
        }
        _ => {}
    }
    let saved = (1.0 - out.volume() / before) * 100.0;
    notes.push(format!("It uses {saved:.0}% less plastic than a solid one."));
    notes.push("Roofs inside may need tree supports. Turn the model so the opening faces down or sideways.".into());
    Ok(built(vec![Part::new("model", out, p.s("base_color"), "main")], notes))
}

pub fn make_wearable(p: &P) -> Said<Build> {
    let (s, mut notes) = opened(p)?;
    let k = p.n("wide") / s.size()[0];
    let s = s.scale(k, k, k);
    let [w, d, h] = s.size();
    let room = shrink(&s, p.n("wall"), Some((w.max(d).max(h) / 200.0).max(1.0)))?;
    if room.is_empty() {
        return Err("there is no space inside for a head; make it wider or the wall thinner".into());
    }
    let b = room.bounds();
    let mut out = s - room;
    let (neck_w, neck_d, eye) = (p.n("neck_w"), p.n("neck_d"), p.n("eye"));
    if neck_w > 0.0 && neck_d > 0.0 {
        out = out - circle(1.0).scale(neck_w, neck_d).ext_at(b[2] + h * 0.12 + 1.0, -1.0);
    }
    if eye > 0.0 {
        let hole = circle(1.0).scale(eye, eye * 0.72).ext(d).stand();
        for x in [-0.5, 0.5] {
            out = out - hole.at(x * p.n("eye_apart"), 0.0, h * p.n("eye_up") / 100.0);
        }
    }
    let base = p.s("base_color");
    let parts = if p.s("split") == "2" {
        vec![
            Part::new("front", out.trim([0.0, -1.0, 0.0], 0.0), base, "front"),
            Part::new("back", out.trim([0.0, 1.0, 0.0], 0.0), base, "back"),
        ]
    } else {
        vec![Part::new("model", out, base, "main")]
    };
    let (x, y) = (b[3] - b[0], b[4] - b[1]);
    let girth = PI * (3.0 * (x + y) - ((3.0 * x + y) * (x + 3.0 * y)).sqrt()) / 2.0;
    notes.push(format!(
        "The space inside is about {:.0} cm around at its widest. Leave 3 to 5 cm more than your head for padding.",
        girth / 10.0
    ));
    notes.push("The front of the model must face the front of the plate.".into());
    Ok(built(parts, notes).warn(
        true,
        "You cannot see well to the sides. Do not wear it on stairs or near traffic.",
    ))
}

pub fn make_holder(p: &P) -> Said<Build> {
    let (s, mut notes) = resized(p)?;
    let [w, d, h] = s.size();
    let what = p.s("what");
    let (wide, mut deep) = match what {
        "can" => (66.8, 100.0),
        "slim_can" => (58.8, 110.0),
        "tealight" => (39.5, 16.0),
        "pencils" => (55.0, 80.0),
        "nfc" => (25.6, 1.2),
        "straw" => (8.2, 40.0),
        "plant" => (70.0, 60.0),
        _ => (p.n("wide"), p.n("deep")),
    };
    if what == "measure" {
        deep = p.n("amount") * 1000.0 / (PI * wide * wide / 4.0);
    }
    let (x, y) = (p.n("across"), p.n("back"));
    let cut = if what == "nfc" {
        notes.push("Stick the tag into the round recess underneath.".into());
        cyl(wide, deep).at(x, y, -0.01)
    } else {
        // the depth counts from the lowest point of the rim, so a full hole holds the full amount
        let around = cyl(wide + 3.0, h + 2.0).up(-1.0) - cyl(wide, h + 4.0).up(-2.0);
        if (s.clone() ^ around.at(x, y, 0.0)).is_empty() {
            return Err("the hole is outside the model".into());
        }
        let ring: Vec<[f64; 2]> = (0..48)
            .map(|i| f64::from(i) * TAU / 48.0)
            .map(|a| [x + (wide / 2.0 + 1.0) * a.cos(), y + (wide / 2.0 + 1.0) * a.sin()])
            .collect();
        let (v, f) = s.mesh();
        let rim = heights(&v, &f, &ring).into_iter().map(|z| z.unwrap_or(0.0).max(0.0));
        let rim = rim.fold(f64::MAX, f64::min);
        if rim - deep < 1.2 {
            let need = ((deep + 1.2) / rim.max(0.1)).max((wide + 4.0) / w.min(d));
            // the rim runs over an edge, so its height says nothing
            if need > 6.0 {
                return Err("the top of the model is too narrow for that hole. Make the model bigger, move the hole, or pick something smaller to hold".into());
            }
            return Err(format!(
                "the model is not big enough for that hole. Resize it to about {:.0} mm tall and try again",
                h * need
            ));
        }
        notes.push(format!("The hole is {} mm wide and {deep:.1} mm deep.", short(wide)));
        cyl(wide, h + 10.0).at(x, y, rim - deep)
    };
    let out = s - cut;
    let apart = out.split().iter().filter(|b| b.volume() > 5.0).count() > 1;
    Ok(built(vec![Part::new("model", out, p.s("base_color"), "main")], notes)
        .warn(
            what == "measure",
            "It is for dry goods and crafts. Printed plastic is hard to clean, so do not use it for wet food.",
        )
        .warn(
            apart,
            "The hole cuts the model apart. Move the hole or make the model bigger.",
        ))
}

/// The highest corner; of equals, the one furthest left and then to the front.
fn highest<'a>(all: impl Iterator<Item = &'a V>) -> Option<V> {
    let key = |p: &V| [-p[2], p[0], p[1]].map(|v| (v * 1000.0).round_ties_even() as i64);
    all.copied().min_by_key(key)
}

pub fn mold(p: &P) -> Said<Build> {
    let (s, mut notes) = resized(p)?;
    let [wide, deep, h] = s.size();
    let (w, base, pour) = (p.n("wall"), p.s("base_color"), p.n("pour"));
    if p.s("style") == "open" {
        let tray = bx(wide + 2.0 * w, deep + 2.0 * w, h + w, 3.0) - s.turn(180.0, 0.0, 0.0).up(h + w);
        let tray = tray - s.slice(0.05).scale(1.0, -1.0).ext_at(1.0, h + w - 0.06);
        notes.push("The flat back of the model is the open side.".into());
        notes.push("Use a release spray. A stiff mold only lets go of soft castings, or shapes that get wider toward the opening.".into());
        return Ok(built(vec![Part::new("mold", tray, base, "main")], notes));
    }
    let mut block = bx(wide + 2.0 * w, deep + 2.0 * w, h + 2.0 * w, 3.0).up(-w) - s.clone();
    // the pour hole starts at the highest point of the model
    let (v, _) = s.mesh();
    let tip = highest(v.iter()).unwrap_or_default();
    let funnel = cone(pour, w * 0.7, pour * 2.0).up(h + w - w * 0.7 + 0.01);
    block = block - (cyl(pour, w + 3.0).up(h - 2.0) + funnel).at(tip[0], 0.0, 0.0);
    let away = |q: &&V| q[2] > h * 0.6 && (q[0] - tip[0]).abs() > pour * 1.5;
    if let Some(vent) = highest(v.iter().filter(away)) {
        block = block - cyl(2.0, h + 2.0 * w).at(vent[0], 0.0, vent[2] - 0.5);
    }
    let (mut front, mut back) = (block.trim([0.0, -1.0, 0.0], 0.0), block.trim([0.0, 1.0, 0.0], 0.0));
    let r = (w * 0.45).min(5.0);
    for x in [-1.0, 1.0] {
        for z in [-w / 2.0, h + w / 2.0] {
            let at = |m: M| m.at(x * (wide / 2.0 + w / 2.0), 0.0, z);
            front = front + (at(ball(2.0 * r, 32)) ^ bx(9999.0, 9999.0, 9999.0, 0.0).at(0.0, 4999.0, -4000.0));
            back = back - at(ball(2.0 * r + 2.0 * p.n("fit"), 32));
        }
    }
    notes.push("Clamp the halves with rubber bands, seal the seam with tape or clay, then pour.".into());
    notes.push("Use a release spray, and a flexible casting material if the shape has undercuts.".into());
    let parts = vec![
        Part::new("front half", front.turn(90.0, 0.0, 0.0), base, "front half"),
        Part::new("back half", back.turn(-90.0, 0.0, 0.0), base, "back half"),
    ];
    Ok(built(parts, notes).warn(true, "Do not use printed molds for food or for hot metal."))
}

pub fn any_model(p: &P) -> Said<Build> {
    let (s, notes) = resized(p)?;
    let copies = p.whole("copies");
    let one = |i: usize| {
        let piece = format!("model {i}");
        Part::new(
            if copies == 1 { "model" } else { &piece },
            s.clone(),
            p.s("base_color"),
            piece.clone(),
        )
    };
    Ok(built((1..=copies).map(one).collect(), notes))
}

pub fn flat_base(p: &P) -> Said<Build> {
    let (mut s, mut notes) = resized(p)?;
    let cut = p.n("cut");
    if cut >= s.size()[2] * 0.9 {
        return Err("that would cut almost all of it away".into());
    }
    if cut > 0.0 {
        s = s.trim([0.0, 0.0, 1.0], cut).center();
    }
    let foot = s.slice(0.05);
    let (plinth, ink) = (p.on("plinth"), p.s("ink_color"));
    if plinth {
        let reach = |ring: &Vec<[f64; 2]>| {
            let far = |k: usize| ring.iter().map(|q| q[k].abs()).fold(0.0, f64::max);
            far(0).hypot(far(1))
        };
        let r = foot.lines().iter().map(reach).fold(0.0, f64::max);
        s = s.up(2.9) + soft(&circle(2.0 * r + 6.0), 3.0, 0.6, false);
    }
    let mut parts = vec![];
    if p.on("legs") {
        let (l, apart, hole) = (p.n("leg"), p.n("apart"), 4.0);
        let d = (l * 0.3).min(apart * 0.8).max(6.0);
        for (i, side) in [(1, -1.0), (2, 1.0)] {
            let x = side * apart / 2.0;
            let strip = foot.clone() ^ rect(1.0, 9999.0, 0.0).at(x, 0.0);
            if strip.is_empty() {
                return Err("the legs are too far apart for this model".into());
            }
            let y = strip.bounds()[1];
            s = s - bore(hole + 0.3, 16.0).at(x, y + 7.0, if plinth { 9.0 } else { 6.0 });
            let shin = C::hull(&[circle(d), circle(d * 0.8).at(0.0, -l)]);
            let toe = circle(d * 0.95).at(0.0, -l);
            let shoe = C::hull(&[toe.clone(), toe.at(d * 0.7 * side, 0.0)]);
            let leg = soft(&(shin + shoe), d * 0.6, d * 0.2, true) - cyl(hole + 0.8, 99.0).up(-1.0);
            let pin = cyl(hole * 1.8, 1.6) + cone(hole, d * 0.6 + 8.0 + 1.6, hole * 0.94);
            parts.push(Part::new(format!("leg {i}"), leg, ink, format!("leg {i}")));
            parts.push(Part::new(format!("pin {i}"), pin, ink, format!("pin {i}")));
        }
        notes.push(
            "Push each pin through a leg and glue only its tip into the model, so that the leg can swing.".into(),
        );
    }
    parts.insert(0, Part::new("model", s, p.s("base_color"), "model"));
    Ok(built(parts, notes))
}

const TOO_THIN: &str = "the model is too thin for a joint there; make it bigger or change the number of joints";

pub fn make_flexi(p: &P) -> Said<Build> {
    let (mut s, mut notes) = opened(p)?;
    let dims = s.size();
    if p.s("along") == "y" || (p.s("along") == "long" && dims[1] > dims[0]) {
        s = s.turn(0.0, 0.0, -90.0).center();
    }
    if p.n("size") > 0.0 {
        let k = p.n("size") / s.size()[0];
        s = s.scale(k, k, k);
    }
    let s = s.trim([0.0, 0.0, 1.0], 0.3);
    if s.is_empty() {
        return Err(TOO_THIN.into());
    }
    let s = s.center();
    let b = s.bounds();
    // joints need height to work in, so size them from the lowest place they land
    let n = p.whole("joints");
    let high = |x: &f64| {
        let q = s.clone() ^ bx(3.0, 9999.0, 9999.0, 0.0).at(*x, 0.0, 0.0);
        if q.is_empty() { 0.0 } else { q.top() }
    };
    let low = steps(b[0], b[3], n + 2)[1..=n]
        .iter()
        .map(high)
        .fold(f64::MAX, f64::min);
    if low < 6.0 {
        return Err(TOO_THIN.into());
    }
    let mut made = play::jointed(p, &s, (b[0], b[3]), low, Some(&s))?;
    notes.append(&mut made.notes);
    Ok(Build { notes, ..made })
}

pub fn split_colors(p: &P) -> Said<Build> {
    let path = p.s("model");
    if !path.to_lowercase().ends_with(".3mf") {
        return Err("this needs a 3MF file, because STL files do not store colors".into());
    }
    let (mut parts, mut warn) = (vec![], vec![]);
    for (i, m) in painted::read(path)?.iter().enumerate() {
        let piece = format!("object {}", i + 1);
        let mut used: Vec<(&str, usize)> = vec![];
        for c in &m.colors {
            match used.iter_mut().find(|u| u.0 == c) {
                Some(u) => u.1 += 1,
                None => used.push((c, 1)),
            }
        }
        used.sort_unstable();
        let base = used
            .iter()
            .copied()
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
            .map_or("", |u| u.0);
        let faces = m.faces.iter().map(|f| f.map(|i| i as u64)).collect();
        let mut body = M::from_mesh(&m.points, faces)?;
        let normals = facing(&m.points, &m.faces);
        for (color, _) in used.iter().filter(|u| u.0 != base) {
            let mut skins = vec![];
            for patch in m.patches(color) {
                match painted::thick(&m.points, &patch, &normals, p.n("depth")) {
                    Ok(skin) => skins.push(skin),
                    Err(_) => warn.push(format!(
                        "One small {color} area had a tangled edge and was left in the main color."
                    )),
                }
            }
            let patch = join(skins) ^ body.clone();
            if !patch.is_empty() {
                parts.push(Part::new(format!("color {color}"), patch.clone(), color, piece.clone()));
                body = body - patch;
            }
        }
        parts.push(Part::new("main color", body, base, piece));
    }
    if parts.iter().all(|q| q.color == parts[0].color) {
        warn.push("Only one color was found in that file.".into());
    }
    warn.sort();
    warn.dedup();
    Ok(Build {
        notes: vec!["Where the paint splits a triangle, the color that covers most of it was used.".into()],
        warnings: warn,
        ..Build::of(parts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(axis: usize, joint: Joint) -> (M, M) {
        let size = [[40.0, 30.0, 20.0], [30.0, 40.0, 20.0], [30.0, 20.0, 40.0]][axis];
        let body = bx(size[0], size[1], size[2], 0.0).at(100.0, 200.0, 0.0);
        let at = [100.0, 200.0, 20.0][axis];
        let mut h = halves(vec![body], axis, at, joint).expect("a cut");
        (h.low.remove(0), h.high.remove(0))
    }

    fn lifted(m: &M, axis: usize, by: f64) -> M {
        let mut c = [0.0; 3];
        c[axis] = by;
        m.at(c[0], c[1], c[2])
    }

    #[test]
    fn joints_fit_and_hold() {
        for axis in 0..3 {
            for joint in [Joint::Snap, Joint::Dovetail] {
                let (low, high) = cut(axis, joint);
                let clash = |by: f64| (low.clone() ^ lifted(&high, axis, by)).volume();
                assert_eq!((low.pieces(), high.pieces()), (1, 1), "axis {axis}");
                assert!(low.volume() > 12_050.0 && high.volume() < 11_950.0, "axis {axis}");
                assert!(clash(0.0) < 0.01, "axis {axis}: they don't fit, {}", clash(0.0));
                assert!(clash(1.5) > 0.5, "axis {axis}: nothing holds them, {}", clash(1.5));
                assert!(clash(30.0) < 0.01);
            }
        }
    }

    #[test]
    fn a_dovetail_slides_the_short_way() {
        let (low, high) = cut(2, Joint::Dovetail);
        for by in [3.0, 11.0, 25.0] {
            assert!((low.clone() ^ high.at(0.0, by, 0.0)).volume() < 0.01);
        }
        assert!((low ^ high.at(3.0, 0.0, 0.0)).volume() > 1.0);
    }

    #[test]
    fn no_room_is_said() {
        let thin = bx(4.0, 4.0, 40.0, 0.0);
        assert!(halves(vec![thin.clone()], 2, 20.0, Joint::Snap).is_err());
        assert!(halves(vec![thin], 2, 20.0, Joint::Dovetail).is_err());
    }
}
