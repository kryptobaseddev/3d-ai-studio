//! Where things are: turns as [x, y, z, w], matrices as rows.

use studio3d_spools::py::round;

pub type V = [f64; 3];
pub type Turn = [V; 3];
/// 3 rows of 4: plate from part.
pub type Place = [[f64; 4]; 3];

pub fn dot(a: &V, b: &V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn times(m: &Turn, p: &V) -> V {
    m.map(|r| dot(&r, p))
}

/// First `b`, then `a`.
pub fn then(a: &Turn, b: &Turn) -> Turn {
    a.map(|r| [0, 1, 2].map(|c| r[0] * b[0][c] + r[1] * b[1][c] + r[2] * b[2][c]))
}

/// The other way round.
pub fn back(m: &Turn) -> Turn {
    [0, 1, 2].map(|r| [0, 1, 2].map(|c| m[c][r]))
}

pub fn put(m: &Place, p: &V) -> V {
    m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
}

pub fn of([x, y, z, w]: [f64; 4]) -> Turn {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

pub fn quat(m: &Turn) -> [f64; 4] {
    let trace = m[0][0] + m[1][1] + m[2][2];
    let known = [m[0][0], m[1][1], m[2][2], trace];
    let most = (1..4).fold(0, |a, b| if known[b] > known[a] { b } else { a });
    let mut q = [0.0; 4];
    if most == 3 {
        q = [m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1], 1.0 + trace];
    } else {
        let (i, j, k) = (most, (most + 1) % 3, (most + 2) % 3);
        q[i] = 1.0 - trace + 2.0 * m[i][i];
        q[j] = m[j][i] + m[i][j];
        q[k] = m[k][i] + m[i][k];
        q[3] = m[k][j] - m[j][k];
    }
    let long = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    q.map(|x| round(x / long, 9) + 0.0)
}

pub fn about(way: &V, a: f64) -> Turn {
    let s = (a / 2.0).sin();
    of([way[0] * s, way[1] * s, way[2] * s, (a / 2.0).cos()])
}

/// The shortest turn that points `way`, which is one long, at the plate.
pub fn face_down(n: &V) -> Turn {
    // n x (0, 0, -1)
    let c = [-n[1], n[0], 0.0];
    let (s, d) = (dot(&c, &c).sqrt(), -n[2]);
    if s > 1e-9 {
        about(&c.map(|x| x / s), s.atan2(d))
    } else if d > 0.0 {
        flip(3)
    } else {
        about(&[1.0, 0.0, 0.0], std::f64::consts::PI)
    }
}

/// Everything as it is, but this axis the other way.
pub fn flip(axis: usize) -> Turn {
    [0, 1, 2].map(|r| {
        [0, 1, 2].map(|c| match (r == c, r == axis) {
            (false, _) => 0.0,
            (_, true) => -1.0,
            _ => 1.0,
        })
    })
}

/// Which of its own axes runs along each axis of the plate.
pub fn along(turn: &Turn) -> [usize; 3] {
    let mut left = vec![0, 1, 2];
    [0, 1, 2].map(|k| {
        let mut best = 0;
        for i in 1..left.len() {
            if turn[k][left[i]].abs() > turn[k][left[best]].abs() {
                best = i;
            }
        }
        left.remove(best)
    })
}

pub type Ends = (V, V);

pub fn ends<'a>(points: impl IntoIterator<Item = &'a V>) -> Ends {
    let none = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    points.into_iter().fold(none, |a, p| over(a, (*p, *p)))
}

/// Around both.
pub fn over(a: Ends, b: Ends) -> Ends {
    (
        [0, 1, 2].map(|k| a.0[k].min(b.0[k])),
        [0, 1, 2].map(|k| a.1[k].max(b.1[k])),
    )
}

pub fn middle((lo, hi): &Ends) -> V {
    [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
}
