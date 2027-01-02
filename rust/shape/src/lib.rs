//! Shapes made of triangles, for the chat and the design tools.

pub mod brim;
pub mod fins;
pub mod kernel;
mod measure;
mod mend;
mod picture;
pub mod raster;
mod rebuild;
mod spans;

pub use measure::{compare, sizes};
pub use mend::{join, make_solid, one_piece};
pub use picture::picture;
pub use rebuild::rebuild;

use studio3d_ready::solid::{Edges, Face, Sets, Solid};

/// What the person is told when it can't be done.
pub type Said<T> = Result<T, String>;

fn extents(s: &Solid) -> [f64; 3] {
    let (lo, hi) = s.size();
    [0, 1, 2].map(|a| hi[a] - lo[a])
}

fn longest(s: &Solid) -> f64 {
    extents(s).into_iter().fold(0.0, f64::max)
}

/// As numpy's `allclose`: within `part` of the second one, plus `more`.
fn near(a: [f64; 3], b: [f64; 3], part: f64, more: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= more + part * b.abs())
}

fn sound(s: &Solid) -> bool {
    s.closed() == (true, true) && s.volume() > 0.0
}

/// Groups of faces that hang together edge to edge, each in order, the one with the first face first.
fn groups(n: usize, pairs: impl Iterator<Item = (usize, usize)>) -> Vec<Vec<usize>> {
    let mut sets = Sets((0..n).collect());
    for (a, b) in pairs {
        sets.join(a, b);
    }
    let mut out: Vec<Vec<usize>> = vec![];
    let mut place = vec![usize::MAX; n];
    for f in 0..n {
        let root = sets.find(f);
        if place[root] == usize::MAX {
            place[root] = out.len();
            out.push(vec![]);
        }
        out[place[root]].push(f);
    }
    out
}

/// The separate skins of a shape.
fn shells(s: &Solid) -> Vec<Vec<usize>> {
    let edges = Edges::of(&s.faces);
    groups(s.faces.len(), edges.pairs().map(|(a, b)| (a / 3, b / 3)))
}

fn split(s: &Solid) -> Vec<Solid> {
    let all = shells(s);
    if all.len() == 1 {
        return vec![s.clone()];
    }
    all.iter().map(|g| only(s, g)).collect()
}

/// Its loose pieces, each by itself.
pub fn loose(s: &Solid) -> Vec<Solid> {
    split(s)
}

pub fn only(s: &Solid, faces: &[usize]) -> Solid {
    // numbered by first use, so that many small pieces of a big shape stay quick
    let mut to = std::collections::HashMap::new();
    let mut points = vec![];
    let faces = faces
        .iter()
        .map(|f| {
            s.faces[*f].map(|i| {
                *to.entry(i).or_insert_with(|| {
                    points.push(s.points[i as usize]);
                    points.len() as i64 - 1
                })
            })
        })
        .collect();
    Solid { points, faces }
}

pub fn together(parts: &[Solid]) -> Solid {
    let (mut points, mut faces): (Vec<[f64; 3]>, Vec<Face>) = (vec![], vec![]);
    for p in parts {
        let n = points.len() as i64;
        points.extend_from_slice(&p.points);
        faces.extend(p.faces.iter().map(|f| f.map(|i| i + n)));
    }
    Solid { points, faces }
}
