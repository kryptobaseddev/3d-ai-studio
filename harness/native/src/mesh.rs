//! Sums over a whole mesh: how good each print direction is, broken edges, and 3MF text.

use rayon::prelude::*;
use std::fmt::Write;

/// Faces this close to the lowest point rest on the plate, so they are not overhangs.
const ON_PLATE: f64 = 0.6;

pub struct Turned {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub overhang: f64,
    pub contact: f64,
}

/// The same sums as `_overhang_analysis` and the loop in `choose` (easy/strength.py), for one rotation.
pub fn turned(
    verts: &[[f64; 3]],
    faces: &[[i64; 3]],
    normals: &[[f64; 3]],
    areas: &[f64],
    r: &[[f64; 3]; 3],
    limit_deg: f64,
) -> Turned {
    let row = |p: &[f64; 3], a: usize| r[a][0] * p[0] + r[a][1] * p[1] + r[a][2] * p[2];
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in faces.iter().flatten().map(|&i| &verts[i as usize]) {
        for a in 0..3 {
            let v = row(p, a);
            lo[a] = lo[a].min(v);
            hi[a] = hi[a].max(v);
        }
    }
    let (mut overhang, mut contact) = (0.0, 0.0);
    for ((f, n), area) in faces.iter().zip(normals).zip(areas) {
        let top = f
            .iter()
            .map(|&i| row(&verts[i as usize], 2) - lo[2])
            .fold(f64::NEG_INFINITY, f64::max);
        if top < 0.05 {
            contact += area;
        }
        if top > ON_PLATE {
            let down = -row(n, 2);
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

/// Edges not shared by exactly two faces.
pub fn broken_edges(faces: &[[i64; 3]]) -> usize {
    let mut e: Vec<(i64, i64)> = faces
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .map(|(a, b)| (a.min(b), a.max(b)))
        .collect();
    e.par_sort_unstable();
    e.chunk_by(|a, b| a == b).filter(|c| c.len() != 2).count()
}

pub fn xml(verts: &[[f64; 3]], faces: &[[i64; 3]]) -> (String, String) {
    let mut v = String::with_capacity(verts.len() * 48);
    for [x, y, z] in verts {
        let _ = write!(v, "<vertex x=\"{x:.4}\" y=\"{y:.4}\" z=\"{z:.4}\"/>");
    }
    let mut t = String::with_capacity(faces.len() * 44);
    for [a, b, c] in faces {
        let _ = write!(t, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
    }
    (v, t)
}
