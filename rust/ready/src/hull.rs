//! The skin that would be left if a shape were wrapped tightly, and the smallest box around it.

use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

pub type V = [f64; 3];

pub fn dot(a: &V, b: &V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: &V, b: &V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn less(a: &V, b: &V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A face's direction and area. One without an area has no direction.
pub fn face(p: [&V; 3]) -> (V, f64) {
    let n = cross(&less(p[1], p[0]), &less(p[2], p[0]));
    let long = dot(&n, &n).sqrt();
    if long > 0.0 {
        (n.map(|x| x / long), long / 2.0)
    } else {
        (n, 0.0)
    }
}

/// A skin with more faces than this is measured on a lighter one.
const MANY: usize = 4000;
/// the directions the lighter one reaches as far in
const REACH: usize = 2000;

pub struct Hull {
    pub points: Vec<V>,
    pub faces: Vec<[usize; 3]>,
    pub normals: Vec<V>,
    pub areas: Vec<f64>,
}

impl Hull {
    /// None for a flat or empty shape.
    pub fn of(points: &[V]) -> Option<Self> {
        let (points, faces) = crate::wrap::wrap(points)?;
        let (normals, areas) = faces.iter().map(|f| face(f.map(|i| &points[i]))).unzip();
        Some(Self {
            points,
            faces,
            normals,
            areas,
        })
    }

    /// The longest side of the smallest box around it, when it is much longer than the next one.
    pub fn long_way(&self, times: f64) -> Option<V> {
        let many = self.faces.len() > MANY;
        let light = if many { self.lighter() } else { None };
        let on = light.as_ref().unwrap_or(self);
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (n, f) in on.faces.iter().enumerate() {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                edges.entry((a.min(b), a.max(b))).or_default().push(n);
            }
        }
        let mut edges: Vec<_> = edges.into_iter().filter(|(_, f)| f.len() == 2).collect();
        edges.sort_unstable();
        // a box is as good on one side as on the other, and nearly the same direction gives nearly the same box
        let mut seen = HashSet::new();
        let fine = if many { 50.0 } else { 1e6 };
        let mut ways: Vec<(&V, &f64)> = self
            .normals
            .iter()
            .zip(&self.areas)
            .filter(|(_, a)| **a > 0.0)
            .collect();
        if many {
            ways.sort_by(|a, b| b.1.total_cmp(a.1)); // a real flat stands for the small faces around it
        }
        let ways: Vec<V> = ways
            .into_iter()
            .map(|(n, _)| match n.iter().rev().find(|x| x.abs() > 1e-9) {
                Some(x) if *x < 0.0 => n.map(|x| -x),
                _ => *n,
            })
            .filter(|n| seen.insert(n.map(|x| (x * fine).round() as i64)))
            .collect();
        let boxes = ways.par_iter().enumerate().filter_map(|(i, up)| {
            let (volume, sides) = on.box_on(up, &edges)?;
            Some((volume, i, sides))
        });
        let (_, _, mut sides) = boxes.min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        sides.sort_by(|a, b| a.0.total_cmp(&b.0));
        (sides[2].0 >= times * sides[1].0).then_some(sides[2].1)
    }

    /// The skin of its outermost points only. It reaches as far in very many directions, and is nearly as big in all others.
    fn lighter(&self) -> Option<Self> {
        let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
        let far = (0..REACH).into_par_iter().filter_map(|i| {
            let z = 1.0 - (2 * i + 1) as f64 / REACH as f64;
            let (sin, cos) = (golden * i as f64).sin_cos();
            let wide = (1.0 - z * z).sqrt();
            let way = [wide * cos, wide * sin, z];
            let all = self.points.iter().map(|p| dot(p, &way)).enumerate();
            all.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
        });
        let mut far: Vec<usize> = far.collect();
        far.sort_unstable();
        far.dedup();
        Self::of(&far.iter().map(|i| self.points[*i]).collect::<Vec<_>>())
    }

    /// The smallest box with one side facing `up`: its volume, and the length and direction of each side.
    fn box_on(&self, up: &V, edges: &[((usize, usize), Vec<usize>)]) -> Option<(f64, [(f64, V); 3])> {
        let sees: Vec<bool> = self.normals.iter().map(|n| dot(n, up) > -1e-10).collect();
        let outline: Vec<(usize, usize)> = edges
            .iter()
            .filter(|(_, f)| sees[f[0]] != sees[f[1]])
            .map(|(e, _)| *e)
            .collect();
        let mut rim: Vec<usize> = outline.iter().flat_map(|e| [e.0, e.1]).collect();
        rim.sort_unstable();
        rim.dedup();
        let wide = |way: &V, of: &mut dyn Iterator<Item = &V>| {
            let (lo, hi) = of.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                let d = dot(way, p);
                (lo.min(d), hi.max(d))
            });
            hi - lo
        };
        let mut best: Option<(f64, f64, f64, V)> = None;
        for (a, b) in outline {
            let along = less(&self.points[b], &self.points[a]);
            let rise = dot(&along, up);
            let flat: V = [0, 1, 2].map(|i| along[i] - rise * up[i]);
            let long = dot(&flat, &flat).sqrt();
            if long < 1e-10 {
                continue;
            }
            let x = flat.map(|v| v / long);
            let y = cross(up, &x);
            let w = wide(&x, &mut rim.iter().map(|i| &self.points[*i]));
            let d = wide(&y, &mut rim.iter().map(|i| &self.points[*i]));
            if best.is_none_or(|(area, ..)| w * d < area) {
                best = Some((w * d, w, d, x));
            }
        }
        let (area, w, d, x) = best?;
        let tall = wide(up, &mut self.points.iter());
        Some((area * tall, [(w, x), (d, cross(up, &x)), (tall, *up)]))
    }
}
