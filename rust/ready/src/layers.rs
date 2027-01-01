//! Layer heights that follow the shape: thin where it is round and nearly flat, thick where it goes straight up.

use crate::{plate::Plate, solid::Solid};

/// Heights from here to there, in mm: the height off the plate, and how thick the layer is there.
pub type Heights = Vec<[f64; 2]>;

pub const HOW: [&str; 3] = ["smooth", "quick", "both"];
/// How far a layer's step may stand out from a slope, in mm.
const STEP: f64 = 0.05;
/// How fine the heights are worked out.
const FINE: f64 = 0.04;
/// How much thicker layers may get over one mm.
const CLIMB: f64 = 0.06;

/// `usual` is the layer height chosen, `ends` the thinnest and thickest the printer can do.
pub fn follow(parts: &[Solid], how: &str, usual: f64, first: f64, ends: [f64; 2]) -> Heights {
    let high = parts.iter().flat_map(|s| &s.points).fold(0.0, |h: f64, p| h.max(p[2]));
    let (lo, hi) = match how {
        "smooth" => (ends[0], usual),
        "quick" => (usual, ends[1]),
        _ => (ends[0], ends[1]),
    };
    let (lo, hi) = (lo.min(usual), hi.max(usual));
    let n = (high / FINE).ceil() as usize + 1;
    let mut all = vec![hi; n];
    for s in parts {
        for f in &s.faces {
            let [a, b, c] = f.map(|i| s.points[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let x = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let long = x.iter().map(|k| k * k).sum::<f64>().sqrt();
            let (from, to) = (a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]));
            // a flat top or bottom has no steps
            if long < 1e-9 || to - from < 1e-3 {
                continue;
            }
            let want = (STEP * long / x[2].abs().max(1e-9)).clamp(lo, hi);
            let at = |z: f64| ((z / FINE).max(0.0) as usize).min(n - 1);
            for h in &mut all[at(from)..=at(to)] {
                *h = h.min(want);
            }
        }
    }
    // no jumps: a layer is at most a little thicker than the one beside it
    let most = CLIMB * FINE;
    for i in 1..n {
        all[i] = all[i].min(all[i - 1] + most);
    }
    for i in (1..n).rev() {
        all[i - 1] = all[i - 1].min(all[i] + most);
    }
    let first = first.min(high);
    let mut out = vec![[0.0, first], [first, first]];
    let of = |i: usize| [(i as f64 * FINE).min(high), all[i]];
    let mut i = (first / FINE).ceil() as usize;
    while i < n {
        // as far as one straight line holds
        let (a, mut j) = (of(i), i + 1);
        while j + 1 < n {
            let b = of(j + 1);
            let on = |k: usize| {
                let p = of(k);
                (a[1] + (b[1] - a[1]) * (p[0] - a[0]) / (b[0] - a[0]) - p[1]).abs() < 0.002
            };
            if !(i + 1..=j).all(on) {
                break;
            }
            j += 1;
        }
        out.push(a);
        i = j;
    }
    out.push([high, all[n - 1]]);
    out.dedup_by(|b, a| b[0] - a[0] < 1e-6 && b[1] == a[1]);
    out
}

/// The same heights for a lower thing on the plate, which the tower between colors asks for.
pub fn up_to(all: &Heights, high: f64) -> Heights {
    let mut out: Heights = all.iter().copied().take_while(|p| p[0] < high - 1e-6).collect();
    if let (Some(a), Some(b)) = (out.last().copied(), all.get(out.len())) {
        out.push([high, a[1] + (b[1] - a[1]) * (high - a[0]) / (b[0] - a[0]).max(1e-9)]);
    }
    out
}

/// As Bambu Studio and OrcaSlicer read it.
pub fn file(plate: &Plate) -> Option<String> {
    let mut out = String::new();
    for (i, all) in plate.heights.iter().enumerate().filter(|(_, h)| !h.is_empty()) {
        let all: Vec<String> = all.iter().map(|[z, h]| format!("{z:.6};{h:.6}")).collect();
        out += &format!("object_id={}|{}\n", i + 1, all.join(";"));
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A post 10 mm high with a slope on top, or only the post.
    fn post(slope: bool) -> Solid {
        let mut s = Solid {
            points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 10.0]],
            faces: vec![[0, 1, 3], [0, 3, 2]],
        };
        if slope {
            s.points.extend([[0.0, 20.0, 12.0], [10.0, 20.0, 12.0]]);
            s.faces.extend([[2, 3, 5], [2, 5, 4]]);
        }
        s
    }

    fn at(all: &Heights, z: f64) -> f64 {
        let i = all.iter().position(|p| p[0] >= z).unwrap();
        let ([a, x], [b, y]) = (all[i - 1], all[i]);
        x + (y - x) * (z - a) / (b - a)
    }

    #[test]
    fn thin_on_slopes_and_thick_on_walls() {
        let ends = [0.08, 0.28];
        let go = |slope, how| follow(&[post(slope)], how, 0.2, 0.2, ends);
        for how in HOW {
            let all = go(true, how);
            assert_eq!((all[0], all[1]), ([0.0, 0.2], [0.2, 0.2]), "{how}");
            assert!(
                (all.last().unwrap()[0] - 12.0).abs() < 1e-9 && all.len() < 30,
                "{all:?}"
            );
            assert!(all.windows(2).all(|w| w[0][0] <= w[1][0]), "{all:?}");
        }
        assert!((at(&go(true, "smooth"), 11.0) - 0.08).abs() < 0.003);
        assert!((at(&go(true, "smooth"), 5.0) - 0.2).abs() < 0.003);
        assert!((at(&go(true, "quick"), 11.0) - 0.2).abs() < 0.003);
        assert!((at(&go(true, "both"), 5.0) - 0.28).abs() < 0.003);
        assert!((at(&go(false, "quick"), 9.9) - 0.28).abs() < 0.003);
        let low = up_to(&go(true, "both"), 6.0);
        assert_eq!(low.last().unwrap()[0], 6.0);
    }
}
