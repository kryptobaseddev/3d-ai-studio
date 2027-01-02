//! Bends a latch as it is in the file: cuts through it, and bends that outline.

use crate::{
    ENOUGH, PRINTS, Report, Said,
    flat::{Loop, Mesh, P, hold, inside, off},
    judge,
    life::{Flex, live},
    lived, number, often,
    plastics::{Plastic, RUB},
    sizes::{clip_facts, open_lips, over, past},
    slice::{Plane, crossings},
    swing::{triple, way},
    word,
};
use serde_json::{Value, json};
use studio3d_ready::{
    hull::{V, dot},
    solid::Solid,
};
use studio3d_spools::py::{Obj, at, round};

fn area(loops: &[Loop]) -> f64 {
    let one = |l: &Loop| {
        (0..l.len())
            .map(|i| (l[i], l[(i + 1) % l.len()]))
            .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
            .sum::<f64>()
    };
    (loops.iter().map(one).sum::<f64>() / 2.0).abs()
}

/// How wide the part is across the cut, counting what is thinner there for less.
fn width(s: &Solid, on: &Plane, here: f64) -> f64 {
    let far = s.points.iter().map(|p| dot(&[0, 1, 2].map(|i| p[i] - on.at[i]), &on.z));
    let (lo, hi) = far.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let step = (hi - lo) / 60.0;
    (0..60)
        .map(|i| lo + step * (f64::from(i) + 0.5))
        .map(|t| (area(&on.moved(t).cut(s)) / here).min(1.0) * step)
        .sum()
}

pub fn bend(s: &Solid, a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.push("layer-pull");
    let often = often(a)?;
    let pin = !at(a, "pin_at").is_null();
    let here = triple(a, if pin { "pin_at" } else { "push_at" })?;
    let on = Plane::new(here, way(a, "across")?).ok_or("across can't be 0, 0, 0")?;
    let loops = on.cut(s);
    let size = area(&loops);
    if size < 0.1 {
        return Err(
            "there is no plastic in that plane. Check the place, and that `across` is the way the latch is wide".into(),
        );
    }
    let wide = number(a, "wide_mm", width(s, &on, size), 0.3, 500.0)?;
    let up = if at(a, "layers_up").is_null() {
        [0.0, 0.0, 1.0]
    } else {
        way(a, "layers_up")?
    };
    let flat = on.way(&up);
    let up = (flat[0].hypot(flat[1]) > 0.5).then(|| flat.map(|x| x / flat[0].hypot(flat[1])));
    if pin {
        clips(r, p, &loops, &on, (wide, up, often), a)
    } else {
        arm(r, p, &loops, &on, (wide, up, often), a)
    }
}

fn spot(on: &Plane, p: P) -> Value {
    let v: V = on.back(p);
    json!(v.map(|x| round(x, 1)))
}

type How = (f64, Option<P>, usize);

/// Snaps over a round pin.
fn clips(mut r: Report, p: &Plastic, loops: &[Loop], on: &Plane, (wide, up, often): How, a: &Obj) -> Said<Value> {
    let pin = number(a, "pin_mm", 3.0, 0.5, 100.0)?;
    let out = on.way(&way(a, "pin_leaves")?);
    let long = out[0].hypot(out[1]);
    if long < 0.9 {
        return Err(
            "pin_leaves is the way the pin goes out of the latch; it can't be the way the latch is wide".into(),
        );
    }
    let out = out.map(|x| x / long);
    let side = [-out[1], out[0]];
    if inside(loops, [0.0; 2]) {
        return Err("pin_at is inside the plastic. Give the middle of the pin when the latch is shut".into());
    }
    // the narrowest place on each side on the way out
    let (mut lips, mut seen) = ([(f64::MAX, [0.0; 2]); 2], false);
    for i in 0..=400 {
        let t = 3.0 * pin * f64::from(i) / 400.0;
        let c = out.map(|x| x * t);
        if inside(loops, c) {
            return Err("something is in the pin's way out. Check pin_leaves".into());
        }
        for (k, sign) in [1.0, -1.0].iter().enumerate() {
            let way = side.map(|x| x * sign);
            if let Some(d) = crossings(loops, c, way).first().filter(|d| **d < 1.5 * pin) {
                seen = true;
                if *d < lips[k].0 - 1e-6 {
                    lips[k] = (*d, [0, 1].map(|j| c[j] + way[j] * d));
                }
            }
        }
    }
    let mouth = lips[0].0 + lips[1].0;
    if !seen || mouth > 1e6 {
        return Err("there is no mouth around that pin. Check pin_at and pin_leaves".into());
    }
    let by = lips.map(|l| (pin / 2.0 - l.0).max(0.0));
    if by[0] + by[1] < 0.02 {
        r.bad.push(format!(
            "The mouth is {mouth:.2} mm wide and the pin {pin:.2} mm, so nothing holds it."
        ));
        r.fix("mouth_mm", pin - 0.3, "Make the mouth narrower than the pin.");
        return Ok(r.done("bend", json!({"mouth_mm": round(mouth, 2)})));
    }
    let m = Mesh::of(loops)?.only(lips[0].1);
    let (f, spots) = open_lips(p, &m, [(lips[0].1, by[0]), (lips[1].1, by[1])], side, wide, up)?;
    let l = live(p, &f, often, PRINTS);
    judge(&mut r, &l, often, "latch");
    let hurts = if f.across > f.along / 2.0 { spots[1] } else { spots[0] };
    if l.good < ENOUGH {
        // everything grows with how far the lips move
        let good = |k: f64| {
            live(
                p,
                &Flex {
                    push: f.push * k,
                    along: f.along * k,
                    across: f.across * k,
                    force: f.force * k,
                    ..f.clone()
                },
                often,
                300,
            )
            .good
                >= 97.0
        };
        let wider = crate::nearest(1.0, 0.05, good).map(|k| ((pin - k * (pin - mouth)) * 20.0).ceil() / 20.0);
        // wider than that and the pin falls out
        if let Some(wider) = wider.filter(|w| pin - w > 0.19) {
            r.fix("mouth_mm", wider, "A wider mouth.");
        }
        r.fixes.push(json!({"change": "shape", "to": null, "at": spot(on, hurts), "say": "It is pulled hardest here. Make this place thinner over a longer stretch, or round its corner."}));
        across(&mut r, &f);
    }
    let push = past(pin, lips.map(|l| l.0), f.force / f.push);
    match push {
        None => r.watch.push("The pin meets the lips so steeply that it jams.".into()),
        Some(n) if n > 60.0 => r.watch.push(format!(
            "It takes about {n:.0} N right at the pin to open, too much for fingers unless a handle gives leverage."
        )),
        Some(n) if n < 4.0 => r
            .watch
            .push(format!("It opens at about {n:.1} N, so a knock can open it.")),
        Some(_) => {}
    }
    if pin - mouth < 0.2 {
        r.watch.push(format!(
            "The mouth is only {:.2} mm narrower than the pin. A print can lose that, and then nothing holds.",
            pin - mouth
        ));
        r.fix(
            "mouth_mm",
            pin - 0.35,
            "A little narrower, so that it still holds when it prints wide.",
        );
    }
    let mut facts = clip_facts(p, &l, &f, often, mouth, push);
    facts["hardest_at"] = spot(on, hurts);
    facts["wide_mm"] = json!(round(wide, 1));
    Ok(r.done("bend", facts))
}

fn across(r: &mut Report, f: &Flex) {
    if f.across > f.along / 2.0 {
        r.fixes.push(json!({"change": "layers_up", "to": null, "say": "The layers are pulled apart there. Print the latch lying on its side."}));
    }
}

/// Held in one place, pushed aside in another.
fn arm(mut r: Report, p: &Plastic, loops: &[Loop], on: &Plane, (wide, up, often): How, a: &Obj) -> Said<Value> {
    let by = triple(a, "push_mm")?;
    let way = on.way(&by);
    let push = way[0].hypot(way[1]);
    if push < 0.02 {
        return Err(
            "push_mm is how far the tip is pushed, in x, y and z, and not along the way the latch is wide".into(),
        );
    }
    let (lo, hi) = (triple(a, "held_from")?, triple(a, "held_to")?);
    let m = Mesh::of(loops)?.only([0.0; 2]);
    let within = |q: &P| {
        let v = on.back(*q);
        (0..3).all(|i| v[i] >= lo[i].min(hi[i]) - 1e-6 && v[i] <= lo[i].max(hi[i]) + 1e-6)
    };
    let mid = [0, 1, 2].map(|i| f64::midpoint(lo[i], hi[i]));
    // the box only has to hold it in the plane of the cut
    let flat = |q: &P| {
        let v = on.back(*q);
        let k = dot(&[0, 1, 2].map(|i| mid[i] - v[i]), &on.z);
        on.flat(&[0, 1, 2].map(|i| v[i] + k * on.z[i]))
    };
    let held: Vec<usize> = (0..m.nodes.len())
        .filter(|i| within(&m.nodes[*i]) || within(&flat(&m.nodes[*i])))
        .collect();
    if held.is_empty() {
        return Err("no plastic is between held_from and held_to in that plane".into());
    }
    let tip = m.near([0.0; 2]);
    if tip.iter().any(|i| held.contains(i)) {
        return Err("the place that is pushed is also held".into());
    }
    let mut skip: Vec<(P, f64)> = tip.iter().map(|i| (m.nodes[*i], 0.5)).collect();
    let most = |i: &usize| m.nodes[*i];
    // the border of what is held is sharper than the part is
    let free: Vec<P> = (0..m.nodes.len())
        .filter(|i| !held.contains(i))
        .map(|i| m.nodes[i])
        .collect();
    let edge = held
        .iter()
        .map(most)
        .filter(|h| free.iter().any(|f| off(*f, *h) < 0.5))
        .take(400);
    skip.extend(edge.map(|h| (h, 0.25)));
    let mut pushes = vec![(tip, way.map(|x| x / push), push)];
    pushes.extend(hold(&held));
    let b = m.bend(p.stiff, wide, &pushes, up, &skip)?;
    let f = Flex {
        push,
        differs: 0.05,
        along: b.along.0,
        across: b.across.0.max(0.0),
        force: b.forces[0].abs(),
        wide,
        loaded: word(a, "closed", "resting") == "bent",
    };
    let l = live(p, &f, often, PRINTS);
    judge(&mut r, &l, often, "latch");
    let hurts = if f.across > f.along / 2.0 {
        b.across.1
    } else {
        b.along.1
    };
    if l.good < ENOUGH {
        let good = |k: f64| {
            live(
                p,
                &Flex {
                    push: f.push * k,
                    along: f.along * k,
                    across: f.across * k,
                    force: f.force * k,
                    ..f.clone()
                },
                often,
                300,
            )
            .good
                >= 97.0
        };
        if let Some(k) = crate::nearest(1.0, 0.05, good) {
            r.fix(
                "push_mm",
                (push * k * 20.0).floor() / 20.0,
                "Push it aside less: a smaller catch.",
            );
        }
        r.fixes.push(json!({"change": "shape", "to": null, "at": spot(on, hurts), "say": "It is pulled hardest here. Round the corner, or make the arm longer or thinner."}));
        across(&mut r, &f);
    }
    let n = |k: &str, usual: f64| -> Said<Value> {
        Ok(over(f.force, number(a, k, usual, 1.0, 90.0)?, RUB).map_or(Value::Null, |x| json!(round(x, 1))))
    };
    Ok(r.done(
        "bend",
        json!({"life": lived(&l, often), "stretch_percent": round(100.0 * f.along.max(f.across) / p.stiff, 2), "aside_n": round(f.force, 1),
               "push_shut_n": n("slope_in_deg", 30.0)?, "pull_open_n": n("slope_out_deg", 45.0)?, "hardest_at": spot(on, hurts), "wide_mm": round(wide, 1)}),
    ))
}
