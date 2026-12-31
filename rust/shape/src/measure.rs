//! Reading sizes off a finished shape, so a plain 3D file can be built again as one with settings.

use crate::{Said, extents, groups, kernel::Body, longest};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use studio3d_ready::{
    hull::{V, cross, dot, face},
    solid::{Edges, Face, Solid},
};
use studio3d_spools::py::{Obj, round};

const MOST: usize = 400_000;
/// Sharper than this between two faces is an edge, not a curve (degrees).
const BEND: f64 = 31.0;
/// Moves the borders between groups off the round numbers people use, so noise can't tear a face in two.
const OFF: f64 = 0.137;

fn r(x: f64, n: usize) -> f64 {
    round(x, n) + 0.0
}

fn list(v: &[f64], n: usize) -> Value {
    v.iter().map(|x| r(*x, n)).collect()
}

/// "+x" and so on, or the direction itself.
fn way(n: &V) -> Value {
    for (k, name) in ["x", "y", "z"].iter().enumerate() {
        if n[k].abs() > 0.9995 {
            return format!("{}{name}", if n[k] > 0.0 { "+" } else { "-" }).into();
        }
    }
    list(n, 3)
}

/// A shape with what is asked of every face.
struct Known<'a> {
    s: &'a Solid,
    normals: Vec<V>,
    areas: Vec<f64>,
    centers: Vec<V>,
    /// faces side by side, and the angle between them
    beside: Vec<(usize, usize, f64)>,
}

impl Known<'_> {
    fn of(s: &Solid) -> Known<'_> {
        let faces: Vec<(V, f64)> = s
            .faces
            .par_iter()
            .map(|f| {
                let (n, a) = face(s.corners(f));
                if a > 1e-14 { (n, a) } else { ([0.0; 3], a) }
            })
            .collect();
        let (normals, areas): (Vec<V>, Vec<f64>) = faces.into_iter().unzip();
        let centers = s.faces.iter().map(|f| {
            let p = s.corners(f);
            [0, 1, 2].map(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0)
        });
        let beside = Edges::of(&s.faces)
            .pairs()
            .map(|(a, b)| {
                let (a, b) = (a / 3, b / 3);
                (a, b, dot(&normals[a], &normals[b]).clamp(-1.0, 1.0).acos())
            })
            .collect();
        Known {
            centers: centers.collect(),
            s,
            normals,
            areas,
            beside,
        }
    }

    fn corners(&self, faces: &[usize]) -> Vec<V> {
        let mut used: Vec<i64> = faces.iter().flat_map(|f| self.s.faces[*f]).collect();
        used.sort_unstable();
        used.dedup();
        used.into_iter().map(|i| self.s.points[i as usize]).collect()
    }

    /// Faces in one plane, joined up, biggest first; and which faces those are.
    fn flats(&self) -> (Vec<Value>, Vec<bool>) {
        let far: Vec<f64> = self.centers.iter().zip(&self.normals).map(|(c, n)| dot(c, n)).collect();
        let mut planes: BTreeMap<[i64; 4], Vec<usize>> = BTreeMap::new();
        let step = |x: f64| (x + OFF).round_ties_even() as i64;
        for (f, (n, d)) in self.normals.iter().zip(&far).enumerate() {
            let key = [
                step(n[0] * 500.0),
                step(n[1] * 500.0),
                step(n[2] * 500.0),
                step(d * 50.0),
            ];
            planes.entry(key).or_default().push(f);
        }
        let planes: Vec<Vec<usize>> = planes.into_values().collect();
        let mut group = vec![0; far.len()];
        for (g, faces) in planes.iter().enumerate() {
            faces.iter().for_each(|f| group[*f] = g);
        }
        let area: Vec<f64> = planes.iter().map(|p| p.iter().map(|f| self.areas[*f]).sum()).collect();
        // a strip of a round wall is flat too, but its neighbors round the bend are about as big; a real face stands out
        let mut next = vec![0.0f64; planes.len()];
        for &(a, b, angle) in &self.beside {
            if angle > 1e-3 && angle < BEND.to_radians() {
                let (a, b) = (group[a], group[b]);
                next[a] = next[a].max(area[b]);
                next[b] = next[b].max(area[a]);
            }
        }
        let least = (0.002 * self.areas.iter().sum::<f64>()).max(1.0);
        let good: Vec<bool> = area
            .iter()
            .zip(&next)
            .map(|(a, n)| *a >= least && *a > 3.0 * n)
            .collect();
        let mut order: Vec<usize> = (0..planes.len()).filter(|g| good[*g]).collect();
        order.sort_by(|a, b| round(area[*b], 4).total_cmp(&round(area[*a], 4)));
        let rows = order.iter().take(24).map(|&g| {
            let f = &planes[g];
            let (lo, hi) = room(&self.corners(f));
            let mut d: Vec<f64> = f.iter().map(|f| far[*f]).collect();
            d.sort_unstable_by(f64::total_cmp);
            let middle = (d[(d.len() - 1) / 2] + d[d.len() / 2]) / 2.0;
            json!({"faces": way(&self.normals[f[0]]), "at_mm": r(middle, 2), "area_mm2": round(area[g], 1), "from": list(&lo, 2), "to": list(&hi, 2)})
        });
        (rows.collect(), group.into_iter().map(|g| good[g]).collect())
    }

    /// Holes, posts and rounded corners, and how much of the surface they are.
    fn rounds(&self, flat: &[bool]) -> (Vec<Value>, f64) {
        let bends = self
            .beside
            .iter()
            .filter(|(a, b, angle)| *angle < BEND.to_radians() && !flat[*a] && !flat[*b]);
        let mut found: Vec<Round> = groups(flat.len(), bends.map(|b| (b.0, b.1)))
            .into_iter()
            .filter(|g| g.len() >= 4)
            .filter_map(|g| self.round(&g))
            .collect();
        found.sort_by(|a, b| (!a.whole).cmp(&!b.whole).then(b.across.total_cmp(&a.across)));
        found.truncate(40);
        let area = found.iter().map(|r| r.area).sum();
        (found.into_iter().map(|r| r.says).collect(), area)
    }

    fn round(&self, faces: &[usize]) -> Option<Round> {
        let area: f64 = faces.iter().map(|f| self.areas[*f]).sum();
        let mut m = [[0.0; 3]; 3];
        for &f in faces {
            let n = &self.normals[f];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += n[i] * n[j] * self.areas[f] / area;
                }
            }
        }
        let (least, second, mut axis) = thinnest(m);
        // written so that a sum that is no number counts as not round
        if !(least <= 1e-3 && second >= 1e-3) {
            return None; // not one round wall
        }
        let big = (0..3).fold(0, |k, i| {
            if round(axis[i].abs(), 6) > round(axis[k].abs(), 6) {
                i
            } else {
                k
            }
        });
        if axis[big] < 0.0 {
            axis = axis.map(|x| -x);
        }
        let e1 = cross(
            &axis,
            &if axis[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            },
        );
        let long = dot(&e1, &e1).sqrt();
        let e1 = e1.map(|x| x / long);
        let e2 = cross(&axis, &e1);
        let points = self.corners(faces);
        let xy: Vec<[f64; 2]> = points.iter().map(|p| [dot(p, &e1), dot(p, &e2)]).collect();
        let ([a, b], radius) = circle(&xy)?;
        let off = xy
            .iter()
            .map(|p| ((p[0] - a).hypot(p[1] - b) - radius).abs())
            .fold(0.0, f64::max);
        if radius < 0.2 || radius > 5.0 * longest(self.s) || off > (0.03 * radius).max(0.05) {
            return None;
        }
        let (mut out, mut angles) = (0.0, vec![]);
        for &f in faces {
            let (c, n) = (&self.centers[f], &self.normals[f]);
            let (x, y) = (dot(c, &e1) - a, dot(c, &e2) - b);
            out += (x * dot(n, &e1) + y * dot(n, &e2)) * self.areas[f];
            angles.push(y.atan2(x));
        }
        angles.sort_unstable_by(f64::total_cmp);
        let round_again = angles[0] + 360f64.to_radians() - angles[angles.len() - 1];
        let gap = angles.windows(2).map(|w| w[1] - w[0]).fold(round_again, f64::max);
        let whole = gap < 50f64.to_radians();
        let along: Vec<f64> = points.iter().map(|p| dot(p, &axis)).collect();
        let (from, to) = along
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(*x), h.max(*x)));
        let mean = along.iter().sum::<f64>() / along.len() as f64;
        let kind = match (whole, out < 0.0) {
            (true, true) => "hole",
            (true, false) => "post",
            (false, true) => "inside corner",
            (false, false) => "rounded corner",
        };
        let along = way(&axis);
        let across = round(2.0 * radius, 2);
        let mut says = json!({
            "kind": kind,
            "diameter_mm": across,
            "axis": along.as_str().map_or(along.clone(), |w| w[1..].into()),
            "center": list(&[0, 1, 2].map(|k| a * e1[k] + b * e2[k] + axis[k] * mean), 2),
            "from_mm": r(from, 2),
            "to_mm": r(to, 2),
        });
        if !whole {
            says["degrees"] = json!((360.0 - gap.to_degrees()).round_ties_even() as i64);
        }
        Some(Round {
            whole,
            across,
            area,
            says,
        })
    }
}

struct Round {
    whole: bool,
    across: f64,
    area: f64,
    says: Value,
}

fn room(points: &[V]) -> (V, V) {
    points
        .iter()
        .fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(l, h), p| {
            ([0, 1, 2].map(|k| l[k].min(p[k])), [0, 1, 2].map(|k| h[k].max(p[k])))
        })
}

/// The circle closest to these points.
fn circle(xy: &[[f64; 2]]) -> Option<([f64; 2], f64)> {
    let n = xy.len() as f64;
    let mean = [0, 1].map(|k| xy.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut uu, mut uv, mut vv, mut pu, mut pv) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in xy {
        let (u, v) = (p[0] - mean[0], p[1] - mean[1]);
        let far = u * u + v * v;
        uu += u * u;
        uv += u * v;
        vv += v * v;
        pu += far * u / 2.0;
        pv += far * v / 2.0;
    }
    let det = uu * vv - uv * uv;
    if det.is_nan() || det <= 1e-12 * (uu + vv).powi(2) {
        return None; // all in one line
    }
    let (a, b) = ((pu * vv - pv * uv) / det, (pv * uu - pu * uv) / det);
    Some(([a + mean[0], b + mean[1]], (a * a + b * b + (uu + vv) / n).sqrt()))
}

/// The two smallest eigenvalues of a symmetric matrix and the direction of the smallest (Jacobi's way).
fn thinnest(mut m: [[f64; 3]; 3]) -> (f64, f64, V) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if m[p][q].abs() < 1e-300 {
                continue;
            }
            let t = (m[q][q] - m[p][p]) / (2.0 * m[p][q]);
            let t = t.signum() / (t.abs() + t.hypot(1.0));
            let c = 1.0 / t.hypot(1.0);
            let s = t * c;
            for row in &mut m {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            for k in 0..3 {
                (m[p][k], m[q][k]) = (c * m[p][k] - s * m[q][k], s * m[p][k] + c * m[q][k]);
            }
            for row in &mut v {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
        }
    }
    let mut order = [0, 1, 2];
    order.sort_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b]));
    let [k, next, _] = order;
    (m[k][k], m[next][next], [v[0][k], v[1][k], v[2][k]])
}

/// Whether a plain shape can become one with settings, said plainly. `covered` is the share that is flat or round.
fn suits(covered: f64) -> Value {
    let (fit, says) = if covered >= 0.85 {
        (
            "good",
            "This should rebuild well: it is almost all flat faces and round holes or corners.",
        )
    } else if covered >= 0.6 {
        ("fair", "This can be rebuilt, but the curved parts will be simplified.")
    } else {
        (
            "poor",
            "This won't rebuild well. It is mostly free curves, so a copy would lose its shape.",
        )
    };
    json!({"fit": fit, "percent": (100.0 * covered).round_ties_even() as i64, "says": says})
}

/// What a person with calipers would write down. Heights are above the bed.
pub fn sizes(s: &Solid, at: Option<f64>) -> Said<Value> {
    if s.faces.len() > MOST {
        return Err("that model has too much detail to measure this way".into());
    }
    let (lo, hi) = s.size();
    let k = Known::of(s);
    let (flat, flat_faces) = k.flats();
    let (rounds, round_area) = k.rounds(&flat_faces);
    let flat_area: f64 = k.areas.iter().zip(&flat_faces).filter(|x| *x.1).map(|x| x.0).sum();
    let covered = (flat_area + round_area) / k.areas.iter().sum::<f64>();
    let side = |a: usize| list(&[lo[a], hi[a]], 2);
    let z = at.unwrap_or(lo[2] + (hi[2] - lo[2]) / 2.0);
    Ok(json!({
        "box_mm": {"x": side(0), "y": side(1), "z": side(2)},
        "volume_mm3": round(s.volume().abs(), 1),
        "rebuild": suits(covered),
        "flat_faces": flat,
        "round": rounds,
        "described": format!("{:.0}% of the surface is flat or round", 100.0 * covered),
        "outline": {"z": round(z, 2), "loops": outline(s, z)},
    }))
}

/// The lines a cut at this height leaves, those with the most corners first.
fn outline(s: &Solid, z: f64) -> Vec<Value> {
    // each face that is cut gives a line between two of its edges; the edges tie the lines together
    // right at a flat face it is the shape just below it, or just above where there is nothing below
    let cuts =
        |f: &Face| f.iter().any(|i| s.points[*i as usize][2] < z) && f.iter().any(|i| s.points[*i as usize][2] >= z);
    let below = s.faces.iter().any(cuts);
    let above = |i: i64| {
        if below {
            s.points[i as usize][2] >= z
        } else {
            s.points[i as usize][2] > z
        }
    };
    let mut next: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut lines: Vec<[(i64, i64); 2]> = vec![];
    for f in &s.faces {
        let cut: Vec<(i64, i64)> = (0..3)
            .map(|k| (f[k], f[(k + 1) % 3]))
            .filter(|(a, b)| above(*a) != above(*b))
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        if let [a, b] = cut[..] {
            next.entry(a).or_default().push(lines.len());
            next.entry(b).or_default().push(lines.len());
            lines.push([a, b]);
        }
    }
    let place = |(a, b): (i64, i64)| {
        let (p, q) = (&s.points[a as usize], &s.points[b as usize]);
        let t = (z - p[2]) / (q[2] - p[2]);
        [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]
    };
    let mut used = vec![false; lines.len()];
    let mut loops: Vec<Vec<[f64; 2]>> = vec![];
    // lines with a loose end first, so that they are followed from there
    let loose = |l: &[(i64, i64); 2]| l.iter().any(|e| next[e].len() == 1);
    let order = (0..lines.len()).filter(|n| loose(&lines[*n])).chain(0..lines.len());
    for first in order.collect::<Vec<_>>() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let [a, b] = lines[first];
        let (from, mut at) = if next[&b].len() == 1 { (b, a) } else { (a, b) };
        let mut line = vec![place(from), place(at)];
        while let Some(&n) = next[&at].iter().find(|n| !used[**n]) {
            used[n] = true;
            at = if lines[n][0] == at { lines[n][1] } else { lines[n][0] };
            line.push(place(at));
        }
        line.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8);
        if line.len() > 2 {
            loops.push(line);
        }
    }
    loops.sort_by_key(|l| std::cmp::Reverse(l.len()));
    let long = longest(s);
    let shown = loops.into_iter().take(12).map(|mut l| {
        if l[0] == l[l.len() - 1] {
            // from the corner at the far left, so that nothing depends on the order of the faces
            l.pop();
            let first = (0..l.len()).min_by(|a, b| l[*a][0].total_cmp(&l[*b][0]).then(l[*a][1].total_cmp(&l[*b][1])));
            l.rotate_left(first.unwrap_or(0));
            l.push(l[0]);
        }
        let mut few = simpler(&l, long / 400.0);
        if few.len() > 40 {
            few = simpler(&l, long / 80.0);
            few.truncate(60);
        }
        json!({"points": few.iter().map(|p| list(p, 2)).collect::<Vec<_>>()})
    });
    shown.collect()
}

/// Fewer corners, none further off than `most` (Douglas and Peucker). A loop stays a loop.
fn simpler(line: &[[f64; 2]], most: f64) -> Vec<[f64; 2]> {
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut todo = vec![(0, line.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let far = |p: &[f64; 2]| {
            let (d, q) = (
                [line[b][0] - line[a][0], line[b][1] - line[a][1]],
                [p[0] - line[a][0], p[1] - line[a][1]],
            );
            let long = d[0] * d[0] + d[1] * d[1];
            let t = if long > 0.0 {
                ((q[0] * d[0] + q[1] * d[1]) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
        };
        let worst = (a + 1..b)
            .map(|i| (far(&line[i]), i))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, i)) = worst.filter(|w| w.0 > most) {
            keep[i] = true;
            todo.push((a, i));
            todo.push((i, b));
        }
    }
    let out: Vec<[f64; 2]> = line.iter().zip(&keep).filter(|x| *x.1).map(|x| *x.0).collect();
    let closed = line[0] == line[line.len() - 1];
    if closed && out.len() < 4 && line.len() >= 4 && most > 1e-9 {
        return simpler(line, most / 4.0);
    }
    out
}

/// How close two shapes are and where they differ. Both stand on the bed, centered, as every version does.
pub fn compare(was: &Solid, now: &Solid) -> Said<Value> {
    let open = || "the surface is not closed".to_owned();
    let (a, b) = (Body::of(was).ok_or_else(open)?, Body::of(now).ok_or_else(open)?);
    let both = a.shared(&b).volume();
    let share = both / (a.volume() + b.volume() - both).max(1e-9);
    let mut out = Obj::new();
    out.insert("match_percent".into(), json!(round(100.0 * share, 1)));
    out.insert("size_before_mm".into(), list(&extents(was), 2));
    out.insert("size_now_mm".into(), list(&extents(now), 2));
    let least = 0.0005 * a.volume();
    for (word, s) in [("missing", a.without(&b)), ("extra", b.without(&a))] {
        out.insert(word.into(), spots(&s, least));
    }
    Ok(out.into())
}

/// The biggest lumps of a difference.
fn spots(s: &Body, least: f64) -> Value {
    let sized = s.lumps().into_iter().map(|p| (p.volume(), p)).filter(|p| p.0 > least);
    let mut all: Vec<(f64, (V, V))> = sized.map(|(v, p)| (round(v, 1), p.solid().size())).collect();
    all.sort_by(|(v, (a, _)), (w, (b, _))| {
        w.total_cmp(v)
            .then(round(a[0], 2).total_cmp(&round(b[0], 2)))
            .then(round(a[1], 2).total_cmp(&round(b[1], 2)))
    });
    let shown = all.iter().take(5);
    shown
        .map(|(v, (lo, hi))| json!({"volume_mm3": v, "from": list(lo, 2), "to": list(hi, 2)}))
        .collect()
}
