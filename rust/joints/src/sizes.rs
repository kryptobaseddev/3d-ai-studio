//! Joints from their sizes alone.

use crate::{
    ENOUGH, PRINTS, Report, Said, TRY,
    flat::{Loop, Mesh, P, hold, off},
    judge,
    life::{Dice, Flex, live, share},
    lived, nearest, needed, number, often,
    plastics::{ACROSS, LEFT, Plastic, RUB, WEAR},
    word,
};
use serde_json::{Value, json};
use std::f64::consts::PI;
use studio3d_spools::py::{Obj, round};

/// Printed holes come out this much smaller: usual, and how much that differs. Up to 0.4 in `hole-sizes`; less on a tuned printer.
const SHRINK: (f64, f64) = (0.2, 0.08);
/// A round pin in a hole pulls its edges this much harder than an even pull would.
const EDGE: f64 = 2.5;
/// What is left over when it is pulled hard once.
const SPARE: f64 = 1.5;
/// Lengths M3 screws are sold in.
const SCREWS: [f64; 12] = [6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0];
/// Fingers manage about this much, and less than this opens by itself in a bag. Our own reading.
const HAND: (f64, f64) = (4.0, 60.0);

pub fn sizes(a: &Obj) -> Said<Value> {
    match word(a, "joint", "") {
        "screw_hinge" => screw_hinge(a),
        "printed_hinge" => printed_hinge(a),
        "snap_arm" => snap_arm(a),
        "clip" => clip(a),
        "spring_latch" => spring_latch(a),
        _ => Err("joint is one of screw_hinge, printed_hinge, snap_arm, clip and spring_latch".into()),
    }
}

/// How hard a push along is, when it has to push something aside over a slope of this many degrees. None: it can't.
pub fn over(aside: f64, slope: f64, rub: f64) -> Option<f64> {
    let t = slope.to_radians().tan();
    let under = 1.0 - rub * t;
    (slope < 89.0 && under > 0.05).then(|| aside * (rub + t) / under)
}

// ---- hinges

pub fn screw_hinge(a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.push("hole-sizes");
    let often = often(a)?;
    let screw = number(a, "screw_mm", 3.0, 2.0, 10.0)?;
    let hole = number(a, "hole_mm", screw + 0.4, 1.0, 30.0)?;
    let wall = match a.get("wall_mm") {
        Some(_) => needed(a, "wall_mm", 0.0, 50.0)?,
        None => (needed(a, "knuckle_mm", screw, 60.0)? - hole) / 2.0,
    };
    let wide = needed(a, "knuckle_wide_mm", 0.5, 400.0)?;
    let side = number(a, "side_gap_mm", 0.4, 0.0, 10.0)?;
    let pull = number(a, "hard_pull_n", 100.0, 1.0, 2000.0)?;
    let upright = word(a, "printed", "lying") == "upright";

    let turns = |hole: f64| share(PRINTS, |d| hole - d.about(SHRINK.0, SHRINK.1) > screw - 0.05 + 0.02);
    let ok = turns(hole);
    if ok < ENOUGH {
        let said = format!(
            "The screw hole comes out too tight to turn freely in {:.0} of 100 prints.",
            100.0 - ok
        );
        if ok < 80.0 { &mut r.bad } else { &mut r.watch }.push(said);
        r.fix(
            "hole_mm",
            screw + 0.4,
            "Make the turning holes 0.4 mm wider than the screw.",
        );
    }
    if hole > screw + 0.8 {
        r.watch.push(format!(
            "The hole is {:.1} mm wider than the screw, so the lid wobbles.",
            hole - screw
        ));
        r.fix(
            "hole_mm",
            screw + 0.4,
            "0.4 mm more than the screw turns freely without much play.",
        );
    }
    let free = |side: f64| share(PRINTS, |d| side - d.about(p.spread.0, p.spread.1) > 0.03);
    let sides = free(side);
    if sides < ENOUGH {
        r.watch.push(format!(
            "The knuckles rub against each other in {:.0} of 100 prints.",
            100.0 - sides
        ));
        r.fix("side_gap_mm", 0.4, "Leave 0.4 mm between the knuckles.");
    }
    // an upright axis has its layers around the hole; a lying one can be split along them
    let holds = p.strong * if upright { 1.0 } else { ACROSS };
    let pulled = |wall: f64| pull * EDGE / (2.0 * wall.max(0.01) * wide);
    let spare = holds / pulled(wall);
    if spare < SPARE {
        let said = format!(
            "A hard pull of {pull:.0} N can split the knuckle: it holds {:.0} N.",
            pull * spare
        );
        if spare < 1.0 { &mut r.bad } else { &mut r.watch }.push(said);
        r.fix("wall_mm", wall * SPARE / spare, "More plastic around the hole.");
        r.fix(
            "knuckle_wide_mm",
            wide * SPARE / spare,
            "Or wider knuckles on the part that has the least.",
        );
    }
    if wall < 1.2 {
        r.watch.push(format!(
            "Only {wall:.1} mm of plastic around the hole: that is one or two lines."
        ));
        r.fix(
            "wall_mm",
            2.4,
            "Six lines around the hole make it strong without more infill.",
        );
    }
    // a half turn there and back, pressed with 5 N
    let worn = WEAR * 5.0 * (PI * screw / 1000.0) * often as f64 / (screw * wide);
    if worn > 0.3 {
        r.watch
            .push(format!("The hole wears {worn:.1} mm wider in {often} openings."));
        r.fix("knuckle_wide_mm", wide * worn / 0.3, "Wider knuckles wear less.");
    }
    let mut facts = json!({
        "turns_freely_percent": round(ok, 1), "knuckles_clear_percent": round(sides, 1), "wall_mm": round(wall, 2),
        "holds_n": round(pull * spare, 0), "hard_pull_n": pull, "play_mm": round((hole - SHRINK.0 - screw).max(0.0) + 0.05, 2),
        "worn_mm": round(worn, 3), "openings": often,
    });
    if a.contains_key("through_mm") {
        let through = needed(a, "through_mm", 2.0, 200.0)?;
        // the nut, and one turn of the thread past it
        let least = through + 0.8 * screw + 0.5;
        match SCREWS.iter().find(|l| **l >= least) {
            Some(l) => facts["screw"] = json!(format!("M{screw} x {l}")),
            None => r
                .watch
                .push("No common screw is long enough. Use two shorter ones, one for each end.".into()),
        }
    }
    r.notes.push("Tighten the nut until the knuckles touch, then back a quarter turn. A lock nut, or a second nut, keeps it there.".into());
    Ok(r.done("screw_hinge", facts))
}

fn printed_hinge(a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.extend(["pip-gaps", "layer-pull"]);
    let often = often(a)?;
    let pin = needed(a, "pin_mm", 1.0, 40.0)?;
    let gap = needed(a, "gap_mm", 0.0, 5.0)?;
    let side = number(a, "side_gap_mm", gap, 0.0, 10.0)?;
    let wide = needed(a, "knuckle_wide_mm", 0.5, 400.0)?;
    let knuckle = needed(a, "knuckle_mm", pin, 80.0)?;
    let pull = number(a, "hard_pull_n", 60.0, 1.0, 2000.0)?;
    let upright = word(a, "printed", "lying") == "upright";
    let cones = word(a, "pin", "rod") == "cones";
    // a lying pin sags into the gap under it
    let sag = if upright { 0.0 } else { 0.03 };
    let free = |g: f64| share(PRINTS, |d| g - sag - d.about(p.spread.0, p.spread.1) > 0.0);
    let (around, sides) = (free(gap), free(side));
    if around.min(sides) < ENOUGH {
        let said = format!(
            "The joint prints stuck together in {:.0} of 100 prints.",
            100.0 - around.min(sides)
        );
        if around.min(sides) < 80.0 {
            &mut r.bad
        } else {
            &mut r.watch
        }
        .push(said);
        if let Some(g) = nearest(gap.min(side), 0.8, |g| free(g) >= 98.0) {
            let g = (g * 20.0).ceil() / 20.0;
            r.fix(
                "gap_mm",
                g,
                "The gap on every side of the pin, and between the knuckles.",
            );
        }
    }
    if gap > 0.5 {
        r.watch
            .push(format!("A gap of {gap} mm on each side makes the lid wobble."));
        r.fix("gap_mm", 0.35, "Wide enough to come free, with less play.");
    }
    let weak = p.strong * if upright { ACROSS } else { 1.0 };
    let wall = (knuckle - pin) / 2.0 - gap;
    let mut facts = json!({
        "comes_free_percent": round(around.min(sides), 1), "wall_mm": round(wall, 2), "play_mm": round(2.0 * (gap - p.spread.0).max(0.0), 2),
        "hard_pull_n": pull, "openings": often,
    });
    let pins = |pin: f64| {
        if cones {
            // cut off halfway up, where it is half as thick
            0.5 * p.strong * ACROSS.max(weak / p.strong) * 2.0 * PI * (pin / 2.0).powi(2) / 4.0
        } else {
            // bent between two knuckles, and cut off at both sides
            let bends = weak * PI * pin.powi(3) / 32.0 * 8.0 / (wide + 2.0 * side);
            let cut = 0.5 * weak * 2.0 * PI * pin * pin / 4.0;
            bends.min(cut)
        }
    };
    let holds = pins(pin);
    if holds < pull * SPARE {
        let said = format!("The pin breaks at about {holds:.0} N; a hard pull is {pull:.0} N.");
        if holds < pull { &mut r.bad } else { &mut r.watch }.push(said);
        if let Some(d) = nearest(pin, 30.0, |d| pins(d) >= pull * SPARE) {
            r.fix("pin_mm", (d * 10.0).ceil() / 10.0, "A thicker pin.");
        }
        if upright && !cones {
            r.fixes.push(json!({"change": "printed", "to": "lying", "say": "Print the pin lying down: upright, its layers snap apart."}));
        }
        r.fixes
            .push(json!({"change": "joint", "to": "screw_hinge", "say": "Or use an M3 screw as the pin."}));
    }
    facts["pin_holds_n"] = json!(round(holds, 0));
    let knuckles = 2.0 * wall.max(0.01) * wide * p.strong * if upright { 1.0 } else { ACROSS } / EDGE;
    facts["knuckle_holds_n"] = json!(round(knuckles, 0));
    if knuckles < pull * SPARE || wall < 1.2 {
        let said =
            format!("The knuckle has {wall:.1} mm of plastic around the pin and splits at about {knuckles:.0} N.");
        if knuckles < pull { &mut r.bad } else { &mut r.watch }.push(said);
        let need = (wall.max(0.01) * pull * SPARE / knuckles).max(1.6);
        r.fix("knuckle_mm", pin + 2.0 * (gap + need), "More plastic around the pin.");
    }
    if cones {
        let deep = needed(a, "cone_deep_mm", 0.2, 30.0)?;
        let least = deep - side;
        facts["cone_holds_by_mm"] = json!(round(least, 2));
        if least < 1.0 {
            let said = format!("When the lid slides to one side, only {least:.1} mm of the cone still holds it.");
            if least < 0.4 { &mut r.bad } else { &mut r.watch }.push(said);
            r.fix("cone_deep_mm", side + 1.2, "Deeper cones can't slip out.");
        }
    }
    let worn = WEAR * 5.0 * (PI * pin / 1000.0) * often as f64 / (pin * wide);
    facts["worn_mm"] = json!(round(worn, 3));
    r.notes
        .push("Free it by turning it a little both ways. Don't pull.".into());
    Ok(r.done("printed_hinge", facts))
}

// ---- latches

#[derive(Clone, Copy)]
struct Arm {
    long: f64,
    thick: f64,
    tip: f64,
    wide: f64,
    catch: f64,
    round: f64,
    across: bool,
    loaded: bool,
}

impl Arm {
    /// How much harder its root is pulled because of the corner there (Peterson's shoulder in bending).
    fn corner(&self) -> f64 {
        (0.907 * (self.round.max(0.2) / self.thick).powf(-0.333)).max(1.0)
    }

    /// The stretch at the root, without the corner. An arm half as thick at its tip stretches less (`snap-guide`).
    fn stretch(&self) -> f64 {
        let thin = (self.tip / self.thick).clamp(0.5, 1.0);
        (1.5 - (1.0 - thin) / 0.5 * (1.5 - 1.0 / 1.09)) * self.thick * self.catch / self.long.powi(2)
    }

    fn flex(&self, p: &Plastic) -> Flex {
        let along = p.stiff * self.stretch() * self.corner();
        Flex {
            push: self.catch,
            differs: 0.05,
            along,
            across: if self.across { along } else { 0.0 },
            force: self.wide * self.thick.powi(2) * p.stiff * self.stretch() / (6.0 * self.long),
            wide: self.wide,
            loaded: self.loaded,
        }
    }
}

fn snap_arm(a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.extend(["snap-guide", "layer-pull"]);
    let often = often(a)?;
    let thick = needed(a, "thick_mm", 0.3, 20.0)?;
    let arm = Arm {
        long: needed(a, "long_mm", 2.0, 300.0)?,
        thick,
        tip: number(a, "tip_thick_mm", thick, 0.3, 20.0)?,
        wide: needed(a, "wide_mm", 0.5, 300.0)?,
        catch: needed(a, "catch_mm", 0.05, 20.0)?,
        round: number(a, "root_round_mm", 0.2, 0.0, 20.0)?,
        across: word(a, "printed", "lying") == "upright",
        loaded: word(a, "closed", "resting") == "bent",
    };
    let (push, pull) = (
        number(a, "slope_in_deg", 30.0, 1.0, 90.0)?,
        number(a, "slope_out_deg", 45.0, 1.0, 90.0)?,
    );
    let flex = arm.flex(p);
    let l = live(p, &flex, often, PRINTS);
    judge(&mut r, &l, often, "arm");
    if l.good < ENOUGH {
        let good = |arm: Arm| live(p, &arm.flex(p), often, TRY).good >= 97.0;
        let up = |x: f64| (x * 10.0).ceil() / 10.0;
        if arm.round < 0.5 * arm.thick {
            let rounder = Arm {
                round: 0.5 * arm.thick,
                ..arm
            };
            let enough = if good(rounder) {
                "This is enough by itself."
            } else {
                "Do this as well as one of the others."
            };
            r.fix(
                "root_round_mm",
                0.5 * arm.thick,
                &format!("Round the corner at the root. {enough}"),
            );
        }
        if arm.across {
            let lying = if good(Arm { across: false, ..arm }) {
                "This is enough by itself."
            } else {
                "Do this first."
            };
            r.fixes.push(json!({"change": "printed", "to": "lying", "say": format!("Print it on its side, so that the layers run along the arm. {lying}")}));
        }
        if let Some(x) = nearest(arm.long, arm.long * 6.0, |long| good(Arm { long, ..arm })) {
            r.fix("long_mm", up(x), "Or a longer arm.");
        }
        if let Some(x) = nearest(arm.thick, 0.8f64.min(arm.thick), |t| {
            good(Arm {
                thick: t,
                tip: arm.tip.min(t),
                ..arm
            })
        }) {
            r.fix(
                "thick_mm",
                (x * 10.0).floor() / 10.0,
                "Or a thinner arm. It also holds less.",
            );
        }
        if let Some(x) = nearest(arm.catch, 0.3f64.min(arm.catch), |catch| good(Arm { catch, ..arm })) {
            r.fix("catch_mm", (x * 20.0).floor() / 20.0, "Or a smaller catch.");
        }
    }
    let (on, off) = (over(flex.force, push, RUB), over(flex.force, pull, RUB));
    hands(&mut r, on, off, "wide_mm");
    if arm.catch < 0.4 {
        r.watch
            .push("A catch this small can be lost in how exactly it prints.".into());
        r.fix("catch_mm", 0.5, "At least half a millimeter.");
    }
    let n = |x: Option<f64>| x.map_or(Value::Null, |x| json!(round(x, 1)));
    Ok(r.done(
        "snap_arm",
        json!({"life": lived(&l, often), "stretch_percent": round(100.0 * flex.along / p.stiff, 2), "push_shut_n": n(on), "pull_open_n": n(off),
               "aside_n": round(flex.force, 1), "corner_makes_it_worse_by": round(arm.corner(), 2)}),
    ))
}

fn hands(r: &mut Report, on: Option<f64>, off: Option<f64>, wider: &str) {
    if on.is_none_or(|f| f > HAND.1) {
        let how = on.map_or("It can't be pushed shut: the slope is too steep.".into(), |f| {
            format!("Pushing it shut takes about {f:.0} N, too much for fingers.")
        });
        r.watch.push(how);
        r.fixes.push(
            json!({"change": "slope_in_deg", "to": 25, "say": "A flatter slope, a smaller catch or a thinner arm."}),
        );
    }
    match off {
        None => r
            .notes
            .push("It won't pull open: that slope locks. Give people a tab to bend it back with.".into()),
        Some(f) if f > HAND.1 => {
            r.watch
                .push(format!("Opening it takes about {f:.0} N, too much for fingers."));
        }
        Some(f) if f < HAND.0 => {
            r.watch
                .push(format!("It opens at about {f:.1} N, so a knock can open it."));
            r.fixes
                .push(json!({"change": wider, "to": null, "say": "Make it wider or thicker, or the catch steeper."}));
        }
        Some(_) => {}
    }
}

/// The hardest push to get a round pin past two lips that stand `half` from its middle line. `each`: N per mm that a lip moves.
pub fn past(pin: f64, half: [f64; 2], each: f64) -> Option<f64> {
    let r = pin / 2.0;
    let mut most: f64 = 0.0;
    for lip in half.iter().filter(|h| **h < r) {
        let start = (r * r - lip * lip).sqrt();
        let mut here: f64 = 0.0;
        for i in 0..=200 {
            let x = start * f64::from(i) / 200.0;
            let y = (r * r - x * x).sqrt();
            here = here.max(over((y - lip) * each, (x / y).atan().to_degrees(), RUB)?);
        }
        most += here;
    }
    Some(most)
}

/// A ring that is open on one side.
fn ring(hole: f64, outer: f64, mouth: f64) -> Loop {
    let h = mouth / 2.0;
    let arc = |r: f64| {
        let from = (h / r).asin();
        (0..=90)
            .map(move |i| from + (2.0 * PI - 2.0 * from) * f64::from(i) / 90.0)
            .map(move |t| [r * t.cos(), r * t.sin()])
    };
    let mut l: Loop = arc(outer).collect();
    let mut back: Loop = arc(hole / 2.0).collect();
    back.reverse();
    l.extend(back);
    l
}

/// Opens two lips, each by this much, sideways. The pull in the plastic and the force on each.
pub fn open_lips(
    p: &Plastic,
    m: &Mesh,
    lips: [(P, f64); 2],
    side: P,
    wide: f64,
    up: Option<P>,
) -> Said<(Flex, [P; 2])> {
    let apart = lips.iter().zip([1.0, -1.0]);
    let mut pushes: Vec<_> = apart.map(|((at, by), way)| (m.near(*at), side, by * way)).collect();
    // its back is pinned at one spot, which only keeps it from floating away
    let gap = |n: &usize| off(m.nodes[*n], lips[0].0) + off(m.nodes[*n], lips[1].0);
    let back = (0..m.nodes.len()).max_by(|a, b| gap(a).total_cmp(&gap(b)));
    pushes.extend(hold(&back.into_iter().collect::<Vec<_>>()));
    let skip = lips.map(|l| (l.0, 0.5));
    let b = m.bend(p.stiff, wide, &pushes, up, &skip)?;
    let push = lips[0].1.max(lips[1].1);
    Ok((
        Flex {
            push,
            differs: 0.05,
            along: b.along.0,
            across: b.across.0.max(0.0),
            force: b.forces[0].abs().max(b.forces[1].abs()),
            wide,
            loaded: false,
        },
        [b.along.1, b.across.1],
    ))
}

fn clip(a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.push("layer-pull");
    let often = often(a)?;
    let pin = number(a, "pin_mm", 3.0, 1.0, 60.0)?;
    let hole = number(a, "hole_mm", pin + 0.3, 1.0, 62.0)?;
    let wall = needed(a, "wall_mm", 0.4, 30.0)?;
    let mouth = needed(a, "mouth_mm", 0.3, 60.0)?;
    let wide = needed(a, "wide_mm", 0.5, 300.0)?;
    if mouth >= pin {
        return Err("the mouth is as wide as the pin, so nothing snaps".into());
    }
    if mouth >= hole {
        return Err("the mouth must be narrower than the hole".into());
    }
    let upright = word(a, "printed", "lying") == "upright";
    let try_one = |wall: f64, mouth: f64| -> Said<Flex> {
        let m = Mesh::of(&[ring(hole, hole / 2.0 + wall, mouth)])?.only([-hole / 2.0 - wall / 2.0, 0.0]);
        let x = ((hole / 2.0).powi(2) - (mouth / 2.0).powi(2)).sqrt();
        let by = (pin - mouth) / 2.0;
        // upright means the pin's axis lies and the layers cross the ring's back
        let up = upright.then_some([0.0, 1.0]);
        Ok(open_lips(
            p,
            &m,
            [([x, mouth / 2.0], by), ([x, -mouth / 2.0], by)],
            [0.0, 1.0],
            wide,
            up,
        )?
        .0)
    };
    let flex = try_one(wall, mouth)?;
    let l = live(p, &flex, often, PRINTS);
    judge(&mut r, &l, often, "ring");
    if l.good < ENOUGH {
        let good = |f: Said<Flex>| f.is_ok_and(|f| live(p, &f, often, TRY).good >= 97.0);
        if let Some(x) = nearest(mouth, pin - 0.15, |m| good(try_one(wall, m))) {
            r.fix(
                "mouth_mm",
                (x * 20.0).ceil() / 20.0,
                "A wider mouth bends the ring less.",
            );
        }
        if let Some(x) = nearest(wall, 0.8f64.min(wall), |w| good(try_one(w, mouth))) {
            r.fix(
                "wall_mm",
                (x * 10.0).floor() / 10.0,
                "Or a thinner ring. It also holds less.",
            );
        }
        r.fixes.push(json!({"change": "shape", "to": null, "say": "Or cut a slot behind the hole, so that longer arms do the bending."}));
    }
    let push = past(pin, [mouth / 2.0; 2], flex.force / flex.push);
    hands(&mut r, push, push, "wide_mm");
    Ok(r.done("clip", clip_facts(p, &l, &flex, often, mouth, push)))
}

pub fn clip_facts(p: &Plastic, l: &crate::life::Life, f: &Flex, often: usize, mouth: f64, push: Option<f64>) -> Value {
    json!({"life": lived(l, often), "mouth_mm": round(mouth, 2), "each_lip_moves_mm": round(f.push, 2),
           "stretch_percent": round(100.0 * f.along.max(f.across) / p.stiff, 2), "on_and_off_n": push.map(|x| round(x, 1))})
}

fn spring_latch(a: &Obj) -> Said<Value> {
    let (p, borrowed) = Plastic::of(word(a, "material", "PETG"))?;
    let mut r = Report::of(p, borrowed);
    r.sources.extend(["draw-latch", "relax", "layer-pull"]);
    let often = often(a)?;
    let bow = word(a, "spring", "bow") == "bow";
    let long = needed(a, "long_mm", 2.0, 300.0)?;
    let thick = needed(a, "thick_mm", 0.3, 20.0)?;
    let wide = needed(a, "wide_mm", 0.5, 300.0)?;
    let squeeze = needed(a, "squeeze_mm", 0.05, 20.0)?;
    let lever = number(a, "pivot_offset_mm", 5.0, 0.5, 60.0)?;
    let past = number(a, "past_center_deg", 10.0, 0.0, 60.0)?;
    let handle = number(a, "handle_mm", 25.0, 2.0, 300.0)?;
    let play = number(a, "pivot_play_mm", 0.4, 0.0, 5.0)?;
    // a bow is held at both ends and pushed in its middle
    let (bends, pushes) = if bow { (12.0, 16.0) } else { (1.5, 0.25) };
    let peak = |squeeze: f64| squeeze + lever * (1.0 - past.to_radians().cos());
    let across = word(a, "printed", "lying") == "upright";
    let flex = |thick: f64, long: f64| {
        let push = peak(squeeze);
        let along = p.stiff * bends * thick * push / (long * long) * 1.1;
        let force = pushes * p.stiff * wide * (thick / long).powi(3) * push;
        Flex {
            push,
            differs: 0.1,
            along,
            across: if across { along } else { 0.0 },
            force,
            wide,
            loaded: true,
        }
    };
    let f = flex(thick, long);
    let l = live(p, &f, often, PRINTS);
    judge(&mut r, &l, often, "spring");
    if l.good < ENOUGH {
        let good = |f: Flex| live(p, &f, often, TRY).good >= 97.0;
        if let Some(x) = nearest(long, long * 5.0, |x| good(flex(thick, x))) {
            r.fix("long_mm", (x * 10.0).ceil() / 10.0, "A longer spring.");
        }
        if let Some(x) = nearest(thick, 0.8f64.min(thick), |x| good(flex(x, long))) {
            r.fix(
                "thick_mm",
                (x * 10.0).floor() / 10.0,
                "Or a thinner one. It also presses less.",
            );
        }
    }
    let new = f.force * squeeze / f.push;
    let tight = |squeeze: f64| {
        share(PRINTS, |d: &mut Dice| {
            squeeze * (LEFT.0 + (LEFT.1 - LEFT.0) * d.even()) > d.about(play, 0.1)
        })
    };
    let still = tight(squeeze);
    if still < ENOUGH {
        let said = format!(
            "After weeks shut it rattles in {:.0} of 100 prints: plastic springs slowly give in.",
            100.0 - still
        );
        if still < 80.0 { &mut r.bad } else { &mut r.watch }.push(said);
        if let Some(x) = nearest(squeeze, 10.0, |x| tight(x) >= 97.0) {
            r.fix(
                "squeeze_mm",
                (x * 10.0).ceil() / 10.0,
                "Squeeze the spring more, with a longer or thinner spring so that it doesn't crack.",
            );
        }
    }
    let arm = lever * past.to_radians().sin();
    if arm < 0.5 {
        r.bad
            .push("It hardly goes past its center, so it can spring open by itself.".into());
        r.fix(
            "past_center_deg",
            (0.7 / lever).clamp(0.0, 0.9).asin().to_degrees().ceil(),
            "Let the handle turn further before it stops.",
        );
    }
    // the hardest spot for the hand, on the way shut
    let hand = (1..90)
        .map(|d| f64::from(d).to_radians())
        .map(|t| (f.force * (1.0 - lever * (1.0 - t.cos()) / f.push)).max(0.0) * lever * t.sin() / handle)
        .fold(0.0, f64::max);
    if hand > HAND.1 {
        r.watch
            .push(format!("Closing it takes about {hand:.0} N at the handle."));
        r.fix("handle_mm", handle * hand / 40.0, "A longer handle.");
    }
    Ok(r.done(
        "spring_latch",
        json!({"life": lived(&l, often), "stretch_percent": round(100.0 * f.along / p.stiff, 2), "presses_new_n": round(new, 1),
               "presses_later_n": [round(new * LEFT.0, 1), round(new * LEFT.1, 1)], "stays_tight_percent": round(still, 1),
               "hand_n": round(hand, 1), "opens_at_n": round(new * arm / handle, 1)}),
    ))
}
