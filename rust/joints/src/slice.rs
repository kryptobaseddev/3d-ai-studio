//! Cuts through a shape: its outline in any plane.

use crate::flat::{Loop, P};
use std::collections::HashMap;
use studio3d_ready::{
    hull::{V, cross, dot},
    solid::Solid,
};

#[derive(Clone, Copy)]
pub struct Plane {
    pub at: V,
    /// its two ways, and the way out of it
    pub x: V,
    pub y: V,
    pub z: V,
}

pub fn unit(v: V) -> Option<V> {
    let n = dot(&v, &v).sqrt();
    (n > 1e-9 && n.is_finite()).then(|| v.map(|x| x / n))
}

pub fn plus(a: &V, b: &V, k: f64) -> V {
    [0, 1, 2].map(|i| a[i] + k * b[i])
}

impl Plane {
    pub fn new(at: V, out: V) -> Option<Self> {
        let z = unit(out)?;
        let side = if z[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let x = unit(plus(&side, &z, -dot(&side, &z)))?;
        Some(Self {
            at,
            x,
            y: cross(&z, &x),
            z,
        })
    }

    pub fn moved(&self, k: f64) -> Self {
        Self {
            at: plus(&self.at, &self.z, k),
            ..*self
        }
    }

    pub fn flat(&self, p: &V) -> P {
        let d = plus(p, &self.at, -1.0);
        [dot(&d, &self.x), dot(&d, &self.y)]
    }

    /// A direction in it, and how much of it there is.
    pub fn way(&self, v: &V) -> P {
        [dot(v, &self.x), dot(v, &self.y)]
    }

    pub fn back(&self, p: P) -> V {
        plus(&plus(&self.at, &self.x, p[0]), &self.y, p[1])
    }

    pub fn cut(&self, s: &Solid) -> Vec<Loop> {
        // never exactly through a corner
        let high: Vec<f64> = s
            .points
            .iter()
            .map(|p| dot(&plus(p, &self.at, -1.0), &self.z))
            .map(|h| if h.abs() < 1e-7 { 1e-7 } else { h })
            .collect();
        let mut next: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
        for f in &s.faces {
            let up = f.map(|i| high[i as usize] > 0.0);
            if up[0] == up[1] && up[1] == up[2] {
                continue;
            }
            let mut ends = [None; 2];
            for k in 0..3 {
                let (a, b) = (k, (k + 1) % 3);
                if up[a] != up[b] {
                    // it comes in where it goes down, and leaves where it goes up, so the plastic is always on the same side
                    ends[usize::from(!up[a])] = Some((f[a].min(f[b]), f[a].max(f[b])));
                }
            }
            if let [Some(a), Some(b)] = ends {
                next.insert(a, b);
            }
        }
        let place = |(a, b): (i64, i64)| {
            let (ha, hb) = (high[a as usize], high[b as usize]);
            let k = ha / (ha - hb);
            let (p, q) = (&s.points[a as usize], &s.points[b as usize]);
            self.flat(&[0, 1, 2].map(|i| p[i] + k * (q[i] - p[i])))
        };
        let mut starts: Vec<_> = next.keys().copied().collect();
        starts.sort_unstable();
        let mut out = vec![];
        for s in starts {
            let (mut l, mut on) = (vec![], s);
            while let Some(to) = next.remove(&on) {
                l.push(place(on));
                on = to;
            }
            if l.len() > 2 {
                out.push(l);
            }
        }
        out
    }
}

/// How far from `from` along `way` the outline is crossed, each time, nearest first.
pub fn crossings(loops: &[Loop], from: P, way: P) -> Vec<f64> {
    let mut out = vec![];
    for l in loops {
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            let (pa, pb) = ([a[0] - from[0], a[1] - from[1]], [b[0] - from[0], b[1] - from[1]]);
            let side = |p: &P| way[0] * p[1] - way[1] * p[0];
            let (sa, sb) = (side(&pa), side(&pb));
            if (sa > 0.0) != (sb > 0.0) {
                let k = sa / (sa - sb);
                let p = [0, 1].map(|i| pa[i] + k * (pb[i] - pa[i]));
                let far = p[0] * way[0] + p[1] * way[1];
                if far > 0.0 {
                    out.push(far);
                }
            }
        }
    }
    out.sort_unstable_by(f64::total_cmp);
    out
}
