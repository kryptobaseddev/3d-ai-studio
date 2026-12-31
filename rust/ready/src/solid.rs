//! Is it a solid that can be printed? Mends what is easy to mend, then measures (`harness/studio3d/validate.py`).

use crate::hull::{V, cross, dot, face, less};
use parry3d_f64::{
    math::Vector,
    query::{Ray, RayCast},
    shape::TriMesh,
};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    f64::consts::PI,
    panic,
};
use studio3d_spools::py::{Obj, round, text};

/// Closer than this is the same place.
const SAME: f64 = 1e-8;
/// A ray starts on the surface; what it meets sooner than this is where it started.
const START: f64 = 1e-5;
const SAMPLES: usize = 2000;
/// Faces this close to the plate rest on it.
const ON_PLATE: f64 = 0.6;
const FILAMENT_AREA: f64 = PI * 0.875 * 0.875;

pub type Face = [i64; 3];
pub type Edge = (i64, i64);

#[derive(Clone)]
pub struct Solid {
    pub points: Vec<V>,
    pub faces: Vec<Face>,
}

/// Every edge as (its two corners in order, its place in the list of faces), sorted.
pub struct Edges(pub Vec<(Edge, usize)>);

impl Edges {
    pub fn of(faces: &[Face]) -> Self {
        let mut all: Vec<(Edge, usize)> = faces
            .par_iter()
            .enumerate()
            .flat_map_iter(|(n, f)| {
                (0..3).map(move |k| {
                    let (a, b) = (f[k], f[(k + 1) % 3]);
                    ((a.min(b), a.max(b)), n * 3 + k)
                })
            })
            .collect();
        all.par_sort_unstable();
        Self(all)
    }

    pub fn groups(&self) -> impl Iterator<Item = &[(Edge, usize)]> {
        self.0.chunk_by(|a, b| a.0 == b.0)
    }

    pub fn pairs(&self) -> impl Iterator<Item = (usize, usize)> {
        self.groups().filter(|g| g.len() == 2).map(|g| (g[0].1, g[1].1))
    }
}

pub fn start(faces: &[Face], e: usize) -> i64 {
    faces[e / 3][e % 3]
}

pub fn end(faces: &[Face], e: usize) -> i64 {
    faces[e / 3][(e + 1) % 3]
}

/// The set a corner belongs to.
pub struct Sets(pub Vec<usize>);

impl Sets {
    pub fn find(&mut self, mut a: usize) -> usize {
        while self.0[a] != a {
            self.0[a] = self.0[self.0[a]];
            a = self.0[a];
        }
        a
    }

    pub fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        self.0[a.max(b)] = a.min(b);
    }
}

impl Solid {
    pub fn corners(&self, f: &Face) -> [&V; 3] {
        f.map(|i| &self.points[i as usize])
    }

    /// Keeps these faces, and only the corners they use, in their order.
    fn tidy(&mut self) {
        let mut to = vec![-1i64; self.points.len()];
        for i in self.faces.iter().flatten() {
            to[*i as usize] = 0;
        }
        let mut n = 0;
        let mut kept = vec![];
        for (t, p) in to.iter_mut().zip(&self.points) {
            if *t == 0 {
                *t = n;
                n += 1;
                kept.push(*p);
            }
        }
        for i in self.faces.iter_mut().flatten() {
            *i = to[*i as usize];
        }
        self.points = kept;
    }

    /// Corners in the same place become one.
    pub fn merge(&mut self) {
        let mut seen: HashMap<[i64; 3], i64> = HashMap::with_capacity(self.points.len());
        let mut used = vec![false; self.points.len()];
        for i in self.faces.iter().flatten() {
            used[*i as usize] = true;
        }
        let to: Vec<i64> = (0..self.points.len())
            .map(|n| {
                let key = self.points[n].map(|x| (x * 1e8).round_ties_even() as i64);
                if used[n] {
                    *seen.entry(key).or_insert(n as i64)
                } else {
                    n as i64
                }
            })
            .collect();
        for i in self.faces.iter_mut().flatten() {
            *i = to[*i as usize];
        }
        self.tidy();
    }

    /// Not a line or a dot.
    fn is_flat(&self, f: &Face) -> bool {
        let p = self.corners(f);
        let (_, area) = face(p);
        [less(p[1], p[0]), less(p[2], p[0])].iter().any(|e| {
            let long = dot(e, e).sqrt();
            // written so that a corner that is no number counts as flat
            !(long > SAME && area * 2.0 / long > SAME)
        })
    }

    /// Neighbours look the same way out, as most of their piece does.
    pub fn wind(&mut self) {
        let edges = Edges::of(&self.faces);
        if edges.pairs().all(|(a, b)| end(&self.faces, a) == start(&self.faces, b)) {
            return;
        }
        let mut next: Vec<Vec<(usize, Edge)>> = vec![vec![]; self.faces.len()];
        for g in edges.groups().filter(|g| g.len() == 2) {
            let (a, b) = (g[0].1 / 3, g[1].1 / 3);
            next[a].push((b, g[0].0));
            next[b].push((a, g[0].0));
        }
        let goes = |f: &Face, e: Edge| (0..3).any(|k| (f[k], f[(k + 1) % 3]) == e);
        let mut done = vec![false; self.faces.len()];
        for first in 0..self.faces.len() {
            if done[first] {
                continue;
            }
            done[first] = true;
            let (mut line, mut piece, mut turned) = (VecDeque::from([first]), vec![first], 0);
            while let Some(f) = line.pop_front() {
                for &(n, e) in &next[f] {
                    if done[n] {
                        continue;
                    }
                    done[n] = true;
                    if goes(&self.faces[f], e) == goes(&self.faces[n], e) {
                        self.faces[n].reverse();
                        turned += 1;
                    }
                    line.push_back(n);
                    piece.push(n);
                }
            }
            if turned * 2 > piece.len() {
                piece.iter().for_each(|n| self.faces[*n].reverse()); // the first was the odd one
            }
        }
    }

    /// (every edge has two faces, and those agree on what is outside)
    pub fn closed(&self) -> (bool, bool) {
        let edges = Edges::of(&self.faces);
        let (mut two, mut agree) = (0, true);
        for (a, b) in edges.pairs() {
            two += 2;
            agree &= end(&self.faces, a) == start(&self.faces, b);
        }
        (!self.faces.is_empty() && two == edges.0.len(), agree)
    }

    pub fn volume(&self) -> f64 {
        // counted from about its middle: exact far from the origin too, and an open shape keeps its number when it is moved
        let some = self.faces.iter().step_by(self.faces.len() / 10 + 1).flatten();
        let (lo, hi) = some
            .map(|i| self.points[*i as usize][0])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
        let middle = (lo + hi) / 2.0;
        let each = self.faces.iter().map(|f| {
            let p = self.corners(f);
            cross(&less(p[1], p[0]), &less(p[2], p[0]))[0] * (p[0][0] + p[1][0] + p[2][0] - 3.0 * middle)
        });
        each.sum::<f64>() / 6.0
    }

    /// Closes holes with three or four corners.
    fn fill(&mut self) {
        let edges = Edges::of(&self.faces);
        let open: Vec<Edge> = edges
            .groups()
            .filter(|g| g.len() == 1)
            .map(|g| (start(&self.faces, g[0].1), end(&self.faces, g[0].1)))
            .collect();
        let given: HashSet<Edge> = open.iter().copied().collect();
        for hole in holes(&open) {
            let new = match hole[..] {
                [a, b, c] => vec![[a, b, c]],
                [a, b, c, d] => {
                    // along the diagonal that makes the smaller patch: the other one can fold over itself
                    let (one, other) = ([[a, b, c], [c, d, a]], [[b, c, d], [d, a, b]]);
                    let area = |t: &[Face; 2]| t.iter().map(|f| face(self.corners(f)).1).sum::<f64>();
                    if area(&other) < area(&one) - SAME { other } else { one }.to_vec()
                }
                _ => continue,
            };
            for mut f in new {
                if (0..3).any(|k| given.contains(&(f[k], f[(k + 1) % 3]))) {
                    f.reverse();
                }
                self.faces.push(f);
            }
        }
    }

    /// Mends it, and says what was done.
    pub fn repair(&mut self) -> Obj {
        let before = self.faces.len();
        let mut did = Obj::new();
        self.merge();
        let good: Vec<Face> = self.faces.iter().filter(|f| !self.is_flat(f)).copied().collect();
        if good.len() < before {
            did.insert("removed_degenerate".into(), json!(before - good.len()));
        }
        let mut seen = HashSet::with_capacity(good.len());
        self.faces = good
            .into_iter()
            .filter(|f| {
                let mut key = *f;
                key.sort_unstable();
                seen.insert(key)
            })
            .collect();
        self.tidy();
        self.wind();
        let closed = self.closed().0;
        if closed && self.volume() < 0.0 {
            self.faces.iter_mut().for_each(|f| f.reverse());
        }
        if !closed {
            if self.faces.len() >= 3 {
                self.fill();
            }
            did.insert("filled_holes".into(), json!(true));
        }
        did.insert("faces_before".into(), json!(before));
        did.insert("faces_after".into(), json!(self.faces.len()));
        did
    }

    /// Loose pieces.
    pub fn pieces(&self) -> usize {
        let mut sets = Sets((0..self.points.len()).collect());
        for f in &self.faces {
            sets.join(f[0] as usize, f[1] as usize);
            sets.join(f[1] as usize, f[2] as usize);
        }
        (0..self.points.len()).filter(|i| sets.find(*i) == *i).count()
    }

    pub fn size(&self) -> (V, V) {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in self.faces.iter().flatten().map(|i| &self.points[*i as usize]) {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
        (lo, hi)
    }

    /// How thick the walls are: from many places on the surface straight in, to the other side.
    fn walls(&self, normals: &[V], areas: &[f64]) -> Value {
        let none = json!({"available": false});
        let mut upto = 0.0;
        let upto: Vec<f64> = areas
            .iter()
            .map(|a| {
                upto += a;
                upto
            })
            .collect();
        let Some(all) = upto.last().filter(|a| **a > 0.0) else {
            return none;
        };
        let mut dice = Dice::new();
        let picks: Vec<usize> = (0..SAMPLES)
            .map(|_| {
                let at = dice.roll() * all;
                upto.partition_point(|u| *u < at).min(areas.len() - 1)
            })
            .collect();
        let rays: Vec<(usize, V)> = picks
            .into_iter()
            .map(|n| {
                let (mut a, mut b) = (dice.roll(), dice.roll());
                if a + b > 1.0 {
                    (a, b) = ((a - 1.0).abs(), (b - 1.0).abs());
                }
                let p = self.corners(&self.faces[n]);
                let (u, v) = (less(p[1], p[0]), less(p[2], p[0]));
                (n, [0, 1, 2].map(|i| p[0][i] + (u[i] * a + v[i] * b)))
            })
            .collect();
        let points = self.points.iter().map(|p| Vector::new(p[0], p[1], p[2])).collect();
        let faces = self.faces.iter().map(|f| f.map(|i| i as u32)).collect();
        let Some(shape) = panic::catch_unwind(|| TriMesh::new(points, faces).ok()).ok().flatten() else {
            return none;
        };
        let mut thick: Vec<f64> = rays
            .par_iter()
            .filter_map(|(n, p)| {
                let way = normals[*n].map(|x| -x);
                let from = [0, 1, 2].map(|i| p[i] + way[i] * START);
                let ray = Ray::new(
                    Vector::new(from[0], from[1], from[2]),
                    Vector::new(way[0], way[1], way[2]),
                );
                shape.cast_local_ray(&ray, f64::MAX, false).map(|t| t + START)
            })
            .filter(|t| t.is_finite())
            .collect();
        if thick.is_empty() {
            return none;
        }
        thick.sort_unstable_by(f64::total_cmp);
        let part = |q: f64| {
            let at = q * (thick.len() - 1) as f64;
            let (lo, hi) = (thick[at.floor() as usize], thick[at.ceil() as usize]);
            round(lo + (hi - lo) * at.fract(), 3)
        };
        json!({"available": true, "method": "ray", "min": part(0.0), "p01": part(0.01), "p05": part(0.05), "median": part(0.5), "n_samples": thick.len()})
    }

    /// What hangs too flat over the air, printed the way it lies.
    fn hangs(&self, normals: &[V], areas: &[f64], limit: f64) -> Value {
        let floor = self.size().0[2];
        let (mut down, mut flagged, mut steepest, mut rests) = (0.0, 0.0, 0.0f64, false);
        for ((f, n), area) in self.faces.iter().zip(normals).zip(areas) {
            let top = self.corners(f).iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
            if top <= floor + ON_PLATE {
                rests = true;
            } else if -n[2] > 1e-6 {
                let angle = (-n[2]).min(1.0).asin().to_degrees();
                down += area;
                steepest = steepest.max(angle);
                if angle > limit {
                    flagged += area;
                }
            }
        }
        json!({
            "limit_deg": limit,
            "steepest_overhang_deg": round(steepest, 1),
            "overhang_area_mm2": round(flagged, 1),
            "overhang_fraction": if down > 0.0 { round(flagged / down, 3) } else { 0.0 },
            "bed_contact_excluded": rests,
            "needs_support": flagged > 0.5,
        })
    }
}

/// Loops of open edges. Where several meet in a corner, the ones a walk through them finds.
pub fn holes(open: &[Edge]) -> Vec<Vec<i64>> {
    let mut next: HashMap<i64, Vec<i64>> = HashMap::new();
    for &(a, b) in open {
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    let mut left: Vec<i64> = next.keys().copied().collect();
    left.sort_unstable();
    let mut seen: HashSet<i64> = HashSet::new();
    let mut found = vec![];
    for root in left {
        if !seen.insert(root) {
            continue;
        }
        // Paton's way: a tree over the corners; each edge outside it closes one loop
        let mut before: HashMap<i64, i64> = HashMap::from([(root, root)]);
        let mut used: HashMap<i64, HashSet<i64>> = HashMap::from([(root, HashSet::new())]);
        let mut stack = vec![root];
        while let Some(z) = stack.pop() {
            for &n in &next[&z] {
                if seen.insert(n) {
                    before.insert(n, z);
                    stack.push(n);
                    used.insert(n, HashSet::from([z]));
                } else if n != z && !used[&z].contains(&n) {
                    let mut loop_ = vec![n, z];
                    let mut p = before[&z];
                    while !used[&n].contains(&p) && p != before[&p] {
                        loop_.push(p);
                        p = before[&p];
                    }
                    loop_.push(p);
                    found.push(loop_);
                    if let Some(u) = used.get_mut(&n) {
                        u.insert(z);
                    }
                }
            }
        }
    }
    found
}

/// The same numbers numpy's `default_rng(0).random()` gives, so that both versions look at the same places. (PCG64, by Melissa O'Neill)
struct Dice(u128);

impl Dice {
    const TIMES: u128 = 0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645;
    const PLUS: u128 = 0x418D_DADB_3AF7_1A82_5881_33BC_4478_73A9;

    fn new() -> Self {
        Self(0x1AA1_B534_5996_452D_0958_5EB7_A695_61E3)
    }

    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(Self::TIMES).wrapping_add(Self::PLUS);
        let x = ((self.0 >> 64) as u64 ^ self.0 as u64).rotate_right((self.0 >> 122) as u32);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// What the report depends on, besides the shape.
pub struct Ask {
    pub profile: String,
    pub min_wall: f64,
    pub overhang: f64,
    pub material: String,
    pub multicolor: bool,
    pub bed: Vec<Value>,
    pub repair: bool,
    pub pieces: i64,
    /// a real slice, when there was one
    pub sliced: Option<Obj>,
}

/// The report on a shape: `{print_ready, score, dimensions, metrics, issues, warnings, suggestions}`.
pub fn check(s: &mut Solid, ask: &Ask) -> Obj {
    let mut metrics = Obj::new();
    if ask.repair {
        metrics.insert("repair".into(), s.repair().into());
    }
    let known: Vec<(V, f64)> = s.faces.par_iter().map(|f| face(s.corners(f))).collect();
    let (normals, areas): (Vec<V>, Vec<f64>) = known.into_iter().unzip();
    let edges = Edges::of(&s.faces);
    let (mut unique, mut broken) = (0i64, 0i64);
    for g in edges.groups() {
        unique += 1;
        broken += i64::from(g.len() != 2);
    }
    let used = s.faces.iter().flatten().collect::<HashSet<_>>().len() as i64;
    let (tight, wound) = s.closed();
    let volume = s.volume();
    let solid = tight && wound && volume.is_finite() && volume > 0.0;
    let volume = volume.abs();
    let euler = used - unique + s.faces.len() as i64;
    let pieces = s.pieces() as i64;
    let genus = ((pieces as f64 - euler as f64 / 2.0).round_ties_even() as i64).max(0);
    let whole = pieces <= ask.pieces.max(1);
    let d1 = tight && wound && solid && broken == 0;

    let (mut issues, mut warnings, mut suggestions): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    if !tight {
        issues.push("D1: mesh is not watertight (open holes) — slicer will warn/repair".into());
    }
    if !wound {
        issues.push("D1: inconsistent face winding/normals — normals not all outward".into());
    }
    if broken > 0 {
        issues.push(format!("D1: {broken} non-manifold edges detected"));
    }
    if !whole {
        issues.push(format!(
            "D1: model is in {pieces} disconnected pieces (expected ≤ {}) — parts are detached/levitating, not one solid; \
             union them or increase overlap so they fuse",
            ask.pieces
        ));
    }
    let (lo, hi) = s.size();
    let size = [0, 1, 2].map(|a| round(hi[a] - lo[a], 2));
    let weighs = crate::slice::weight(&ask.material);
    for (k, v) in [
        ("bbox_mm", json!(size)),
        ("volume_mm3", json!(round(volume, 2))),
        ("surface_area_mm2", json!(round(areas.iter().sum(), 2))),
        ("triangles", json!(s.faces.len())),
        ("vertices", json!(s.points.len())),
        ("est_mass_g_solid", json!(round(volume / 1000.0 * weighs, 2))),
        ("est_filament_m_solid", json!(round(volume / FILAMENT_AREA / 1000.0, 2))),
        ("material", json!(ask.material)),
        ("printer_profile", json!(ask.profile)),
        ("watertight", json!(tight)),
    ] {
        metrics.insert(k.into(), v);
    }
    let wall = s.walls(&normals, &areas);
    let hang = s.hangs(&normals, &areas, ask.overhang);
    let fits = size
        .iter()
        .zip(&ask.bed)
        .all(|(e, b)| *e <= b.as_f64().unwrap_or(0.0) + 1e-6);
    let thin = wall["p05"].as_f64();
    if let Some(t) = thin.filter(|t| *t < ask.min_wall) {
        warnings.push(format!(
            "D3: thinnest walls ~{}mm are below the {}mm minimum for {} — thin features may fail to print",
            text(&json!(t)),
            text(&json!(ask.min_wall)),
            ask.profile
        ));
    }
    let d3 = fits && thin.is_none_or(|t| t >= ask.min_wall * 0.9);
    let list = |v: &[Value]| format!("[{}]", v.iter().map(text).collect::<Vec<_>>().join(", "));
    if !fits {
        issues.push(format!(
            "D3: model {}mm exceeds the build volume {}mm — scale down or split",
            list(&size.map(|x| json!(x))),
            list(&ask.bed)
        ));
    }
    if hang["needs_support"] == true {
        suggestions.push(format!(
            "D3: steep overhangs (up to {}deg) — enable supports or reorient on the bed",
            text(&hang["steepest_overhang_deg"])
        ));
    }
    let mut d2 = json!({
        "pass": d1,
        "method": "proxy",
        "rationale": "watertight + manifold + valid volume opens cleanly in Bambu Studio/PrusaSlicer",
    });
    for (k, v) in ask.sliced.iter().flatten() {
        d2[k] = v.clone();
    }
    let d2_pass = d2["pass"] == true;
    if d2["method"] == "slice" {
        if !d2["filament_g"].is_null() {
            metrics.insert("filament_g_sliced".into(), d2["filament_g"].clone());
        }
        if d2["print_time"].as_str().is_some_and(|t| !t.is_empty()) {
            metrics.insert("print_time".into(), d2["print_time"].clone());
        }
    }
    if ask.multicolor {
        suggestions.push("D4: multicolor model — export 3MF to preserve AMS color mapping".into());
    }
    metrics.insert(
        "kernel_metrics".into(),
        json!({
            "watertight": tight,
            "manifold": d1,
            "non_manifold_edges": broken,
            "euler_number": euler,
            "genus": genus,
            "n_components": pieces,
            "expected_components": ask.pieces,
            "single_connected": whole,
            "volume_mm3": round(volume, 2),
            "bbox_mm": size,
            "triangles": s.faces.len(),
            "wall_p05_mm": thin,
            "min_wall_required_mm": ask.min_wall,
            "steepest_overhang_deg": hang["steepest_overhang_deg"],
            "overhang_needs_support": hang["needs_support"],
            "bed_fit": fits,
        }),
    );
    let dimensions = json!({
        "D1_mesh_integrity": {
            "pass": d1,
            "watertight": tight,
            "winding_consistent": wound,
            "is_volume": solid,
            "non_manifold_edges": broken,
            "self_intersections": null,
            "euler_number": euler,
            "n_components": pieces,
            "expected_components": ask.pieces,
            "single_connected": whole,
            "genus": genus,
        },
        "D3_print_geometry": {
            "pass": d3,
            "min_wall_required_mm": ask.min_wall,
            "bed_fit": fits,
            "bed_mm": ask.bed,
            "overhang_needs_support": hang["needs_support"],
            "steepest_overhang_deg": hang["steepest_overhang_deg"],
        },
        "D2_slicer_pass": d2,
        "D4_workflow": {
            "pass": true,
            "units": "mm",
            "recommended_format": if ask.multicolor { "3mf" } else { "stl" },
            "note": if ask.multicolor {
                "3MF carries color/material/AMS mapping; STL is geometry-only"
            } else {
                "single-color: STL is universally supported; 3MF still recommended for Bambu"
            },
        },
    });
    metrics.insert("wall_thickness".into(), wall);
    metrics.insert("overhang".into(), hang);
    let first = match (d1 && whole, tight && whole) {
        (true, _) => 45,
        (_, true) => 20,
        _ => 0,
    };
    let third = match (d3, fits) {
        (true, _) => 20,
        (_, true) => 10,
        _ => 0,
    };
    let score = first + if d2_pass { 25 } else { 0 } + third + 10;
    let report = json!({
        "print_ready": d1 && whole && d2_pass && fits,
        "score": score,
        "dimensions": dimensions,
        "metrics": metrics,
        "issues": issues,
        "warnings": warnings,
        "suggestions": suggestions,
    });
    report.as_object().cloned().unwrap_or_default()
}
