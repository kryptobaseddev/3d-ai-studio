//! What the tools are built from (`harness/studio3d/tools/shapes.py`). Millimeters, z up. Solids sit on z=0 unless said otherwise.

use crate::Said;
use manifold3d::{CrossSection, FillRule, JoinType, Manifold};
use std::{
    f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2, TAU},
    ops::{Add, BitXor, Sub},
};

/// Straight lines in a circle.
pub const SEG: i32 = 96;

/// A solid.
#[derive(Clone)]
pub struct M(Manifold);

/// A flat shape.
#[derive(Clone)]
pub struct C(CrossSection);

macro_rules! ops {
    ($t:ident) => {
        impl Add for $t {
            type Output = Self;
            fn add(self, other: Self) -> Self {
                Self(self.0.union(&other.0))
            }
        }
        impl Sub for $t {
            type Output = Self;
            fn sub(self, other: Self) -> Self {
                Self(self.0.difference(&other.0))
            }
        }
        impl BitXor for $t {
            type Output = Self;
            fn bitxor(self, other: Self) -> Self {
                Self(self.0.intersection(&other.0))
            }
        }
    };
}
ops!(M);
ops!(C);

/// Everything as one.
pub fn join(all: impl IntoIterator<Item = M>) -> M {
    let all: Vec<Manifold> = all.into_iter().map(|m| m.0).filter(|m| !m.is_empty()).collect();
    M(Manifold::batch_union(&all))
}

pub fn join_flat(all: impl IntoIterator<Item = C>) -> C {
    let all: Vec<CrossSection> = all.into_iter().map(|c| c.0).filter(|c| !c.is_empty()).collect();
    C(CrossSection::batch_union(&all))
}

impl M {
    pub fn none() -> Self {
        Self(Manifold::empty())
    }

    pub fn at(&self, x: f64, y: f64, z: f64) -> Self {
        Self(self.0.translate(x, y, z))
    }

    pub fn up(&self, z: f64) -> Self {
        self.at(0.0, 0.0, z)
    }

    /// Degrees round x, then y, then z.
    pub fn turn(&self, x: f64, y: f64, z: f64) -> Self {
        Self(self.0.rotate(x, y, z))
    }

    /// Lifts a flat plate so that its picture faces the front.
    pub fn stand(&self) -> Self {
        self.turn(90.0, 0.0, 0.0)
    }

    /// Something drawn as seen from the side, now along x.
    pub fn along_x(&self) -> Self {
        self.turn(90.0, 0.0, 90.0)
    }

    /// Four columns: where x, y and z go, and the shift.
    pub fn moved(&self, m: &[[f64; 3]; 4]) -> Self {
        let mut flat = [0.0; 12];
        for (to, from) in flat.iter_mut().zip(m.iter().flatten()) {
            *to = *from;
        }
        Self(self.0.transform(&flat))
    }

    pub fn scale(&self, x: f64, y: f64, z: f64) -> Self {
        Self(self.0.scale(x, y, z))
    }

    pub fn simplify(&self, off: f64) -> Self {
        Self(self.0.simplify(off))
    }

    /// Without what is behind a plane, `off` from the middle.
    pub fn trim(&self, front: [f64; 3], off: f64) -> Self {
        Self(self.0.trim_by_plane(front, off))
    }

    /// The other hand of it: what was in front along this axis is now behind.
    pub fn flip(&self, axis: [f64; 3]) -> Self {
        Self(self.0.mirror(axis))
    }

    /// Its outline at a height.
    pub fn slice(&self, z: f64) -> C {
        C(self.0.slice_to_cross_section(z))
    }

    pub fn hull_points(points: &[[f64; 3]]) -> Self {
        Self(Manifold::hull_pts(points))
    }

    pub fn volume(&self) -> f64 {
        self.0.volume()
    }

    /// What is above this height.
    pub fn above(&self, z: f64) -> Self {
        Self(self.0.trim_by_plane([0.0, 0.0, 1.0], z))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The rubber band round them all.
    pub fn hull(all: &[Self]) -> Self {
        Self(Manifold::batch_hull(
            &all.iter().map(|m| m.0.clone()).collect::<Vec<_>>(),
        ))
    }

    pub fn top(&self) -> f64 {
        self.0.bounding_box().map_or(0.0, |b| b.max()[2])
    }

    pub fn bottom(&self) -> f64 {
        self.0.bounding_box().map_or(0.0, |b| b.min()[2])
    }

    /// How many loose pieces it has.
    /// Like `warp`, with all the corners at once. `fine` may be endless, for no new ones.
    pub fn warp_all(&self, fine: f64, f: impl FnOnce(&[[f64; 3]]) -> Vec<[f64; 3]>) -> Self {
        let from = if fine.is_finite() {
            self.finer(fine)
        } else {
            self.clone()
        };
        Self(from.0.warp_batch(|v| {
            let new = f(v);
            v.copy_from_slice(&new);
        }))
    }

    /// With no edge longer than this.
    pub fn finer(&self, fine: f64) -> Self {
        Self(self.0.refine_to_length(fine))
    }

    pub fn area(&self) -> f64 {
        self.0.surface_area()
    }

    /// The body where `f` is more than `level`, between two corners.
    pub fn where_above(
        f: impl Fn(f64, f64, f64) -> f64 + Sync,
        space: ([f64; 3], [f64; 3]),
        fine: f64,
        level: f64,
    ) -> Self {
        Self(Manifold::from_sdf(f, space, fine, level, -1.0))
    }

    pub fn triangles(&self) -> usize {
        self.0.num_tri()
    }

    /// Standing on the plate, in the middle.
    pub fn center(&self) -> Self {
        let b = self.bounds();
        self.at(-(b[0] + b[3]) / 2.0, -(b[1] + b[4]) / 2.0, -b[2])
    }

    pub fn size(&self) -> [f64; 3] {
        let b = self.bounds();
        [b[3] - b[0], b[4] - b[1], b[5] - b[2]]
    }

    /// The lowest x, y and z and the highest.
    pub fn bounds(&self) -> [f64; 6] {
        self.0.bounding_box().map_or([0.0; 6], |b| {
            let ([x0, y0, z0], [x1, y1, z1]) = (b.min(), b.max());
            [x0, y0, z0, x1, y1, z1]
        })
    }

    pub fn split(&self) -> Vec<Self> {
        self.0.decompose().into_iter().map(Self).collect()
    }

    /// How many loose bodies it is.
    pub fn pieces(&self) -> usize {
        self.0.decompose().len()
    }

    /// Moves every corner, after making its faces small enough to bend.
    pub fn warp(&self, fine: f64, f: impl Fn(f64, f64, f64) -> [f64; 3]) -> Self {
        Self(self.0.refine_to_length(fine).warp(f))
    }

    /// Bends a flat solid round a cylinder: x goes round, y goes up, z goes outward. `radius` is asked for every height, for a cone.
    pub fn wrap(&self, radius: impl Fn(f64) -> f64) -> Self {
        self.warp(1.5, |x, y, z| {
            let base = radius(y);
            let (a, r) = (x / base, base + z);
            [r * a.sin(), -r * a.cos(), y]
        })
    }

    /// (corners, faces)
    pub fn mesh(&self) -> (Vec<[f64; 3]>, Vec<[i64; 3]>) {
        let (points, wide, faces) = self.0.to_mesh_f64();
        (
            points.chunks_exact(wide.max(3)).map(|p| [p[0], p[1], p[2]]).collect(),
            faces.as_chunks::<3>().0.iter().map(|f| f.map(|i| i as i64)).collect(),
        )
    }

    /// From a closed surface, whichever way its faces were wound.
    pub fn from_mesh(points: &[[f64; 3]], mut faces: Vec<[u64; 3]>) -> Said<Self> {
        let volume: f64 = faces
            .iter()
            .map(|f| {
                let [a, b, c] = f.map(|i| points[i as usize]);
                a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0])
            })
            .sum();
        if volume < 0.0 {
            faces.iter_mut().for_each(|f| f.reverse());
        }
        match Manifold::from_mesh_f64(&points.concat(), 3, &faces.concat()) {
            Ok(m) if !m.is_empty() => Ok(Self(m)),
            _ => Err("the surface is not closed".into()),
        }
    }
}

impl C {
    pub fn none() -> Self {
        Self(CrossSection::empty())
    }

    pub fn at(&self, x: f64, y: f64) -> Self {
        Self(self.0.translate(x, y))
    }

    pub fn turn(&self, degrees: f64) -> Self {
        Self(self.0.rotate(degrees))
    }

    pub fn scale(&self, x: f64, y: f64) -> Self {
        Self(self.0.scale(x, y))
    }

    /// Left becomes right.
    pub fn mirror(&self) -> Self {
        Self(self.0.mirror(1.0, 0.0))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn pieces(&self) -> Vec<Self> {
        self.0.decompose().into_iter().map(Self).collect()
    }

    pub fn area(&self) -> f64 {
        self.0.area()
    }

    /// [left, bottom, right, top]
    pub fn bounds(&self) -> [f64; 4] {
        let b = self.0.bounds();
        let (lo, hi) = (b.min(), b.max());
        [lo[0], lo[1], hi[0], hi[1]]
    }

    pub fn size(&self) -> (f64, f64) {
        let [x0, y0, x1, y1] = self.bounds();
        (x1 - x0, y1 - y0)
    }

    pub fn center(&self) -> Self {
        let [x0, y0, x1, y1] = self.bounds();
        self.at(-(x0 + x1) / 2.0, -(y0 + y1) / 2.0)
    }

    /// As wide as this, in proportion, centered.
    pub fn fit(&self, w: f64) -> Self {
        let k = w / self.size().0;
        self.center().scale(k, k)
    }

    /// As large as goes in this, in proportion, centered.
    pub fn fit_in(&self, w: f64, h: f64) -> Self {
        let (x, y) = self.size();
        let k = (w / x).min(h / y);
        self.center().scale(k, k)
    }

    pub fn simplify(&self, off: f64) -> Self {
        Self(self.0.simplify(off))
    }

    /// Wider all round by this much, with round corners. Below zero: narrower.
    pub fn grow(&self, by: f64) -> Self {
        Self(self.0.offset(by, JoinType::Round, 2.0, 48))
    }

    /// Swept round the z axis, starting from x. The drawing's up is z.
    pub fn revolve(&self, degrees: f64) -> M {
        M(Manifold::revolve(&self.0, SEG, degrees))
    }

    /// Without its holes.
    pub fn fill(&self) -> Self {
        let solid = |p: Vec<[f64; 2]>| C(CrossSection::from_polygons_with_fill_rule(&[p], FillRule::NonZero));
        join_flat(self.0.to_polygons().into_iter().map(|p| {
            let back = p.iter().rev().copied().collect();
            solid(p) + solid(back)
        }))
    }

    /// `h` high.
    pub fn ext(&self, h: f64) -> M {
        if self.is_empty() || h <= 0.0 {
            return M::none();
        }
        M(Manifold::extrude(&self.0, h))
    }

    /// `h` high, starting at `z`.
    pub fn ext_at(&self, h: f64, z: f64) -> M {
        self.ext(h).up(z)
    }

    pub fn hull(all: &[Self]) -> Self {
        Self(CrossSection::batch_hull(
            &all.iter().map(|c| c.0.clone()).collect::<Vec<_>>(),
        ))
    }

    /// Its outlines, holes the other way round.
    pub fn lines(&self) -> Vec<Vec<[f64; 2]>> {
        self.0.to_polygons()
    }

    /// Outlines where every second one is a hole, whichever way they turn.
    pub fn even_odd(all: &[Vec<[f64; 2]>]) -> Self {
        Self(CrossSection::from_polygons_with_fill_rule(all, FillRule::EvenOdd))
    }

    pub fn from_lines(all: &[Vec<[f64; 2]>]) -> Self {
        Self(CrossSection::from_polygons_with_fill_rule(all, FillRule::NonZero))
    }
}

/// As numpy does it, so that both versions work with the very same numbers.
pub fn steps(from: f64, to: f64, n: usize) -> Vec<f64> {
    let step = (to - from) / (n.max(2) - 1) as f64;
    let mut out: Vec<f64> = (0..n).map(|i| from + i as f64 * step).collect();
    if n > 1 {
        out[n - 1] = to;
    }
    out
}

// ---- flat shapes

pub fn circle(d: f64) -> C {
    circle_of(d, SEG)
}

pub fn circle_of(d: f64, seg: i32) -> C {
    C(CrossSection::circle(d / 2.0, seg))
}

pub fn rect(w: f64, h: f64, r: f64) -> C {
    let r = r.min(w / 2.0 - 0.01).min(h / 2.0 - 0.01);
    if r <= 0.01 {
        return C(CrossSection::square(w, h, true));
    }
    let c = circle_of(2.0 * r, 48);
    let corners = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)];
    C::hull(&corners.map(|(x, y)| c.at(x * (w / 2.0 - r), y * (h / 2.0 - r))))
}

pub fn poly(points: &[(f64, f64)]) -> C {
    let p: Vec<[f64; 2]> = points.iter().map(|p| [p.0, p.1]).collect();
    C(CrossSection::from_simple_polygon_with_fill_rule(&p, FillRule::EvenOdd))
}

pub fn hull_of(points: &[(f64, f64)]) -> C {
    C(CrossSection::hull_simple_polygon(
        &points.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>(),
    ))
}

pub fn ngon(n: usize, turn: f64) -> C {
    let at = |i: usize| i as f64 * 2.0 * PI / n as f64 + turn;
    poly(&(0..n).map(|i| (at(i).cos(), at(i).sin())).collect::<Vec<_>>())
}

/// The points and the same ones on the other side, back from the last but one.
fn both_sides(p: &[(f64, f64)]) -> C {
    let back = p.iter().rev().skip(1).map(|(x, y)| (-x, *y));
    poly(&p.iter().copied().chain(back).collect::<Vec<_>>())
}

fn curve(n: usize, f: impl Fn(f64) -> (f64, f64)) -> C {
    poly(&(0..n).map(|i| f(i as f64 * (TAU / n as f64))).collect::<Vec<_>>())
}

fn flower(n: usize, depth: f64) -> C {
    curve(40 * n, |t| {
        let r = 1.0 + depth * (n as f64 * t).cos();
        (r * t.cos(), r * t.sin())
    })
}

fn drop() -> C {
    curve(90, |t| (0.5 * t.sin() * (t / 2.0).sin().powf(1.4), 0.72 * t.cos()))
}

fn blobs(all: &[(f64, f64, f64)]) -> impl Iterator<Item = C> {
    all.iter().map(|(d, x, y)| circle(*d).at(*x, *y))
}

fn limb(d: f64, a: (f64, f64), e: f64, b: (f64, f64)) -> C {
    C::hull(&[circle(d).at(a.0, a.1), circle(e).at(b.0, b.1)])
}

fn drawn(kind: &str) -> Said<C> {
    Ok(match kind {
        "circle" => circle(1.0),
        "square" => rect(1.0, 1.0, 0.0),
        "rounded" => rect(1.0, 1.0, 0.14),
        "heart" => curve(120, |t| {
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            (16.0 * t.sin().powi(3), y)
        }),
        "star" => {
            let at = |i: usize| (if i % 2 == 1 { 0.48 } else { 1.0 }, i as f64 * PI / 5.0 + PI / 2.0);
            let points: Vec<_> = (0..10).map(at).map(|(r, a)| (r * a.cos(), r * a.sin())).collect();
            poly(&points).grow(0.04)
        }
        "hexagon" => ngon(6, 0.0),
        "octagon" => ngon(8, PI / 8.0),
        "flower" => flower(8, 0.1),
        "scallop" => flower(18, 0.035),
        "shield" => {
            let side: Vec<(f64, f64)> = steps(0.0, 1.0, 24)
                .iter()
                .map(|t| {
                    (
                        0.5 * (t * PI / 2.0).cos().max(0.0).powf(0.8),
                        -0.62 * (t * PI / 2.0).sin(),
                    )
                })
                .collect();
            let back = side.iter().rev().map(|(x, y)| (-x, *y));
            poly(
                &[(-0.5, 0.5), (0.5, 0.5)]
                    .into_iter()
                    .chain(side.iter().copied())
                    .chain(back)
                    .collect::<Vec<_>>(),
            )
        }
        "cloud" => {
            let puffs = [
                (0.5, -0.42, 0.0),
                (0.7, -0.1, 0.12),
                (0.56, 0.28, 0.06),
                (0.4, 0.55, -0.03),
            ];
            join_flat(blobs(&puffs).chain([rect(1.0, 0.3, 0.14).at(0.05, -0.11)]))
        }
        "tree" => both_sides(&[
            (0.09, 0.0),
            (0.09, 0.14),
            (0.5, 0.14),
            (0.27, 0.42),
            (0.4, 0.42),
            (0.19, 0.7),
            (0.28, 0.7),
            (0.0, 1.0),
        ])
        .grow(0.015),
        "stocking" => join_flat([
            rect(0.42, 0.16, 0.05).at(0.0, 0.92),
            rect(0.34, 0.8, 0.0).at(0.0, 0.5),
            limb(0.34, (0.0, 0.17), 0.3, (-0.36, 0.15)),
        ])
        .grow(0.005),
        "sweater" => both_sides(&[
            (0.30, 0.0),
            (0.30, 0.55),
            (0.55, 0.22),
            (0.72, 0.34),
            (0.42, 0.90),
            (0.14, 1.0),
            (0.0, 0.93),
        ])
        .grow(0.03),
        "mitten" => join_flat([
            rect(0.5, 0.85, 0.24).at(0.0, 0.1),
            limb(0.2, (0.2, -0.15), 0.2, (0.42, 0.14)),
            rect(0.56, 0.2, 0.05).at(0.0, -0.4),
        ]),
        "gingerbread" => {
            let limbs = [
                ((0.0, 0.52), (-0.36, 0.60)),
                ((0.0, 0.52), (0.36, 0.60)),
                ((0.0, 0.4), (-0.2, 0.12)),
                ((0.0, 0.4), (0.2, 0.12)),
            ];
            let body = blobs(&[(0.46, 0.0, 0.88), (0.36, 0.0, 0.45)]).collect::<Vec<_>>();
            join_flat(body.into_iter().chain(limbs.map(|(a, b)| limb(0.24, a, 0.24, b))))
        }
        "bone" => {
            let ends = [
                (0.34, -0.5, -0.14),
                (0.34, -0.5, 0.14),
                (0.34, 0.5, -0.14),
                (0.34, 0.5, 0.14),
            ];
            join_flat([rect(1.0, 0.3, 0.0)].into_iter().chain(blobs(&ends)))
        }
        "paw" => {
            let toe = circle(0.27).scale(0.85, 1.15);
            let toes = [(-0.42, 0.15), (-0.16, 0.4), (0.16, 0.4), (0.42, 0.15)].map(|(x, y)| toe.at(x, y));
            join_flat([circle(0.66).scale(1.05, 0.86).at(0.0, -0.18)].into_iter().chain(toes))
        }
        "cat" => join_flat([
            circle(1.0).scale(1.0, 0.86),
            poly(&[(-0.46, 0.15), (-0.42, 0.62), (-0.08, 0.42)]),
            poly(&[(0.46, 0.15), (0.42, 0.62), (0.08, 0.42)]),
        ]),
        "bear" => join_flat(blobs(&[(1.0, 0.0, 0.0), (0.42, -0.38, 0.40), (0.42, 0.38, 0.40)])),
        "drop" => drop(),
        "leaf" => {
            let half: Vec<(f64, f64)> = steps(-1.0, 1.0, 50)
                .iter()
                .map(|t| (0.42 * (1.0 - t * t).powf(0.8) * (1.0 - 0.25 * t), *t))
                .collect();
            let back = half.iter().rev().map(|(x, y)| (-x, *y));
            poly(&half.iter().copied().chain(back).collect::<Vec<_>>())
        }
        "fish" => circle(1.0).scale(1.0, 0.6) + poly(&[(0.38, 0.0), (0.78, 0.3), (0.7, 0.0), (0.78, -0.3)]),
        "house" => poly(&[(-0.5, -0.5), (0.5, -0.5), (0.5, 0.15), (0.0, 0.62), (-0.5, 0.15)]),
        "wine_glass" => join_flat([
            drop().scale(1.0, -0.55).at(0.0, 0.55) ^ rect(2.0, 0.75, 0.0).at(0.0, 0.5),
            rect(0.09, 0.8, 0.0).at(0.0, 0.02),
            rect(0.5, 0.08, 0.04).at(0.0, -0.4),
        ]),
        "martini_glass" => {
            let glass = [
                (-0.5, 0.6),
                (0.5, 0.6),
                (0.045, 0.05),
                (0.045, -0.4),
                (-0.045, -0.4),
                (-0.045, 0.05),
            ];
            poly(&glass) + rect(0.5, 0.08, 0.04).at(0.0, -0.4)
        }
        _ => return Err(format!("there is no shape called '{kind}'")),
    })
}

/// Every named outline.
pub const KINDS: [&str; 26] = [
    "circle",
    "square",
    "rounded",
    "heart",
    "star",
    "hexagon",
    "octagon",
    "flower",
    "scallop",
    "shield",
    "cloud",
    "tree",
    "stocking",
    "sweater",
    "mitten",
    "gingerbread",
    "bone",
    "paw",
    "cat",
    "bear",
    "drop",
    "leaf",
    "fish",
    "house",
    "wine_glass",
    "martini_glass",
];

/// A named outline, `w` wide and `h` high. It keeps its proportions, unless `stretch` says so or it is a plain one with a height.
pub fn shape(kind: &str, w: f64, h: Option<f64>, stretch: Option<bool>) -> Said<C> {
    if let ("rounded", Some(h)) = (kind, h) {
        return Ok(rect(w, h, w.min(h) * 0.14));
    }
    let plain = matches!(kind, "circle" | "square" | "rounded" | "scallop");
    let c = drawn(kind)?.center();
    let (x, y) = c.size();
    let tall = h.unwrap_or(w);
    if stretch.unwrap_or(plain && h.is_some()) {
        return Ok(c.scale(w / x, tall / y));
    }
    let k = (w / x).min(tall / y);
    Ok(c.scale(k, k))
}

/// A named outline as large as fits, keeping its proportions.
pub fn fitted(kind: &str, w: f64, h: f64) -> Said<C> {
    let c = drawn(kind)?.center();
    let (x, y) = c.size();
    let k = (w / x).min(h / y);
    Ok(c.scale(k, k))
}

// ---- solids

pub fn bx(w: f64, d: f64, h: f64, r: f64) -> M {
    rect(w, d, r).ext(h)
}

pub fn cyl(d: f64, h: f64) -> M {
    cone(d, h, d)
}

/// `d` wide at the bottom and `top` at the top.
pub fn cone(d: f64, h: f64, top: f64) -> M {
    cone_of(d, h, top, SEG)
}

pub fn cone_of(d: f64, h: f64, top: f64, seg: i32) -> M {
    M(Manifold::cylinder(h, d / 2.0, top / 2.0, seg, false))
}

pub fn ball(d: f64, seg: i32) -> M {
    M(Manifold::sphere(d / 2.0, seg))
}

/// With a rounded top edge, and bottom edge if asked, in steps finer than a print layer.
pub fn soft(c: &C, h: f64, edge: f64, bottom: bool) -> M {
    soft_in(c, h, edge, bottom, 0.2)
}

pub fn soft_in(c: &C, h: f64, edge: f64, bottom: bool, layer: f64) -> M {
    let edge = edge.min(h * if bottom { 0.5 } else { 0.95 });
    let n = 3.max((edge / layer * 1.5) as usize);
    let zs = steps(0.0, edge, n + 1);
    let mut slabs = vec![c.ext_at(
        h - edge * if bottom { 2.0 } else { 1.0 } + 0.001,
        if bottom { edge } else { 0.0 },
    )];
    for z in zs.windows(2) {
        let inset = edge - (edge.powi(2) - ((z[0] + z[1]) / 2.0).powi(2)).max(0.0).sqrt();
        let k = c.grow(-inset);
        if k.is_empty() {
            break;
        }
        slabs.push(k.ext_at(z[1] - z[0] + 0.001, h - edge + z[0]));
        if bottom {
            slabs.push(k.ext_at(z[1] - z[0] + 0.001, edge - z[1]));
        }
    }
    join(slabs)
}

pub fn ring(outer: f64, inner: f64, h: f64) -> M {
    (circle(outer) - circle(inner)).ext(h)
}

/// A hole along y with a pointed roof, so it prints without support. Centered on the origin.
pub fn bore(d: f64, length: f64) -> M {
    let r = d / 2.0;
    let c = circle_of(d, 48)
        + poly(&[
            (-r * FRAC_1_SQRT_2, r * FRAC_1_SQRT_2),
            (r * FRAC_1_SQRT_2, r * FRAC_1_SQRT_2),
            (0.0, r * SQRT_2),
        ]);
    c.ext(length).up(-length / 2.0).stand()
}

/// A solid whose radius is given for every height and every angle.
pub fn turned(radius: &[Vec<f64>], zs: &[f64]) -> Said<M> {
    let (n, m) = (radius.len(), radius[0].len());
    let mut points = Vec::with_capacity(n * m + 2);
    for (row, z) in radius.iter().zip(zs) {
        for (j, r) in row.iter().enumerate() {
            let a = j as f64 * 2.0 * PI / m as f64;
            points.push([r * a.cos(), r * a.sin(), *z]);
        }
    }
    points.push([0.0, 0.0, zs[0]]);
    points.push([0.0, 0.0, zs[n - 1]]);
    let p = |r: usize, c: usize| (r * m + c % m) as u64;
    let mut faces = Vec::with_capacity(2 * n * m);
    for i in 0..n - 1 {
        for j in 0..m {
            faces.push([p(i, j), p(i, j + 1), p(i + 1, j + 1)]);
            faces.push([p(i, j), p(i + 1, j + 1), p(i + 1, j)]);
        }
    }
    let (lo, hi) = ((n * m) as u64, (n * m + 1) as u64);
    for j in 0..m {
        faces.push([lo, p(0, j + 1), p(0, j)]);
        faces.push([hi, p(n - 1, j), p(n - 1, j + 1)]);
    }
    M::from_mesh(&points, faces)
}

/// Closes two grids of points, one above the other, into a solid. `round` joins the last row to the first.
pub fn between(top: &[Vec<[f64; 3]>], bottom: &[Vec<[f64; 3]>], round: bool) -> Said<M> {
    let (n, m) = (top.len(), top[0].len());
    let k = (n * m) as u64;
    let p = |r: usize, c: usize| (r % n * m + c) as u64;
    let mut faces = vec![];
    for i in 0..if round { n } else { n - 1 } {
        for j in 0..m - 1 {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            faces.extend([[a, b, c], [a, c, d], [c + k, b + k, a + k], [d + k, c + k, a + k]]);
        }
    }
    let mut skirt = |rim: Vec<u64>| {
        for (i, x) in rim.iter().enumerate() {
            let y = rim[(i + 1) % rim.len()];
            faces.extend([[y, *x, x + k], [y, x + k, y + k]]);
        }
    };
    if round {
        skirt((0..n).map(|i| p(i, 0)).collect());
        skirt((0..n).rev().map(|i| p(i, m - 1)).collect());
    } else {
        let down = (0..n).map(|i| p(i, 0)).chain((1..m).map(|j| p(n - 1, j)));
        let back = (0..n - 1)
            .rev()
            .map(|i| p(i, m - 1))
            .chain((1..m - 1).rev().map(|j| p(0, j)));
        skirt(down.chain(back).collect());
    }
    let points: Vec<[f64; 3]> = top.iter().chain(bottom).flatten().copied().collect();
    M::from_mesh(&points, faces)
}

/// A picture of heights (its first row is the far edge) as a solid `w` by `h` that stands on z = 0.
pub fn relief<'a>(z: impl Iterator<Item = &'a [f64]>, w: f64, h: f64) -> Said<M> {
    let rows: Vec<&[f64]> = z.collect();
    let (xs, ys) = (
        steps(-w / 2.0, w / 2.0, rows[0].len()),
        steps(h / 2.0, -h / 2.0, rows.len()),
    );
    let grid = |high: bool| -> Vec<Vec<[f64; 3]>> {
        let line = |(row, y): (&&[f64], &f64)| {
            row.iter()
                .zip(&xs)
                .map(|(z, x)| [*x, *y, if high { *z } else { 0.0 }])
                .collect()
        };
        rows.iter().zip(&ys).map(line).collect()
    };
    between(&grid(true), &grid(false), false)
}

/// A right-hand screw, `d` wide outside. For the hole, make one that is wider by the gap and cut it out.
pub fn thread(d: f64, pitch: f64, length: f64, depth: Option<f64>, lead_in: bool) -> Said<M> {
    let depth = depth.unwrap_or(0.6134 * pitch);
    let zs = steps(0.0, length, 8.max((length / pitch * 14.0) as usize) + 1);
    let radius: Vec<Vec<f64>> = zs
        .iter()
        .map(|z| {
            let ends = if lead_in {
                (z.min(length - z) / (pitch * 0.8)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            (0..SEG)
                .map(|j| {
                    let phase = (z / pitch - f64::from(j) / f64::from(SEG)).rem_euclid(1.0);
                    let crest = 1.0 - (phase - 0.5).abs() * 2.0; // 0 in the root, 1 on the crest
                    d / 2.0 - depth + depth * ((crest - 0.125) / 0.6).clamp(0.0, 1.0) * ends
                })
                .collect()
        })
        .collect();
    turned(&radius, &zs)
}

/// A regular prism, measured across its flats.
pub fn prism(sides: usize, across: f64, h: f64) -> M {
    let half = PI / sides as f64;
    let k = across / 2.0 / half.cos();
    ngon(sides, half).scale(k, k).ext(h)
}

/// (width, depth, corner, height above the plate) of a rounded rectangle
pub type Level = (f64, f64, f64, f64);

/// A straight-sided block between two rounded rectangles.
pub fn slab(low: Level, high: Level) -> M {
    let e = 1e-3;
    M::hull(&[
        rect(low.0, low.1, low.2).ext_at(e, low.3),
        rect(high.0, high.1, high.2).ext_at(e, high.3 - e),
    ])
}

pub fn polar(s: &M, n: usize) -> Vec<M> {
    (0..n).map(|i| s.turn(0.0, 0.0, 360.0 * i as f64 / n as f64)).collect()
}

pub fn polar_flat(c: &C, n: usize) -> Vec<C> {
    (0..n).map(|i| c.turn(360.0 * i as f64 / n as f64)).collect()
}

// ---- names.py

/// One solid outline behind loose letters; bridges any that still float free.
pub fn backing(c: &C, margin: f64) -> C {
    let b = c.grow(margin).fill();
    let bits = b.pieces();
    if bits.len() < 2 {
        return b;
    }
    let [x0, _, x1, _] = c.bounds();
    let mut lines: Vec<f64> = bits
        .iter()
        .map(C::bounds)
        .map(|q| ((q[1] + q[3]) / 2.0).round_ties_even())
        .collect();
    lines.sort_by(f64::total_cmp);
    lines.dedup();
    let (low, high, x) = (lines[0], lines[lines.len() - 1], (x0 + x1) / 2.0);
    let spine = rect((margin * 2.0).max(6.0), high - low + 1.0, 0.0).at(x, (high + low) / 2.0);
    let bars = lines.iter().map(|y| rect(x1 - x0, margin.max(3.0), 0.0).at(x, *y));
    join_flat([b, spine].into_iter().chain(bars)).fill()
}

/// The largest rectangle, roughly `aspect` wide for each high, that fits inside an outline: (width, height, center).
pub fn plate_room(plate: &C, margin: f64, aspect: f64) -> (f64, f64, (f64, f64)) {
    let inner = plate.grow(-margin);
    let [x0, y0, x1, y1] = inner.bounds();
    let x = (x0 + x1) / 2.0;
    let mut best = (0.0, (x1 - x0) * 0.6, (y1 - y0) * 0.3, (x, (y0 + y1) / 2.0));
    for cy in &steps(y0, y1, 15)[1..14] {
        for h in steps(0.12, 0.9, 14).iter().map(|k| k * (y1 - y0)) {
            if (inner.clone() ^ rect(3.0 * (x1 - x0), h, 0.0).at(x, *cy)).is_empty() {
                continue;
            }
            for w in steps(0.95, 0.2, 12).iter().map(|k| k * (x1 - x0)) {
                let r = rect(w, h, 0.0).at(x, *cy);
                let all = r.area();
                if (r - inner.clone()).area() < 1e-3 * all {
                    let score = w.min(h * aspect * 1.6) * h.min(w / aspect * 1.6);
                    if score > best.0 {
                        best = (score, w, h, (x, *cy));
                    }
                    break;
                }
            }
        }
    }
    (best.1, best.2, best.3)
}
