//! A recipe's shapes as exact solids. Same words as templates/recipe.py, plus round, bevel and hollow.
use crate::flat::{self, Corner, R, v};
use crate::sums::{Names, Val, fill_in, work_out};
use serde_json::Value;
use springrep::math::{Frame, Transform, Vec3};
use springrep::profile::Profile;
use springrep::topo::{Brep, EdgeId, FaceId};
use springrep::{blend, boolean, edit, loft, primitive, sweep};
use std::f64::consts::{PI, TAU};
use std::time::{Duration, Instant};

const COMMON: [&str; 8] = ["op", "at", "turn", "size_by", "mirror", "repeat", "as", "if"];
/// op, needed, optional
const OPS: [(&str, &str, &str); 17] = [
    ("box", "size", "corner edge"), ("cylinder", "width height", "top"), ("ball", "width", ""), ("tube", "width hole height", ""),
    ("prism", "sides width height", ""), ("plate", "width height", "kind depth edge"), ("text", "text size height", "font max_width max_height"),
    ("outline", "points height", "round edge"), ("turned", "points", ""), ("thread", "width pitch height", ""),
    ("join", "of", ""), ("cut", "from take", ""), ("overlap", "of", ""), ("hull", "of", ""),
    // new here: today's engine can't do these
    ("round", "from by", "edges"), ("bevel", "from by", "edges"), ("hollow", "from wall", "open"),
];

pub struct Run<'a> {
    pub names: Names,
    steps: usize,
    end: Instant,
    pub warnings: &'a mut Vec<String>,
}

fn e(x: springrep::Error) -> String {
    x.to_string()
}

fn at(z: f64) -> Frame {
    Frame::new(Vec3::new(0.0, 0.0, z), Vec3::Z, Vec3::X).unwrap()
}

fn up(p: &Profile, h: f64) -> R<Brep> {
    sweep::extrude(p, &at(0.0), h, "s").map_err(e)
}

pub fn join(s: Vec<Brep>) -> R<Option<Brep>> {
    match s.len() {
        0 | 1 => Ok(s.into_iter().next()),
        _ => boolean::union_all(&s.iter().collect::<Vec<_>>()).map(Some).map_err(e),
    }
}

/// Edges by where they are: "top", "bottom", "upright" or "all".
fn edges(b: &Brep, which: &str) -> R<Vec<EdgeId>> {
    let size = springrep::measure::bbox(b);
    let flat = |id: EdgeId, z: f64| {
        let g = b.edge(id);
        let mid = g.curve.as_ref().map(|c| c.eval((g.range.0 + g.range.1) / 2.0));
        [Some(b.vertex(g.start).point), mid, Some(b.vertex(g.end).point)].iter().flatten().all(|p| (p.z - z).abs() < 1e-6)
    };
    let pick = |f: &dyn Fn(EdgeId) -> bool| b.edge_ids().filter(|&i| !b.edge(i).is_degenerate() && f(i)).collect::<Vec<_>>();
    let found = match which {
        "all" => pick(&|_| true),
        "top" => pick(&|i| flat(i, size.max.z)),
        "bottom" => pick(&|i| flat(i, size.min.z)),
        "upright" => pick(&|i| {
            let (p, q) = (b.vertex(b.edge(i).start).point, b.vertex(b.edge(i).end).point);
            (p.x - q.x).hypot(p.y - q.y) < 1e-6 && (p.z - q.z).abs() > 1e-6
        }),
        _ => return Err(format!("edges must be all, top, bottom or upright, not {which:?}")),
    };
    if found.is_empty() { Err(format!("there are no {which} edges to round")) } else { Ok(found) }
}

fn cap(b: &Brep, z: f64) -> Vec<FaceId> {
    b.face_ids().filter(|&f| {
        let g = b.face(f);
        g.loops.iter().flat_map(|&l| &b.lp(l).coedges).all(|&c| {
            let id = b.coedge(c).edge;
            [b.edge(id).start, b.edge(id).end].iter().all(|&p| (b.vertex(p).point.z - z).abs() < 1e-6)
        }) && matches!(g.surface, springrep::geom::Surface::Plane(_))
    }).collect()
}

fn soft(p: &Profile, h: f64, edge: f64) -> R<Brep> {
    let s = up(p, h)?;
    let edge = edge.min(h * 0.95);
    if edge <= 0.05 {
        return Ok(s);
    }
    blend::fillet_edges(&s, &edges(&s, "top")?, edge, "round").map_err(|x| format!("the top edge can't be rounded by {edge} mm here ({x})"))
}

impl<'a> Run<'a> {
    pub fn new(names: Names, warnings: &'a mut Vec<String>) -> Self {
        Run { names, steps: 0, end: Instant::now() + Duration::from_secs(20), warnings }
    }

    pub fn val(&self, x: &Value) -> R<Val> {
        match x {
            Value::Number(n) => Ok(Val::Num(n.as_f64().ok_or("a number is too big")?)),
            Value::Bool(b) => Ok(Val::Bool(*b)),
            Value::String(s) => work_out(s, &self.names),
            _ => Err("a number in this template is not a number".into()),
        }
    }
    pub fn num(&self, n: &Value, key: &str, lo: f64, hi: f64) -> R<f64> {
        self.within(&n[key], key, lo, hi)
    }
    fn within(&self, x: &Value, what: &str, lo: f64, hi: f64) -> R<f64> {
        let x = self.val(x)?.num()?;
        if (lo..=hi).contains(&x) { Ok(x) } else { Err(format!("{what} came out as {x}, and must be from {lo} to {hi}")) }
    }
    fn mm(&self, n: &Value, key: &str) -> R<f64> {
        self.num(n, key, 0.01, 2000.0)
    }
    fn or(&self, n: &Value, key: &str, other: f64) -> R<f64> {
        if n.get(key).is_some() { self.num(n, key, 0.0, 2000.0) } else { Ok(other) }
    }
    fn word(&self, n: &Value, key: &str, other: &str) -> R<String> {
        fill_in(n.get(key).and_then(Value::as_str).unwrap_or(other), &self.names)
    }
    fn three(&self, x: &Value, what: &str) -> R<[f64; 3]> {
        let a = x.as_array().filter(|a| a.len() == 3).ok_or(format!("{what} needs three numbers"))?;
        Ok([0, 1, 2].map(|i| self.within(&a[i], what, -36000.0, 36000.0)).into_iter().collect::<R<Vec<_>>>()?.try_into().unwrap())
    }
    fn points(&self, n: &Value) -> R<Vec<(f64, f64)>> {
        let a = n["points"].as_array().filter(|a| (3..=400).contains(&a.len())).ok_or("an outline needs 3 to 400 points")?;
        a.iter().map(|p| match p.as_array().map(Vec::as_slice) {
            Some([x, y]) => Ok((self.within(x, "a point", -2000.0, 2000.0)?, self.within(y, "a point", -2000.0, 2000.0)?)),
            _ => Err("each point of an outline needs two numbers".into()),
        }).collect()
    }
    fn many(&mut self, n: &Value, key: &str, depth: usize) -> R<Vec<Brep>> {
        let a = n[key].as_array().filter(|a| (1..=200).contains(&a.len())).ok_or("a list of shapes needs 1 to 200 of them")?;
        let mut out = vec![];
        for x in a {
            out.extend(self.shape(x, depth + 1)?);
        }
        Ok(out)
    }

    /// One shape and its repeats. None is an empty shape.
    pub fn shape(&mut self, n: &Value, depth: usize) -> R<Option<Brep>> {
        let op = n["op"].as_str().unwrap_or("");
        let Some((_, needed, optional)) = OPS.iter().find(|o| o.0 == op) else { return Err(format!("unknown shape {op:?}")) };
        if depth > 24 {
            return Err("this template nests shapes too deeply".into());
        }
        for k in needed.split_whitespace() {
            n.get(k).ok_or(format!("{op} needs {k}"))?;
        }
        for k in n.as_object().unwrap().keys() {
            if !needed.split(' ').chain(optional.split(' ')).chain(COMMON).any(|x| x == k) {
                return Err(format!("{op} has no {k}"));
            }
        }
        if n.get("repeat").is_none() {
            return self.one(n, op, depth);
        }
        let count = self.num(n, "repeat", 0.0, 500.0)? as usize;
        let counter = n.get("as").and_then(Value::as_str).unwrap_or("i").to_string();
        let before = self.names.get(&counter).cloned();
        let mut out = vec![];
        for i in 0..count {
            self.names.insert(counter.clone(), Val::Num(i as f64));
            out.extend(self.one(n, op, depth)?);
        }
        match before {
            Some(x) => self.names.insert(counter, x),
            None => self.names.remove(&counter),
        };
        join(out)
    }

    fn one(&mut self, n: &Value, op: &str, depth: usize) -> R<Option<Brep>> {
        self.steps += 1;
        if self.steps > 3000 || Instant::now() > self.end {
            return Err("those settings make this template too much work; use fewer or bigger parts".into());
        }
        if let Some(test) = n.get("if") && !self.val(test)?.yes() {
            return Ok(None);
        }
        let Some(mut s) = self.make(n, op, depth)? else { return Ok(None) };
        if n.get("size_by").is_some() {
            let k = self.num(n, "size_by", 0.01, 100.0)?;
            s.transform_similar([[k, 0.0, 0.0], [0.0, k, 0.0], [0.0, 0.0, k]], Vec3::ZERO).map_err(e)?;
        }
        if let Some(m) = n.get("mirror") {
            let i = ["x", "y", "z"].iter().position(|a| m == a).ok_or("mirror must be x, y or z")?;
            let k = |j| if i == j { -1.0 } else { 1.0 };
            s.transform_similar([[k(0), 0.0, 0.0], [0.0, k(1), 0.0], [0.0, 0.0, k(2)]], Vec3::ZERO).map_err(e)?;
        }
        if let Some(t) = n.get("turn") {
            for (a, axis) in self.three(t, "a turn")?.into_iter().zip([Vec3::X, Vec3::Y, Vec3::Z]) {
                if a != 0.0 {
                    s.transform(&Transform::rotation(Vec3::ZERO, axis, a.to_radians()));
                }
            }
        }
        if let Some(p) = n.get("at") {
            let [x, y, z] = self.three(p, "a position")?;
            s.transform(&Transform::translation(Vec3::new(x, y, z)));
        }
        Ok(Some(s))
    }

    fn make(&mut self, n: &Value, op: &str, depth: usize) -> R<Option<Brep>> {
        let tall = |r: &Self| r.mm(n, "height");
        Ok(Some(match op {
            "box" => {
                let (c, h) = self.corners(n)?.unwrap();
                soft(&flat::band(&c)?, h, self.or(n, "edge", 0.0)?)?
            }
            "cylinder" => {
                let (a, h) = (self.mm(n, "width")? / 2.0, tall(self)?);
                let b = self.or(n, "top", 2.0 * a)? / 2.0;
                if a == b { up(&Profile::circle(v(0.0, 0.0), 2.0 * a), h)? } else { primitive::cone(&at(0.0), a, b, h, "s").map_err(e)? }
            }
            "ball" => primitive::sphere(&at(0.0), self.mm(n, "width")? / 2.0, "s").map_err(e)?,
            "tube" => {
                let (w, hole) = (self.mm(n, "width")?, self.mm(n, "hole")?);
                if hole >= w {
                    return Err("a hole came out wider than the part round it; make the part bigger or the hole smaller".into());
                }
                let p = Profile::named_circle(v(0.0, 0.0), w, "out").with_holes(Profile::named_circle(v(0.0, 0.0), hole, "in").loops);
                up(&p.normalized().map_err(e)?, tall(self)?)?
            }
            "prism" => up(&flat::prism(self.num(n, "sides", 3.0, 64.0)? as usize, self.mm(n, "width")?), tall(self)?)?,
            "plate" => {
                let d = if n.get("depth").is_some() { Some(self.mm(n, "depth")?) } else { None };
                let p = flat::named(&self.word(n, "kind", "rounded")?, self.mm(n, "width")?, d)?;
                soft(&p, tall(self)?, self.or(n, "edge", 0.0)?)?
            }
            "text" => {
                let words = self.word(n, "text", "")?;
                if words.trim().is_empty() {
                    return Ok(None);
                }
                let most = (self.or(n, "max_width", 1e9)?, self.or(n, "max_height", 1e9)?);
                let h = tall(self)?;
                let ink = flat::text(&words, self.mm(n, "size")?, &self.word(n, "font", "bold")?, most)?;
                return join(ink.iter().map(|p| up(p, h)).collect::<R<_>>()?);
            }
            "outline" => {
                let k = self.or(n, "round", 0.0)?;
                let p = self.points(n)?;
                let p = if k > 0.0 { flat::softened(&p, k)? } else { flat::polygon(&p) };
                soft(&p, tall(self)?, self.or(n, "edge", 0.0)?)?
            }
            "turned" => {
                let p = self.points(n)?;
                if p.iter().any(|p| p.0 < 0.0) {
                    return Err("a turned shape can't cross its own middle".into());
                }
                let f = Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).map_err(e)?;
                sweep::revolve(&flat::polygon(&p), &f, Vec3::ZERO, Vec3::Z, TAU, "s").map_err(e)?
            }
            "thread" => self.thread(self.mm(n, "width")?, self.num(n, "pitch", 0.7, 20.0)?, tall(self)?)?,
            "join" => return join(self.many(n, "of", depth)?),
            "cut" => {
                let take = self.many(n, "take", depth)?;
                let Some(from) = self.shape(&n["from"], depth + 1)? else { return Ok(None) };
                if take.is_empty() { from } else { boolean::difference_all(&from, &take.iter().collect::<Vec<_>>()).map_err(e)? }
            }
            "overlap" => {
                let mut all = self.many(n, "of", depth)?.into_iter();
                let Some(mut a) = all.next() else { return Ok(None) };
                for b in all {
                    a = boolean::intersection(&a, &b).map_err(e)?;
                }
                a
            }
            "hull" => return self.hull(n),
            "round" | "bevel" | "hollow" => {
                let Some(s) = self.shape(&n["from"], depth + 1)? else { return Ok(None) };
                if op == "hollow" {
                    let b = springrep::measure::bbox(&s);
                    let open = match self.word(n, "open", "top")?.as_str() {
                        "top" => cap(&s, b.max.z),
                        "bottom" => cap(&s, b.min.z),
                        "none" => vec![],
                        x => return Err(format!("open must be top, bottom or none, not {x:?}")),
                    };
                    edit::shell(&s, &open, self.mm(n, "wall")?, edit::Wall::Inward, "inside").map_err(e)?
                } else {
                    let (which, by) = (edges(&s, &self.word(n, "edges", "all")?)?, self.mm(n, "by")?);
                    if op == "round" { blend::fillet_edges(&s, &which, by, "round") } else { blend::chamfer_edges(&s, &which, by, "bevel") }
                        .map_err(|x| format!("those edges can't take {by} mm; try a smaller number ({x})"))?
                }
            }
            _ => unreachable!(),
        }))
    }

    /// An upright shape's outline as round corners, and its height, if it is that simple.
    fn corners(&self, n: &Value) -> R<Option<(Vec<Corner>, f64)>> {
        Ok(match n["op"].as_str() {
            Some("box") => {
                let [w, d, h] = self.three(&n["size"], "a box")?;
                if w.min(d).min(h) < 0.01 {
                    return Err("a box came out with no size".into());
                }
                Some((flat::rect(w, d, self.or(n, "corner", 0.0)?), h))
            }
            Some("cylinder") if n.get("top").is_none() => Some((vec![(0.0, 0.0, self.mm(n, "width")? / 2.0)], self.mm(n, "height")?)),
            _ => None,
        })
    }

    /// A skin pulled tight round upright boxes and cylinders. Exact when they stand between the same two heights.
    fn hull(&mut self, n: &Value) -> R<Option<Brep>> {
        let mut all: Vec<(Vec<Corner>, f64, f64)> = vec![];
        for x in n["of"].as_array().ok_or("a hull needs a list")? {
            if x.get("if").is_some_and(|t| !self.val(t).is_ok_and(|v| v.yes())) {
                continue;
            }
            let plain = ["turn", "mirror", "size_by", "repeat"].iter().all(|k| x.get(k).is_none());
            let (mut c, h) = self.corners(x)?.filter(|_| plain).ok_or("this prototype pulls a skin round upright boxes and cylinders only")?;
            let [dx, dy, z] = x.get("at").map_or(Ok([0.0; 3]), |p| self.three(p, "a position"))?;
            c.iter_mut().for_each(|c| *c = (c.0 + dx, c.1 + dy, c.2));
            all.push((c, z, z + h));
        }
        let Some(first) = all.first().cloned() else { return Ok(None) };
        let prism = |c: &[Corner], a: f64, b: f64| sweep::extrude(&flat::band(c)?, &at(a), b - a, "s").map_err(e);
        if all.iter().all(|x| (x.1 - first.1).abs() < 1e-9 && (x.2 - first.2).abs() < 1e-9) {
            let c: Vec<Corner> = all.iter().flat_map(|x| x.0.clone()).collect();
            return prism(&c, first.1, first.2).map(Some);
        }
        let [a, b] = all.as_slice() else { return Err("this prototype pulls a skin over two heights only".into()) };
        let (a, b) = if a.1 <= b.1 { (a, b) } else { (b, a) };
        let wide = |c: &[Corner]| c.iter().map(|c| c.0 + c.2).fold(f64::MIN, f64::max) - c.iter().map(|c| c.0 - c.2).fold(f64::MAX, f64::min);
        let (za, zb) = if wide(&a.0) >= wide(&b.0) { (a.2, b.2) } else { (a.1, b.1) };
        let cut = |c: &[Corner], z: f64| Ok::<_, String>(loft::Section::new(flat::band(c)?, at(z)));
        let side = loft::loft_developable(&[cut(&a.0, za)?, cut(&b.0, zb)?], "side").map_err(e)?;
        join(vec![prism(&a.0, a.1, a.2)?, side, prism(&b.0, b.1, b.2)?])
    }

    /// A right-hand screw. One turned ridge joined to its core, then trimmed level.
    fn thread(&self, d: f64, p: f64, h: f64) -> R<Brep> {
        if p > d / 3.0 || h / p > 80.0 {
            return Err("that thread is too coarse or too long".into());
        }
        let (r, deep) = (d / 2.0, 0.6134 * p);
        let root = r - deep;
        let core = sweep::extrude(&Profile::circle(v(0.0, 0.0), 2.0 * root + 0.1), &at(-p), h + 2.0 * p, "core").map_err(e)?;
        let f = Frame::new(Vec3::new(0.0, 0.0, -p), -Vec3::Y, Vec3::X).map_err(e)?;
        let ridge = flat::polygon(&[(root, -p * 0.4375), (r, -p * 0.1375), (r, p * 0.1375), (root, p * 0.4375)]);
        let screw = sweep::Helix { origin: Vec3::ZERO, axis: Vec3::Z, rise: p / TAU, sign: 1.0 };
        let ridge = sweep::helix(&ridge, &f, &screw, 2.0 * PI * (h / p + 2.0), "ridge").map_err(e)?;
        let all = boolean::union(&core, &ridge).map_err(e)?;
        boolean::intersection(&all, &up(&Profile::rect(v(0.0, 0.0), 2.0 * d, 2.0 * d), h)?).map_err(e)
    }
}
