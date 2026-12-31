//! A template's recipe as triangles from the start, for what the exact engine (harness/engine) can't build.
//! Twin of `by_triangles` in `templates/recipe.py`. A recipe is read here, never run: templates come from strangers.

use crate::{
    Build, Part, Said,
    kit::{C, KINDS, M, ball, cone, join, poly, prism, rect, ring, shape, soft, thread},
    short, text,
};
use bambuly_engine::{
    TOO_MUCH,
    sums::{Names, Val, fill_in, work_out},
};
use serde_json::{Map, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const MOST_STEPS: usize = 3000;
const MOST_TRIANGLES: usize = 400_000;
const DEEPEST: usize = 24;
const MOST_MM: f64 = 2000.0;
const TIME: Duration = Duration::from_secs(20);
const COMMON: [&str; 8] = ["op", "at", "turn", "size_by", "mirror", "repeat", "as", "if"];

/// Each shape with what it needs and what it may have.
const OPS: [(&str, &[&str], &[&str]); 14] = [
    ("box", &["size"], &["corner", "edge"]),
    ("cylinder", &["width", "height"], &["top"]),
    ("ball", &["width"], &[]),
    ("tube", &["width", "hole", "height"], &[]),
    ("prism", &["sides", "width", "height"], &[]),
    ("plate", &["width", "height"], &["kind", "depth", "edge"]),
    (
        "text",
        &["text", "size", "height"],
        &["font", "max_width", "max_height"],
    ),
    ("outline", &["points", "height"], &["round", "edge"]),
    ("turned", &["points"], &[]),
    ("thread", &["width", "pitch", "height"], &[]),
    ("join", &["of"], &[]),
    ("cut", &["from", "take"], &[]),
    ("overlap", &["of"], &[]),
    ("hull", &["of"], &[]),
];

type Node = Map<String, Value>;

fn no<T>(why: impl Into<String>) -> Said<T> {
    Err(why.into())
}

fn value(v: &Value, names: &Names) -> Said<Val> {
    match v {
        Value::Bool(b) => Ok(Val::Bool(*b)),
        Value::Number(n) => Ok(Val::Num(n.as_f64().unwrap_or(f64::NAN))),
        Value::String(s) => work_out(s, names),
        _ => no("a number in this template is not a number"),
    }
}

/// Words with {setting} in them.
fn words(v: &Value, names: &Names) -> Said<String> {
    match v {
        Value::String(s) => fill_in(s, names),
        v => fill_in(&v.to_string(), names),
    }
}

fn first(s: &str, most: usize) -> String {
    s.chars().take(most).collect()
}

struct Run<'a> {
    names: Names,
    fonts: &'a Path,
    steps: usize,
    end: Instant,
}

impl Run<'_> {
    fn num(&self, v: &Value, what: &str, lo: f64, hi: f64) -> Said<f64> {
        let x = value(v, &self.names)?;
        match &x {
            Val::Text(_) => {}
            x => {
                let x = x.num()?;
                if x.is_finite() && (lo..=hi).contains(&x) {
                    return Ok(x);
                }
            }
        }
        no(format!(
            "{what} came out as {}, and must be from {} to {}",
            x.show(),
            short(lo),
            short(hi)
        ))
    }

    fn mm(&self, n: &Node, k: &str) -> Said<f64> {
        self.num(&n[k], "a size", 0.01, MOST_MM)
    }

    fn maybe(&self, n: &Node, k: &str) -> Said<Option<f64>> {
        n.contains_key(k).then(|| self.mm(n, k)).transpose()
    }

    /// A number that may be left out.
    fn or(&self, n: &Node, k: &str, what: &str, usual: f64, lo: f64, hi: f64) -> Said<f64> {
        n.get(k).map_or(Ok(usual), |v| self.num(v, what, lo, hi))
    }

    fn three(&self, v: &Value, what: &str) -> Said<[f64; 3]> {
        let Some([x, y, z]) = v.as_array().map(Vec::as_slice) else {
            return no(format!("{what} needs three numbers"));
        };
        let one = |v| self.num(v, what, -36000.0, 36000.0);
        Ok([one(x)?, one(y)?, one(z)?])
    }

    fn points(&self, v: &Value) -> Said<Vec<(f64, f64)>> {
        let all = v.as_array().filter(|a| (3..=400).contains(&a.len()));
        let Some(all) = all.filter(|a| a.iter().all(|p| p.as_array().is_some_and(|p| p.len() == 2))) else {
            return no("an outline needs 3 to 400 points, each with two numbers");
        };
        let one = |v| self.num(v, "a size", -MOST_MM, MOST_MM);
        all.iter().map(|p| Ok((one(&p[0])?, one(&p[1])?))).collect()
    }

    fn many(&mut self, v: &Value, depth: usize) -> Said<Vec<M>> {
        let Some(all) = v.as_array().filter(|a| (1..=200).contains(&a.len())) else {
            return no("a list of shapes needs 1 to 200 of them");
        };
        all.iter().map(|x| self.shape(x, depth + 1)).collect()
    }

    fn shape(&mut self, n: &Value, depth: usize) -> Said<M> {
        let op = n["op"].as_str();
        let (Some(n), Some((op, needs, may))) = (n.as_object(), op.and_then(|o| OPS.iter().find(|x| x.0 == o))) else {
            let what = if n.is_object() { &n["op"] } else { n };
            let what = match what {
                Value::Null => "None".into(),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            };
            let all: Vec<&str> = OPS.iter().map(|o| o.0).collect();
            return no(format!(
                "unknown shape '{}'; there are {}",
                first(&what, 40),
                all.join(", ")
            ));
        };
        if depth > DEEPEST {
            return no("this template nests shapes too deeply");
        }
        let mut missing: Vec<&str> = needs.iter().copied().filter(|k| !n.contains_key(*k)).collect();
        if !missing.is_empty() {
            missing.sort_unstable();
            return no(format!("{op} needs {}", missing.join(", ")));
        }
        let known = |k: &&str| needs.contains(k) || may.contains(k) || COMMON.contains(k);
        let mut extra: Vec<&str> = n.keys().map(String::as_str).filter(|k| !known(k)).collect();
        if !extra.is_empty() {
            extra.sort_unstable();
            return no(format!("{op} has no {}", first(&extra.join(", "), 60)));
        }
        let Some(repeat) = n.get("repeat") else {
            return self.one(op, n, depth);
        };
        let count = self.num(repeat, "a repeat", 0.0, 500.0)? as usize;
        let counter = n.get("as").map_or(Some("i"), Value::as_str).unwrap_or_default();
        if !(1..=8).contains(&counter.len()) || !counter.bytes().all(|b| b.is_ascii_lowercase()) {
            return no("a repeat's counter must be a short word");
        }
        let before = self.names.clone();
        let mut out = vec![];
        for i in 0..count {
            self.names.clone_from(&before);
            self.names.insert(counter.into(), Val::Num(i as f64));
            out.push(self.one(op, n, depth)?);
        }
        self.names = before;
        light(join(out))
    }

    fn one(&mut self, op: &str, n: &Node, depth: usize) -> Said<M> {
        self.steps += 1;
        if self.steps > MOST_STEPS || Instant::now() > self.end {
            return no(TOO_MUCH);
        }
        if n.get("if")
            .map(|v| value(v, &self.names))
            .transpose()?
            .is_some_and(|v| !v.yes())
        {
            return Ok(M::none());
        }
        let mut s = self.made(op, n, depth)?;
        if let Some(v) = n.get("size_by") {
            let k = self.num(v, "a scale", 0.01, 100.0)?;
            s = s.scale(k, k, k);
        }
        if let Some(v) = n.get("mirror") {
            s = s.flip(match v.as_str() {
                Some("x") => [1.0, 0.0, 0.0],
                Some("y") => [0.0, 1.0, 0.0],
                Some("z") => [0.0, 0.0, 1.0],
                _ => return no("mirror must be x, y or z"),
            });
        }
        if let Some(v) = n.get("turn") {
            let [x, y, z] = self.three(v, "a turn")?;
            s = s.turn(x, y, z);
        }
        if let Some(v) = n.get("at") {
            let [x, y, z] = self.three(v, "a position")?;
            s = s.at(x, y, z);
        }
        light(s)
    }

    fn thick(&self, c: &C, n: &Node, height: f64) -> Said<M> {
        let edge = self.or(n, "edge", "a rounded edge", 0.0, 0.0, 50.0)?;
        Ok(if edge > 0.05 {
            soft(c, height, edge, false)
        } else {
            c.ext(height)
        })
    }

    fn made(&mut self, op: &str, n: &Node, depth: usize) -> Said<M> {
        Ok(match op {
            "box" => {
                let Some(size) = n["size"].as_array().filter(|a| a.len() == 3) else {
                    return no("a box needs three sizes");
                };
                let size = size
                    .iter()
                    .map(|v| self.num(v, "a size", 0.01, MOST_MM))
                    .collect::<Said<Vec<_>>>()?;
                let corner = self.or(n, "corner", "a corner", 0.0, 0.0, MOST_MM)?;
                let corner = corner.min(size[0].min(size[1]) / 2.0 - 0.01);
                self.thick(&rect(size[0], size[1], corner), n, size[2])?
            }
            "cylinder" => {
                let (w, h) = (self.mm(n, "width")?, self.mm(n, "height")?);
                let top = self.or(n, "top", "a top width", w, 0.0, MOST_MM)?;
                cone(w, h, top)
            }
            "ball" => ball(self.mm(n, "width")?, 64),
            "tube" => {
                let (w, hole) = (self.mm(n, "width")?, self.mm(n, "hole")?);
                if hole >= w {
                    return no(
                        "a hole came out wider than the part round it; make the part bigger or the hole smaller",
                    );
                }
                ring(w, hole, self.mm(n, "height")?)
            }
            "prism" => {
                let sides = self.num(&n["sides"], "a number of sides", 3.0, 64.0)? as usize;
                prism(sides, self.mm(n, "width")?, self.mm(n, "height")?)
            }
            "plate" => {
                let kind = n.get("kind").map_or(Ok("rounded".into()), |v| words(v, &self.names))?;
                let (w, d) = (self.mm(n, "width")?, self.maybe(n, "depth")?);
                let height = self.mm(n, "height")?;
                let c = shape(&kind, w, d, None)
                    .map_err(|_| format!("unknown outline '{kind}'; there are {}", KINDS.join(", ")))?;
                self.thick(&c, n, height)?
            }
            "text" => {
                let said = words(&n["text"], &self.names)?;
                if said.trim().is_empty() {
                    return Ok(M::none());
                }
                let font = n.get("font").map_or(Ok("bold".into()), |v| words(v, &self.names))?;
                let (wide, high) = (self.maybe(n, "max_width")?, self.maybe(n, "max_height")?);
                let any = f64::INFINITY;
                let c = text::text(
                    self.fonts,
                    &said,
                    self.mm(n, "size")?,
                    &font,
                    wide.unwrap_or(any),
                    high.unwrap_or(any),
                )?;
                c.ext(self.mm(n, "height")?)
            }
            "outline" => {
                let mut c = poly(&self.points(&n["points"])?);
                let k = self.or(n, "round", "a rounding", 0.0, 0.0, 200.0)?;
                if k > 0.0 {
                    c = c.grow(-k).grow(2.0 * k).grow(-k);
                }
                if c.is_empty() {
                    return no("an outline is too thin for these settings");
                }
                self.thick(&c, n, self.mm(n, "height")?)?
            }
            "turned" => {
                let points = self.points(&n["points"])?;
                if points.iter().any(|p| p.0 < 0.0) {
                    return no("a turned shape can't cross its own middle");
                }
                poly(&points).revolve(360.0)
            }
            "thread" => {
                let (w, h) = (self.mm(n, "width")?, self.mm(n, "height")?);
                let p = self.num(&n["pitch"], "a thread", 0.7, 20.0)?;
                if p > w / 3.0 || h / p > 80.0 {
                    return no("that thread is too coarse or too long");
                }
                thread(w, p, h, None, true)?
            }
            "join" => join(self.many(&n["of"], depth)?),
            "cut" => {
                let take = join(self.many(&n["take"], depth)?);
                self.shape(&n["from"], depth + 1)? - take
            }
            "overlap" => self
                .many(&n["of"], depth)?
                .into_iter()
                .reduce(|a, b| a ^ b)
                .unwrap_or_else(M::none),
            _ => {
                let all: Vec<M> = self
                    .many(&n["of"], depth)?
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect();
                if all.is_empty() { M::none() } else { M::hull(&all) }
            }
        })
    }
}

fn light(s: M) -> Said<M> {
    if s.triangles() > MOST_TRIANGLES {
        return no("those settings make this template too detailed; use fewer or bigger parts");
    }
    Ok(s)
}

fn list<'a>(d: &'a Node, key: &str, most: usize) -> Said<&'a [Value]> {
    match d.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) if a.len() <= most => Ok(a),
        _ => no(format!("{key} must be a list of at most {most}")),
    }
}

fn only(d: &Node, known: &[&str]) -> bool {
    d.keys().all(|k| known.contains(&k.as_str()))
}

/// A recipe and its settings to parts. A failed check of the recipe's own is an error too.
pub fn build(recipe: &Value, mut names: Names, fonts: &Path) -> Said<Build> {
    let known = ["parts", "notes", "warnings", "checks", "sums"];
    let Some(recipe) = recipe.as_object().filter(|d| only(d, &known)) else {
        return no("a recipe holds only parts, sums, checks, notes and warnings");
    };
    let none = Node::new();
    let sums = recipe
        .get("sums")
        .map_or(Some(&none), Value::as_object)
        .filter(|d| d.len() <= 60);
    for (k, v) in sums.ok_or("a recipe has at most 60 sums")? {
        let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
        if k.len() > 31 || !k.starts_with(|c: char| c.is_ascii_lowercase()) || !k.bytes().all(fine) {
            return no(format!("'{}' is not a good name for a sum", first(k, 30)));
        }
        let v = value(v, &names)?;
        names.insert(k.clone(), v);
    }
    for c in list(recipe, "checks", 30)? {
        let Some(c) = c
            .as_object()
            .filter(|c| c.len() == 2 && c.contains_key("if") && c.contains_key("say"))
        else {
            return no("a check needs if and say");
        };
        if value(&c["if"], &names)?.yes() {
            return no(words(&c["say"], &names)?);
        }
    }
    let mut run = Run {
        names: names.clone(),
        fonts,
        steps: 0,
        end: Instant::now() + TIME,
    };
    let mut parts = vec![];
    for (i, p) in list(recipe, "parts", 60)?.iter().enumerate() {
        let known = ["name", "color", "piece", "shape", "repeat"];
        let Some(p) = p.as_object().filter(|p| p.contains_key("shape") && only(p, &known)) else {
            return no("a part has a name, a color, a piece and a shape");
        };
        let count = run.or(p, "repeat", "a repeat", 1.0, 0.0, 60.0)? as usize;
        for k in 0..count {
            run.names.clone_from(&names);
            run.names.insert("part".into(), Val::Num(k as f64));
            let color = p.get("color").map_or(Ok("#3a86ff".into()), |v| words(v, &names))?;
            let known = color
                .strip_prefix('#')
                .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
            if !known {
                return no(format!("'{}' is not a color", first(&color, 20)));
            }
            let more = if p.contains_key("repeat") {
                format!(" {}", k + 1)
            } else {
                String::new()
            };
            let called = |key: &str, usual: String| {
                let said = p.get(key).map_or(Ok(usual), |v| words(v, &run.names));
                said.map(|s| first(&s, 60) + &more)
            };
            let (name, piece) = (
                called("name", format!("part {}", i + 1))?,
                called("piece", "main".into())?,
            );
            let solid = run.shape(&p["shape"], 0)?;
            parts.push(Part::new(name, solid, &color.to_lowercase(), piece));
        }
    }
    if parts.is_empty() {
        return no("a recipe needs at least one part");
    }
    let say = |key: &str| {
        list(recipe, key, 8)?
            .iter()
            .map(|v| words(v, &names))
            .collect::<Said<Vec<_>>>()
    };
    Ok(Build {
        notes: say("notes")?,
        warnings: say("warnings")?,
        ..Build::of(parts)
    })
}
