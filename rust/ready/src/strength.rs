//! Picks the print direction.
//!
//! A printed part is weakest where layers are pulled apart, so a pull should run ALONG the layers: |pull . up| near 0. This
//! is a ranking, not a stress simulation.

use crate::hull::{Hull, V, dot, face};
use rayon::prelude::*;
use studio3d_spools::{Res, no, py::round};

/// Faces this close to the lowest point rest on the plate, so they are not overhangs.
const ON_PLATE: f64 = 0.6;
/// how many of the skin's flats are tried, besides the six sides
const FLATS: usize = 18;
const MOST: usize = 60;
/// longer than this many times its width snaps across its length
const LONG: f64 = 1.6;

pub type Turn = [V; 3];
pub type Move = [[f64; 4]; 4];

pub struct Turned {
    pub lo: V,
    pub hi: V,
    pub overhang: f64,
    pub contact: f64,
}

/// What a shape needs when it is turned this way: its size, the area that needs support and the area on the plate.
pub fn turned(verts: &[V], faces: &[[i64; 3]], normals: &[V], areas: &[f64], r: &Turn, limit_deg: f64) -> Turned {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in faces.iter().flatten().map(|&i| &verts[i as usize]) {
        for a in 0..3 {
            let v = dot(&r[a], p);
            lo[a] = lo[a].min(v);
            hi[a] = hi[a].max(v);
        }
    }
    let (mut overhang, mut contact) = (0.0, 0.0);
    for ((f, n), area) in faces.iter().zip(normals).zip(areas) {
        let up = f.iter().map(|&i| dot(&r[2], &verts[i as usize]) - lo[2]);
        let top = up.fold(f64::NEG_INFINITY, f64::max);
        if top < 0.05 {
            contact += area;
        }
        if top > ON_PLATE {
            let down = -dot(&r[2], n);
            if down > 1e-6 && down.min(1.0).asin().to_degrees() > limit_deg {
                overhang += area;
            }
        }
    }
    Turned {
        lo,
        hi,
        overhang,
        contact,
    }
}

pub struct Row {
    pub score: f64,
    pub transform: Move,
    pub fits: bool,
    pub overhang: f64,
    pub contact: f64,
    pub height: f64,
    pub across: f64,
    pub as_is: bool,
}

pub struct Choice {
    pub best: usize,
    pub rows: Vec<Row>,
    pub pull: Option<V>,
    pub source: &'static str,
}

/// 'Down' directions worth trying: the six sides, then the largest flats of the skin.
fn ways(hull: Option<&Hull>) -> Vec<V> {
    let mut all: Vec<V> = vec![
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
    ];
    let mut flats: Vec<([i64; 3], V, f64)> = hull
        .into_iter()
        .flat_map(|h| h.normals.iter().zip(&h.areas))
        .map(|(n, a)| (n.map(|x| (x * 100.0).round_ties_even() as i64), n.map(|x| x * a), *a))
        .collect();
    flats.sort_by_key(|(k, ..)| *k);
    let mut flats: Vec<(V, f64)> = flats
        .chunk_by(|a, b| a.0 == b.0)
        .map(|c| {
            let way = [0, 1, 2].map(|i| c.iter().map(|(_, n, _)| n[i]).sum());
            (way, c.iter().map(|(.., a)| a).sum())
        })
        .collect();
    flats.sort_by(|a, b| b.1.total_cmp(&a.1));
    // the flat's own direction: a rounded one would leave a long part a hair off the plate
    // those as large as the last one get their turn too, or chance would decide
    let least = flats.get(FLATS - 1).map_or(0.0, |f| f.1 * (1.0 - 1e-6));
    for (v, _) in flats.into_iter().take_while(|f| f.1 >= least).take(MOST) {
        let long = dot(&v, &v).sqrt();
        let v = v.map(|x| x / long);
        if long > 0.0 && all.iter().all(|d| dot(&v, d) < 0.995) {
            all.push(v);
        }
    }
    all
}

/// Three directions at right angles, the first of them `a`. trimesh, which the first version used, finds the same ones, so a part lies on the plate
/// the same way.
fn frame(a: &V) -> [V; 3] {
    let rest = a[1].hypot(a[2]);
    let mut out = [*a, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if rest > 0.0 {
        let long = -dot(a, a).sqrt().copysign(a[0]);
        let v = [1.0, a[1] / (a[0] - long), a[2] / (a[0] - long)];
        let t = (long - a[0]) / long;
        for (i, to) in out.iter_mut().enumerate().skip(1) {
            *to = [0, 1, 2].map(|j| f64::from(u8::from(i == j)) - t * v[i] * v[j]);
        }
    }
    if dot(&crate::hull::cross(&out[0], &out[1]), &out[2]) < 0.0 {
        out[2] = out[2].map(|x| -x);
    }
    out
}

/// The turn that brings `a` to `b`.
fn turn(a: &V, b: &V) -> Turn {
    let (a, b) = (frame(a), frame(b));
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| (0..3).map(|k| b[k][r] * a[k][c]).sum()))
}

/// The best way to lay a shape on a plate of this size. `pull` is the direction it will be pulled in, if a person said.
pub fn choose(points: &[V], faces: &[[i64; 3]], bed: V, pull: Option<V>, goal: &str, limit_deg: f64) -> Res<Choice> {
    let known: Vec<(V, f64)> = faces.par_iter().map(|f| face(f.map(|i| &points[i as usize]))).collect();
    let (normals, areas): (Vec<V>, Vec<f64>) = known.into_iter().unzip();
    let mut used: Vec<i64> = faces.as_flattened().to_vec();
    used.sort_unstable();
    used.dedup();
    let solid: Vec<V> = used.iter().map(|i| points[*i as usize]).collect();
    let hull = Hull::of(&solid);
    let (pull, source) = match pull {
        Some(p) => {
            let long = dot(&p, &p).sqrt();
            if !long.is_finite() || long < 1e-9 {
                return no("pull must be a non-zero [x, y, z] direction");
            }
            (Some(p.map(|x| x / long)), "you said")
        }
        None => match hull.as_ref().and_then(|h| h.long_way(LONG)) {
            Some(p) => (Some(p), "guessed from the shape"),
            None => (None, "none"),
        },
    };
    let weight = match (pull, goal) {
        (None, _) => 0.0,
        (_, "strong") => 6.0,
        (_, "everyday") => 2.0,
        _ => 1.0,
    };
    let weight = if source == "you said" {
        f64::max(weight, 4.0)
    } else {
        weight
    };
    let or_one = |x: f64| if x > 0.0 { x } else { 1.0 };
    let area = or_one(areas.iter().sum());
    let size = [0, 1, 2].map(|a| {
        let each = solid.iter().map(|p| p[a]);
        each.clone().fold(f64::NEG_INFINITY, f64::max) - each.fold(f64::INFINITY, f64::min)
    });
    let across = or_one(dot(&size, &size).sqrt());
    let ways = ways(hull.as_ref());
    let rows: Vec<Row> = ways
        .par_iter()
        .enumerate()
        .map(|(i, down)| {
            let r = if i == 0 {
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            } else {
                turn(down, &[0.0, 0.0, -1.0])
            };
            let t = turned(points, faces, &normals, &areas, &r, limit_deg);
            let [w, d, tall] = [0, 1, 2].map(|a| t.hi[a] - t.lo[a]);
            let fits = tall <= bed[2] && ((w <= bed[0] && d <= bed[1]) || (d <= bed[0] && w <= bed[1]));
            let pulled = pull.map_or(0.0, |p| dot(&r[2], &p).abs());
            // tall on a small footprint wobbles and gets knocked over
            let tippy = if t.contact > 1.0 {
                (tall / (4.0 * t.contact.sqrt() + 1e-6)).min(1.0)
            } else {
                1.0
            };
            let over = round(t.overhang, 1);
            let score = 8.0 * over / area + weight * pulled * pulled + 0.8 * tippy + 0.5 * tall / across;
            let to = [-(t.lo[0] + t.hi[0]) / 2.0, -(t.lo[1] + t.hi[1]) / 2.0, -t.lo[2]];
            let row = |a: usize| [r[a][0], r[a][1], r[a][2], to[a]];
            Row {
                score: round(score, 4),
                transform: [row(0), row(1), row(2), [0.0, 0.0, 0.0, 1.0]],
                fits,
                overhang: over,
                contact: round(t.contact, 1),
                height: round(tall, 1),
                across: round(pulled, 3),
                as_is: i == 0,
            }
        })
        .collect();
    // the first of equals, and how it came is the very first
    let fitting = rows.iter().enumerate().filter(|(_, r)| r.fits);
    let best = fitting.min_by(|a, b| a.1.score.total_cmp(&b.1.score)).map(|(i, _)| i);
    match best {
        Some(best) => Ok(Choice {
            best,
            rows,
            pull,
            source,
        }),
        None => no("the part is too big for this printer in every direction tried"),
    }
}
