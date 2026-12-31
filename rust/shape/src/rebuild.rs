//! Remakes a broken surface as one closed solid; detail finer than a cell is lost.
//!
//! Marks the cells the surface touches, fills what they enclose, then draws a smooth skin round the result.
//! AI-made meshes often have holes and overlapping skins no repair can fix.

use crate::{Said, extents, kernel::Body, longest, near};
use rayon::prelude::*;
use studio3d_ready::{
    hull::{dot, face, less},
    solid::Solid,
};

/// Empty cells around the shape.
const PAD: usize = 4;
/// Length of an edge of the new skin, in cells.
const EDGE: f64 = 1.3;
/// How far the smoothing reaches: `exp(-x² / 2·0.8²)`.
const SOFT: f64 = 0.8;

/// The finest grid that keeps the whole shape: a gap wider than a few cells lets the inside leak out.
pub fn rebuild(s: &Solid) -> Said<Solid> {
    let long = longest(s);
    let area: f64 = s.faces.iter().map(|f| face(s.corners(f)).1).sum();
    if long > 0.0 && long.is_finite() {
        for cells in [160, 96, 56, 32] {
            let cell = long / f64::from(cells);
            if let Some(out) = remake(s, cells)
                && near(extents(&out), extents(s), 0.08, 3.0 * cell)
                // with less in it than a wall a quarter of a cell thick, the inside did leak out and only crumbs of the skin are left
                && out.volume() > 0.25 * area * cell
            {
                return Ok(out);
            }
        }
    }
    Err("that shape has gaps too big to close; it can't be made solid".into())
}

struct Grid {
    n: [usize; 3],
}

impl Grid {
    fn len(&self) -> usize {
        self.n.iter().product()
    }

    fn steps(&self) -> [usize; 3] {
        [self.n[1] * self.n[2], self.n[2], 1]
    }

    fn at(&self, i: usize) -> [usize; 3] {
        [i / (self.n[1] * self.n[2]), i / self.n[2] % self.n[1], i % self.n[2]]
    }

    /// The cells that share a side with this one.
    fn beside(&self, i: usize) -> impl Iterator<Item = Option<usize>> {
        let (at, n, step) = (self.at(i), self.n, self.steps());
        (0..3).flat_map(move |a| {
            [
                (at[a] > 0).then(|| i - step[a]),
                (at[a] + 1 < n[a]).then(|| i + step[a]),
            ]
        })
    }

    /// One cell more all round.
    fn grow(&self, on: &[bool]) -> Vec<bool> {
        let any = |i: usize| on[i] || self.beside(i).flatten().any(|j| on[j]);
        (0..on.len()).into_par_iter().map(any).collect()
    }

    /// One cell less all round. Outside the grid there is nothing.
    fn shrink(&self, on: &[bool]) -> Vec<bool> {
        let all = |i: usize| on[i] && self.beside(i).all(|j| j.is_some_and(|j| on[j]));
        (0..on.len()).into_par_iter().map(all).collect()
    }

    /// Every cell that can be reached from `first` through cells that are `like`.
    fn flood(&self, on: &[bool], like: bool, first: usize, seen: &mut [bool]) -> Vec<usize> {
        let mut found = vec![first];
        seen[first] = true;
        let mut next = 0;
        while next < found.len() {
            for j in self.beside(found[next]).flatten() {
                if on[j] == like && !seen[j] {
                    seen[j] = true;
                    found.push(j);
                }
            }
            next += 1;
        }
        found
    }

    fn smooth(&self, mut field: Vec<f32>) -> Vec<f32> {
        let reach = (4.0 * SOFT + 0.5) as i64;
        let weight: Vec<f64> = (-reach..=reach)
            .map(|x| (-0.5 * (x * x) as f64 / (SOFT * SOFT)).exp())
            .collect();
        let all: f64 = weight.iter().sum();
        for (step, n) in self.steps().into_iter().zip(self.n) {
            let one = |i: usize| {
                let at = (i / step % n) as i64;
                let sum = (-reach..=reach).zip(&weight).map(|(d, w)| {
                    let to = (at + d).clamp(0, n as i64 - 1);
                    w * f64::from(field[(i as i64 + (to - at) * step as i64) as usize])
                });
                (sum.sum::<f64>() / all) as f32
            };
            field = (0..field.len()).into_par_iter().map(one).collect();
        }
        field
    }
}

fn remake(s: &Solid, cells: i32) -> Option<Solid> {
    let size = extents(s);
    let pitch = longest(s) / f64::from(cells);
    let lo = s.size().0.map(|x| x - PAD as f64 * pitch);
    let grid = Grid {
        n: size.map(|e| (e / pitch).ceil() as usize + 2 * PAD + 1),
    };
    let mut skin = vec![false; grid.len()];
    let step = grid.steps();
    // points on every face, no further apart than half a cell
    for f in &s.faces {
        let p = s.corners(f);
        let (u, v) = (less(p[1], p[0]), less(p[2], p[0]));
        let w = less(p[2], p[1]);
        let long = [&u, &v, &w].map(|e| dot(e, e)).into_iter().fold(0.0, f64::max).sqrt();
        let n = (2.0 * long / pitch).ceil().max(1.0);
        for i in 0..=n as usize {
            for j in 0..=n as usize - i {
                let (a, b) = (i as f64 / n, j as f64 / n);
                let cell =
                    [0, 1, 2].map(|k| ((p[0][k] + u[k] * a + v[k] * b - lo[k]) / pitch).round_ties_even() as usize);
                skin[cell[0] * step[0] + cell[1] * step[1] + cell[2]] = true;
            }
        }
    }
    let skin = grid.shrink(&grid.shrink(&grid.grow(&grid.grow(&skin))));
    let mut air = vec![false; skin.len()];
    grid.flood(&skin, false, 0, &mut air);
    let mut solid: Vec<bool> = air.iter().map(|a| !a).collect();
    // drop floating crumbs
    let mut seen = vec![false; solid.len()];
    let mut lumps = vec![];
    for i in 0..solid.len() {
        if solid[i] && !seen[i] {
            lumps.push(grid.flood(&solid, true, i, &mut seen));
        }
    }
    let most = lumps.iter().map(Vec::len).max()?;
    for lump in lumps.iter().filter(|l| (l.len() as f64) < 0.02 * most as f64) {
        lump.iter().for_each(|i| solid[*i] = false);
    }
    let inner = grid.shrink(&solid); // the skin's cells sit half outside the surface
    let field = solid
        .iter()
        .zip(&inner)
        .map(|(a, b)| (f32::from(u8::from(*a)) + f32::from(u8::from(*b))) / 2.0)
        .collect();
    let field = grid.smooth(field);
    let [nx, ny, nz] = grid.n;
    let depth = |x: f64, y: f64, z: f64| -> f64 {
        let (i, j, k) = (x as usize, y as usize, z as usize);
        if x < 0.0 || y < 0.0 || z < 0.0 || i + 1 >= nx || j + 1 >= ny || k + 1 >= nz {
            return -0.5;
        }
        let (u, v, w) = (x - i as f64, y - j as f64, z - k as f64);
        let o = i * step[0] + j * step[1] + k;
        let row = |o: usize| f64::from(field[o]) * (1.0 - w) + f64::from(field[o + 1]) * w;
        let side = |o: usize| row(o) * (1.0 - v) + row(o + step[1]) * v;
        side(o) * (1.0 - u) + side(o + step[0]) * u - 0.5
    };
    let mut out = Body::skin(depth, grid.n.map(|n| (n - 1) as f64), EDGE).solid();
    for p in &mut out.points {
        *p = [0, 1, 2].map(|a| p[a] * pitch + lo[a]);
    }
    (!out.faces.is_empty()).then_some(out)
}
