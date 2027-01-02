//! Snap-off support fins: everything around the engine that draws them (easy/vendor/support-fins.mjs). The engine is another maker's
//! JavaScript and is run by Node, as it is.

use crate::{Said, extents, kernel::Body, near, only, shells, sound, spans, split, together};
use parry3d_f64::{
    math::Vector,
    query::{PointQuery, Ray, RayCast},
    shape::TriMesh,
};
use serde_json::{Map, Value, json};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{self, Command},
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};
use studio3d_ready::{
    open,
    program::{self, tail},
    solid::Solid,
};

type V = [f64; 3];
type Choices = Map<String, Value>;

/// Slopes flatter than this hang over the air.
const LIMIT: f64 = 50.0;
/// The engine spaces its walls up to 12 mm apart.
const REACH: f64 = 6.5;
/// Less than this, in mm², hangs over by itself.
const LITTLE: f64 = 1.0;
const MANY: usize = 100_000;
const PLACES: usize = 1500;

/// Where the engine is and how it is asked.
pub struct Engine<'a> {
    pub node: &'a Path,
    pub script: &'a Path,
    /// data/fin_settings.json: what each of our settings is called there
    pub names: &'a Path,
    pub layer: f64,
    pub material: &'a str,
    pub choices: &'a Choices,
}

/// Why there is no answer.
pub enum Fail {
    /// for the person to read
    No(String),
    /// the engine stopped or took too long
    Engine(String),
}

/// What came of it: the numbers, the part when it was changed, and the fins.
pub struct Made {
    pub facts: Value,
    /// fins left out because they would be stuck in a hole, where a short bridge does instead
    pub left_out: i64,
    pub part: Option<Solid>,
    pub walls: Option<Solid>,
}

/// A folder that is gone when we are done with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> std::io::Result<Self> {
        static TURN: AtomicU64 = AtomicU64::new(0);
        let d = env::temp_dir().join(format!(
            "studio3d-fins-{}-{}",
            process::id(),
            TURN.fetch_add(1, Relaxed)
        ));
        fs::create_dir(&d).map(|()| Self(d))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

fn normal([a, b, c]: [&V; 3]) -> V {
    let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
    [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ]
}

fn long(v: &V) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn write_stl(s: &Solid, to: &Path) -> std::io::Result<()> {
    let mut out = Vec::with_capacity(84 + s.faces.len() * 50);
    out.extend([0; 80]);
    out.extend((s.faces.len() as u32).to_le_bytes());
    for f in &s.faces {
        let c = s.corners(f);
        let n = normal(c);
        let l = long(&n).max(1e-30);
        for v in [&n.map(|x| x / l), c[0], c[1], c[2]] {
            v.iter().for_each(|x| out.extend((*x as f32).to_le_bytes()));
        }
        out.extend([0; 2]);
    }
    fs::File::create(to)?.write_all(&out)
}

/// The gap a fin leaves under the part: two layers for PETG, which welds to a closer support, one for the rest.
fn gap(layer: f64, material: &str) -> String {
    let layers = if material.to_uppercase().starts_with("PETG") {
        2.0
    } else {
        1.0
    };
    studio3d_spools::py::short((layer * layers).clamp(0.2, 0.6))
}

impl Engine<'_> {
    fn choice(&self, k: &str) -> Option<&str> {
        self.choices.get(k).and_then(Value::as_str)
    }

    /// Our fin settings as the engine's own words.
    fn flags(&self) -> Said<Vec<String>> {
        let raw = fs::read(self.names).map_err(|e| e.to_string())?;
        let names: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        let gap = gap(self.layer, self.material);
        let mut all = vec![("fin_gap", self.choice("fin_gap").unwrap_or(&gap))];
        all.extend(
            self.choices
                .iter()
                .filter(|(k, _)| *k != "fin_gap")
                .map(|(k, v)| (k.as_str(), v.as_str().unwrap_or_default())),
        );
        let mut out = vec![];
        for (key, v) in all.into_iter().filter(|(k, _)| !k.starts_with("brim_")) {
            let flag = names[key]["flag"]
                .as_str()
                .ok_or_else(|| format!("unknown fin setting {key}"))?;
            if names[key]["type"] == "yes_no" {
                out.push(format!("--{}{flag}", if v == "1" { "" } else { "no-" }));
            } else if key != "fin_mode" {
                out.extend([format!("--{flag}"), v.trim_end_matches('%').into()]);
            }
        }
        Ok(out)
    }

    /// Run it once. `alone` writes only the fins; otherwise the part comes with them, its screw holes stepped.
    fn run(&self, from: &Path, to: &Path, mode: &str, alone: bool) -> Said<Value> {
        let mut cmd = Command::new(self.node);
        cmd.arg(self.script).arg(from).arg("-o").arg(to);
        if alone {
            cmd.arg("--fins-only");
        }
        cmd.args([
            "--json",
            "--mode",
            mode,
            "--layer-height",
            &studio3d_spools::py::short(self.layer),
        ])
        .args(self.flags()?);
        let r = program::ask(&mut cmd, None, 120.0)
            .map_err(|e| e.to_string())?
            .ok_or("the fin engine took too long")?;
        let (out, err) = (String::from_utf8_lossy(&r.out), String::from_utf8_lossy(&r.err));
        let mut got: Value =
            (out.trim().lines().last().and_then(|l| serde_json::from_str(l).ok())).ok_or_else(|| {
                let why = if err.is_empty() {
                    "the fin engine gave no answer"
                } else {
                    &err
                };
                tail(why, 300).to_string()
            })?;
        if r.code != 0 || studio3d_spools::py::truthy(&got["error"]) {
            return Err(tail(got["error"].as_str().unwrap_or(&err), 300).into());
        }
        Ok(got["stats"].take())
    }
}

/// Bodies that touch or overlap made into one, so that a letter standing on a plate isn't taken for an overhang.
/// None: it stays as it is.
pub fn joined(s: &Solid) -> Option<Solid> {
    if shells(s).len() < 2 || s.volume() < 0.0 {
        return None;
    }
    // Counted as exactly as an STL file is. With finer numbers, edges come out that are holes once the part is saved.
    let parts = Body::coarse(s)?.lumps();
    if parts.iter().any(|p| p.volume() <= 0.0) {
        return None; // a hollow inside, not a part of its own
    }
    let one = Body::all(&parts).solid();
    let ((a, b), (c, d)) = (one.size(), s.size());
    let same = near(a, c, 1e-5, 0.01) && near(b, d, 1e-5, 0.01);
    (!one.faces.is_empty() && one.closed().0 && same).then_some(one)
}

/// A copy with fewer triangles for the engine to look at, at most a quarter of the fin gap away from the real shape.
pub fn lighter(s: &Solid) -> Option<Solid> {
    if s.faces.len() <= MANY || s.volume() < 0.0 {
        return None;
    }
    let small = Body::coarse(s)?
        .lighter(if s.faces.len() < 6 * MANY { 0.02 } else { 0.05 })
        .solid();
    (!small.faces.is_empty()).then_some(small)
}

/// Whether this face looks down, flatter than the limit, and doesn't lie on the plate.
fn flat(c: [&V; 3], limit: f64, low: f64) -> bool {
    let n = normal(c);
    let l = long(&n);
    l > 0.0 && (-n[2] / l).clamp(0.0, 1.0).asin().to_degrees() > limit && c.iter().any(|p| p[2] > low + 0.6)
}

/// Overhang area, and how much of it has a fin just below or a short bridge away. What holds itself isn't counted.
pub fn held(s: &Solid, limit: f64, fins: Option<&Solid>) -> (f64, f64) {
    let (walls, low) = (mesh(s), s.size().0[2]);
    let mut hang = vec![];
    let mut total = 0.0;
    for f in &s.faces {
        let c = s.corners(f);
        if flat(c, limit, low) {
            let l = long(&normal(c));
            let share = walls.as_ref().map_or(1.0, |m| spans::bare(m, c, limit));
            if share > 0.0 {
                total += share * l / 2.0;
                hang.push((total, c));
            }
        }
    }
    let Some(near) = fins.filter(|_| !hang.is_empty()).and_then(finder) else {
        return (total, 0.0);
    };
    // places spread evenly over all of it, always the same ones
    let place = |i: usize| {
        let at = total * (i as f64 + 0.5) / PLACES as f64;
        let c = hang[hang.partition_point(|h| h.0 < at).min(hang.len() - 1)].1;
        let (mut u, mut v) = (
            (i as f64 * 0.754_877_666_246_693).fract(),
            (i as f64 * 0.569_840_290_998_053).fract(),
        );
        if u + v > 1.0 {
            (u, v) = (1.0 - u, 1.0 - v);
        }
        [0, 1, 2].map(|k| c[0][k] + u * (c[1][k] - c[0][k]) + v * (c[2][k] - c[0][k]))
    };
    let good = (0..PLACES).filter(|i| near(&place(*i)) <= REACH).count();
    (total, total * good as f64 / PLACES as f64)
}

fn mesh(s: &Solid) -> Option<TriMesh> {
    let points = s.points.iter().map(|p| Vector::new(p[0], p[1], p[2])).collect();
    let faces = s.faces.iter().map(|f| f.map(|i| i as u32)).collect();
    TriMesh::new(points, faces).ok()
}

/// How far a place is from this shape.
fn finder(s: &Solid) -> Option<impl Fn(&V) -> f64 + use<>> {
    let mesh = mesh(s)?;
    Some(move |p: &V| {
        let p = Vector::new(p[0], p[1], p[2]);
        let q = mesh.project_local_point(p, false).point;
        ((p.x - q.x).powi(2) + (p.y - q.y).powi(2) + (p.z - q.z).powi(2)).sqrt()
    })
}

/// A hole this wide needs no fin: its ceiling is a short bridge.
const NARROW: f64 = 12.0;

/// The fins without those that stand on the part deep in a narrow hole, such as the socket of a snap pin: nobody gets them out again.
/// Also how many fins that were.
fn in_reach(s: &Solid, walls: Solid) -> (Option<Solid>, i64) {
    let Some(mesh) = mesh(s) else {
        return (Some(walls), 0);
    };
    let bed = s.size().0[2] + 0.3;
    // a fin and its teeth are bodies of their own that touch
    let mut fins: Vec<(Vec<Solid>, V, V)> = vec![];
    for b in split(&walls) {
        let (mut all, (mut lo, mut hi)) = (vec![b.clone()], b.size());
        while let Some(i) = fins
            .iter()
            .position(|(_, a, c)| (0..3).all(|k| lo[k] <= c[k] + 0.05 && a[k] <= hi[k] + 0.05))
        {
            let (more, a, c) = fins.swap_remove(i);
            all.extend(more);
            lo = [0, 1, 2].map(|k| lo[k].min(a[k]));
            hi = [0, 1, 2].map(|k| hi[k].max(c[k]));
        }
        fins.push((all, lo, hi));
    }
    let shut_in = |lo: &V, hi: &V| {
        if lo[2] < bed {
            return false;
        }
        let from = [0, 1, 2].map(|k| f64::midpoint(lo[k], hi[k]));
        let wall = |i: usize| {
            let (y, x) = (i as f64 * std::f64::consts::FRAC_PI_4).sin_cos();
            let ray = Ray::new(Vector::new(from[0], from[1], from[2]), Vector::new(x, y, 0.0));
            mesh.cast_local_ray(&ray, 2.0 * NARROW, false)
        };
        let to: Vec<Option<f64>> = (0..8).map(wall).collect();
        let narrow = (0..4).any(|i| to[i].zip(to[i + 4]).is_some_and(|(a, b)| a + b <= NARROW));
        // a screw hole goes right through, so there is no wall at its ends: a near floor and roof show it instead
        let end = |z: f64| {
            mesh.cast_local_ray(
                &Ray::new(Vector::new(from[0], from[1], from[2]), Vector::new(0.0, 0.0, z)),
                NARROW,
                false,
            )
        };
        let covered = || end(1.0).zip(end(-1.0)).is_some_and(|(a, b)| a + b <= NARROW);
        narrow && (to.iter().flatten().count() >= 5 || covered())
    };
    let all = fins.len();
    fins.retain(|(_, lo, hi)| !shut_in(lo, hi));
    let gone = all - fins.len();
    if gone == 0 {
        return (Some(walls), 0);
    }
    let left: Vec<Solid> = fins.into_iter().flat_map(|f| f.0).collect();
    ((!left.is_empty()).then(|| together(&left)), gone as i64)
}

/// How much of the part hangs too flat over the air to print, in mm².
pub fn overhang(s: &Solid) -> f64 {
    held(s, LIMIT, None).0
}

fn solid_in(path: &Path) -> Option<Solid> {
    open::open(path).ok()
}

/// The part with its sunk screw holes stepped, its fins and the numbers, or None when it has no such holes.
fn stepped(s: &Solid, from: &Path, to: &Path, mode: &str, e: &Engine) -> Option<(Solid, Option<Solid>, Value)> {
    let st = e.run(from, to, mode, false).ok()?;
    if !studio3d_spools::py::truthy(&st["counterbores"]) {
        return None;
    }
    let mut bodies: Vec<Solid> = split(&solid_in(to)?).into_iter().filter(|b| b.closed().0).collect();
    let room = |b: &Solid| extents(b).iter().product::<f64>();
    let biggest = (0..bodies.len()).max_by(|a, b| room(&bodies[*a]).total_cmp(&room(&bodies[*b])))?;
    let part = bodies.remove(biggest);
    let ((a, b), (c, d)) = (part.size(), s.size());
    let share = part.volume() / s.volume();
    if !near(a, c, 1e-5, 0.02) || !near(b, d, 1e-5, 0.02) || !(share > 0.9 && share <= 1.0001) {
        return None;
    }
    bodies.retain(|b| b.faces.len() > 3 && b.volume().abs() > 1e-3);
    let walls = (!bodies.is_empty()).then(|| together(&bodies));
    Some((part, walls, st))
}

/// Fins under what hangs over. The part itself changes only where a screw head is sunk into its underside, which gets two
/// thin steps instead of a fin.
pub fn best(s: &Solid, e: &Engine) -> Result<Made, Fail> {
    if s.size().0[2].abs() > 0.01 {
        return Err(Fail::No("put the model on the bed (z = 0) before adding fins".into()));
    }
    let broken = |e: std::io::Error| Fail::Engine(e.to_string());
    let angle = e.choice("fin_threshold").and_then(|t| t.parse::<f64>().ok());
    let limit = angle.map_or(LIMIT, |t| LIMIT.max(90.0 - t));
    let modes: &[&str] = match e.choice("fin_mode").unwrap_or("automatic") {
        "fewer" => &["auto"],
        "every overhang" => &["full"],
        _ => &["auto", "full"],
    };
    let tmp = Scratch::new().map_err(broken)?;
    let from = tmp.0.join("part.stl");
    let light = lighter(s);
    write_stl(light.as_ref().unwrap_or(s), &from).map_err(broken)?;
    let mut best: Option<(Option<Solid>, f64, f64, Value, &str)> = None;
    for mode in modes {
        let to = tmp.0.join(format!("{mode}.stl"));
        let st = match e.run(&from, &to, mode, true) {
            Ok(st) => st,
            Err(_) if best.is_some() => break,
            Err(why) => return Err(Fail::Engine(why)),
        };
        let fins = solid_in(&to);
        let (need, had) = held(s, limit, fins.as_ref());
        if best.as_ref().is_none_or(|b| had > b.2 * 1.05) {
            best = Some((fins, need, had, st, mode));
        }
        if need == 0.0 || had >= 0.9 * need {
            break; // the light version is enough
        }
    }
    let Some((mut walls, mut need, mut had, mut st, mode)) = best else {
        return Err(Fail::Engine("the fin engine gave no answer".into()));
    };
    let (mut part, mut steps) = (None, 0);
    let low = s.size().0[2];
    // the ceiling of a sunk screw head is a short bridge, but for the hole in its middle
    if light.is_none()
        && s.faces.iter().any(|f| flat(s.corners(f), limit, low))
        && e.choice("fin_screw_holes") != Some("0")
        && let Some((new, fins, said)) = stepped(s, &from, &tmp.0.join("whole.stl"), mode, e)
    {
        (need, had) = held(&new, limit, fins.as_ref());
        if !["unserved", "fullBare"]
            .iter()
            .any(|k| studio3d_spools::py::truthy(&said[*k]))
        {
            had = need; // what is left bare are the steps, which bridge
        }
        steps = said["counterbores"].as_i64().unwrap_or(0);
        (part, walls, st) = (Some(new), fins, said);
    }
    let share = if need >= LITTLE { had / need } else { 1.0 };
    let every = e.choice("fin_mode") == Some("every overhang");
    let stands = ["swayBraces", "padTriangles"]
        .iter()
        .any(|k| studio3d_spools::py::truthy(&st[*k]));
    if need < LITTLE && !every && !stands {
        walls = None; // nothing that hangs over needs one
    }
    let (walls, gone) = walls.map_or((None, 0), |w| in_reach(part.as_ref().unwrap_or(s), w));
    let mut warnings = vec![];
    if share < 0.9 {
        warnings.push(if walls.is_some() {
            format!(
                "Fins reach {:.0}% of the overhang; turn on slicer supports for the rest.",
                share * 100.0
            )
        } else {
            "No fins fit under this overhang; use slicer supports.".into()
        });
    }
    if studio3d_spools::py::truthy(&st["floating"]) {
        warnings.push("Part of this model starts in mid-air. Look at the preview before printing.".into());
    }
    let n = |k: &str| st[k].as_f64().unwrap_or(0.0) as i64;
    let braces = n("swayBraces");
    if e.choice("fin_braces") == Some("1") && braces == 0 {
        warnings.push("No side of this part suits a brace.".into());
    }
    let count = match (&walls, n("braces") + n("props")) {
        (None, _) => 0,
        (_, 0) => i64::from(braces == 0),
        (_, n) => (n - gone).max(1),
    };
    let round = studio3d_spools::py::round;
    let facts = json!({
        "fins": count, "braces": braces, "screw_holes": steps, "teeth": n("tines") + n("swayTines"),
        "covered": round(share, 3), "uncovered_mm2": round(need - had, 1), "engine": "printfins",
        "fin_volume_mm3": walls.as_ref().map_or(0.0, |w| round(w.volume().abs(), 1)),
        "foot": studio3d_spools::py::truthy(&st["padTriangles"]), "warnings": warnings,
    });
    Ok(Made {
        facts,
        left_out: gone,
        part,
        walls,
    })
}

/// One fin under each line on the part in this STL file: {triangles, length, height, tines} or {reason}.
pub fn draw(part: &Path, lines: &[[V; 2]], e: &Engine) -> Said<Vec<Value>> {
    if lines.is_empty() {
        return Ok(vec![]);
    }
    let own = gap(e.layer, e.material);
    let number = |v: &str| {
        v.trim_end_matches('%')
            .parse::<f64>()
            .map_err(|_| "that fin setting is no number".to_string())
    };
    let mut o = json!({
        "layerHeight": e.layer, "gap": number(e.choice("fin_gap").unwrap_or(&own))?, "tines": e.choice("fin_teeth") != Some("0"),
        "bottomAnchors": e.choice("fin_foot_lines") == Some("1"), "tineDensity": number(e.choice("fin_grip").unwrap_or("0"))? / 100.0,
        "plateOnly": e.choice("fin_plate_only") == Some("1"),
    });
    for (key, name) in [("fin_side_gap", "sideClearance"), ("fin_foot_gap", "bottomGap")] {
        if let Some(v) = e.choice(key) {
            o[name] = number(v)?.into();
        }
    }
    let ask = json!({"part": part, "lines": lines, "options": o}).to_string();
    let mut cmd = Command::new(e.node);
    cmd.arg(e.script).arg("draw");
    let r = program::ask(&mut cmd, Some(ask.into_bytes()), 120.0).map_err(|e| e.to_string())?;
    let r = r.ok_or("the fin engine took too long")?;
    let drawn: Vec<Value> = serde_json::from_slice(&r.out).map_err(|_| {
        let err = String::from_utf8_lossy(&r.err);
        tail(
            if err.is_empty() {
                "the fin engine gave no answer"
            } else {
                &err
            },
            300,
        )
        .to_string()
    })?;
    let good = under(&open::open(part)?, lines);
    if drawn.len() != lines.len() {
        return Err("the fin engine gave no answer".into());
    }
    let one = |(mut w, good): (Value, bool)| match w["reason"].as_str() {
        Some(why) => {
            w["reason"] = why.replace(" — ", ": ").into();
            w
        }
        None if good => w,
        None => json!({"reason": "both ends must be on the underside of the part"}),
    };
    Ok(drawn.into_iter().zip(good).map(one).collect())
}

/// Which lines have both ends on an underside. The engine doesn't ask, and would draw a loose wall beside the part.
fn under(s: &Solid, lines: &[[V; 2]]) -> Vec<bool> {
    let down: Vec<usize> = (0..s.faces.len())
        .filter(|i| {
            let c = s.corners(&s.faces[*i]);
            let n = normal(c);
            n[2] < -0.05 * long(&n) && (c[0][2] + c[1][2] + c[2][2]) / 3.0 > 0.05
        })
        .collect();
    let near = if down.is_empty() { None } else { finder(&only(s, &down)) };
    let good = |p: &V| near.as_ref().is_some_and(|f| f(p) < 0.3);
    lines.iter().map(|l| l.iter().all(good)).collect()
}

/// What trimesh's `heal` does: mends it, and passes it through the joining kernel when that wasn't enough.
pub fn heal(s: &mut Solid) {
    s.repair();
    if !s.closed().0
        && let Some(b) = Body::of(s)
    {
        let new = b.solid();
        if !new.faces.is_empty() && sound(&new) {
            *s = new;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slab(lo: V, hi: V) -> Solid {
        let points = (0..8)
            .map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] }))
            .collect();
        let faces = vec![
            [0, 2, 3],
            [0, 3, 1],
            [4, 5, 7],
            [4, 7, 6],
            [0, 1, 5],
            [0, 5, 4],
            [2, 6, 7],
            [2, 7, 3],
            [0, 4, 6],
            [0, 6, 2],
            [1, 3, 7],
            [1, 7, 5],
        ];
        Solid { points, faces }
    }

    #[test]
    fn no_fin_is_left_in_a_narrow_hole() {
        // a floor, two sides, a back and a roof: a hole that is open to the front, `wide` mm across
        let hole = |wide: f64| {
            together(&[
                slab([-20.0, 0.0, 0.0], [20.0, 20.0, 4.0]),
                slab([-20.0, 0.0, 4.0], [-wide / 2.0, 20.0, 12.0]),
                slab([wide / 2.0, 0.0, 4.0], [20.0, 20.0, 12.0]),
                slab([-wide / 2.0, 12.0, 4.0], [wide / 2.0, 20.0, 12.0]),
                slab([-20.0, 0.0, 12.0], [20.0, 20.0, 16.0]),
            ])
        };
        let inside = slab([-0.5, 2.0, 4.2], [0.5, 10.0, 11.8]);
        let beside = slab([30.0, 2.0, 0.0], [31.0, 10.0, 11.8]);
        let both = together(&[inside.clone(), beside]);
        let (left, gone) = in_reach(&hole(8.0), both);
        assert_eq!((left.map(|w| split(&w).len()), gone), (Some(1), 1));
        let (left, gone) = in_reach(&hole(8.0), inside.clone());
        assert_eq!((left.is_none(), gone), (true, 1));
        // a hand fits in here, and the roof is too wide for a bridge
        assert_eq!(in_reach(&hole(30.0), inside.clone()).1, 0);
        // a nut pocket at the end of a screw hole: open to the front, and a way out at the back
        let through = together(&[
            slab([-20.0, 0.0, 0.0], [20.0, 20.0, 4.0]),
            slab([-20.0, 0.0, 4.0], [-4.0, 20.0, 12.0]),
            slab([4.0, 0.0, 4.0], [20.0, 20.0, 12.0]),
            slab([-20.0, 0.0, 12.0], [20.0, 20.0, 16.0]),
        ]);
        let (left, gone) = in_reach(&through, inside);
        assert_eq!((left.is_none(), gone), (true, 1));
        // under a high roof between two posts it can be taken out
        let high = together(&[
            slab([-20.0, 0.0, 0.0], [20.0, 20.0, 4.0]),
            slab([-20.0, 5.0, 4.0], [-4.0, 7.0, 40.0]),
            slab([4.0, 5.0, 4.0], [20.0, 7.0, 40.0]),
            slab([-20.0, 0.0, 40.0], [20.0, 20.0, 44.0]),
        ]);
        assert_eq!(in_reach(&high, slab([-0.5, 2.0, 4.2], [0.5, 10.0, 39.8])).1, 0);
        // the roof itself: a short bridge is no overhang, a wide one is, but for its two corners
        let roof = |wide: f64| overhang(&joined(&hole(wide)).unwrap());
        assert!(roof(8.0) == 0.0 && roof(30.0) > 200.0);
    }

    #[test]
    fn a_lip_holds_itself_and_a_shelf_does_not() {
        let shelf = |out: f64| {
            together(&[
                slab([-10.0, 0.0, 0.0], [10.0, 10.0, 20.0]),
                slab([-10.0, -out, 15.0], [10.0, 0.0, 20.0]),
            ])
        };
        assert_eq!(overhang(&shelf(0.6)), 0.0);
        assert_eq!(overhang(&shelf(3.0)).round(), 60.0);
        // a wide slope too flat to print is held only where it meets the wall, 20 mm of it here
        let mut slope = slab([-10.0, -12.0, 15.0], [10.0, 0.0, 20.0]);
        slope
            .points
            .iter_mut()
            .filter(|p| p[1] < 0.0 && p[2] < 16.0)
            .for_each(|p| p[2] = 19.0);
        let part = together(&[slab([-10.0, 0.0, 0.0], [10.0, 10.0, 20.0]), slope]);
        assert!(overhang(&part) > 200.0);
    }
}
