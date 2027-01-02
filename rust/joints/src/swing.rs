//! Turns one part around another, as a lid on its hinge, and looks where they meet. Reads the hinge's own sizes off the shapes too.

use crate::{
    Report, Said,
    flat::{Loop, inside},
    number, often,
    plastics::Plastic,
    sizes,
    slice::{Plane, crossings, plus, unit},
    word,
};
use parry3d_f64::{
    math::{Pose, Vector},
    query::{self, ClosestPoints, PointQuery},
    shape::TriMesh,
};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;
use studio3d_ready::{
    hull::{V, cross, dot},
    solid::Solid,
};
use studio3d_shape::{kernel::Body, loose, together};
use studio3d_spools::py::{Obj, at, round};

const RAYS: usize = 48;
const STEP: f64 = 0.5;
/// Holes wider than this aren't a hinge's.
const WIDE: f64 = 15.0;

pub fn triple(a: &Obj, k: &str) -> Said<V> {
    let v: Option<Vec<f64>> = at(a, k).as_array().and_then(|l| l.iter().map(Value::as_f64).collect());
    let v = v.filter(|v| v.len() == 3 && v.iter().all(|x| x.is_finite() && x.abs() < 1e5));
    v.map(|v| [v[0], v[1], v[2]])
        .ok_or_else(|| format!("{k} is a place: three numbers in mm, x, y and z"))
}

/// "x", "-y" and so on, or three numbers.
pub fn way(a: &Obj, k: &str) -> Said<V> {
    if let Some(s) = at(a, k).as_str() {
        let (sign, s) = s
            .strip_prefix('-')
            .map_or((1.0, s.trim_start_matches('+')), |s| (-1.0, s));
        let n = ["x", "y", "z"].iter().position(|n| *n == s);
        let n = n.ok_or_else(|| format!("{k} is x, y or z, with a minus for the other way"))?;
        let mut v = [0.0; 3];
        v[n] = sign;
        return Ok(v);
    }
    unit(triple(a, k)?).ok_or_else(|| format!("{k} can't be 0, 0, 0"))
}

fn mesh(s: &Solid) -> Said<TriMesh> {
    let points = s.points.iter().map(|p| Vector::new(p[0], p[1], p[2])).collect();
    let faces = s.faces.iter().map(|f| f.map(|i| i as u32)).collect();
    TriMesh::new(points, faces).map_err(|_| "that part has no surface".into())
}

/// From corner to corner, in words.
fn reach(s: &Solid) -> String {
    let side = |i: usize, pick: fn(f64, f64) -> f64| s.points.iter().map(|p| p[i]).reduce(pick).unwrap_or(0.0);
    let corner = |pick| [0, 1, 2].map(|i| format!("{:.1}", side(i, pick))).join(", ");
    format!("[{}] to [{}]", corner(f64::min), corner(f64::max))
}

/// The loose piece of a file that is at a place, and all the rest.
pub fn pick(s: &Solid, near: V) -> Said<(Solid, Solid)> {
    let parts: Vec<Solid> = loose(s).into_iter().filter(|p| p.volume() > 0.0).collect();
    if parts.len() < 2 {
        return Err("the file is one piece, so nothing in it can turn. Either the parts touch somewhere, and would print stuck together, or you need to give them as two files".into());
    }
    let point = Vector::new(near[0], near[1], near[2]);
    let far: Vec<f64> = parts
        .iter()
        .map(|p| mesh(p).map_or(f64::MAX, |m| m.distance_to_local_point(point, false)))
        .collect();
    let best = (0..parts.len()).min_by(|a, b| far[*a].total_cmp(&far[*b])).unwrap_or(0);
    if far[best] > 2.0 {
        return Err(format!(
            "there is no part at that place; the nearest is {:.0} mm away. The parts reach from and to: {}",
            far[best],
            parts.iter().take(12).map(reach).collect::<Vec<_>>().join("; ")
        ));
    }
    let mut parts = parts;
    let one = parts.swap_remove(best);
    Ok((one, together(&parts)))
}

pub fn turned(s: &Solid, on: &V, along: &V, deg: f64) -> Solid {
    let (sin, cos) = deg.to_radians().sin_cos();
    let points = s.points.iter().map(|p| {
        let d = plus(p, on, -1.0);
        let c = cross(along, &d);
        let k = dot(along, &d) * (1.0 - cos);
        [0, 1, 2].map(|i| on[i] + d[i] * cos + c[i] * sin + along[i] * k)
    });
    Solid {
        points: points.collect(),
        faces: s.faces.clone(),
    }
}

fn place(v: &V) -> Value {
    json!(v.map(|x| round(x, 1)))
}

// ---- the hinge itself

/// What is around the axis at one spot.
#[derive(Clone, Copy, PartialEq)]
enum Around {
    Nothing,
    /// a hole: half as wide as this, with this much plastic around it
    Hole(f64, f64),
    /// plastic on the axis, this far out at least
    Pin(f64),
}

fn around(loops: &[Loop]) -> Around {
    let rays: Vec<Vec<f64>> = (0..RAYS)
        .map(|i| TAU * (i as f64 + 0.37) / RAYS as f64)
        .map(|t| crossings(loops, [0.0; 2], [t.cos(), t.sin()]))
        .collect();
    let first = rays.iter().filter_map(|r| r.first().copied()).fold(f64::MAX, f64::min);
    if first > WIDE {
        return Around::Nothing;
    }
    if inside(loops, [0.0; 2]) {
        return Around::Pin(first);
    }
    // closed most of the way around, or it isn't a hole
    let hit: Vec<&Vec<f64>> = rays.iter().filter(|r| r.len() > 1 && r[0] < 2.5 * first).collect();
    if hit.len() * 10 < RAYS * 9 {
        return Around::Nothing;
    }
    Around::Hole(first, hit.iter().map(|r| r[1] - r[0]).fold(f64::MAX, f64::min))
}

struct Knuckle {
    moving: bool,
    from: f64,
    to: f64,
    /// half the width of its narrowest hole, the plastic around it there, and for how long it is that narrow
    hole: Option<(f64, f64, f64)>,
    pin: Option<f64>,
}

fn knuckles(s: &Solid, moving: bool, on: &Plane, span: (f64, f64)) -> Vec<Knuckle> {
    let n = ((span.1 - span.0) / STEP).ceil().min(1200.0) as usize;
    let look = |t: f64| around(&on.moved(t).cut(s));
    let all: Vec<(f64, Around)> = (0..=n)
        .into_par_iter()
        .map(|i| span.0 + STEP * i as f64 + 0.013)
        .map(|t| (t, look(t)))
        .collect();
    // where it begins, to a hundredth
    let edge = |mut out: f64, mut within: f64| {
        for _ in 0..7 {
            let mid = f64::midpoint(out, within);
            if look(mid) == Around::Nothing {
                out = mid
            } else {
                within = mid
            }
        }
        within
    };
    let mut found = vec![];
    for run in all.chunk_by(|a, b| (a.1 == Around::Nothing) == (b.1 == Around::Nothing)) {
        if run[0].1 == Around::Nothing {
            continue;
        }
        let holes: Vec<(f64, f64)> = run
            .iter()
            .filter_map(|r| {
                if let Around::Hole(h, w) = r.1 {
                    Some((h, w))
                } else {
                    None
                }
            })
            .collect();
        let pins = run
            .iter()
            .filter_map(|r| if let Around::Pin(h) = r.1 { Some(h) } else { None });
        let least = holes.iter().map(|h| h.0).fold(f64::MAX, f64::min);
        let tight: Vec<_> = holes.iter().filter(|h| h.0 < least + 0.15).collect();
        let (a, b) = (run[0].0, run[run.len() - 1].0);
        found.push(Knuckle {
            moving,
            from: edge(a - STEP, a),
            to: edge(b + STEP, b),
            hole: (!tight.is_empty()).then(|| {
                (
                    least,
                    tight.iter().map(|h| h.1).fold(f64::MAX, f64::min),
                    tight.len() as f64 * STEP,
                )
            }),
            pin: pins.reduce(f64::min),
        });
    }
    found
}

/// Reads the hinge and tests it, when there is one on that axis.
fn hinge(moving: &Solid, fixed: &Solid, on: &Plane, a: &Obj) -> Said<Value> {
    let span = |s: &Solid| {
        let far = s.points.iter().map(|p| dot(&plus(p, &on.at, -1.0), &on.z));
        far.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
    };
    let (m, f) = (span(moving), span(fixed));
    let both = (m.0.min(f.0), m.1.max(f.1));
    let mut all = knuckles(moving, true, on, both);
    all.extend(knuckles(fixed, false, on, both));
    all.sort_by(|a, b| a.from.total_cmp(&b.from));
    let show = |k: &Knuckle| {
        let mut o = json!({"part": if k.moving { "moving" } else { "fixed" }, "from_mm": round(k.from, 1), "wide_mm": round(k.to - k.from, 2)});
        if let Some((h, w, long)) = k.hole {
            o["hole_mm"] = json!(round(2.0 * h, 2));
            o["wall_mm"] = json!(round(w, 2));
            o["narrow_for_mm"] = json!(round(long, 1));
        }
        if let Some(p) = k.pin {
            o["pin_mm"] = json!(round(2.0 * p, 2));
        }
        o
    };
    let side = all
        .windows(2)
        .filter(|w| w[0].moving != w[1].moving)
        .map(|w| w[1].from - w[0].to)
        .filter(|g| (-0.01..5.0).contains(g))
        .reduce(f64::min);
    let mut out =
        json!({"knuckles": all.iter().map(show).collect::<Vec<_>>(), "side_gap_mm": side.map(|g| round(g, 2))});
    let of = |moving: bool| all.iter().filter(move |k| k.moving == moving).filter_map(|k| k.hole);
    let wide = |moving: bool| of(moving).map(|h| h.2).sum::<f64>();
    if wide(true) > 0.0 && wide(false) > 0.0 {
        let hole = of(true).chain(of(false)).map(|h| 2.0 * h.0).fold(f64::MAX, f64::min);
        let mut b = Obj::new();
        for k in ["material", "openings", "screw_mm", "hard_pull_n", "printed"] {
            if !at(a, k).is_null() {
                b.insert(k.into(), at(a, k).clone());
            }
        }
        // the parts turn on the screw as long as one of them is loose on it, so the tightest hole is judged
        b.insert("hole_mm".into(), json!(hole));
        b.insert(
            "wall_mm".into(),
            json!(
                of(true)
                    .chain(of(false))
                    .map(|h| h.1)
                    .fold(f64::MAX, f64::min)
                    .clamp(0.0, 50.0)
            ),
        );
        b.insert(
            "knuckle_wide_mm".into(),
            json!(wide(true).min(wide(false)).clamp(0.5, 400.0)),
        );
        if let Some(g) = side {
            b.insert("side_gap_mm".into(), json!(g.clamp(0.0, 5.0)));
        }
        out["test"] = sizes::screw_hinge(&b)?;
    }
    Ok(out)
}

// ---- turning

struct Spot {
    deg: f64,
    /// mm³ of both in one place
    shared: f64,
    gap: f64,
    at: V,
}

fn spot(moving: &Solid, still: (&Solid, &TriMesh), on: &V, along: &V, deg: f64) -> Said<Spot> {
    let m = turned(moving, on, along, deg);
    let t = mesh(&m)?;
    let none = Pose::identity();
    let near = query::closest_points(&none, &t, &none, still.1, 20.0).map_err(|e| e.to_string())?;
    let at = |p: &Vector| [p.x, p.y, p.z];
    Ok(match near {
        ClosestPoints::WithinMargin(a, b) => {
            let (a, b) = (at(&a), at(&b));
            let d = plus(&a, &b, -1.0);
            Spot {
                deg,
                shared: 0.0,
                gap: dot(&d, &d).sqrt(),
                at: a,
            }
        }
        ClosestPoints::Disjoint => Spot {
            deg,
            shared: 0.0,
            gap: 20.0,
            at: *on,
        },
        ClosestPoints::Intersecting => {
            let of = |s: &Solid| Body::of(s).ok_or_else(|| "a part isn't closed, so it can't be tested".to_string());
            let both = of(&m)?.shared(&of(still.0)?);
            let s = both.solid();
            let middle = if s.points.is_empty() {
                *on
            } else {
                let (lo, hi) = s.size();
                [0, 1, 2].map(|i| f64::midpoint(lo[i], hi[i]))
            };
            Spot {
                deg,
                shared: both.volume().max(0.0),
                gap: 0.0,
                at: middle,
            }
        }
    })
}

/// Angles next to each other, as "12 to 30".
fn spans(v: &[&Spot], step: f64) -> String {
    let runs = v.chunk_by(|a, b| b.deg - a.deg < 1.5 * step);
    let say = |r: &[&Spot]| {
        let (a, b) = (r[0].deg, r[r.len() - 1].deg);
        if a == b {
            format!("{a:.0}")
        } else {
            format!("{a:.0} to {b:.0}")
        }
    };
    runs.map(say).collect::<Vec<_>>().join(", ")
}

/// The same, with the turning part in a file of its own, or picked out of the one file by a place on it.
pub fn swing_in(still: &Solid, moving: Option<&Solid>, a: &Obj) -> Said<Value> {
    if let Some(m) = moving {
        return swing(m, still, a);
    }
    if at(a, "moving_at").is_null() {
        return Err("say which part turns: a place on it as moving_at, in the same file, closed".into());
    }
    let (m, rest) = pick(still, triple(a, "moving_at")?)?;
    swing(&m, &rest, a)
}

pub fn swing(moving: &Solid, fixed: &Solid, a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    often(a)?;
    let on = triple(a, "axis_at")?;
    let along = way(a, "axis_along")?;
    let plane = Plane::new(on, along).ok_or("axis_along can't be 0, 0, 0")?;
    let to = number(a, "open_deg", 110.0, -360.0, 360.0)?;
    let need = number(a, "least_gap_mm", 0.2, 0.0, 5.0)?;
    if to.abs() < 1.0 {
        return Err("open_deg is how far it opens, in degrees. A minus turns it the other way".into());
    }
    let step = (to.abs() / 60.0).clamp(1.0, 3.0);
    let n = (to.abs() / step).round() as usize;
    let still = mesh(fixed)?;
    let all: Vec<Spot> = (0..=n)
        .into_par_iter()
        .map(|i| spot(moving, (fixed, &still), &on, &along, to * i as f64 / n as f64))
        .collect::<Said<_>>()?;
    let step = to.abs() / n as f64;
    let clash: Vec<&Spot> = all.iter().filter(|s| s.shared > 0.05).collect();
    // just after closed, parts that rest on each other are still close
    let tight: Vec<&Spot> = all
        .iter()
        .filter(|s| s.shared <= 0.05 && s.gap < need && s.deg.abs() > 8.0)
        .collect();
    let show = |s: &&Spot| json!({"deg": round(s.deg, 0), "at": place(&s.at), "gap_mm": round(s.gap, 2), "overlap_mm3": round(s.shared, 2)});
    let worst = clash.iter().max_by(|a, b| a.shared.total_cmp(&b.shared));
    if let Some(w) = worst {
        let when = spans(&clash, step);
        r.bad.push(format!("The parts run into each other at {when} degrees. Worst at {:.0} degrees, around x {:.1}, y {:.1}, z {:.1}.", w.deg, w.at[0], w.at[1], w.at[2]));
        r.fixes.push(json!({"change": "shape", "to": null, "at": place(&w.at), "say": "Cut away or round the edge at that place, or move the axis further out."}));
    }
    if let Some(w) = tight.iter().min_by(|a, b| a.gap.total_cmp(&b.gap)) {
        let said = format!(
            "Only {:.2} mm between the parts at {} degrees, around x {:.1}, y {:.1}, z {:.1}. A print isn't that exact, so they will rub or catch.",
            w.gap,
            spans(&tight, step),
            w.at[0],
            w.at[1],
            w.at[2]
        );
        if w.gap < need / 2.0 { &mut r.bad } else { &mut r.watch }.push(said);
        r.fixes.push(json!({"change": "shape", "to": need.max(0.3), "at": place(&w.at), "say": "Leave at least this gap at that place."}));
    }
    let mut hinge = hinge(moving, fixed, &plane, a)?;
    let test = &hinge["test"].take();
    for (k, to) in [("problems", &mut r.bad), ("watch", &mut r.watch)] {
        to.extend(
            test[k]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from)),
        );
    }
    r.fixes.extend(test["fixes"].as_array().into_iter().flatten().cloned());
    if test.is_null() {
        r.notes.push("No holes of both parts were found on that axis, so only the turning was tested. If this is a hinge, check axis_at and axis_along.".into());
    } else {
        r.sources.push("hole-sizes");
        r.notes
            .push("The knuckles were read off the shapes, around the axis you gave.".into());
    }
    let free = all
        .iter()
        .take_while(|s| s.shared <= 0.05)
        .last()
        .map(|s| round(s.deg, 0));
    let least = all
        .iter()
        .filter(|s| s.deg.abs() > 8.0)
        .min_by(|a, b| a.gap.total_cmp(&b.gap));
    hinge["test"] = test["facts"].clone();
    Ok(r.done(
        "swing",
        json!({"positions": all.len(), "opens_freely_to_deg": free, "closed": all.first().as_ref().map(show), "closest": least.as_ref().map(show),
               "worst": worst.map(show), "hinge": hinge}),
    ))
}
