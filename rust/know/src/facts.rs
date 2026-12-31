//! The things about a model's shape that decide its settings. Measured on the part as it lies on the plate, without supports.

use serde_json::{Value, json};
use std::{collections::BTreeMap, f32::consts::PI, fs, thread};
use studio3d_spools::{Fail, Res, no, py::round};

/// Two lines of a 0.4 mm nozzle, and a line and a half. The usual walls squeeze two lines into what lies between, and leave out
/// much of what is narrower still (sliced letters of 4 to 12 mm).
const WIDTHS: [f32; 2] = [0.84, 0.63];
/// A thin spot smaller than this, in mm2, is a tip and no detail.
const TIP: f32 = 3.0;
/// The most cells along the plate, and the finest cell in mm.
const MOST: f32 = 2000.0;
const FINEST: f32 = 0.08;

type P = [f32; 3];

struct Tri {
    at: [P; 3],
    /// the unit normal, and the area
    n: P,
    area: f32,
}

pub fn of_file(path: &Value) -> Res {
    let path = path.as_str().unwrap_or_default();
    let raw = fs::read(path).map_err(|e| Fail::NoFile(format!("{path}: {e}")))?;
    of(&triangles(&raw)?)
}

/// A binary STL, the kind this app writes.
fn triangles(raw: &[u8]) -> Res<Vec<Tri>> {
    let count = raw
        .get(80..84)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_le_bytes) as usize;
    if count == 0 || raw.len() != 84 + count * 50 {
        return no("that is not a binary STL");
    }
    let mut all = Vec::with_capacity(count);
    for t in raw[84..].as_chunks::<50>().0 {
        let f = |i: usize| f32::from_le_bytes([t[i], t[i + 1], t[i + 2], t[i + 3]]);
        let at: [P; 3] = [0, 1, 2].map(|k| [0, 1, 2].map(|i| f(12 + k * 12 + i * 4)));
        if at.iter().flatten().any(|x| !x.is_finite()) {
            return no("the model has broken points");
        }
        let [u, v] = [1, 2].map(|k| [0, 1, 2].map(|i| at[k][i] - at[0][i]));
        let c = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = c.iter().map(|x| x * x).sum::<f32>().sqrt();
        if len > 0.0 {
            all.push(Tri {
                at,
                n: c.map(|x| x / len),
                area: len / 2.0,
            });
        }
    }
    if all.is_empty() {
        no("the model is empty")
    } else {
        Ok(all)
    }
}

fn of(tris: &[Tri]) -> Res {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in tris.iter().flat_map(|t| &t.at) {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    let size = [0, 1, 2].map(|i| hi[i] - lo[i]);
    let (mut contact, mut over) = (0f32, 0f32);
    // the flat faces that look down and up, by height in steps of 0.05 mm
    let (mut down, mut up) = (BTreeMap::<i64, f32>::new(), BTreeMap::<i64, f32>::new());
    for t in tris {
        let z = t.at.iter().map(|p| p[2] - lo[2]).sum::<f32>() / 3.0;
        let step = (z / 0.05).round() as i64;
        if t.n[2] < -0.996 && z < 0.05 {
            contact += t.area;
        } else if t.n[2] < -0.866 {
            // flatter than 30 degrees, where Bambu's supports start
            over += t.area;
            if t.n[2] < -0.996 {
                *down.entry(step).or_default() += t.area;
            }
        } else if t.n[2] > 0.996 {
            *up.entry(step).or_default() += t.area;
        }
    }
    let largest = |m: &BTreeMap<i64, f32>| m.values().copied().fold(0f32, f32::max);
    let ceiling = largest(&down);
    let foot = 2.0 * (contact.max(0.01) / PI).sqrt();
    let r = |v: f32, places: usize| round(f64::from(v), places);
    let [thin, hair] = thin(tris, lo, hi, &up);
    Ok(json!({
        "length_mm": r(size[0].max(size[1]), 1), "height_mm": r(size[2], 1), "thick_mm": r(size[0].min(size[1]).min(size[2]), 1),
        "contact_mm2": r(contact, 1), "tall": r(size[2] / foot, 2),
        "overhang_mm2": r(over, 1), "ceiling_mm2": r(ceiling, 1), "ceiling_share": r(if over > 0.0 { ceiling / over } else { 0.0 }, 2),
        "top_mm2": r(largest(&up), 1), "thin_share": r(thin, 2), "hair_share": r(hair, 2),
    }))
}

/// How much of the layer with the thinnest features is narrower than each width, from 0 to 1. Looks at evenly spread layers, and at the one
/// under every flat top, because that is where letters are.
fn thin(tris: &[Tri], lo: P, hi: P, up: &BTreeMap<i64, f32>) -> [f32; 2] {
    let tall = hi[2] - lo[2];
    let most = |a: [f32; 2], b: [f32; 2]| [a[0].max(b[0]), a[1].max(b[1])];
    let mut tops: Vec<_> = up.iter().filter(|t| *t.1 >= 1.0).collect();
    tops.sort_by(|a, b| b.1.total_cmp(a.1));
    let under = tops.iter().take(12).map(|t| *t.0 as f32 * 0.05 - 0.1013);
    let spread = (0..12).map(|i| tall * (i as f32 + 0.5) / 12.0 + 0.0013);
    let levels: Vec<f32> = spread
        .chain(under)
        .filter(|z| *z > 0.0 && *z < tall)
        .map(|z| z + lo[2])
        .collect();
    let cores = thread::available_parallelism().map_or(1, usize::from).min(8);
    thread::scope(|s| {
        let hands: Vec<_> = (0..cores)
            .map(|k| {
                let mine: Vec<f32> = levels.iter().copied().skip(k).step_by(cores).collect();
                s.spawn(move || mine.into_iter().map(|z| thin_at(tris, z)).fold([0.0; 2], most))
            })
            .collect();
        hands.into_iter().filter_map(|h| h.join().ok()).fold([0.0; 2], most)
    })
}

fn thin_at(tris: &[Tri], z: f32) -> [f32; 2] {
    // each cut: its two ends, and whether going right across it enters the part
    let mut cuts: Vec<([f32; 2], [f32; 2], i32)> = vec![];
    for t in tris {
        let mut ends = [[0f32; 2]; 2];
        let mut n = 0;
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (t.at[a], t.at[b]);
            if (a[2] < z) != (b[2] < z) && n < 2 {
                let k = (z - a[2]) / (b[2] - a[2]);
                ends[n] = [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k];
                n += 1;
            }
        }
        if n == 2 {
            cuts.push((ends[0], ends[1], if t.n[0] < 0.0 { 1 } else { -1 }));
        }
    }
    if cuts.is_empty() {
        return [0.0; 2];
    }
    let side = |i: usize, f: fn(f32, f32) -> f32, from: f32| cuts.iter().flat_map(|c| [c.0[i], c.1[i]]).fold(from, f);
    let (x0, y0) = (side(0, f32::min, f32::MAX), side(1, f32::min, f32::MAX));
    let (x1, y1) = (side(0, f32::max, f32::MIN), side(1, f32::max, f32::MIN));
    let cell = FINEST.max((x1 - x0).max(y1 - y0) / MOST);
    // an empty edge of one cell all round
    let (w, h) = (((x1 - x0) / cell) as usize + 3, ((y1 - y0) / cell) as usize + 3);
    let (x0, y0) = (x0 - cell, y0 - cell);
    let mut rows: Vec<Vec<(f32, i32)>> = vec![vec![]; h];
    for (a, b, turn) in &cuts {
        let (a, b) = if a[1] <= b[1] { (a, b) } else { (b, a) };
        let first = ((a[1] - y0) / cell - 0.5).ceil().max(0.0) as usize;
        for (j, row) in rows.iter_mut().enumerate().skip(first) {
            let y = y0 + (j as f32 + 0.5) * cell;
            if y >= b[1] {
                break;
            }
            row.push((a[0] + (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]), *turn));
        }
    }
    let mut full = vec![false; w * h];
    for (row, line) in rows.iter_mut().zip(full.chunks_exact_mut(w)) {
        row.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut inside = 0;
        for pair in row.windows(2) {
            inside += pair[0].1;
            if inside > 0 {
                let to = |x: f32| (((x - x0) / cell - 0.5).ceil().max(0.0) as usize).min(w);
                let (from, to) = (to(pair[0].0), to(pair[1].0));
                if from < to {
                    line[from..to].fill(true);
                }
            }
        }
    }
    let area = |n: usize| n as f32 * cell * cell;
    let all = full.iter().filter(|x| **x).count();
    if area(all) < TIP {
        return [0.0; 2];
    }
    let edge = near(&full, w, false);
    WIDTHS.map(|wide| {
        // what a disk this wide can reach is wide enough
        let r = wide / 2.0 / cell;
        let deep: Vec<bool> = edge.iter().map(|d| *d > r * r).collect();
        let reach = (r + 1.0) * (r + 1.0);
        let thin = full
            .iter()
            .zip(near(&deep, w, true))
            .filter(|(f, d)| **f && *d > reach)
            .count();
        if area(thin) < TIP {
            0.0
        } else {
            thin as f32 / all as f32
        }
    })
}

/// For every cell, how far the nearest cell with this value is, squared, in cells. Exact (Felzenszwalb and Huttenlocher, 2012).
fn near(cells: &[bool], w: usize, what: bool) -> Vec<f32> {
    let far = 1e12f32;
    let h = cells.len() / w;
    let mut d: Vec<f32> = cells.iter().map(|c| if *c == what { 0.0 } else { far }).collect();
    let mut work = Pass::new(w.max(h));
    for row in d.chunks_exact_mut(w) {
        work.line.clear();
        work.line.extend_from_slice(row);
        work.run(|i, v| row[i] = v);
    }
    for x in 0..w {
        work.line.clear();
        work.line.extend((0..h).map(|y| d[y * w + x]));
        work.run(|y, v| d[y * w + x] = v);
    }
    d
}

struct Pass {
    line: Vec<f32>,
    low: Vec<usize>,
    from: Vec<f32>,
}

impl Pass {
    fn new(n: usize) -> Self {
        Self {
            line: Vec::with_capacity(n),
            low: vec![0; n],
            from: vec![0.0; n + 1],
        }
    }

    fn run(&mut self, mut put: impl FnMut(usize, f32)) {
        let Self { line: f, low, from } = self;
        let mut k = 0;
        low[0] = 0;
        (from[0], from[1]) = (f32::NEG_INFINITY, f32::INFINITY);
        for q in 1..f.len() {
            loop {
                let p = low[k];
                let s = ((f[q] - f[p]) + (q * q - p * p) as f32) / (2 * (q - p)) as f32;
                if s <= from[k] && k > 0 {
                    k -= 1;
                    continue;
                }
                k += 1;
                low[k] = q;
                from[k] = s;
                from[k + 1] = f32::INFINITY;
                break;
            }
        }
        k = 0;
        for q in 0..f.len() {
            while from[k + 1] < q as f32 {
                k += 1;
            }
            let away = q.abs_diff(low[k]) as f32;
            put(q, away * away + f[low[k]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from corner to corner, as 12 triangles.
    fn block(a: P, b: P) -> Vec<Tri> {
        let c = |i: usize| {
            [
                if i & 1 > 0 { b[0] } else { a[0] },
                if i & 2 > 0 { b[1] } else { a[1] },
                if i & 4 > 0 { b[2] } else { a[2] },
            ]
        };
        let faces = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let mut raw = vec![0u8; 80];
        raw.extend(12u32.to_le_bytes());
        for f in faces {
            for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
                raw.extend([0; 12]);
                t.iter().flat_map(|i| c(*i)).for_each(|x| raw.extend(x.to_le_bytes()));
                raw.extend([0; 2]);
            }
        }
        triangles(&raw).expect("a box")
    }

    #[test]
    fn a_table_has_a_flat_ceiling_and_a_small_foot() {
        let mut t = block([-5.0, -5.0, 0.0], [5.0, 5.0, 30.0]);
        t.extend(block([-20.0, -20.0, 30.0], [20.0, 20.0, 34.0]));
        let f = of(&t).expect("facts");
        assert_eq!(
            (f["contact_mm2"].as_f64(), f["height_mm"].as_f64()),
            (Some(100.0), Some(34.0))
        );
        assert_eq!(
            (f["ceiling_mm2"].as_f64(), f["ceiling_share"].as_f64()),
            (Some(1600.0), Some(1.0))
        );
        assert_eq!(
            (f["top_mm2"].as_f64(), f["thin_share"].as_f64()),
            (Some(1600.0), Some(0.0))
        );
    }

    #[test]
    fn thin_ribs_are_seen_and_thick_ones_are_not() {
        for (wide, thin) in [(0.6, true), (1.2, false)] {
            let mut t = block([0.0, 0.0, 0.0], [40.0, 20.0, 2.0]);
            (0..8).for_each(|i| {
                t.extend(block(
                    [i as f32 * 4.0 + 2.0, 3.0, 1.9],
                    [i as f32 * 4.0 + 2.0 + wide, 17.0, 3.0],
                ))
            });
            let share = of(&t).expect("facts")["thin_share"].as_f64().expect("a number");
            assert_eq!(share > 0.9, thin, "{wide} mm gave {share}");
        }
    }

    #[test]
    fn other_files_are_refused() {
        assert!(triangles(b"solid words").is_err());
        assert!(triangles(&[0; 200]).is_err());
    }
}
