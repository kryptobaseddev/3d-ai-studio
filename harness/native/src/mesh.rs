//! Sums over a whole mesh: broken edges, and 3MF text.

use rayon::prelude::*;
use std::fmt::Write;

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
