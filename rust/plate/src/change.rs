//! What a person or an agent changes on a plate. All of the changes happen, or none.

use crate::{
    add::{add, arrange, color, for_one, hex, loaded},
    files::{self, tidy_name},
    pages::Others,
    place::{self, V},
    shape::{self, Cut, New, PEG},
    store::{Color, Desk, GAP, MARKS, MOST, MOST_COLORS, Object, Part, Plate, hold, new_id},
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, or_text, repr, text, truthy},
};
use studio3d_tools::Joint;

const ALL: [&str; 24] = [
    "add", "move", "turn", "lay", "size", "mirror", "copy", "fill", "remove", "rename", "arrange", "color", "paint",
    "gaps", "supports", "seam", "settings", "layers", "cut", "split", "join", "swap", "send", "plate",
];
const SIDES: [(&str, V); 6] = [
    ("top", [0.0, 0.0, 1.0]),
    ("bottom", [0.0, 0.0, -1.0]),
    ("front", [0.0, -1.0, 0.0]),
    ("back", [0.0, 1.0, 0.0]),
    ("left", [-1.0, 0.0, 0.0]),
    ("right", [1.0, 0.0, 0.0]),
];
/// How far a part may hang over before the best side to lie on needs support.
const LEAN: f64 = 50.0;

fn sides() -> String {
    SIDES.map(|(n, _)| n).join(", ")
}

fn wrong_form<T>() -> Res<T> {
    no("a value in that change has the wrong form")
}

fn between(v: &Value, lo: f64, hi: f64) -> Res<f64> {
    match v.as_f64().filter(|x| (lo..=hi).contains(x)) {
        Some(x) => Ok(x),
        None => no("a number is out of range"),
    }
}

/// Whether its layers follow the shape, and how.
fn layers(how: &Value) -> Res<Option<String>> {
    match how.as_str() {
        None if how.is_null() => Ok(None),
        Some("even") => Ok(None),
        Some(h) if studio3d_ready::layers::HOW.contains(&h) => Ok(Some(h.into())),
        _ => no("layers are even, smooth, quick or both"),
    }
}

/// One change. What it uses is taken out of it, so what is left at the end is a mistake.
struct Op(Obj);

impl Op {
    fn maybe(&mut self, k: &str) -> Option<Value> {
        self.0.shift_remove(k)
    }

    fn need(&mut self, k: &str) -> Res<Value> {
        self.maybe(k)
            .ok_or_else(|| Fail::Value(format!("that change needs '{k}'")))
    }

    fn number(&mut self, k: &str, usual: f64, lo: f64, hi: f64) -> Res<f64> {
        self.maybe(k).map_or(Ok(usual), |v| between(&v, lo, hi))
    }

    fn axis(&mut self, usual: &str, help: &str) -> Res<usize> {
        let v = self.maybe("axis").unwrap_or_else(|| usual.into());
        match ["x", "y", "z"].iter().position(|a| v == *a) {
            Some(k) => Ok(k),
            None => no(format!("axis is x, y or z{help}")),
        }
    }

    /// The object it is about.
    fn pick(&mut self, p: &Plate) -> Res<usize> {
        if p.objects.len() == 1 && !self.0.contains_key("object") {
            return Ok(0);
        }
        let v = self.need("object")?;
        find(p, &text(&v))
    }

    /// Which of its parts.
    fn parts(&mut self, o: &Object) -> Res<Vec<usize>> {
        let want = match self.maybe("part") {
            None | Some(Value::Null) => return Ok((0..o.parts.len()).collect()),
            Some(v) => v,
        };
        if let Some(n) = want.as_u64().filter(|n| (1..=o.parts.len() as u64).contains(n)) {
            return Ok(vec![n as usize - 1]);
        }
        let name = text(&want).to_lowercase();
        let hits: Vec<usize> = (0..o.parts.len())
            .filter(|i| o.parts[*i].name.to_lowercase() == name)
            .collect();
        if !hits.is_empty() {
            return Ok(hits);
        }
        let called = |(i, q): (usize, &Part)| match q.name.as_str() {
            "" => (i + 1).to_string(),
            n => n.into(),
        };
        let all: Vec<String> = o.parts.iter().enumerate().map(called).collect();
        no(format!(
            "{} has no part {}; its parts are {}",
            o.name,
            repr(&want),
            all.join(", ")
        ))
    }
}

fn find(p: &Plate, want: &str) -> Res<usize> {
    let by_name = |o: &Object| o.name.to_lowercase() == want.to_lowercase();
    let at = p.objects.iter().position(|o| o.id == want);
    match at.or_else(|| p.objects.iter().position(by_name)) {
        Some(i) => Ok(i),
        None => no(format!("there is no object {} on the plate", repr(&want.into()))),
    }
}

/// The object an outside request names.
pub fn one<'a>(p: &'a Plate, want: &str) -> Res<&'a Object> {
    find(p, want).map(|i| &p.objects[i])
}

/// Does all of these, or none. Returns the whole plate.
pub fn change(desk: &Desk, id: &str, ops: &Value, rev: &Value) -> Res<Plate> {
    let ops = match ops.as_array() {
        Some(a) if (1..=100).contains(&a.len()) => a,
        _ => return no("give from 1 to 100 changes"),
    };
    let _one = hold();
    let mut p = desk.load(id)?;
    if !rev.is_null() && rev.as_i64() != Some(p.rev) {
        return no("the plate changed somewhere else in the meantime. Try that again");
    }
    let (mut have, mut others) = (None, Others(vec![]));
    for op in ops {
        let Some(op) = op.as_object() else {
            return no("each change is {\"do\": ..., ...}");
        };
        let mut op = Op(op.clone());
        let what = op.maybe("do");
        let Some(what) = what.as_ref().and_then(Value::as_str).filter(|w| ALL.contains(w)) else {
            return no(format!("a change needs \"do\", one of: {}", ALL.join(", ")));
        };
        let have = have.get_or_insert_with(|| loaded(desk, p.printer.name.as_deref()));
        match what {
            "send" | "plate" => send(desk, &mut p, what, &mut op, &mut others)?,
            "arrange" => tidy(desk, &mut p, &mut op, &mut others)?,
            _ => run(desk, &mut p, what, &mut op, have)?,
        }
        if !op.0.is_empty() {
            let left: Vec<&str> = op.0.keys().map(String::as_str).collect();
            return no(format!("that change doesn't take {}", left.join(", ")));
        }
    }
    if p.objects.len() > MOST {
        return no(format!("a plate can hold {MOST} objects"));
    }
    for o in others.0 {
        desk.save(o)?;
    }
    desk.save(p)
}

/// One more plate, or what goes to another.
fn send(desk: &Desk, p: &mut Plate, what: &str, op: &mut Op, others: &mut Others) -> Res<()> {
    if what == "plate" {
        return others.new_one(desk, p).map(drop);
    }
    let go = match op.maybe("objects") {
        Some(Value::Array(all)) if !all.is_empty() => all
            .iter()
            .map(|w| find(p, &text(w)).map(|i| p.objects[i].id.clone()))
            .collect::<Res<HashSet<_>>>()?,
        Some(_) => return wrong_form(),
        None => HashSet::from([p.objects[op.pick(p)?].id.clone()]),
    };
    others.send(desk, p, &go, &op.need("to")?)
}

fn tidy(desk: &Desk, p: &mut Plate, op: &mut Op, others: &mut Others) -> Res<()> {
    let gap = op.number("gap", GAP, 0.0, 100.0)?;
    let more = op.maybe("more_plates").is_some_and(|v| truthy(&v));
    let free = ids(p.objects.iter().filter(|o| !o.locked));
    let lost = arrange(desk, p, &free, gap)?;
    if more {
        return others.spill(desk, p, lost, gap);
    }
    if lost.is_empty() {
        Ok(())
    } else {
        no("not everything fits on this plate")
    }
}

fn ids<'a>(all: impl IntoIterator<Item = &'a Object>) -> HashSet<String> {
    all.into_iter().map(|o| o.id.clone()).collect()
}

fn copies(p: &mut Plate, i: usize, n: usize) -> HashSet<String> {
    let new: Vec<Object> = (0..n)
        .map(|_| Object {
            id: new_id(),
            ..p.objects[i].clone()
        })
        .collect();
    let named = ids(&new);
    p.objects.extend(new);
    named
}

fn run(desk: &Desk, p: &mut Plate, what: &str, op: &mut Op, have: &[Value]) -> Res<()> {
    if what == "add" {
        let source = op.need("source")?;
        let Some(source) = source.as_str() else {
            return wrong_form();
        };
        let n = op.number("count", 1.0, 1.0, 50.0)? as usize;
        return (0..n).try_for_each(|_| add(desk, p, source, have).map(drop));
    }
    if what == "join" {
        return join(desk, p, op);
    }
    let i = op.pick(p)?;
    match what {
        "move" => {
            let [x, y] = p.objects[i].at;
            p.objects[i].at = [op.number("x", x, -2000.0, 2000.0)?, op.number("y", y, -2000.0, 2000.0)?];
        }
        "turn" => {
            let a = between(&op.need("degrees")?, -360.0, 360.0)?.to_radians();
            let mut way = [0.0; 3];
            way[op.axis("z", "")?] = 1.0;
            let o = &mut p.objects[i];
            o.turn = place::quat(&place::then(&place::about(&way, a), &o.turned()));
        }
        "lay" => lay(desk, p, i, op)?,
        "size" => size(desk, &mut p.objects[i], op)?,
        "mirror" => {
            // seen on the plate: turn the other way and flip its own axis
            let k = op.axis("x", "")?;
            let o = &mut p.objects[i];
            let turn = o.turned();
            let own = place::along(&turn)[k];
            o.turn = place::quat(&place::then(&place::then(&place::flip(k), &turn), &place::flip(own)));
            o.size[own] *= -1.0;
        }
        "copy" => {
            let n = op.number("count", 1.0, 1.0, MOST as f64)? as usize;
            let new = copies(p, i, n);
            let lost = arrange(desk, p, &new, GAP)?.len();
            if lost > 0 {
                return no(format!("only {} more fit on the plate", n - lost));
            }
        }
        "fill" => {
            let (lo, hi) = desk.around(&p.objects[i])?;
            let ([w, d], room) = (p.printer.flat(), (hi[0] - lo[0]) * (hi[1] - lo[1]));
            let most = (3.0 * w * d / room.max(1.0)) as usize + 1;
            let new = copies(p, i, most.min(MOST.saturating_sub(p.objects.len())));
            let lost = arrange(desk, p, &new, GAP)?;
            p.objects.retain(|o| !lost.contains(&o.id));
        }
        "remove" => drop(p.objects.remove(i)),
        "rename" => {
            let name = tidy_name(&text(&op.need("name")?));
            if !name.is_empty() {
                p.objects[i].name = name;
            }
        }
        "color" => {
            // the whole part in one color; paint on it goes
            let parts = op.parts(&p.objects[i])?;
            let number = color(p, &op.need("color")?, have, false)?;
            for k in parts {
                let q = &mut p.objects[i].parts[k];
                (q.color, q.paint) = (number, None);
            }
        }
        "paint" => {
            let number = match op.need("color")? {
                Value::Null => 0,
                c if c == "none" => 0,
                c => color(p, &c, have, false)?,
            } as u8;
            brush(desk, p, i, op, None, number)?;
        }
        "gaps" => {
            let parts = op.parts(&p.objects[i])?;
            let most = op.number("mm2", 4.0, 0.01, 10_000.0)? as f32;
            for k in parts {
                let q = &p.objects[i].parts[k];
                let mut b = desk.mesh(q)?.painter(p.objects[i].size, &desk.paint_in(&q.paint)?)?;
                if b.gaps(most) > 0 {
                    p.objects[i].parts[k].paint = desk.keep_paint(&b.save())?;
                }
            }
        }
        "supports" | "seam" => {
            let here = op.need("mark")?;
            let Some(n) = ["none", "here", "avoid"].iter().position(|m| here == *m) else {
                return no("mark is here, avoid or none");
            };
            brush(desk, p, i, op, MARKS.iter().position(|m| *m == what), n as u8)?;
        }
        "settings" => {
            let Value::Object(new) = op.need("process")? else {
                return wrong_form();
            };
            let o = &p.objects[i];
            let (off, new): (Vec<_>, Vec<_>) = new.into_iter().partition(|(_, v)| v.is_null());
            let new = for_one(
                desk,
                p,
                o.parts.first().map_or(1, |q| q.color),
                &new.into_iter().collect(),
            )?;
            let own = &mut p.objects[i].settings;
            own.retain(|k, _| !off.iter().any(|(o, _)| o == k));
            own.extend(new);
        }
        "layers" => p.objects[i].layers = layers(&op.need("how")?)?,
        "cut" => cut(desk, p, i, op)?,
        "split" => {
            let new = shape::split(desk, &p.objects[i])?;
            let free = ids(&new);
            p.objects.splice(i..=i, new);
            if !desk.clashes(p)?.is_empty() {
                arrange(desk, p, &free, GAP)?;
            }
        }
        _ => swap(desk, p, i, op, have)?,
    }
    Ok(())
}

fn lay(desk: &Desk, p: &mut Plate, i: usize, op: &mut Op) -> Res<()> {
    let side = op.maybe("side").unwrap_or_else(|| "best".into());
    let bed = p.printer.room();
    let o = &mut p.objects[i];
    let turn = o.turned();
    let by = if side == "best" {
        let (mut points, mut faces) = (vec![], vec![]);
        for q in &o.parts {
            let (m, n) = (desk.mesh(q)?, points.len() as i64);
            points.extend(
                m.points()
                    .map(|p| place::times(&turn, &[0, 1, 2].map(|k| p[k] * o.size[k]))),
            );
            faces.extend(m.f.iter().map(|f| {
                let [a, b, c] = f.map(|i| i64::from(i) + n);
                if o.mirrored() { [c, b, a] } else { [a, b, c] }
            }));
        }
        let c = studio3d_ready::strength::choose(&points, &faces, bed, None, "everyday", LEAN)?;
        let t = c.rows[c.best].transform;
        [0, 1, 2].map(|r| [t[r][0], t[r][1], t[r][2]])
    } else {
        match SIDES.iter().find(|(n, _)| side == *n) {
            Some((_, way)) => place::face_down(way),
            None => return no(format!("side is best, {}: the side that goes down", sides())),
        }
    };
    o.turn = place::quat(&place::then(&by, &turn));
    Ok(())
}

fn size(desk: &Desk, o: &mut Object, op: &mut Op) -> Res<()> {
    let (lo, hi) = desk.around(o)?;
    let now = [0, 1, 2].map(|k| hi[k] - lo[k]);
    if let Some(v) = op.maybe("percent") {
        // of the size it came in
        let k = between(&v, 0.1, 10_000.0)? / 100.0;
        o.size = o.size.map(|s| k.copysign(s));
    } else if let Some(v) = op.maybe("longest_mm") {
        let k = between(&v, 0.1, 2000.0)? / now.into_iter().fold(f64::MIN, f64::max);
        o.size = o.size.map(|s| s * k);
    } else {
        let mm = op.need("mm")?;
        let Some([x, y, z]) = mm.as_array().map(Vec::as_slice) else {
            return no("mm is [x, y, z]; use null to keep one");
        };
        let along = place::along(&o.turned());
        for (k, v) in [x, y, z].into_iter().enumerate().filter(|(_, v)| !v.is_null()) {
            o.size[along[k]] *= between(v, 0.1, 2000.0)? / now[k];
        }
    }
    Ok(())
}

/// Paints colors, or with `mark` where supports or the seam go.
fn brush(desk: &Desk, p: &mut Plate, i: usize, op: &mut Op, mark: Option<usize>, number: u8) -> Res<()> {
    let parts = op.parts(&p.objects[i])?;
    let Value::Object(w) = op.need("where")? else {
        return wrong_form();
    };
    let o = &p.objects[i];
    let (back, up) = (place::back(&o.turned()), desk.matrix(o)?[2][3]);
    let small = |v: V| v.map(|x| x as f32);
    let or = |k: &str, usual: f64, lo: f64, hi: f64| w.get(k).map_or(Ok(usual), |v| between(v, lo, hi));
    enum Step {
        All,
        Facing([f32; 3], f32),
        Band([f32; 3], f32, f32),
        Dab([f32; 3], f32),
    }
    let step = if w.get("all").is_some_and(truthy) {
        Step::All
    } else if let Some(side) = w.get("side") {
        let Some((_, way)) = SIDES.iter().find(|(n, _)| side == *n) else {
            return no(format!("side is one of {}", sides()));
        };
        Step::Facing(small(place::times(&back, way)), or("degrees", 30.0, 1.0, 180.0)? as f32)
    } else if w.contains_key("to_mm") || w.contains_key("from_mm") {
        let (a, b) = (or("from_mm", 0.0, -1.0, 3000.0)?, or("to_mm", 3000.0, 0.0, 3000.0)?);
        let a = if a > 0.0 { a } else { -1.0 };
        let way = small(place::times(&back, &[0.0, 0.0, 1.0]));
        Step::Band(way, (a - up) as f32, (b - up) as f32)
    } else if let Some(at) = w.get("at") {
        let Some([x, y, z]) = at.as_array().map(Vec::as_slice) else {
            return wrong_form();
        };
        let at = [
            between(x, -2000.0, 3000.0)?,
            between(y, -2000.0, 3000.0)?,
            between(z, -2000.0, 3000.0)?,
        ];
        let at = [at[0] - o.at[0], at[1] - o.at[1], at[2] - up];
        Step::Dab(small(place::times(&back, &at)), or("radius", 5.0, 0.2, 500.0)? as f32)
    } else {
        return no(
            "where is {\"all\": true}, {\"side\": \"top\"}, {\"from_mm\": 2, \"to_mm\": 4} or {\"at\": [x, y, z], \"radius\": 5}",
        );
    };
    for k in parts {
        let q = &p.objects[i].parts[k];
        let was = mark.map_or(&q.paint, |k| q.marks()[k]);
        let mut b = desk.mesh(q)?.painter(p.objects[i].size, &desk.paint_in(was)?)?;
        match step {
            Step::All => b.all(number),
            Step::Facing(way, degrees) => b.facing(way, degrees, number),
            Step::Band(way, from, to) => b.band(way, from, to, number),
            Step::Dab(at, r) => b.dab(0, at, r, number, true),
        }
        let (new, q) = (desk.keep_paint(&b.save())?, &mut p.objects[i].parts[k]);
        match mark {
            Some(m) => *q.mark(m) = new,
            None => q.paint = new,
        }
    }
    Ok(())
}

fn cut(desk: &Desk, p: &mut Plate, i: usize, op: &mut Op) -> Res<()> {
    let k = op.axis("z", ": z cuts level with the plate")?;
    let (lo, hi) = desk.around(&p.objects[i])?;
    let at = lo[k] + between(&op.need("at")?, 0.0, hi[k] - lo[k])?;
    let keep = op.maybe("keep").unwrap_or_else(|| "both".into());
    let pegs = op.maybe("pegs").is_some_and(|v| truthy(&v)); // what it was called before there were others
    let joint = match op.maybe("joint").as_ref().map(or_text).as_deref() {
        None | Some("") if pegs => Joint::Pegs(PEG),
        None | Some("" | "none") => Joint::Flat,
        Some("pegs") => Joint::Pegs(PEG),
        Some("snap") => Joint::Snap,
        Some("dovetail") => Joint::Dovetail,
        _ => return no("joint is none, pegs, snap or dovetail"),
    };
    let Some(keep) = keep.as_str().filter(|k| ["both", "low", "high"].contains(k)) else {
        return no("keep is both, low or high");
    };
    if (at - lo[k]).min(hi[k] - at) < 0.2 {
        return no("cut at least 0.2 mm from the edge");
    }
    let how = Cut {
        axis: k,
        at,
        keep,
        joint,
    };
    let new = shape::cut(desk, &p.objects[i], &how)?;
    let free = ids(new.iter().skip(1));
    p.objects.splice(i..=i, new);
    arrange(desk, p, &free, GAP).map(drop)
}

/// Several objects become parts of one, where they stand.
fn join(desk: &Desk, p: &mut Plate, op: &mut Op) -> Res<()> {
    let want = op.need("objects")?;
    let Some(want) = want.as_array().filter(|w| w.len() > 1) else {
        return no("give two or more objects to join");
    };
    let chosen = want.iter().map(|w| find(p, &text(w))).collect::<Res<Vec<_>>>()?;
    let mut parts = vec![];
    for i in &chosen {
        let o = &p.objects[*i];
        for mut q in shape::world(desk, o)? {
            if q.name.is_empty() {
                q.name = o.name.clone();
            }
            parts.push(q);
        }
    }
    let first = chosen[0];
    let (own, layers) = (p.objects[first].settings.clone(), p.objects[first].layers.clone());
    p.objects[first] = shape::object(desk, &p.objects[first].name.clone(), &parts)?;
    (p.objects[first].settings, p.objects[first].layers) = (own, layers);
    let mut at = 0;
    p.objects.retain(|_| {
        at += 1;
        at - 1 == first || !chosen.contains(&(at - 1))
    });
    Ok(())
}

/// The model came back from the text and picture screen: put it in the same place, with its colors.
fn swap(desk: &Desk, p: &mut Plate, i: usize, op: &mut Op, have: &[Value]) -> Res<()> {
    let last = |v: &Value| or_text(v).rsplit('/').next().unwrap_or_default().to_string();
    let upload = last(&op.need("upload")?);
    let made = op.maybe("made").map(|v| last(&v)).filter(|m| !m.is_empty());
    let rich = made.map(|m| desk.out.join("_tools").join(m).join("model.3mf"));
    let got = match rich.filter(|r| r.is_file()) {
        Some(r) => files::read(&r)?,
        None => files::read(&desk.out.join("_uploads").join(&upload))?,
    };
    let base = p.objects[i].parts.first().map_or(1, |q| q.color);
    let mut new = vec![];
    for q in got.into_iter().flat_map(|g| g.parts) {
        let number = if new.is_empty() {
            base
        } else {
            let own = q.color.filter(|c| !c.is_empty()).unwrap_or_else(|| "#ff6b35".into());
            color(p, &json!(own), have, true)?
        };
        new.push(New {
            name: q.name,
            v: q.v,
            f: q.f,
            color: number,
            paint: String::new(),
            marks: Default::default(),
        });
    }
    let mut o = shape::swap(desk, &p.objects[i], new)?;
    o.upload = Some(upload);
    p.objects[i] = o;
    Ok(())
}

/// What a person did on screen. The browser sends the whole plate back, so everything in it is checked.
pub fn put(desk: &Desk, id: &str, rev: &Value, new: &Value) -> Res<Plate> {
    let _one = hold();
    let mut p = desk.load(id)?;
    if rev.as_i64() != Some(p.rev) {
        return no("the plate changed somewhere else in the meantime");
    }
    let list = |k: &str| new[k].as_array().ok_or_else(|| Fail::Missing(k.into()));
    let some = |v: &Value| truthy(v).then(|| or_text(v));
    let cut = |s: String, n: usize| s.chars().take(n).collect::<String>();
    let mut colors = vec![];
    for c in list("colors")? {
        let Some(hue) = c["color"].as_str().and_then(hex) else {
            return no("unknown color");
        };
        let slot = match c["slot"].as_array().map(Vec::as_slice) {
            None | Some([]) => None,
            Some([unit, slot, ..]) if unit.is_i64() && slot.is_i64() => {
                Some([unit, slot].map(|n| n.as_i64().unwrap_or(0)))
            }
            _ => return no("unknown slot"),
        };
        colors.push(Color {
            color: hue,
            material: cut(some(&c["material"]).unwrap_or_else(|| "PLA".into()), 20).to_uppercase(),
            filament: some(&c["filament"]).map(|f| cut(f, 80)),
            slot,
            label: some(&c["label"]).map(|l| cut(l, 40)),
        });
    }
    let all = list("objects")?;
    if colors.is_empty() && !all.is_empty() || colors.len() > MOST_COLORS || all.len() > MOST {
        return no("too much for one plate");
    }
    let mut ids = HashSet::new();
    let mut objects = vec![];
    for o in all {
        let name = o["id"].as_str().unwrap_or_default();
        let plain = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !(4..=20).contains(&name.len()) || !plain || !ids.insert(name) {
            return no("unknown object");
        }
        let numbers = |k: &str, most: f64| -> Res<Vec<f64>> {
            o[k].as_array()
                .into_iter()
                .flatten()
                .map(|x| between(x, -most, most))
                .collect()
        };
        let place = || Fail::Value("unknown place".into());
        let turn: [f64; 4] = numbers("turn", 1.0)?.try_into().map_err(|_| place())?;
        let at: [f64; 2] = numbers("at", 2000.0)?.try_into().map_err(|_| place())?;
        let size: [f64; 3] = numbers("size", 1000.0)?.try_into().map_err(|_| place())?;
        let given = o["parts"].as_array().filter(|a| !a.is_empty()).ok_or_else(place)?;
        if (turn.iter().map(|x| x * x).sum::<f64>().sqrt() - 1.0).abs() > 1e-3 {
            return Err(place());
        }
        if size.iter().any(|s| s.abs() < 1e-4) {
            return no("that is too small to print");
        }
        let mut parts = vec![];
        for x in given {
            let there = |k: &str, end: &str| Ok::<_, Fail>(desk.file_of(&or_text(&x[k]), end)?.is_file());
            let paints = ["paint", MARKS[0], MARKS[1]];
            let lost = |k: &&str| Ok::<_, Fail>(truthy(&x[*k]) && !there(k, "paint")?);
            let lost = paints.iter().map(lost).collect::<Res<Vec<_>>>()?;
            if !there("shape", "mesh")? || lost.contains(&true) {
                return no("unknown shape");
            }
            let number = x["color"].as_u64().unwrap_or(0) as usize;
            if !(1..=colors.len()).contains(&number) {
                return no("unknown color");
            }
            parts.push(Part {
                name: cut(or_text(&x["name"]), 60),
                shape: or_text(&x["shape"]),
                color: number,
                paint: some(&x["paint"]),
                supports: some(&x["supports"]),
                seam: some(&x["seam"]),
            });
        }
        let called = cut(or_text(&o["name"]), 60);
        objects.push(Object {
            id: name.into(),
            name: if called.is_empty() { "Model".into() } else { called },
            at,
            turn,
            size,
            parts,
            upload: some(&o["upload"]).map(|u| u.rsplit('/').next().unwrap_or_default().into()),
            locked: truthy(&o["locked"]),
            settings: o["settings"].as_object().cloned().unwrap_or_default(),
            layers: layers(&o["layers"])?,
        });
    }
    let was: HashMap<String, Obj> = p.objects.drain(..).map(|o| (o.id, o.settings)).collect();
    p.colors = colors;
    for o in &mut objects {
        if was.get(&o.id) != Some(&o.settings) {
            o.settings = for_one(desk, &p, o.parts.first().map_or(1, |q| q.color), &o.settings)?;
        }
    }
    p.objects = objects;
    let name = tidy_name(&or_text(&new["name"]));
    if !name.is_empty() {
        p.name = name;
    }
    desk.save(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn a_turn_there_and_back_is_no_turn() {
        for way in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            for a in [0.3, PI / 2.0, 3.0, PI] {
                let q = place::quat(&place::then(&place::about(&way, a), &place::about(&way, -a)));
                assert!((q[3].abs() - 1.0).abs() < 1e-9, "{q:?}");
            }
        }
        for (_, way) in SIDES {
            let down = place::times(&place::face_down(&way), &way);
            assert!((down[2] + 1.0).abs() < 1e-9, "{down:?}");
        }
    }
}
