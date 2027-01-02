//! A brim that peels off: a flat edge around the part, a hair away from it, that touches it only at small points. It holds a tall
//! part to the plate like a brim, and comes off like a snap-off fin. No slicer has one.

use crate::kernel::{Body, Flat};
use studio3d_ready::solid::Solid;

/// The air between the part and the edge, in mm. Less, and the two melt together.
const GAP: f64 = 0.4;
/// How wide a point is: one line of the nozzle.
const POINT: f64 = 0.6;
/// The way along the outline from point to point.
const EVERY: f64 = 5.0;
/// How far a point reaches into the edge.
const INTO: f64 = 0.6;
/// Anything thinner than this would not print as part of the edge.
const THIN: f64 = 1.2;
/// How far points stay away from a corner.
const CORNER: f64 = 1.0;

/// What touches the plate, holes and all. None: a shape is not closed, or none of it touches.
pub fn foot(parts: &[Solid], first: f64) -> Option<Flat> {
    let low = parts.iter().map(|s| s.size().0[2]).fold(f64::INFINITY, f64::min);
    let cuts = parts
        .iter()
        .map(|s| Some(Body::of(s).or_else(|| Body::coarse(s))?.cut(low + first / 2.0)))
        .collect::<Option<Vec<_>>>()?;
    let all = Flat::all(&cuts).simpler(0.01);
    (all.area() > 0.1).then_some(all)
}

/// Whether a part this high sways too much on this foot to stand by itself. A push at the top pulls on the edge of the foot
/// with the height times half the foot's width over its second moment of area, and the sway grows with the height again.
pub fn sways(foot: &Flat, high: f64) -> bool {
    const MOST: f64 = 12.0;
    let (mut area, mut first, mut second) = (0.0, [0.0; 2], [0.0; 3]);
    let lines = foot.lines();
    for l in &lines {
        for (i, a) in l.iter().enumerate() {
            let b = l[(i + 1) % l.len()];
            let c = a[0] * b[1] - b[0] * a[1];
            area += c / 2.0;
            for k in 0..2 {
                first[k] += c * (a[k] + b[k]) / 6.0;
                second[k] += c * (a[k] * a[k] + a[k] * b[k] + b[k] * b[k]) / 12.0;
            }
            second[2] += c * (a[0] * b[1] + 2.0 * a[0] * a[1] + 2.0 * b[0] * b[1] + b[0] * a[1]) / 24.0;
        }
    }
    if area <= 0.0 {
        return false;
    }
    let middle = first.map(|f| f / area);
    let (xx, yy) = (
        second[0] - area * middle[0] * middle[0],
        second[1] - area * middle[1] * middle[1],
    );
    let xy = second[2] - area * middle[0] * middle[1];
    // the way it falls most easily
    let turn = f64::midpoint(0.0, (2.0 * xy).atan2(xx - yy)) + std::f64::consts::FRAC_PI_2;
    let least = f64::midpoint(xx, yy) - ((xx - yy) / 2.0).hypot(xy);
    let along = lines.iter().flatten().map(|p| p[0] * turn.cos() + p[1] * turn.sin());
    let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
    high * high * (hi - lo) / 2.0 / least.max(1e-9) > MOST
}

/// The edge around `foot`, `wide` mm and one layer high, starting at z = 0. It stays inside `bed` ([x0, y0, x1, y1]) and out of
/// the way of `others`. Gives back where it lies, too. None where there is no room for it.
pub fn around(foot: &Flat, others: &Flat, wide: f64, bed: [f64; 4], first: f64) -> Option<(Solid, Flat)> {
    let outside = foot.filled();
    let [x0, y0, x1, y1] = bed;
    let room = Flat::of(&[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]).without(&others.grow(GAP));
    let edge = outside.grow(GAP + wide).without(&outside.grow(GAP)).shared(&room);
    let edge = edge.grow(-THIN / 2.0).grow(THIN / 2.0).shared(&edge);
    let mut all = vec![];
    for piece in edge.pieces() {
        let points: Vec<Flat> = points(&outside)
            .iter()
            .filter(|p| p.shared(&piece).area() > 0.5 * POINT * INTO)
            .map(|p| p.without(foot).shared(&room))
            .collect();
        // a loose bit of edge holds nothing
        if points.len() > 1 {
            all.push(piece);
            all.extend(points);
        }
    }
    let all = Flat::all(&all);
    (all.area() > 1.0).then(|| (all.raised(first).solid(), all))
}

/// Small bars from the outline outward, evenly spread.
fn points(outside: &Flat) -> Vec<Flat> {
    let mut out = vec![];
    for line in outside.lines() {
        let n = line.len();
        let side = |i: usize| {
            let (a, b) = (line[i], line[(i + 1) % n]);
            (a, b, (b[0] - a[0]).hypot(b[1] - a[1]))
        };
        let long: f64 = (0..n).map(|i| side(i).2).sum();
        let many = ((long / EVERY).round() as usize).max(3);
        let (mut i, mut done) = (0, 0.0);
        for k in 0..many {
            let at = (k as f64 + 0.5) * long / many as f64;
            while i + 1 < n && done + side(i).2 < at {
                done += side(i).2;
                i += 1;
            }
            let (a, b, l) = side(i);
            if l < 1e-9 {
                continue;
            }
            let along = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
            let t = if l > 2.0 * CORNER {
                (at - done).clamp(CORNER, l - CORNER)
            } else {
                (at - done).clamp(0.0, l)
            };
            let from = [a[0] + t * along[0], a[1] + t * along[1]];
            let mut off = [along[1], -along[0]];
            if outside.has([from[0] + 0.02 * off[0], from[1] + 0.02 * off[1]]) {
                off = off.map(|x| -x);
            }
            let corner = |side: f64, far: f64| [0, 1].map(|k| from[k] + side * POINT / 2.0 * along[k] + far * off[k]);
            let far = GAP + INTO;
            out.push(Flat::of(&[
                corner(-1.0, 0.0),
                corner(1.0, 0.0),
                corner(1.0, far),
                corner(-1.0, far),
            ]));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const BED: [f64; 4] = [0.0, 0.0, 300.0, 300.0];

    fn square(x: f64, y: f64, side: f64) -> Flat {
        Flat::of(&[[x, y], [x + side, y], [x + side, y + side], [x, y + side]])
    }

    #[test]
    fn it_touches_only_at_points_and_stays_out_of_holes() {
        let part = square(100.0, 100.0, 20.0).without(&square(105.0, 105.0, 10.0));
        let (solid, place) = around(&part, &Flat::empty(), 5.0, BED, 0.2).unwrap();
        assert_eq!(place.shared(&part).area(), 0.0);
        assert_eq!(place.shared(&square(105.0, 105.0, 10.0)).area(), 0.0);
        // a hair further out there are 16 points of 0.6 mm, and nothing else
        let near = place.shared(&part.filled().grow(0.1));
        assert_eq!(near.pieces().len(), 16);
        assert!((near.area() - 16.0 * POINT * 0.1).abs() < 0.01);
        let (lo, hi) = solid.size();
        assert!((hi[2] - lo[2] - 0.2).abs() < 1e-9 && (lo[0] - 94.6).abs() < 0.01);
        assert!(solid.closed().0);
    }

    #[test]
    fn tall_parts_on_small_feet_sway() {
        // the hinge test piece: 38 x 2.2 mm and 29 high, whichever way it is turned
        let thin = |turn: f64| {
            let (s, c) = turn.sin_cos();
            Flat::of(
                &[[-19.0, -1.1], [19.0, -1.1], [19.0, 1.1], [-19.0, 1.1]]
                    .map(|[x, y]| [50.0 + c * x - s * y, 70.0 + s * x + c * y]),
            )
        };
        assert!(
            [0.0, 0.4, 1.2, 1.6]
                .iter()
                .all(|t| sways(&thin(*t), 29.0) && !sways(&thin(*t), 15.0))
        );
        assert!(sways(&square(0.0, 0.0, 10.0), 60.0) && !sways(&square(0.0, 0.0, 20.0), 60.0));
        // four small legs far apart stand well
        let legs = [[0.0, 0.0], [50.0, 0.0], [0.0, 50.0], [50.0, 50.0]].map(|[x, y]| square(x, y, 5.0));
        assert!(!sways(&Flat::all(&legs), 100.0));
    }

    #[test]
    fn it_keeps_away_from_others_and_the_edge_of_the_plate() {
        let (part, other) = (square(1.0, 50.0, 20.0), square(24.0, 50.0, 20.0));
        let (_, place) = around(&part, &other, 5.0, BED, 0.2).unwrap();
        assert_eq!(place.shared(&other.grow(GAP - 0.01)).area(), 0.0);
        assert!(place.lines().iter().flatten().all(|p| p[0] >= 0.0));
    }
}
