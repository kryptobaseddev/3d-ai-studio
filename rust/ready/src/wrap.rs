//! Wraps points tightly: the smallest shape without dents around them (quickhull).
//!
//! Which side of a face a point is on is decided exactly, so many points on one flat, as on any round edge, can't tie it in knots. A
//! point on a face's plane doesn't see that face, so a flat is only added to, never made again: memory stays in line with the points.

use crate::hull::{V, cross, dot, face, less};
use robust::{Coord3D, orient3d};
use std::collections::VecDeque;

const NONE: usize = usize::MAX;

struct Face {
    at: [usize; 3],
    /// `next[i]` is across the edge from `at[i]` to the one after it
    next: [usize; 3],
    out: V,
    /// the points left that see it, as (how far off, which)
    sees: Vec<(f64, usize)>,
    alive: bool,
    /// the last point it was looked at for
    asked: usize,
}

struct Wrap<'a> {
    p: &'a [V],
    faces: Vec<Face>,
    free: Vec<usize>,
    /// faces that were given a point, first come first served: the shape then grows evenly, which is much faster
    todo: VecDeque<usize>,
    near: f64,
    asked: usize,
}

fn exact(p: &V) -> Coord3D<f64> {
    Coord3D {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

/// How far a point is from a line.
fn off_line(p: &V, a: &V, way: &V) -> f64 {
    let c = cross(&less(p, a), way);
    dot(&c, &c)
}

fn furthest(p: &[V], far: impl Fn(&V) -> f64) -> usize {
    let all = p.iter().map(far).enumerate();
    all.fold((0, f64::NEG_INFINITY), |best, x| if x.1 > best.1 { x } else { best })
        .0
}

impl Wrap<'_> {
    /// Exactly: is the point outside this face?
    fn is_out(&self, f: usize, i: usize) -> bool {
        let [a, b, c] = self.faces[f].at.map(|i| exact(&self.p[i]));
        orient3d(a, b, c, exact(&self.p[i])) < 0.0
    }

    fn far(&self, f: usize, i: usize) -> f64 {
        let f = &self.faces[f];
        dot(&f.out, &less(&self.p[i], &self.p[f.at[0]]))
    }

    fn add(&mut self, at: [usize; 3], next: [usize; 3]) -> usize {
        let new = Face {
            at,
            next,
            out: face(at.map(|i| &self.p[i])).0,
            sees: vec![],
            alive: true,
            asked: NONE,
        };
        if let Some(f) = self.free.pop() {
            self.faces[f] = new;
            f
        } else {
            self.faces.push(new);
            self.faces.len() - 1
        }
    }

    /// Every face the point sees, all of them joined to the first.
    fn seen_from(&mut self, i: usize, first: usize) -> Vec<usize> {
        self.asked += 1;
        let asked = self.asked;
        self.faces[first].asked = asked;
        let (mut seen, mut n) = (vec![first], 0);
        while n < seen.len() {
            for g in self.faces[seen[n]].next {
                if self.faces[g].asked != asked {
                    self.faces[g].asked = asked;
                    if self.is_out(g, i) {
                        seen.push(g);
                    }
                }
            }
            n += 1;
        }
        seen
    }

    /// Gives the point to the face it is furthest from. One that hardly sticks out anywhere counts as inside.
    fn hand_out(&mut self, i: usize, to: &[usize]) {
        let mut first = None;
        let mut best = (self.near, NONE);
        for &f in to {
            let far = self.far(f, i);
            if (far > best.0 || (first.is_none() && far > -self.near)) && self.is_out(f, i) {
                first = first.or(Some(f));
                if far > best.0 {
                    best = (far, f);
                }
            }
        }
        if let (NONE, Some(f)) = (best.1, first) {
            for f in self.seen_from(i, f) {
                let far = self.far(f, i);
                if far > best.0 {
                    best = (far, f);
                }
            }
        }
        if best.1 != NONE {
            self.faces[best.1].sees.push((best.0, i));
            self.todo.push_back(best.1);
        }
    }

    /// Takes the point in: what it sees goes, and a cone from the rim up to it comes instead.
    fn grow(&mut self, i: usize, first: usize) -> Option<()> {
        let seen = self.seen_from(i, first);
        for &f in &seen {
            self.faces[f].alive = false;
        }
        // once around the rim
        let (from, side) = seen.iter().find_map(|&f| {
            let open = (0..3).find(|&k| self.faces[self.faces[f].next[k]].alive)?;
            Some((f, open))
        })?;
        let (mut f, mut k, mut rim) = (from, side, vec![]);
        loop {
            let g = self.faces[f].next[k];
            if self.faces[g].alive {
                rim.push((self.faces[f].at[k], self.faces[f].at[(k + 1) % 3], g, f));
                k = (k + 1) % 3;
            } else {
                k = ((0..3)
                    .find(|&j| self.faces[g].next[j] == f && self.faces[g].at[j] == self.faces[f].at[(k + 1) % 3])?
                    + 1)
                    % 3;
                f = g;
            }
            if (f, k) == (from, side) {
                break;
            }
            if rim.len() > 3 * seen.len() {
                return None;
            }
        }
        let mut new = vec![];
        for &(a, b, g, f) in &rim {
            let n = self.add([a, b, i], [g, NONE, NONE]);
            let back = (0..3).find(|&j| self.faces[g].next[j] == f && self.faces[g].at[j] == b)?;
            self.faces[g].next[back] = n;
            new.push(n);
        }
        for (n, &f) in new.iter().enumerate() {
            self.faces[f].next[1] = new[(n + 1) % new.len()];
            self.faces[f].next[2] = new[(n + new.len() - 1) % new.len()];
        }
        // who saw what is gone sees a new face, or one just outside the rim
        let mut to = new;
        to.extend(rim.iter().map(|r| r.2));
        to.sort_unstable();
        to.dedup();
        for f in seen {
            for (_, q) in std::mem::take(&mut self.faces[f].sees) {
                if q != i {
                    self.hand_out(q, &to);
                }
            }
            self.free.push(f);
        }
        Some(())
    }
}

/// Its corners and faces, seen from outside counterclockwise. None for points that all lie on one flat, one line or one spot.
pub fn wrap(p: &[V]) -> Option<(Vec<V>, Vec<[usize; 3]>)> {
    let a = furthest(p, |q| -q[0]);
    let b = furthest(p, |q| {
        dot(&less(q, p.get(a).unwrap_or(q)), &less(q, p.get(a).unwrap_or(q)))
    });
    let long = less(p.get(b)?, &p[a]);
    let size = dot(&long, &long).sqrt();
    let near = size * 1e-11;
    let way = long.map(|x| x / size);
    let c = furthest(p, |q| off_line(q, &p[a], &way));
    let up = face([&p[a], &p[b], &p[c]]).0;
    let d = furthest(p, |q| dot(&up, &less(q, &p[a])).abs());
    let solid = off_line(&p[c], &p[a], &way).sqrt() > near && dot(&up, &less(&p[d], &p[a])).abs() > near;
    if !(size > 0.0 && solid) {
        return None;
    }
    let side = orient3d(exact(&p[a]), exact(&p[b]), exact(&p[c]), exact(&p[d]));
    let (b, c) = match side {
        x if x > 0.0 => (b, c),
        x if x < 0.0 => (c, b),
        _ => return None,
    };
    let mut w = Wrap {
        p,
        faces: vec![],
        free: vec![],
        todo: VecDeque::new(),
        near,
        asked: 0,
    };
    w.add([a, b, c], [1, 2, 3]);
    w.add([b, a, d], [0, 3, 2]);
    w.add([c, b, d], [0, 1, 3]);
    w.add([a, c, d], [0, 2, 1]);
    for i in 0..p.len() {
        if ![a, b, c, d].contains(&i) {
            w.hand_out(i, &[0, 1, 2, 3]);
        }
    }
    while let Some(f) = w.todo.pop_front() {
        if w.faces[f].alive
            && let Some(&(_, i)) = w.faces[f].sees.iter().max_by(|x, y| x.0.total_cmp(&y.0))
        {
            w.grow(i, f)?;
            w.todo.push_back(f); // its place may have gone to a new face
        }
    }
    let mut named = vec![NONE; p.len()];
    let (mut points, mut faces) = (vec![], vec![]);
    for f in w.faces.iter().filter(|f| f.alive) {
        faces.push(f.at.map(|i| {
            if named[i] == NONE {
                named[i] = points.len();
                points.push(p[i]);
            }
            named[i]
        }));
    }
    Some((points, faces))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Numbers from 0 to 1 that look like chance.
    fn dice(mut s: u64) -> impl FnMut() -> f64 {
        move || {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (s >> 33) as f64 / (1u64 << 31) as f64
        }
    }

    fn tilt(p: &mut [V], a: f64, b: f64) {
        for q in p {
            let (x, y) = (q[0] * a.cos() - q[1] * a.sin(), q[0] * a.sin() + q[1] * a.cos());
            *q = [x, y * b.cos() - q[2] * b.sin(), y * b.sin() + q[2] * b.cos()];
        }
    }

    /// Closed, without dents, and everything inside.
    fn check(p: &[V]) -> usize {
        let (points, faces) = wrap(p).expect("a skin");
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        for f in &faces {
            for k in 0..3 {
                *edges.entry((f[k], f[(k + 1) % 3])).or_default() += 1;
            }
        }
        assert!(edges.iter().all(|((a, b), n)| *n == 1 && edges.contains_key(&(*b, *a))));
        assert_eq!(points.len() + faces.len(), edges.len() / 2 + 2);
        let size = p.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
        for f in &faces {
            let [a, b, c] = f.map(|i| exact(&points[i]));
            for q in p {
                if orient3d(a, b, c, exact(q)) < 0.0 {
                    let (out, area) = face(f.map(|i| &points[i]));
                    // a sliver has no direction to speak of
                    let far = dot(&out, &less(q, &points[f[0]]));
                    assert!(far * area.min(1.0) < size * 1e-9, "{far} outside");
                }
            }
        }
        faces.len()
    }

    #[test]
    fn wraps_anything() {
        for seed in 0..600 {
            let mut r = dice(seed);
            let n = 4 + (r() * 150.0) as usize;
            let mut p: Vec<V> = (0..n)
                .map(|i| match seed % 6 {
                    0 => [r() * 50.0, r() * 50.0, r() * 50.0],
                    1 => [r(), r(), r()].map(|x| (x * 4.0).floor()), // many on the same flats, lines and spots
                    2 => {
                        let a = (i / 2) as f64 / (n / 2) as f64 * std::f64::consts::TAU;
                        [8.0 * a.cos(), 8.0 * a.sin(), (i % 2) as f64 * 30.0]
                    }
                    3 => {
                        let v = [r() - 0.5, r() - 0.5, r() - 0.5];
                        let long = dot(&v, &v).sqrt();
                        v.map(|x| x / long * 20.0)
                    }
                    4 => [(i % 8) as f64, (i / 8) as f64, if i == 3 { 1.0 } else { 0.0 }],
                    _ => [r() * 100.0, r() * 100.0, r() * 0.01],
                })
                .collect();
            if seed % 12 > 5 {
                tilt(&mut p, r() * 6.0, r() * 6.0);
            }
            if wrap(&p).is_some() {
                check(&p);
            } else {
                assert!(seed % 6 == 1 || n < 9, "{seed}");
            }
        }
    }

    #[test]
    fn a_round_edge_stays_cheap() {
        for turned in [false, true] {
            let n = 60_000;
            let mut p: Vec<V> = (0..2 * n)
                .map(|i| {
                    let a = (i / 2) as f64 / n as f64 * std::f64::consts::TAU;
                    [8.0 * a.cos(), 8.0 * a.sin(), (i % 2) as f64 * 120.0]
                })
                .collect();
            if turned {
                tilt(&mut p, 0.7, 1.1);
            }
            let (points, faces) = wrap(&p).expect("a skin");
            assert!(faces.len() == 2 * points.len() - 4 && points.len() > n);
        }
    }

    #[test]
    fn flat_things_have_none() {
        assert!(wrap(&[]).is_none() && wrap(&[[1.0; 3]; 9]).is_none());
        assert!(wrap(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [5.0, 0.0, 0.0]]).is_none());
        assert!(
            wrap(&[
                [0.0; 3],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.3, 0.2, 0.0]
            ])
            .is_none()
        );
    }
}
