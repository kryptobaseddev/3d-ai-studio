//! Flat outlines: rounded rectangles, stars, hulls of circles, lettering. Curves stay curves.
use springrep::math::Vec2;
use springrep::profile::region::{Geom, Op, Region};
use springrep::profile::{NamedSegment, Profile, ProfileLoop, Segment};
use std::f64::consts::{PI, TAU};
use std::path::Path;

pub type R<T> = Result<T, String>;
/// A round corner: center x, center y, radius. A sharp corner has radius 0.
pub type Corner = (f64, f64, f64);

pub fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(a: Vec2, b: Vec2) -> Segment {
    Segment::Line { a, b }
}

fn outline(segments: Vec<Segment>) -> Profile {
    Profile::outline(
        segments
            .into_iter()
            .enumerate()
            .map(|(i, s)| NamedSegment::new(s, format!("e{i}")))
            .collect(),
    )
}

pub fn rect(w: f64, d: f64, r: f64) -> Vec<Corner> {
    let r = r.min(w / 2.0 - 0.01).min(d / 2.0 - 0.01);
    let r = if r <= 0.01 { 0.0 } else { r };
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(x, y)| (x * (w / 2.0 - r), y * (d / 2.0 - r), r))
        .to_vec()
}

/// How far round corners reach in one direction.
pub fn reach(c: &[Corner], a: f64) -> f64 {
    c.iter()
        .map(|c| c.0 * a.cos() + c.1 * a.sin() + c.2)
        .fold(f64::MIN, f64::max)
}

/// The outline a rubber band makes round some circles and points: true arcs joined by straight tangents.
pub fn band(corners: &[Corner]) -> R<Profile> {
    // Which circles the band touches, and in what order, seen from every direction.
    let reach = |c: &Corner, a: f64| reach(&[*c], a);
    let mut order: Vec<Corner> = vec![];
    for i in 0..720 {
        let a = TAU * (i as f64 + 0.37) / 720.0;
        let far = corners
            .iter()
            .max_by(|p, q| reach(p, a).total_cmp(&reach(q, a)))
            .ok_or("nothing to put a band round")?;
        if order.last() != Some(far) {
            order.push(*far);
        }
    }
    if order.len() > 1 && order.first() == order.last() {
        order.pop();
    }
    if order.len() == 1 {
        let (x, y, r) = order[0];
        return if r > 0.0 {
            Ok(Profile::circle(v(x, y), 2.0 * r))
        } else {
            Err("a shape came out as a single point".into())
        };
    }
    // the direction in which the band leaves p for q, both to its left
    let lean = |p: Corner, q: Corner| {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        dy.atan2(dx) - PI / 2.0 + ((p.2 - q.2) / dx.hypot(dy)).clamp(-1.0, 1.0).asin()
    };
    let at = |c: Corner, a: f64| v(c.0 + c.2 * a.cos(), c.1 + c.2 * a.sin());
    let n = order.len();
    let mut out = vec![];
    for i in 0..n {
        let (before, c, next) = (order[(i + n - 1) % n], order[i], order[(i + 1) % n]);
        let (from, to) = (lean(before, c), lean(c, next));
        let sweep = (to - from).rem_euclid(TAU);
        if c.2 > 0.0 && sweep > 1e-9 && sweep < TAU - 1e-9 {
            out.push(Segment::Arc {
                center: v(c.0, c.1),
                radius: c.2,
                start: from,
                sweep,
            });
        }
        out.push(line(at(c, to), at(next, to)));
    }
    Ok(outline(out))
}

pub fn polygon(points: &[(f64, f64)]) -> Profile {
    let n = points.len();
    let area: f64 = (0..n)
        .map(|i| points[i].0 * points[(i + 1) % n].1 - points[(i + 1) % n].0 * points[i].1)
        .sum();
    let mut p: Vec<Vec2> = points.iter().map(|p| v(p.0, p.1)).collect();
    if area < 0.0 {
        p.reverse();
    }
    p.dedup_by(|a, b| (*a - *b).norm() < 1e-7);
    if p.len() > 1 && (p[0] - p[p.len() - 1]).norm() < 1e-7 {
        p.pop();
    }
    outline(
        (0..p.len())
            .map(|i| line(p[i], p[(i + 1) % p.len()]))
            .collect(),
    )
}

/// The same outline with every curve as short straight lines, within 0.02 mm.
pub fn straight(p: &Profile) -> R<Profile> {
    let mut out: Points = vec![];
    for s in p.loops.iter().flat_map(|l| &l.segments) {
        let (c, r, start, sweep) = match &s.segment {
            Segment::Line { a, .. } => {
                out.push((a.x, a.y));
                continue;
            }
            Segment::Arc {
                center,
                radius,
                start,
                sweep,
            } => (*center, *radius, *start, *sweep),
            Segment::Circle { center, radius, .. } => (*center, *radius, 0.0, TAU),
            Segment::Ellipse {
                major,
                minor,
                rotation,
                ..
            } => {
                let (s, c) = rotation.sin_cos();
                out.extend(
                    turn(96, |_| 1.0, 0.0)
                        .iter()
                        .map(|p| (p.0 * major, p.1 * minor))
                        .map(|p| (p.0 * c - p.1 * s, p.0 * s + p.1 * c)),
                );
                continue;
            }
            _ => return Err("this outline can't be made of straight lines".into()),
        };
        let n = (sweep.abs() / (2.0 * (1.0 - 0.02 / r.max(0.04)).acos()))
            .ceil()
            .max(1.0) as usize;
        out.extend(
            (0..n)
                .map(|i| start + sweep * i as f64 / n as f64)
                .map(|a| (c.x + r * a.cos(), c.y + r * a.sin())),
        );
    }
    Ok(polygon(&out))
}

/// The same outline pulled in by `by`. Empty where nothing is left.
pub fn inset(p: &Profile, by: f64) -> R<Vec<Profile>> {
    use cavalier_contours::polyline::{PlineSource, PlineSourceMut, Polyline};
    let mut path = Polyline::new_closed();
    for s in p.loops.iter().flat_map(|l| &l.segments) {
        match &s.segment {
            Segment::Line { a, .. } => path.add(a.x, a.y, 0.0),
            Segment::Arc {
                center: c,
                radius,
                start,
                sweep,
            } => {
                // each stretch of an arc must turn less than half way round
                for i in 0..2 {
                    let a = start + sweep / 2.0 * i as f64;
                    path.add(
                        c.x + radius * a.cos(),
                        c.y + radius * a.sin(),
                        (sweep / 8.0).tan(),
                    );
                }
            }
            Segment::Circle { center, radius, .. } => {
                return Ok(if *radius > by {
                    vec![Profile::circle(*center, 2.0 * (radius - by))]
                } else {
                    vec![]
                });
            }
            _ => return Err("this outline can't be pulled in".into()),
        }
    }
    let path = path.remove_repeat_pos(1e-6).unwrap_or(path);
    Ok(path
        .parallel_offset(by)
        .iter()
        .filter(|q| q.area() > 1e-4)
        .map(|q| {
            outline(
                q.iter_segments()
                    .map(|(a, b)| {
                        let (p, q) = (v(a.x, a.y), v(b.x, b.y));
                        if a.bulge.abs() < 1e-9 {
                            return line(p, q);
                        }
                        let sweep = 4.0 * a.bulge.atan();
                        let d = q - p;
                        let c = (p + q) * 0.5 + v(-d.y, d.x) * (0.5 / (sweep / 2.0).tan());
                        Segment::Arc {
                            center: c,
                            radius: (p - c).norm(),
                            start: (p.y - c.y).atan2(p.x - c.x),
                            sweep,
                        }
                    })
                    .collect(),
            )
        })
        .collect())
}

/// A polygon with every corner rounded, inside and outside ones. Short edges get as much as fits.
pub fn softened(points: &[(f64, f64)], by: f64) -> R<Profile> {
    let sharp = polygon(points);
    let p: Vec<Vec2> = sharp.loops[0]
        .segments
        .iter()
        .map(|s| s.segment.start())
        .collect();
    let n = p.len();
    // how far along its edges the rounding of corner i reaches, for each mm of radius
    let reach: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (p[i] - p[(i + n - 1) % n], p[(i + 1) % n] - p[i]);
            (a.cross(b).atan2(a.dot(b)) / 2.0).tan().abs()
        })
        .collect();
    let r = |i: usize| {
        let (h, j) = ((i + n - 1) % n, (i + 1) % n);
        let fits = |a: usize, b: usize| p[a].dist(p[b]) * 0.999 / (reach[a] + reach[b]).max(1e-9);
        by.min(fits(h, i)).min(fits(i, j))
    };
    let mut out = vec![];
    let mut from = None;
    let mut first = p[0];
    for i in 0..=n {
        let i = i % n;
        let (u, w) = (p[i] - p[(i + n - 1) % n], p[(i + 1) % n] - p[i]);
        let (u, w) = (u * (1.0 / u.norm()), w * (1.0 / w.norm()));
        let angle = u.cross(w).atan2(u.dot(w));
        let (rad, cut) = (r(i), r(i) * reach[i]);
        let (a, b) = (p[i] - u * cut, p[i] + w * cut);
        if let Some(f) = from {
            out.push(line(f, if i == 0 { first } else { a }));
        } else {
            first = a;
        }
        if i == 0 && from.is_some() {
            break;
        }
        if angle.abs() > 1e-6 {
            let c = a + v(-u.y, u.x) * (rad * angle.signum());
            let out_way = a - c;
            out.push(Segment::Arc {
                center: c,
                radius: rad,
                start: out_way.y.atan2(out_way.x),
                sweep: angle,
            });
        }
        from = Some(b);
    }
    Ok(outline(out))
}

fn turn(n: usize, f: impl Fn(usize) -> f64, start: f64) -> Points {
    (0..n)
        .map(|i| (f(i), start + TAU * i as f64 / n as f64))
        .map(|(r, a)| (r * a.cos(), r * a.sin()))
        .collect()
}

type Points = Vec<(f64, f64)>;

fn both_sides(p: &[(f64, f64)]) -> Points {
    p.iter()
        .copied()
        .chain(p.iter().rev().filter(|p| p.0 != 0.0).map(|p| (-p.0, p.1)))
        .collect()
}

fn placed(mut r: Region, mid: Vec2, k: f64) -> Region {
    for s in r.loops.iter_mut().flat_map(|l| &mut l.segs) {
        match &mut s.geom {
            Geom::Line { a, b } => (*a, *b) = ((*a - mid) * k, (*b - mid) * k),
            Geom::Arc { c, r, .. } => (*c, *r) = ((*c - mid) * k, *r * k),
        }
    }
    r
}

/// A flat drawing put together from round and straight pieces.
struct Ink(R<Region>);

impl Ink {
    fn of(p: R<Profile>) -> Ink {
        Ink(p.and_then(|p| Region::of(&p).map_err(|e| e.to_string())))
    }
    fn poly(p: &[(f64, f64)]) -> Ink {
        Ink::of(Ok(polygon(p)))
    }
    fn rect(w: f64, h: f64, r: f64, x: f64, y: f64) -> Ink {
        Ink::of(band(
            &rect(w, h, r)
                .iter()
                .map(|c| (c.0 + x, c.1 + y, c.2))
                .collect::<Vec<_>>(),
        ))
    }
    /// A round dot, or an oval.
    fn dot(d: f64, wide: f64, tall: f64, x: f64, y: f64) -> Ink {
        if wide == tall {
            return Ink::of(Ok(Profile::circle(v(x, y), d * wide)));
        }
        Ink::of(Ok(curve(
            12,
            |t| (t.cos(), t.sin()),
            d * wide,
            d * tall,
            true,
        )))
        .moved(x, y)
    }
    /// Two dots with a rubber band round them.
    fn limb(a: Corner, b: Corner) -> Ink {
        Ink::of(band(&[(a.0, a.1, a.2 / 2.0), (b.0, b.1, b.2 / 2.0)]))
    }
    fn with(self, other: Ink, op: Op) -> Ink {
        Ink(self
            .0
            .and_then(|a| a.combine(&other.0?, op).map_err(|e| e.to_string())))
    }
    fn add(self, other: Ink) -> Ink {
        self.with(other, Op::Add)
    }
    fn moved(self, x: f64, y: f64) -> Ink {
        Ink(self.0.map(|r| placed(r, v(-x, -y), 1.0)))
    }
    fn grow(self, by: f64) -> Ink {
        Ink(self.0.and_then(|a| a.offset(by).map_err(|e| e.to_string())))
    }
    /// Scaled to fill w x h without changing its proportions.
    fn fit(self, w: f64, h: f64) -> R<Vec<Profile>> {
        let r = self.0?.merged();
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for s in r.segs() {
            for i in 0..=256 {
                let p = s.geom.at(i as f64 / 256.0);
                b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
            }
        }
        let k = (w / (b.2 - b.0)).min(h / (b.3 - b.1));
        let mid = v((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
        placed(r, mid, k).profiles().map_err(|e| e.to_string())
    }
}

/// Two arcs that leave `p` along `t` and reach `q` along `u`, turning smoothly into each other.
fn arcs(p: Vec2, t: Vec2, q: Vec2, u: Vec2) -> [Segment; 2] {
    let (d, sum) = (q - p, t + u);
    let (a, b) = (2.0 * (1.0 - t.dot(u)), d.dot(sum));
    let reach = if a < 1e-9 {
        d.dot(d) / (2.0 * b)
    } else {
        ((b * b + a * d.dot(d)).sqrt() - b) / a
    };
    let m = (p + q + (t - u) * reach) * 0.5;
    let arc = |from: Vec2, to: Vec2, at: Vec2, along: Vec2| {
        let n = v(-along.y, along.x); // the center lies on this line through `at`
        let far = if at == from { to } else { from } - at;
        let r = far.dot(far) / (2.0 * n.dot(far));
        if !r.is_finite() || r.abs() > 1e5 {
            return line(from, to);
        }
        let c = at + n * r;
        let (x, y) = (from - c, to - c);
        Segment::Arc {
            center: c,
            radius: r.abs(),
            start: x.y.atan2(x.x),
            sweep: x.cross(y).atan2(x.dot(y)),
        }
    };
    [arc(p, m, p, t), arc(m, q, q, u)]
}

/// A closed curve as `2 n` arcs, scaled to fill w x h.
fn curve(n: usize, f: impl Fn(f64) -> (f64, f64), w: f64, h: f64, stretch: bool) -> Profile {
    let step = TAU / n as f64;
    let far = (0..4096)
        .map(|i| f(i as f64 / 4096.0 * TAU))
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| {
            (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1))
        });
    let (kx, ky) = (w / (far.2 - far.0), h / (far.3 - far.1));
    let (kx, ky) = if stretch {
        (kx, ky)
    } else {
        (kx.min(ky), kx.min(ky))
    };
    let raw = |t: f64| {
        let p = f(t);
        v(
            (p.0 - (far.0 + far.2) / 2.0) * kx,
            (p.1 - (far.1 + far.3) / 2.0) * ky,
        )
    };
    let turned: f64 = (0..256)
        .map(|i| raw(i as f64 / 256.0 * TAU).cross(raw((i + 1) as f64 / 256.0 * TAU)))
        .sum();
    let at = |t: f64| raw(t * turned.signum());
    // the direction at the end of a stretch, looking only into it, so a point stays a point
    let way = |t: f64, side: f64| {
        let (p, near, far) = (at(t), at(t + side * 1e-4), at(t + side * 2e-4));
        let (d, rough) = ((near * 4.0 - far - p * 3.0) * side, (near - p) * side);
        let d = if d.norm() < rough.norm() * 0.5 {
            rough
        } else {
            d
        }; // at a point the curve stands still for a moment
        d * (1.0 / d.norm())
    };
    let mut out: Vec<Segment> = vec![];
    for s in (0..n).flat_map(|i| {
        let (a, b) = (i as f64 * step, (i + 1) as f64 * step);
        arcs(
            at(a),
            way(a, 1.0),
            at(if i + 1 == n { 0.0 } else { b }),
            way(b, -1.0),
        )
    }) {
        if !out.last_mut().is_some_and(|last| goes_on(last, &s)) {
            out.push(s);
        }
    }
    if out.len() > 2 {
        let first = out[0].clone();
        if goes_on(out.last_mut().unwrap(), &first) {
            out.remove(0);
        }
    }
    outline(out)
}

/// Lengthens an arc by the next one where both lie on the same circle.
fn goes_on(a: &mut Segment, b: &Segment) -> bool {
    match (a, b) {
        (
            Segment::Arc {
                center: c,
                radius: r,
                start: a0,
                sweep: s,
            },
            Segment::Arc {
                center,
                radius,
                start: b0,
                sweep,
            },
        ) if c.dist(*center) < 1e-3
            && (*r - radius).abs() < 1e-3
            && (*s > 0.0) == (*sweep > 0.0) =>
        {
            // one arc through the start, the joint and the end, so both ends stay where they were
            let on = |c: Vec2, r: f64, a: f64| v(c.x + r * a.cos(), c.y + r * a.sin());
            let (p, m, q) = (
                on(*c, *r, *a0),
                on(*center, *radius, *b0),
                on(*center, *radius, b0 + sweep),
            );
            let (d, f) = (m - p, q - p);
            let k = 2.0 * d.cross(f);
            let to = v(
                f.y * d.dot(d) - d.y * f.dot(f),
                d.x * f.dot(f) - f.x * d.dot(d),
            ) * (1.0 / k);
            *c = p + to;
            *r = to.norm();
            let (x, y) = (p - *c, q - *c);
            *a0 = x.y.atan2(x.x);
            let turn = x.cross(y).atan2(x.dot(y));
            *s = if (turn > 0.0) == (*sweep > 0.0) {
                turn
            } else {
                turn + TAU * sweep.signum()
            };
            true
        }
        _ => false,
    }
}

/// A wavy ring: one arc for each petal and one for each dip, as close to `1 + deep cos(n t)` as that gets.
fn petals(n: usize, deep: f64, w: f64, h: f64, stretch: bool) -> Profile {
    let f = |t: f64| {
        (
            (1.0 + deep * (n as f64 * t).cos()) * t.cos(),
            (1.0 + deep * (n as f64 * t).cos()) * t.sin(),
        )
    };
    curve(2 * n, f, w, h, stretch)
}

/// A named outline, filled to w x d. The same drawings as shapes.py; some are more than one piece.
pub fn named(kind: &str, w: f64, d: Option<f64>) -> R<Vec<Profile>> {
    let h = d.unwrap_or(w);
    let bar = |x: f64, y: f64, x2: f64, y2: f64, d: f64| Ink::limb((x, y, d), (x2, y2, d));
    let foot = || Ink::rect(0.5, 0.08, 0.04, 0.0, -0.4);
    match kind {
        "circle" if h == w => return Ok(vec![Profile::circle(v(0.0, 0.0), w)]),
        "circle" => {
            let long = w.max(h) / 2.0;
            return Ok(vec![outline(vec![Segment::Ellipse {
                center: v(0.0, 0.0),
                rotation: if w >= h { 0.0 } else { PI / 2.0 },
                major: long,
                minor: w.min(h) / 2.0,
                start: 0.0,
                sweep: TAU,
            }])]);
        }
        "square" => return Ok(vec![band(&rect(w, h, 0.0))?]),
        "rounded" => return Ok(vec![band(&rect(w, h, w.min(h) * 0.14))?]),
        "heart" => {
            let f = |t: f64| {
                (
                    16.0 * t.sin().powi(3),
                    13.0 * t.cos()
                        - 5.0 * (2.0 * t).cos()
                        - 2.0 * (3.0 * t).cos()
                        - (4.0 * t).cos(),
                )
            };
            return Ok(vec![curve(12, f, w, h, false)]);
        }
        "flower" => return Ok(vec![petals(8, 0.1, w, h, false)]),
        "scallop" => return Ok(vec![petals(18, 0.035, w, h, d.is_some())]),
        _ => {}
    }
    let ink = match kind {
        "star" => {
            Ink::poly(&turn(10, |i| if i % 2 == 1 { 0.48 } else { 1.0 }, PI / 2.0)).grow(0.04)
        }
        "hexagon" => Ink::poly(&turn(6, |_| 1.0, 0.0)),
        "octagon" => Ink::poly(&turn(8, |_| 1.0, PI / 8.0)),
        "shield" => {
            let side = (0..24).map(|i| i as f64 / 23.0 * PI / 2.0).map(|t| {
                (
                    if t > 1.57 {
                        0.0
                    } else {
                        0.5 * t.cos().powf(0.8)
                    },
                    -0.62 * t.sin(),
                )
            });
            Ink::poly(&both_sides(
                &std::iter::once((0.5, 0.5)).chain(side).collect::<Vec<_>>(),
            ))
        }
        "tree" => Ink::poly(&both_sides(&[
            (0.09, 0.0),
            (0.09, 0.14),
            (0.5, 0.14),
            (0.27, 0.42),
            (0.4, 0.42),
            (0.19, 0.7),
            (0.28, 0.7),
            (0.0, 1.0),
        ]))
        .grow(0.015),
        "stocking" => Ink::rect(0.42, 0.16, 0.05, 0.0, 0.92)
            .add(Ink::rect(0.34, 0.8, 0.0, 0.0, 0.5))
            .add(Ink::limb((0.0, 0.17, 0.34), (-0.36, 0.15, 0.3)))
            .grow(0.005),
        "sweater" => Ink::poly(&both_sides(&[
            (0.30, 0.0),
            (0.30, 0.55),
            (0.55, 0.22),
            (0.72, 0.34),
            (0.42, 0.90),
            (0.14, 1.0),
            (0.0, 0.93),
        ]))
        .grow(0.03),
        "mitten" => Ink::rect(0.5, 0.85, 0.24, 0.0, 0.1)
            .add(bar(0.2, -0.15, 0.42, 0.14, 0.2))
            .add(Ink::rect(0.56, 0.2, 0.05, 0.0, -0.4)),
        "gingerbread" => Ink::dot(0.46, 1.0, 1.0, 0.0, 0.88)
            .add(Ink::dot(0.36, 1.0, 1.0, 0.0, 0.45))
            .add(bar(0.0, 0.52, -0.36, 0.60, 0.24))
            .add(bar(0.0, 0.52, 0.36, 0.60, 0.24))
            .add(bar(0.0, 0.4, -0.2, 0.12, 0.24))
            .add(bar(0.0, 0.4, 0.2, 0.12, 0.24)),
        "cloud" => [
            (0.5, -0.42, 0.0),
            (0.7, -0.1, 0.12),
            (0.56, 0.28, 0.06),
            (0.4, 0.55, -0.03),
        ]
        .iter()
        .fold(Ink::rect(1.0, 0.3, 0.14, 0.05, -0.11), |a, p| {
            a.add(Ink::dot(p.0, 1.0, 1.0, p.1, p.2))
        }),
        "bone" => [(-0.5, -0.14), (-0.5, 0.14), (0.5, -0.14), (0.5, 0.14)]
            .iter()
            .fold(Ink::rect(1.0, 0.3, 0.0, 0.0, 0.0), |a, p| {
                a.add(Ink::dot(0.34, 1.0, 1.0, p.0, p.1))
            }),
        "paw" => [(-0.42, 0.15), (-0.16, 0.4), (0.16, 0.4), (0.42, 0.15)]
            .iter()
            .fold(Ink::dot(0.66, 1.05, 0.86, 0.0, -0.18), |a, p| {
                a.add(Ink::dot(0.27, 0.85, 1.15, p.0, p.1))
            }),
        "cat" => {
            let ear = [(-0.46, 0.15), (-0.42, 0.62), (-0.08, 0.42)];
            Ink::dot(1.0, 1.0, 0.86, 0.0, 0.0)
                .add(Ink::poly(&ear))
                .add(Ink::poly(&ear.map(|p| (-p.0, p.1))))
        }
        "bear" => Ink::dot(1.0, 1.0, 1.0, 0.0, 0.0)
            .add(Ink::dot(0.42, 1.0, 1.0, -0.38, 0.40))
            .add(Ink::dot(0.42, 1.0, 1.0, 0.38, 0.40)),
        "drop" => Ink::poly(&drop()),
        "leaf" => {
            let edge: Points = (0..50)
                .map(|i| -1.0 + 2.0 * i as f64 / 49.0)
                .map(|t: f64| {
                    (
                        0.42 * (1.0 - t * t).max(0.0).powf(0.8) * (1.0 - 0.25 * t),
                        t,
                    )
                })
                .collect();
            Ink::poly(&both_sides(&edge))
        }
        "fish" => Ink::dot(1.0, 1.0, 0.6, 0.0, 0.0).add(Ink::poly(&[
            (0.38, 0.0),
            (0.78, 0.3),
            (0.7, 0.0),
            (0.78, -0.3),
        ])),
        "house" => Ink::poly(&[
            (-0.5, -0.5),
            (0.5, -0.5),
            (0.5, 0.15),
            (0.0, 0.62),
            (-0.5, 0.15),
        ]),
        "wine_glass" => Ink::poly(
            &drop()
                .iter()
                .map(|p| (p.0, p.1 * -0.55 + 0.55))
                .collect::<Vec<_>>(),
        )
        .with(Ink::rect(2.0, 0.75, 0.0, 0.0, 0.5), Op::Intersect)
        .add(Ink::rect(0.09, 0.8, 0.0, 0.0, 0.02))
        .add(foot()),
        "martini_glass" => Ink::poly(&[
            (-0.5, 0.6),
            (0.5, 0.6),
            (0.045, 0.05),
            (0.045, -0.4),
            (-0.045, -0.4),
            (-0.045, 0.05),
        ])
        .add(foot()),
        _ => return Err(format!("unknown outline {kind:?}")),
    };
    ink.fit(w, h)
}

fn drop() -> Points {
    (0..90)
        .map(|i| TAU * i as f64 / 90.0)
        .map(|t| {
            (
                0.5 * t.sin() * (t / 2.0).sin().max(0.0).powf(1.4),
                0.72 * t.cos(),
            )
        })
        .collect()
}

pub fn prism(sides: usize, across: f64) -> Profile {
    let r = across / 2.0 / (PI / sides as f64).cos();
    polygon(&turn(sides, |_| r, PI / sides as f64))
}

// ---------------------------------------------------------------- lettering

/// One closed curve of a letter: every stretch as its control points, the first being where the last one ended.
type Curve = Vec<Vec<Vec2>>;

#[derive(Default)]
struct Pen {
    curves: Vec<Curve>,
    at: Vec2Opt,
    shift: Vec2Opt,
}
type Vec2Opt = (f64, f64);

impl Pen {
    fn to(&mut self, ctrl: &[(f32, f32)]) {
        let p = |q: &(f32, f32)| (q.0 as f64 + self.shift.0, q.1 as f64 + self.shift.1);
        let pts: Vec<Vec2Opt> = ctrl.iter().map(p).collect();
        let end = pts[pts.len() - 1];
        if (end.0 - self.at.0).hypot(end.1 - self.at.1) > 1e-6 {
            let all = std::iter::once(self.at)
                .chain(pts)
                .map(|p| v(p.0, p.1))
                .collect();
            self.curves.last_mut().unwrap().push(all);
        }
        self.at = end;
    }
}

impl rustybuzz::ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.curves.push(vec![]);
        self.at = (x as f64 + self.shift.0, y as f64 + self.shift.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.to(&[(x, y)]);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.to(&[(a, b), (x, y)]);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.to(&[(a, b), (c, d), (x, y)]);
    }
    fn close(&mut self) {
        let Some(start) = self.curves.last().and_then(|c| c.first()).map(|s| s[0]) else {
            return;
        };
        let back = (
            (start.x - self.shift.0) as f32,
            (start.y - self.shift.1) as f32,
        );
        self.to(&[back]);
    }
}

fn along(c: &[Vec2], t: f64) -> Vec2 {
    let mut p = c.to_vec();
    while p.len() > 1 {
        p = p.windows(2).map(|w| w[0] * (1.0 - t) + w[1] * t).collect();
    }
    p[0]
}

fn trace(c: &Curve, n: usize) -> Vec<Vec2> {
    c.iter()
        .flat_map(|s| {
            (0..if s.len() == 2 { 1 } else { n }).map(move |i| along(s, i as f64 / n as f64))
        })
        .collect()
}

fn area(p: &[Vec2]) -> f64 {
    (0..p.len())
        .map(|i| p[i].cross(p[(i + 1) % p.len()]))
        .sum::<f64>()
        / 2.0
}

fn inside(q: Vec2, p: &[Vec2]) -> bool {
    (0..p.len())
        .filter(|&i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x
        })
        .count()
        % 2
        == 1
}

/// Lettering with capitals `tall` high, shrunk to fit, centered. One outline for each separate piece of ink.
pub fn text(words: &str, tall: f64, font: &str, most: (f64, f64), fonts: &Path) -> R<Vec<Profile>> {
    let unknown = || format!("unknown lettering {font:?}");
    if font.is_empty() || !font.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(unknown());
    }
    let data = std::fs::read(fonts.join(font).with_extension("ttf")).map_err(|_| unknown())?;
    let face = rustybuzz::Face::from_slice(&data, 0).ok_or("that lettering can't be read")?;
    let write = |s: &str| -> R<Vec<Curve>> {
        let mut words = rustybuzz::UnicodeBuffer::new();
        words.push_str(s);
        let set = rustybuzz::shape(&face, &[], words);
        let mut pen = Pen::default();
        let mut x = 0.0;
        for (g, p) in set.glyph_infos().iter().zip(set.glyph_positions()) {
            if g.glyph_id == 0 {
                return Err(format!(
                    "the {font} lettering has no shape for some characters in {s:?}; leave out emoji or try another style"
                ));
            }
            pen.shift = (x + p.x_offset as f64, p.y_offset as f64);
            face.outline_glyph(rustybuzz::ttf_parser::GlyphId(g.glyph_id as u16), &mut pen);
            x += p.x_advance as f64;
        }
        pen.curves.retain(|c| c.len() > 1);
        Ok(pen.curves)
    };
    let h = bounds(&write("H")?);
    let cap = h.3 - h.1;
    let mut curves = vec![];
    for (i, s) in words
        .replace("\\n", "\n")
        .replace('|', "\n")
        .split('\n')
        .map(str::trim)
        .enumerate()
    {
        let mut c = write(s)?;
        if !c.is_empty() {
            let b = bounds(&c);
            shift(&mut c, -(b.0 + b.2) / 2.0, -(i as f64) * 1.45 * cap, 1.0);
            curves.extend(c);
        }
    }
    if curves.is_empty() {
        return Err("type some letters or numbers first".into());
    }
    let b = bounds(&curves);
    let k = tall / cap;
    let k = k
        * (most.0 / ((b.2 - b.0) * k))
            .min(most.1 / ((b.3 - b.1) * k))
            .min(1.0);
    shift(&mut curves, -(b.0 + b.2) / 2.0, -(b.1 + b.3) / 2.0, k);
    letters(&curves).or_else(|_| overlapped(&curves))
}

/// Letters whose outlines cross themselves, as some lettering is drawn: the ink is worked out with short straight lines.
fn overlapped(curves: &[Curve]) -> R<Vec<Profile>> {
    use i_overlay::{core::fill_rule::FillRule, float::simplify::SimplifyShape};
    let paths: Vec<Vec<[f64; 2]>> = curves
        .iter()
        .map(|c| trace(c, 5).iter().map(|p| [p.x, p.y]).collect())
        .collect();
    let ink = paths.simplify_shape(FillRule::NonZero);
    let path = |p: &Vec<[f64; 2]>| p.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>();
    ink.iter()
        .filter_map(|s| s.split_first())
        .map(|(out, holes)| {
            polygon(&path(out))
                .with_holes(holes.iter().flat_map(|h| polygon(&path(h)).loops))
                .normalized()
                .map_err(|e| e.to_string())
        })
        .collect()
}

fn letters(curves: &[Curve]) -> R<Vec<Profile>> {
    // Holes run the other way round from the ink. Which way that is depends on the font.
    let traced: Vec<Vec<Vec2>> = curves.iter().map(|c| trace(c, 16)).collect();
    let big = traced
        .iter()
        .map(|t| area(t))
        .max_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap();
    let ink: Vec<usize> = (0..curves.len())
        .filter(|&i| area(&traced[i]) * big > 0.0)
        .collect();
    let part = |i: usize| ProfileLoop {
        segments: curves[i]
            .iter()
            .enumerate()
            .map(|(n, s)| {
                NamedSegment::new(
                    match s.as_slice() {
                        [a, b] => line(*a, *b),
                        s => Segment::Bezier {
                            ctrl: s.to_vec(),
                            weights: vec![1.0; s.len()],
                        },
                    },
                    format!("c{i}_{n}"),
                )
            })
            .collect(),
    };
    ink.iter()
        .map(|&i| {
            let holes = (0..curves.len()).filter(|&h| {
                area(&traced[h]) * big < 0.0
                    && inside(traced[h][0], &traced[i])
                    && !ink.iter().any(|&j| {
                        j != i
                            && inside(traced[j][0], &traced[i])
                            && inside(traced[h][0], &traced[j])
                    })
            });
            Profile {
                loops: vec![part(i)],
            }
            .with_holes(holes.map(part))
            .normalized()
            .map_err(|e| e.to_string())
        })
        .collect()
}

fn bounds(c: &[Curve]) -> (f64, f64, f64, f64) {
    c.iter()
        .flat_map(|c| trace(c, 16))
        .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| {
            (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y))
        })
}

fn shift(c: &mut [Curve], x: f64, y: f64, k: f64) {
    c.iter_mut()
        .flatten()
        .flatten()
        .for_each(|p| *p = (*p + v(x, y)) * k);
}
