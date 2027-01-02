//! Undersides that hold themselves: short bridges, which a printer draws from wall to wall through the air, and lips hardly wider
//! than one line.

use parry3d_f64::{
    math::Vector,
    query::{Ray, RayCast},
    shape::TriMesh,
};

/// A ceiling this wide, in mm, holds itself: the roof of a screw hole, a notch, a slot.
pub const SHORT: f64 = 12.0;
/// How far below a ceiling its walls are looked for. A layer or so.
const BELOW: f64 = 0.3;
/// A lip that reaches out no further than this over the wall that carries it, in mm.
const LIP: f64 = 1.0;
/// How far below a lip that wall is looked for.
const UNDER: [f64; 3] = [BELOW, 0.6, 1.0];
/// How far to its corners a face is looked at.
const OUT: f64 = 0.85;

/// How much of this underside hangs in the air, from 0 to 1. What lies between two walls that are near enough doesn't, nor does
/// one that is close to a wall all over. Flatter than `limit`, in degrees, needs holding.
pub fn bare(mesh: &TriMesh, c: [&[f64; 3]; 3], limit: f64) -> f64 {
    let steep = limit.to_radians().sin();
    let middle = [0, 1, 2].map(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
    let to = |p: &[f64; 3]| [0, 1, 2].map(|k| middle[k] + OUT * (p[k] - middle[k]));
    let edge = |a: &[f64; 3], b: &[f64; 3]| to(&[0, 1, 2].map(|k| f64::midpoint(a[k], b[k])));
    let big = (0..3).any(|i| (0..3).map(|k| (c[i][k] - c[(i + 1) % 3][k]).powi(2)).sum::<f64>() > 4.0);
    let mut places = vec![middle, to(c[0]), to(c[1]), to(c[2])];
    if big {
        places.extend([edge(c[0], c[1]), edge(c[1], c[2]), edge(c[2], c[0])]);
    }
    let open: Vec<_> = places.iter().filter(|p| !between(mesh, p)).collect();
    if open.iter().all(|p| lip(mesh, p, steep)) {
        return 0.0;
    }
    open.len() as f64 / places.len() as f64
}

/// How far it is to a wall, this much lower, in one of eight directions, and how much that wall faces down: 1 is a ceiling.
fn wall(mesh: &TriMesh, p: &[f64; 3], lower: f64, i: usize, most: f64) -> Option<(f64, f64)> {
    let (y, x) = (i as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
    let ray = Ray::new(Vector::new(p[0], p[1], p[2] - lower), Vector::new(x, y, 0.0));
    let hit = mesh.cast_local_ray_and_get_normal(&ray, most, false)?;
    Some((hit.time_of_impact, -hit.normal.z))
}

fn between(mesh: &TriMesh, p: &[f64; 3]) -> bool {
    let to = |i| wall(mesh, p, BELOW, i, SHORT);
    (0..4).any(|i| to(i).is_some_and(|a| to(i + 4).is_some_and(|b| a.0 + b.0 <= SHORT)))
}

/// Near a wall that is steep enough to print by itself.
fn lip(mesh: &TriMesh, p: &[f64; 3], steep: f64) -> bool {
    UNDER
        .iter()
        .any(|d| (0..8).any(|i| wall(mesh, p, *d, i, LIP).is_some_and(|w| w.1 <= steep)))
}
