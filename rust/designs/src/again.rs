//! A model whose surface is broken, rebuilt from the room it takes up. Twin of `remesh` in tools/shapes.py.

use studio3d_ready::solid::Solid;
use studio3d_tools::M;

/// Cells along the longest side.
const CELLS: f64 = 170.0;

struct Grid {
    low: [f64; 3],
    cell: f64,
    n: [usize; 3],
    full: Vec<bool>,
}

impl Grid {
    fn at(&self, [x, y, z]: [usize; 3]) -> usize {
        (x * self.n[1] + y) * self.n[2] + z
    }

    fn is_full(&self, p: [i64; 3]) -> f64 {
        let inside = (0..3).all(|i| p[i] >= 0 && p[i] < self.n[i] as i64);
        f64::from(u8::from(inside && self.full[self.at(p.map(|i| i as usize))]))
    }

    /// From 0 in an empty cell to 1 in a full one, and evenly in between.
    fn depth(&self, p: [f64; 3]) -> f64 {
        let q: [f64; 3] = [0, 1, 2].map(|i| (p[i] - self.low[i]) / self.cell);
        let (base, part) = (q.map(|v| v.floor() as i64), q.map(|v| v - v.floor()));
        (0..8)
            .map(|k| {
                let up = [k & 1, k >> 1 & 1, k >> 2 & 1];
                let share: f64 = (0..3)
                    .map(|i| if up[i] == 1 { part[i] } else { 1.0 - part[i] })
                    .product();
                share * self.is_full([0, 1, 2].map(|i| base[i] + up[i]))
            })
            .sum()
    }
}

pub fn remade(s: &Solid) -> Result<M, String> {
    let (low, high) = s.size();
    let long = (0..3).map(|i| high[i] - low[i]).fold(0.0, f64::max);
    if !(long > 0.0 && long.is_finite()) {
        return Err("the surface is not closed".into());
    }
    let cell = long / CELLS;
    // one empty cell all around
    let n = [0, 1, 2].map(|i| ((high[i] - low[i]) / cell).round() as usize + 3);
    let mut g = Grid {
        low: low.map(|v| v - cell),
        cell,
        n,
        full: vec![false; n.iter().product()],
    };
    for f in &s.faces {
        skin(&mut g, s.corners(f).map(|p| *p));
    }
    fill(&mut g);
    let far = [0, 1, 2].map(|i| g.low[i] + (g.n[i] - 1) as f64 * cell);
    let out = M::where_above(|x, y, z| g.depth([x, y, z]), (g.low, far), cell * 1.3, 0.5);
    if out.triangles() == 0 {
        return Err("the surface is not closed".into());
    }
    Ok(out)
}

/// Marks the cells that a triangle passes through, by dots less than half a cell apart.
fn skin(g: &mut Grid, [a, b, c]: [[f64; 3]; 3]) {
    let far = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt();
    let steps = (far(a, b).max(far(b, c)).max(far(c, a)) / g.cell * 2.0).ceil().max(1.0) as usize;
    for i in 0..=steps {
        for j in 0..=steps - i {
            let (u, v) = (i as f64 / steps as f64, j as f64 / steps as f64);
            let p = [0, 1, 2].map(|k| {
                let x = a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v;
                (((x - g.low[k]) / g.cell).round() as usize).min(g.n[k] - 1)
            });
            let at = g.at(p);
            g.full[at] = true;
        }
    }
}

/// Everything that can't be reached from outside is inside.
fn fill(g: &mut Grid) {
    let mut outside = vec![false; g.full.len()];
    let mut todo = vec![[0usize; 3]];
    outside[0] = true;
    while let Some(p) = todo.pop() {
        for k in 0..3 {
            for up in [false, true] {
                let mut q = p;
                q[k] = if up { p[k] + 1 } else { p[k].wrapping_sub(1) };
                if q[k] >= g.n[k] {
                    continue;
                }
                let at = g.at(q);
                if !g.full[at] && !outside[at] {
                    outside[at] = true;
                    todo.push(q);
                }
            }
        }
    }
    g.full = outside.into_iter().map(|o| !o).collect();
}
