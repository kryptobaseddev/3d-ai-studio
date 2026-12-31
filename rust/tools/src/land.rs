//! Landscape tiles.

use crate::{
    Build, P, Part, Said,
    areas::Grid,
    kit::*,
    sums::{Bell, Dice},
};
use std::f64::consts::PI;

const N: usize = 160;

/// Makes the few heights in `v` into `N`, smoothly (scipy's "zoom" with cubic splines).
fn smooth(v: &[f64]) -> Vec<f64> {
    let n = v.len();
    let pole = 3.0_f64.sqrt() - 2.0;
    let end = pole.powi(n as i32 - 1);
    let mut c: Vec<f64> = v.iter().map(|x| x * 6.0).collect();
    let mut first = c[0] + end * c[n - 1];
    let mut z = pole;
    for i in 1..n - 1 {
        first += z * (c[i] + end * c[n - 1 - i]);
        z *= pole;
    }
    c[0] = first / (1.0 - end * end);
    for i in 1..n {
        c[i] += pole * c[i - 1];
    }
    c[n - 1] = (pole * c[n - 2] + c[n - 1]) * pole / (pole * pole - 1.0);
    for i in (0..n - 1).rev() {
        c[i] = pole * (c[i + 1] - c[i]);
    }
    let last = (n - 1) as f64;
    let step = last / (N - 1) as f64;
    (0..N)
        .map(|i| {
            let x = i as f64 * step;
            if x > last {
                return 0.0; // a hair past the end counts as outside there, and so it does here
            }
            let (at, t) = (x.floor() as i64, x - x.floor());
            let u = 1.0 - t;
            let k = [
                u * u * u / 6.0,
                (t * t * (t - 2.0) * 3.0 + 4.0) / 6.0,
                (u * u * (u - 2.0) * 3.0 + 4.0) / 6.0,
                t * t * t / 6.0,
            ];
            let fold = |i: i64| {
                let i = i.abs();
                (if i >= n as i64 { 2 * (n as i64 - 1) - i } else { i }) as usize
            };
            (0..4).map(|j| k[j] * c[fold(at - 1 + j as i64)]).sum()
        })
        .collect()
}

/// Lowest 0 and highest 1.
fn full(z: &mut Grid<f64>, least: f64) {
    let (lo, hi) =
        z.v.iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    z.v.iter_mut().for_each(|v| *v = (*v - lo) / (hi - lo).max(least));
}

pub fn terrain(p: &P) -> Said<Build> {
    let (land, seed, square) = (p.s("land"), p.n("seed"), p.s("shape") == "square");
    let (size, base, tall) = (p.n("size"), p.n("base"), p.n("relief"));
    let (mut dice, bell) = (Dice::new(seed as u32), Bell::new());
    let mut z = Grid {
        wide: N,
        high: N,
        v: vec![0.0; N * N],
    };
    for (few, amp) in [(6, 1.0), (9, 0.5), (15, 0.26), (27, 0.12), (51, 0.05)] {
        let v: Vec<f64> = (0..few * few).map(|_| dice.bell(&bell)).collect();
        let down: Vec<Vec<f64>> = (0..few)
            .map(|x| smooth(&(0..few).map(|y| v[y * few + x]).collect::<Vec<_>>()))
            .collect();
        for (y, row) in z.v.chunks_mut(N).enumerate() {
            let line: Vec<f64> = down.iter().map(|c| c[y]).collect();
            row.iter_mut().zip(smooth(&line)).for_each(|(z, v)| *z += amp * v);
        }
    }
    full(&mut z, 0.0);
    let at = steps(-1.0, 1.0, N);
    for (i, z) in z.v.iter_mut().enumerate() {
        let (x, y) = (at[i % N], at[i / N]);
        *z = match land {
            "mountains" => (1.0 - (2.0 * *z - 1.0).abs()).powf(1.6) * 0.6 + *z * *z * 0.6,
            "canyon" => {
                let step = ((*z * 1.3).clamp(0.0, 1.0) * 5.0).round_ties_even() / 5.0 * 0.85 + *z * 0.15;
                if (y + 0.35 * (3.0 * x + seed).sin()).abs() < 0.16 {
                    step * 0.12
                } else {
                    step
                }
            }
            "dunes" => 0.35 * *z + 0.5 * (6.0 * (x + 0.4 * *z) + 2.0 * y).sin().abs().powf(1.5),
            "islands" => (*z * 1.8 - 0.75).clamp(0.0, 1.0),
            _ => *z,
        };
    }
    if land == "canyon" {
        z = z.soft(0.8);
    }
    full(&mut z, 1e-6);
    // every tile meets its neighbors at the same edge height
    let tile = shape(p.s("shape"), size, None, None)?;
    for (i, z) in z.v.iter_mut().enumerate() {
        let (x, y) = (at[i % N].abs(), at[i / N].abs());
        let r = if square {
            x.max(y)
        } else {
            (y / 0.866).max(x + y / 1.732)
        };
        let fade = ((1.0 - r) / 0.22).clamp(0.0, 1.0);
        *z = *z * fade * fade * (3.0 - 2.0 * fade);
    }
    if p.on("grid") {
        for spot in 0..9 {
            let (cx, cy) = (f64::from(spot / 3 - 1) * 0.5, f64::from(spot % 3 - 1) * 0.45);
            let inside = |i: usize| (at[i % N] - cx).hypot(at[i / N] - cy) < 0.15;
            let on: Vec<usize> = (0..N * N).filter(|i| inside(*i)).collect();
            let mean = on.iter().map(|i| z.v[*i]).sum::<f64>() / on.len() as f64;
            for i in on {
                for j in [i, i - 1, i + 1, i - N, i + N] {
                    z.v[j] = mean;
                }
            }
        }
    }
    let z = z.map(|v| base + 0.2 + v * tall);
    let ground = relief(z.rows(), size, size)? ^ tile.ext(999.0);
    let mut parts = vec![];
    if matches!(land, "islands" | "canyon") {
        let level = base + 0.2 + tall * if land == "islands" { 0.05 } else { 0.1 };
        let water = tile.ext_at(level - base + 1.0, base - 1.0) - ground.clone();
        parts.push(Part::new("water", water, p.s("ink_color"), "main"));
    }
    parts.insert(0, Part::new("land", ground, p.s("base_color"), "main"));
    if p.on("magnets") {
        if base < 7.0 {
            return Err("magnet holes need a base at least 7 mm thick".into());
        }
        let (k, far, first) = if square { (4, 1.0, 0.0) } else { (6, 0.866, PI / 6.0) };
        for i in 0..k {
            let turn = (first + PI * 2.0 / f64::from(k) * f64::from(i)).to_degrees();
            let hole = cyl(6.2, 5.0)
                .turn(0.0, 90.0, 0.0)
                .at(size / 2.0 * far - 2.2, 0.0, 3.6)
                .turn(0.0, 0.0, turn);
            for q in &mut parts {
                q.solid = q.solid.clone() - hole.clone();
            }
        }
    }
    Ok(Build::of(parts))
}
