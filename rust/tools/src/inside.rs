//! The room inside a model, a wall's thickness from its surface.

use crate::{Said, kit::M};
use rayon::prelude::*;

/// How deep every point of a grid lies in the model, in mm; outside is below zero.
struct Depth {
    size: [usize; 3],
    low: [f64; 3],
    pitch: f64,
    v: Vec<f64>,
}

const FAR: f64 = 1e18;

/// The squared distance to the nearest zero, along one line of squared distances (Felzenszwalb and Huttenlocher).
fn nearest(line: &mut [f64], at: &mut Vec<usize>, from: &mut Vec<f64>) {
    let n = line.len();
    let old = line.to_vec();
    let meet = |a: usize, b: usize| {
        let (x, y) = (a as f64, b as f64);
        ((old[b] + y * y) - (old[a] + x * x)) / (2.0 * (y - x))
    };
    at.clear();
    from.clear();
    for i in (0..n).filter(|i| old[*i] < FAR) {
        while let (Some(last), Some(start)) = (at.last(), from.last()) {
            if meet(*last, i) <= *start {
                at.pop();
                from.pop();
            } else {
                break;
            }
        }
        from.push(at.last().map_or(f64::NEG_INFINITY, |a| meet(*a, i)));
        at.push(i);
    }
    let mut k = 0;
    for (i, v) in line.iter_mut().enumerate().filter(|_| !at.is_empty()) {
        while k + 1 < at.len() && from[k + 1] < i as f64 {
            k += 1;
        }
        *v = (i as f64 - at[k] as f64).powi(2) + old[at[k]];
    }
}

/// How far every point of the grid is from the nearest one that isn't `on`, in steps.
fn far(on: &[bool], [nx, ny, nz]: [usize; 3]) -> Vec<f64> {
    let mut v: Vec<f64> = on.iter().map(|on| if *on { FAR } else { 0.0 }).collect();
    v.par_chunks_mut(nz)
        .for_each_init(|| (vec![], vec![]), |(a, b), line| nearest(line, a, b));
    v.par_chunks_mut(ny * nz).for_each(|sheet| {
        let (mut a, mut b) = (vec![], vec![]);
        for z in 0..nz {
            let mut line: Vec<f64> = (0..ny).map(|y| sheet[y * nz + z]).collect();
            nearest(&mut line, &mut a, &mut b);
            line.iter().enumerate().for_each(|(y, d)| sheet[y * nz + z] = *d);
        }
    });
    let columns: Vec<Vec<f64>> = (0..ny * nz)
        .into_par_iter()
        .map(|i| {
            let mut line: Vec<f64> = (0..nx).map(|x| v[x * ny * nz + i]).collect();
            nearest(&mut line, &mut vec![], &mut vec![]);
            line
        })
        .collect();
    (0..nx * ny * nz)
        .into_par_iter()
        .map(|i| columns[i % (ny * nz)][i / (ny * nz)].sqrt())
        .collect()
}

impl Depth {
    fn of(s: &M, pitch: f64) -> Said<Self> {
        let b = s.bounds();
        let low = [0, 1, 2].map(|k| b[k] - 2.0 * pitch);
        let size = [0, 1, 2].map(|k| ((b[k + 3] - low[k]) / pitch).ceil() as usize + 3);
        let [nx, ny, nz] = size;
        if nx * ny * nz > 40_000_000 {
            return Err("that is too big at this detail; use a larger wall or a smaller size".into());
        }
        let layers: Vec<Vec<bool>> = (0..nz)
            .map(|z| {
                let mut on = vec![false; nx * ny];
                let lines = s.slice(low[2] + z as f64 * pitch).lines();
                let mut cross: Vec<Vec<f64>> = vec![vec![]; nx];
                for ring in &lines {
                    for (i, q) in ring.iter().enumerate() {
                        let p = ring[(i + 1) % ring.len()];
                        let [a, b] = [q, &p].map(|q| [(q[0] - low[0]) / pitch, (q[1] - low[1]) / pitch]);
                        let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
                        for (x, cross) in cross
                            .iter_mut()
                            .enumerate()
                            .take(b[0].ceil() as usize)
                            .skip(a[0].ceil() as usize)
                        {
                            cross.push(a[1] + (b[1] - a[1]) * (x as f64 - a[0]) / (b[0] - a[0]));
                        }
                    }
                }
                for (x, mut c) in cross.into_iter().enumerate() {
                    c.sort_by(f64::total_cmp);
                    for q in c.as_chunks::<2>().0 {
                        let (from, to) = (q[0].ceil().max(0.0) as usize, (q[1].floor() + 1.0).max(0.0) as usize);
                        on[x * ny..][from.min(ny)..to.min(ny).max(from.min(ny))].fill(true);
                    }
                }
                on
            })
            .collect();
        let on: Vec<bool> = (0..nx * ny * nz).map(|i| layers[i % nz][i / nz]).collect();
        let off: Vec<bool> = on.iter().map(|on| !on).collect();
        let (deep, out) = rayon::join(|| far(&on, size), || far(&off, size));
        let one = |i: usize| (deep[i] - out[i] + if on[i] { -0.5 } else { 0.5 }) * pitch;
        Ok(Self {
            size,
            low,
            pitch,
            v: (0..on.len()).map(one).collect(),
        })
    }

    /// Between the points of the grid.
    fn at(&self, p: [f64; 3]) -> f64 {
        let [_, ny, nz] = self.size;
        let q = [0, 1, 2].map(|k| {
            let x = ((p[k] - self.low[k]) / self.pitch).clamp(0.0, (self.size[k] - 1) as f64);
            let i = (x as usize).min(self.size[k] - 2);
            (i, x - i as f64)
        });
        let mut sum = 0.0;
        for corner in 0..8 {
            let up = [corner & 1, corner >> 1 & 1, corner >> 2];
            let k: f64 = (0..3).map(|k| if up[k] == 1 { q[k].1 } else { 1.0 - q[k].1 }).product();
            let i = [0, 1, 2].map(|k| q[k].0 + up[k]);
            sum += k * self.v[(i[0] * ny + i[1]) * nz + i[2]];
        }
        sum
    }
}

/// The space left inside a skin `wall` thick; empty if there is no room. `pitch` is how fine it looks.
pub fn shrink(s: &M, wall: f64, pitch: Option<f64>) -> Said<M> {
    let size = s.size();
    // finer than the wall, or it comes out with holes
    let fine = (size.iter().copied().fold(0.0, f64::max) / 150.0).min(wall / 1.5);
    let least = (size.iter().product::<f64>() / 12e6).cbrt().max(0.35);
    let pitch = pitch.unwrap_or_else(|| fine.max(least));
    let depth = Depth::of(s, pitch)?;
    if depth.v.iter().copied().fold(f64::NEG_INFINITY, f64::max) <= wall + pitch / 2.0 {
        return Ok(M::none());
    }
    let high = [0, 1, 2].map(|k| depth.low[k] + (depth.size[k] - 1) as f64 * pitch);
    // the finder looks at twice as many places as the grid has, so it can take longer steps
    let step = pitch * 1.3;
    Ok(M::where_above(
        |x, y, z| depth.at([x, y, z]),
        (depth.low, high),
        step,
        wall + pitch * 1e-3,
    ))
}
