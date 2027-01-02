//! Bends a flat outline and says where it is pulled hardest: triangles with a node on each side (finite elements, plane stress).

use crate::Said;
use spade::{AngleLimit, ConstrainedDelaunayTriangulation, Point2, RefinementParameters, Triangulation};
use std::collections::{HashMap, VecDeque};

pub type P = [f64; 2];
pub type Loop = Vec<P>;

/// The plastic gets thinner by this part of what it stretches.
const SQUEEZE: f64 = 0.38;
const MOST: usize = 9000;
/// A pull is taken over this far around a point, as a sharp corner in a file is never that sharp in a print (mm).
const ROUND: f64 = 0.15;

pub fn off(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Is it in the plastic?
pub fn inside(loops: &[Loop], p: P) -> bool {
    let mut odd = false;
    for l in loops {
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                odd = !odd;
            }
        }
    }
    odd
}

fn area(l: &Loop) -> f64 {
    let n = l.len();
    (0..n)
        .map(|i| (l[i], l[(i + 1) % n]))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// Without corners that change nothing.
fn plain(l: &Loop) -> Loop {
    let mut out: Loop = vec![];
    for p in l {
        if out.last().is_none_or(|q| off(*q, *p) > 0.02) {
            out.push(*p);
        }
    }
    while out.len() > 3 && off(out[0], out[out.len() - 1]) <= 0.02 {
        out.pop();
    }
    let mut i = 0;
    while i < out.len() && out.len() > 3 {
        let (a, b, c) = (out[(i + out.len() - 1) % out.len()], out[i], out[(i + 1) % out.len()]);
        let high = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / off(a, c).max(1e-9);
        if high < 0.002 {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

pub struct Mesh {
    pub nodes: Vec<P>,
    /// three corners, then the middles of the sides after each of them
    parts: Vec<[usize; 6]>,
}

pub struct Bent {
    /// the force on each pushed node along its push, added up for each group of pushes, N
    pub forces: Vec<f64>,
    /// the hardest pull, MPa, and where
    pub along: (f64, P),
    /// the hardest pull across the layers
    pub across: (f64, P),
}

/// Nodes that are moved: which, the way (1 long), and how far that way. They stay free to move sideways of it.
pub type Push = (Vec<usize>, P, f64);

/// Nodes that don't move at all.
pub fn hold(who: &[usize]) -> [Push; 2] {
    [(who.to_vec(), [1.0, 0.0], 0.0), (who.to_vec(), [0.0, 1.0], 0.0)]
}

impl Mesh {
    pub fn of(loops: &[Loop]) -> Said<Self> {
        let bad = |_| "its outline can't be read there: it crosses itself".to_string();
        let loops: Vec<Loop> = loops
            .iter()
            .map(plain)
            .filter(|l| l.len() > 2 && area(l).abs() > 0.05)
            .collect();
        let size: f64 = {
            let all: Vec<f64> = loops.iter().map(|l| area(l).abs()).collect();
            all.iter().copied().fold(0.0, f64::max)
        };
        if size == 0.0 {
            return Err("there is no plastic at that place".into());
        }
        let mut t = ConstrainedDelaunayTriangulation::<Point2<f64>>::new();
        for l in &loops {
            let ids = l.iter().map(|p| t.insert(Point2::new(p[0], p[1])));
            let ids: Vec<_> = ids.collect::<Result<_, _>>().map_err(|_| bad(()))?;
            for i in 0..ids.len() {
                let (a, b) = (ids[i], ids[(i + 1) % ids.len()]);
                if a == b {
                    continue;
                }
                if !t.can_add_constraint(a, b) {
                    return Err(bad(()));
                }
                t.add_constraint(a, b);
            }
        }
        let how = RefinementParameters::<f64>::new()
            .exclude_outer_faces(true)
            .with_angle_limit(AngleLimit::from_deg(25.0))
            .with_min_required_area(0.0008)
            .with_max_allowed_area((size / 1800.0).clamp(0.004, 0.5))
            .with_max_additional_vertices(MOST);
        t.refine(how);
        let mut nodes: Vec<P> = t.vertices().map(|v| [v.position().x, v.position().y]).collect();
        let mut half: HashMap<(usize, usize), usize> = HashMap::new();
        let mut parts = vec![];
        for f in t.inner_faces() {
            let v = f.vertices().map(|v| v.index());
            let c = [0, 1].map(|k| v.iter().map(|i| nodes[*i][k]).sum::<f64>() / 3.0);
            if !inside(&loops, c) {
                continue;
            }
            let mid = [(0, 1), (1, 2), (2, 0)].map(|(i, j)| {
                let (a, b) = (v[i].min(v[j]), v[i].max(v[j]));
                *half.entry((a, b)).or_insert_with(|| {
                    nodes.push([0, 1].map(|k| (nodes[a][k] + nodes[b][k]) / 2.0));
                    nodes.len() - 1
                })
            });
            parts.push([v[0], v[1], v[2], mid[0], mid[1], mid[2]]);
        }
        if parts.is_empty() {
            return Err("there is no plastic at that place".into());
        }
        Ok(Self { nodes, parts })
    }

    /// Only what hangs together with this place.
    pub fn only(mut self, near: P) -> Self {
        let mut beside: Vec<Vec<usize>> = vec![vec![]; self.nodes.len()];
        for (n, e) in self.parts.iter().enumerate() {
            e.iter().for_each(|i| beside[*i].push(n));
        }
        let gap = |e: &[usize; 6]| e.iter().map(|i| off(self.nodes[*i], near)).fold(f64::MAX, f64::min);
        let first = (0..self.parts.len()).min_by(|a, b| gap(&self.parts[*a]).total_cmp(&gap(&self.parts[*b])));
        let (mut seen, mut next) = (vec![false; self.parts.len()], VecDeque::from_iter(first));
        while let Some(n) = next.pop_front() {
            if std::mem::replace(&mut seen[n], true) {
                continue;
            }
            next.extend(self.parts[n].iter().flat_map(|i| &beside[*i]).filter(|m| !seen[**m]));
        }
        let mut n = 0;
        self.parts.retain(|_| {
            n += 1;
            seen[n - 1]
        });
        // numbered so that what is close in the shape is close in the sums
        let mut to = vec![usize::MAX; self.nodes.len()];
        let mut order: Vec<usize> = vec![];
        let mut around: Vec<Vec<usize>> = vec![vec![]; self.nodes.len()];
        for e in &self.parts {
            for a in e {
                around[*a].extend(e.iter().filter(|b| *b != a));
            }
        }
        for a in &mut around {
            a.sort_unstable();
            a.dedup();
        }
        let start = |from: usize| {
            let (mut seen, mut all) = (vec![false; around.len()], vec![from]);
            seen[from] = true;
            let mut i = 0;
            while i < all.len() {
                for b in &around[all[i]] {
                    if !std::mem::replace(&mut seen[*b], true) {
                        all.push(*b);
                    }
                }
                i += 1;
            }
            all
        };
        if let Some(e) = self.parts.first() {
            let far = *start(e[0]).last().unwrap_or(&e[0]);
            order = start(*start(far).last().unwrap_or(&far));
        }
        order.iter().enumerate().for_each(|(i, n)| to[*n] = i);
        self.nodes = order.iter().map(|n| self.nodes[*n]).collect();
        self.parts.iter_mut().flatten().for_each(|i| *i = to[*i]);
        self
    }

    /// The node at a place. Pushing more than one of them would also keep the part from turning there.
    pub fn near(&self, at: P) -> Vec<usize> {
        let gap = |i: &usize| off(self.nodes[*i], at);
        (0..self.nodes.len())
            .min_by(|a, b| gap(a).total_cmp(&gap(b)))
            .into_iter()
            .collect()
    }

    /// How the strains follow from the nodes' moves, at a place in a triangle; and how much area that place stands for.
    fn place(&self, e: &[usize; 6], a: f64, b: f64) -> ([P; 6], f64) {
        let c = 1.0 - a - b;
        let by_a = [1.0 - 4.0 * c, 4.0 * a - 1.0, 0.0, 4.0 * (c - a), 4.0 * b, -4.0 * b];
        let by_b = [1.0 - 4.0 * c, 0.0, 4.0 * b - 1.0, -4.0 * a, 4.0 * a, 4.0 * (c - b)];
        let sum = |by: &[f64; 6], k: usize| (0..6).map(|i| by[i] * self.nodes[e[i]][k]).sum::<f64>();
        let (xa, ya, xb, yb) = (sum(&by_a, 0), sum(&by_a, 1), sum(&by_b, 0), sum(&by_b, 1));
        let det = xa * yb - ya * xb;
        let out = std::array::from_fn(|i| [(yb * by_a[i] - ya * by_b[i]) / det, (xa * by_b[i] - xb * by_a[i]) / det]);
        (out, det.abs() / 6.0)
    }

    /// Pushes it. `up`: the way the layers lie on each other, where that is in this plane. Places near `skip` aren't judged.
    pub fn bend(&self, stiff: f64, thick: f64, pushes: &[Push], up: Option<P>, skip: &[(P, f64)]) -> Said<Bent> {
        const SPOTS: [P; 3] = [[1.0 / 6.0, 1.0 / 6.0], [2.0 / 3.0, 1.0 / 6.0], [1.0 / 6.0, 2.0 / 3.0]];
        let n = 2 * self.nodes.len();
        let e0 = stiff / (1.0 - SQUEEZE * SQUEEZE);
        let side = stiff / (2.0 * (1.0 + SQUEEZE));
        // each row of the sums from its first number on
        let mut from: Vec<usize> = (0..n).collect();
        for e in &self.parts {
            let low = 2 * e.iter().min().copied().unwrap_or(0);
            e.iter()
                .for_each(|i| [0, 1].iter().for_each(|k| from[2 * i + k] = from[2 * i + k].min(low)));
        }
        let mut rows: Vec<Vec<f64>> = (0..n).map(|i| vec![0.0; i + 1 - from[i]]).collect();
        for e in &self.parts {
            for s in SPOTS {
                let (d, w) = self.place(e, s[0], s[1]);
                for i in 0..6 {
                    for j in 0..6 {
                        let (p, q) = (d[i], d[j]);
                        let k = [
                            [
                                e0 * p[0] * q[0] + side * p[1] * q[1],
                                e0 * SQUEEZE * p[0] * q[1] + side * p[1] * q[0],
                            ],
                            [
                                e0 * SQUEEZE * p[1] * q[0] + side * p[0] * q[1],
                                e0 * p[1] * q[1] + side * p[0] * q[0],
                            ],
                        ];
                        for (x, kx) in k.iter().enumerate() {
                            for (y, v) in kx.iter().enumerate() {
                                let (r, c) = (2 * e[i] + x, 2 * e[j] + y);
                                if c <= r {
                                    rows[r][c - from[r]] += v * w * thick;
                                }
                            }
                        }
                    }
                }
            }
        }
        let hard = stiff * thick * 1e4;
        let mut right = vec![0.0; n];
        for (who, way, by) in pushes {
            for r in who.iter().map(|i| 2 * i) {
                rows[r][r - from[r]] += hard * way[0] * way[0];
                rows[r + 1][r + 1 - from[r + 1]] += hard * way[1] * way[1];
                rows[r + 1][r - from[r + 1]] += hard * way[0] * way[1];
                right[r] += hard * by * way[0];
                right[r + 1] += hard * by * way[1];
            }
        }
        solve(&mut rows, &from, &mut right)?;
        // the pull at three places in each triangle
        let (mut all, mut held) = (vec![], vec![[0.0; 2]; self.nodes.len()]);
        for e in &self.parts {
            for s in SPOTS {
                let (d, w) = self.place(e, s[0], s[1]);
                let mut g = [0.0; 3];
                for i in 0..6 {
                    let (u, v) = (right[2 * e[i]], right[2 * e[i] + 1]);
                    g[0] += d[i][0] * u;
                    g[1] += d[i][1] * v;
                    g[2] += d[i][1] * u + d[i][0] * v;
                }
                let t = [e0 * (g[0] + SQUEEZE * g[1]), e0 * (g[1] + SQUEEZE * g[0]), side * g[2]];
                for i in 0..6 {
                    held[e[i]][0] += (t[0] * d[i][0] + t[2] * d[i][1]) * w * thick;
                    held[e[i]][1] += (t[1] * d[i][1] + t[2] * d[i][0]) * w * thick;
                }
                let (a, b) = (s[0], s[1]);
                let at = [0, 1]
                    .map(|k| (1.0 - a - b) * self.nodes[e[0]][k] + a * self.nodes[e[1]][k] + b * self.nodes[e[2]][k]);
                if !skip.iter().any(|(c, r)| off(*c, at) < *r) {
                    all.push((at, w, t));
                }
            }
        }
        let most = |t: &[f64; 3]| (t[0] + t[1]) / 2.0 + ((t[0] - t[1]) / 2.0).hypot(t[2]);
        let over = |t: &[f64; 3]| {
            up.map_or(0.0, |u| {
                t[0] * u[0] * u[0] + t[1] * u[1] * u[1] + 2.0 * t[2] * u[0] * u[1]
            })
        };
        // what it pushes back with, along each push
        let back = |(who, way, _): &Push| who.iter().map(|i| held[*i][0] * way[0] + held[*i][1] * way[1]).sum();
        Ok(Bent {
            forces: pushes.iter().map(back).collect(),
            along: worst(&all, most),
            across: worst(&all, over),
        })
    }
}

/// The hardest place, taken over a small round.
fn worst(all: &[(P, f64, [f64; 3])], of: impl Fn(&[f64; 3]) -> f64) -> (f64, P) {
    let mut order: Vec<(f64, usize)> = all.iter().enumerate().map(|(i, a)| (of(&a.2), i)).collect();
    order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut best = (0.0, [0.0; 2]);
    for (_, i) in order.iter().take(150) {
        let c = all[*i].0;
        let near = all.iter().filter(|a| off(a.0, c) < ROUND);
        let (sum, w) = near.fold((0.0, 0.0), |(s, w), a| (s + a.1 * of(&a.2), w + a.1));
        if sum / w > best.0 {
            best = (sum / w, c);
        }
    }
    best
}

/// Splits the rows into L and D in place, then finds the answer in `right` (each row begins at its first number).
fn solve(rows: &mut [Vec<f64>], from: &[usize], right: &mut [f64]) -> Said<()> {
    let n = rows.len();
    let mut d = vec![0.0; n];
    for i in 0..n {
        let (done, rest) = rows.split_at_mut(i);
        let row = &mut rest[0];
        let first = from[i];
        for j in first..i {
            let low = first.max(from[j]);
            let (a, b) = (&row[low - first..j - first], &done[j][low - from[j]..j - from[j]]);
            let sum: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
            row[j - first] -= sum;
        }
        let mut own = row[i - first];
        for j in first..i {
            let v = row[j - first];
            row[j - first] = v / d[j];
            own -= v * row[j - first];
        }
        if own <= 0.0 || !own.is_finite() {
            return Err("its outline has a place without any width, so it can't be bent".into());
        }
        d[i] = own;
    }
    for i in 0..n {
        let first = from[i];
        let sum: f64 = rows[i][..i - first]
            .iter()
            .zip(&right[first..i])
            .map(|(a, b)| a * b)
            .sum();
        right[i] -= sum;
    }
    (0..n).for_each(|i| right[i] /= d[i]);
    for i in (0..n).rev() {
        let (first, x) = (from[i], right[i]);
        for (j, l) in rows[i][..i - first].iter().enumerate() {
            right[first + j] -= l * x;
        }
    }
    Ok(())
}
