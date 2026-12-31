//! A shaded picture of a shape, with no graphics card.

use crate::raster::Canvas;
use studio3d_ready::{
    hull::{cross, dot, face},
    solid::Solid,
};

const BLUE: [f64; 3] = [120.0, 170.0, 235.0];

/// `px` by `px`, three bytes each. `turn` and `lift` say, in degrees, where one looks from.
pub fn picture(s: &Solid, turn: f64, lift: f64, px: usize) -> Vec<u8> {
    let (a, e) = (turn.to_radians(), lift.to_radians());
    let toward = [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()];
    let right = [-a.sin(), a.cos(), 0.0];
    let up = cross(&toward, &right);
    let seen: Vec<[f64; 3]> = s
        .points
        .iter()
        .map(|p| [dot(p, &right), dot(p, &up), dot(p, &toward)])
        .collect();
    let side = |k: usize| {
        let used = s.faces.iter().flatten().map(|i| seen[*i as usize][k]);
        used.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)))
    };
    let (x, y) = (side(0), side(1));
    let span = (x.1 - x.0).max(y.1 - y.0).max(1e-6);
    // drawn twice as big, then made smaller, for smooth edges
    let big = 2 * px;
    let k = 0.86 * big as f64 / span;
    let middle = big as f64 / 2.0 - 0.5;
    let place = |p: &[f64; 3]| {
        [
            (p[0] - (x.0 + x.1) / 2.0) * k + middle,
            (p[1] - (y.0 + y.1) / 2.0) * k + middle,
            p[2],
        ]
    };
    let light = [0, 1, 2].map(|i| right[i] * -0.35 + up[i] * 0.55 + toward[i] * 0.76);
    let long = dot(&light, &light).sqrt();
    let mut c = Canvas::new(big, big, 255);
    for f in &s.faces {
        let bright = (dot(&face(s.corners(f)).0, &light) / long).clamp(0.0, 1.0);
        c.triangle(f.map(|i| place(&seen[i as usize])), 0.3 + 0.7 * bright, BLUE);
    }
    let at = |x: usize, y: usize, k: usize| u16::from(c.rgb[(y * big + x) * 3 + k]);
    let mut out = Vec::with_capacity(px * px * 3);
    for y in (0..big).step_by(2) {
        for x in (0..big).step_by(2) {
            for k in 0..3 {
                let four = at(x, y, k) + at(x + 1, y, k) + at(x, y + 1, k) + at(x + 1, y + 1, k);
                out.push(((four + 2) / 4) as u8);
            }
        }
    }
    out
}
