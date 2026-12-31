//! Bend a flat drawing onto the surface of a model.
//!
//! A strip is walked along the surface from the middle of the drawing, left and right, turning with the
//! surface about the drawing's own up direction. Every point is then dropped onto the surface from its place on that strip.

use rayon::prelude::*;

type V3 = [f64; 3];

fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn sub(a: V3, b: V3) -> V3 {
    add(a, b, -1.0)
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: V3) -> V3 {
    let n = dot(a, a).sqrt();
    if n > 0.0 { a.map(|x| x / n) } else { a }
}

struct Tri {
    a: V3,
    e1: V3,
    e2: V3,
    n: V3,
}

struct Node {
    lo: V3,
    hi: V3,
    /// Triangles `from..to` in a leaf; otherwise the children are the next node and the one `right` places on.
    from: usize,
    to: usize,
    right: usize,
}

/// The triangles near the drawing, in a tree of boxes.
struct Surface {
    tris: Vec<Tri>,
    nodes: Vec<Node>,
}

const LEAF: usize = 4;

/// The tree over `tris`, the first of which is number `from` of all of them.
fn tree(tris: &mut [Tri], from: usize) -> Vec<Node> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for t in tris.iter() {
        for p in [t.a, add(t.a, t.e1, 1.0), add(t.a, t.e2, 1.0)] {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let to = from + tris.len();
    let mut out = vec![Node {
        lo,
        hi,
        from,
        to,
        right: 0,
    }];
    if tris.len() > LEAF {
        let size = sub(hi, lo);
        let k = if size[0] >= size[1] && size[0] >= size[2] {
            0
        } else if size[1] >= size[2] {
            1
        } else {
            2
        };
        let mid = tris.len() / 2;
        let middle = |t: &Tri| 3.0 * t.a[k] + t.e1[k] + t.e2[k];
        tris.select_nth_unstable_by(mid, |a, b| middle(a).total_cmp(&middle(b)));
        let (a, b) = tris.split_at_mut(mid);
        let (left, right) = if a.len() > 4000 {
            rayon::join(|| tree(a, from), || tree(b, from + mid))
        } else {
            (tree(a, from), tree(b, from + mid))
        };
        out[0].right = 1 + left.len();
        out.extend(left);
        out.extend(right);
    }
    out
}

impl Surface {
    fn new(v: &[V3], f: &[[i64; 3]], at: V3, reach: f64) -> Self {
        let near = |t: &[i64; 3]| {
            let p = t.map(|i| v[i as usize]);
            let outside =
                (0..3).any(|k| p.iter().all(|q| q[k] < at[k] - reach) || p.iter().all(|q| q[k] > at[k] + reach));
            let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
            let n = cross(e1, e2);
            (!outside && dot(n, n) > 0.0).then(|| Tri {
                a: p[0],
                e1,
                e2,
                n: unit(n),
            })
        };
        let mut tris: Vec<Tri> = f.par_iter().filter_map(near).collect();
        let nodes = if tris.is_empty() {
            Vec::new()
        } else {
            tree(&mut tris, 0)
        };
        Surface { tris, nodes }
    }

    /// Every (height, facing, face) on the line through `o` along `d`, no further than `reach` from `o`.
    fn along(&self, o: V3, d: V3, reach: f64, hits: &mut Vec<(f64, f64, usize)>) {
        hits.clear();
        if self.nodes.is_empty() {
            return;
        }
        let mut todo = vec![0];
        while let Some(i) = todo.pop() {
            let b = &self.nodes[i];
            let (mut t0, mut t1) = (-reach, reach);
            for k in 0..3 {
                if d[k].abs() < 1e-12 {
                    if o[k] < b.lo[k] - 1e-9 || o[k] > b.hi[k] + 1e-9 {
                        t0 = f64::MAX;
                    }
                } else {
                    let (x, y) = ((b.lo[k] - 1e-9 - o[k]) / d[k], (b.hi[k] + 1e-9 - o[k]) / d[k]);
                    t0 = t0.max(x.min(y));
                    t1 = t1.min(x.max(y));
                }
            }
            if t0 > t1 {
                continue;
            }
            if b.right != 0 {
                todo.push(i + 1);
                todo.push(i + b.right);
                continue;
            }
            for (j, t) in (b.from..).zip(&self.tris[b.from..b.to]) {
                let p = cross(d, t.e2);
                let det = dot(t.e1, p);
                if det.abs() < 1e-14 {
                    continue;
                }
                let s = sub(o, t.a);
                let u = dot(s, p) / det;
                let q = cross(s, t.e1);
                let w = dot(d, q) / det;
                if u < -1e-9 || w < -1e-9 || u + w > 1.0 + 1e-9 {
                    continue;
                }
                let h = dot(t.e2, q) / det;
                if h.abs() <= reach {
                    hits.push((h, dot(t.n, d), j));
                }
            }
        }
    }

    /// The surface facing `d` that is nearest to `o`: its height above `o`, how thick the model is under it, and its face.
    fn drop(&self, o: V3, d: V3, reach: f64, hits: &mut Vec<(f64, f64, usize)>) -> Option<(f64, f64, usize)> {
        self.along(o, d, reach, hits);
        let &(h, _, j) = hits
            .iter()
            .filter(|x| x.1 > FACING)
            .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))?;
        let under = hits
            .iter()
            .filter(|x| x.1 < 0.0 && x.0 < h - 1e-6)
            .map(|x| h - x.0)
            .fold(f64::INFINITY, f64::min);
        Some((h, under, j))
    }
}

const FACING: f64 = 0.05;
/// A turn sharper than this in one step is an edge, which lettering does not follow.
const EDGE_COS: f64 = 0.766;
/// How quickly the strip takes on the direction of the surface, in mm. Smooths out bumps.
const SOFT: f64 = 1.5;

struct Spot {
    s: f64,
    p: V3,
    n: V3,
}

/// The strip on one side, up to `far` mm along the surface. A negative step walks left.
fn walk(m: &Surface, (start, out): (V3, V3), up: V3, far: f64, step: f64, reach: f64) -> Vec<Spot> {
    let (sign, step) = (step.signum(), step.abs());
    let (mut p, mut n, mut s, mut loose) = (start, out, 0.0, false);
    let mut spots = Vec::new();
    let mut hits = Vec::new();
    while s < far {
        let r = cross(up, n);
        let mut q = add(p, r, sign * step);
        if !loose {
            match m.drop(q, n, reach, &mut hits) {
                Some((h, _, j)) if h.abs() <= 2.5 * step => {
                    let face = m.tris[j].n;
                    let flat = unit(add(face, up, -dot(face, up)));
                    if dot(flat, n) < EDGE_COS {
                        loose = true;
                    } else {
                        q = add(q, n, h);
                        let a = (step / SOFT).min(1.0);
                        n = unit(add(n.map(|x| x * (1.0 - a)), flat, a));
                    }
                }
                _ => loose = true,
            }
        }
        let d = sub(q, p);
        s += dot(d, d).sqrt();
        p = q;
        spots.push(Spot { s: sign * s, p, n });
    }
    spots
}

/// Where the points of a flat drawing (x right, y up, z off the surface) end up, which of them found the surface, and the
/// model's thickness under each.
pub fn lay(v: &[V3], f: &[[i64; 3]], at: V3, out: V3, up: V3, points: &[V3]) -> (Vec<V3>, Vec<bool>, Vec<f64>) {
    let far = points.iter().fold(0.0_f64, |m, p| m.max(p[0].abs()));
    let high = points.iter().fold(0.0_f64, |m, p| m.max(p[1].abs()));
    let reach = 0.75 * far.max(high) + 3.0;
    let step = (far / 30.0).clamp(0.25, 1.0);
    let m = Surface::new(v, f, at, (far * far + high * high).sqrt() * 1.5 + reach + 2.0);
    let mut hits = Vec::new();
    let start = m
        .drop(at, out, reach, &mut hits)
        .map_or(at, |(h, _, _)| add(at, out, h));
    let mut strip = walk(&m, (start, out), up, far, -step, reach);
    strip.reverse();
    strip.push(Spot {
        s: 0.0,
        p: start,
        n: out,
    });
    strip.extend(walk(&m, (start, out), up, far, step, reach));

    let place = |hits: &mut Vec<(f64, f64, usize)>, q: &V3| {
        let i = strip.partition_point(|s| s.s <= q[0]).clamp(1, strip.len().max(2) - 1);
        let (o, n) = if strip.len() > 1 {
            let (a, b) = (&strip[i - 1], &strip[i]);
            let t = ((q[0] - a.s) / (b.s - a.s)).clamp(0.0, 1.0);
            (add(a.p, sub(b.p, a.p), t), unit(add(a.n, sub(b.n, a.n), t)))
        } else {
            (start, out)
        };
        let o = add(o, up, q[1]);
        (o, n, m.drop(o, n, reach, hits))
    };
    let found: Vec<_> = points.par_iter().map_init(Vec::new, place).collect();
    // a point past the edge of the model goes on at the height of the nearest one that is not
    let known: Vec<usize> = (0..points.len()).filter(|&i| found[i].2.is_some()).collect();
    let some: Vec<usize> = known.iter().step_by(known.len() / 1500 + 1).copied().collect();
    let mut laid = Vec::with_capacity(points.len());
    let (mut hit, mut thick) = (Vec::with_capacity(points.len()), Vec::with_capacity(points.len()));
    for (q, (o, n, d)) in points.iter().zip(&found) {
        let h = d.map(|x| x.0).unwrap_or_else(|| {
            let gap = |i: usize| (points[i][0] - q[0]).powi(2) + (points[i][1] - q[1]).powi(2);
            some.iter()
                .min_by(|&&a, &&b| gap(a).total_cmp(&gap(b)))
                .and_then(|&i| found[i].2)
                .map_or(0.0, |x| x.0)
        });
        laid.push(add(*o, *n, h + q[2]));
        hit.push(d.is_some());
        thick.push(d.map_or(f64::INFINITY, |x| x.1));
    }
    (laid, hit, thick)
}
