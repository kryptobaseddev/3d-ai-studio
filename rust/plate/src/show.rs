//! What leaves the plate: a picture, one object as a file, and the 3MF that is sliced.

use crate::{
    broken,
    change::one,
    paint::{ONE, codes, leaves},
    place::{self, V},
    store::{Desk, MARKS, Object, Plate, hold},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::Write as _,
    fs::{self, File},
    io::Write as _,
    path::{Path, PathBuf},
};
use studio3d_job::slugify;
use studio3d_spools::{
    Fail, Res, keep, no,
    py::{Obj, truthy},
};
use studio3d_tools::files::{Item, glb, picture as draw, stl};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Triangles in one color, on the plate.
struct Layer {
    color: String,
    points: Vec<V>,
}

impl Layer {
    fn faces(&self) -> Vec<[i64; 3]> {
        (0..self.points.len() as i64 / 3)
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect()
    }
}

/// Everything on the plate, with paint that crosses triangles drawn exactly.
fn colored(desk: &Desk, p: &Plate) -> Res<Vec<Layer>> {
    let mut out = vec![];
    for o in &p.objects {
        let m = desk.matrix(o)?;
        for q in &o.parts {
            let mut by: BTreeMap<u8, Vec<V>> = BTreeMap::new();
            for (t, c) in leaves(&*desk.mesh(q)?, &desk.paint(q)?)? {
                let mut t = t.map(|v| place::put(&m, &v.map(f64::from)));
                if o.mirrored() {
                    t.reverse();
                }
                by.entry(c).or_default().extend(t);
            }
            for (c, points) in by {
                let n = if c == 0 { q.color } else { usize::from(c) };
                let color = p.colors.get(n.wrapping_sub(1));
                let color = color.ok_or_else(|| Fail::Value(NOT_HERE.into()))?.color.clone();
                out.push(Layer { color, points });
            }
        }
    }
    Ok(out)
}

const NOT_HERE: &str = "the paint uses a color that is not on this plate";

/// The plate as an agent sees it. `close` shows only the part of it that has something on it, so paint can be judged.
pub fn picture(desk: &Desk, id: &str, view: (f64, f64), close: bool) -> Res<PathBuf> {
    let p = desk.load(id)?;
    let [w, d] = p.printer.flat();
    let (mut lo, mut hi) = ([0.0, 0.0], [w, d]);
    if close && !p.objects.is_empty() {
        let mut all = place::ends([]);
        for o in &p.objects {
            all = place::over(all, desk.around(o)?);
        }
        (lo, hi) = ([0, 1].map(|k| all.0[k] - 12.0), [0, 1].map(|k| all.1[k] + 12.0));
    }
    let corner = |i: usize| {
        let on = |bit: usize, a: f64, b: f64| if i >> bit & 1 == 1 { b } else { a };
        [on(0, lo[0], hi[0]), on(1, lo[1], hi[1]), on(2, -1.05, -0.05)]
    };
    const BOX: [[usize; 4]; 6] = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let sides = BOX.iter().flat_map(|[a, b, c, d]| [*a, *b, *c, *a, *c, *d]);
    let mut layers = vec![Layer {
        color: "#c9cdd4".into(),
        points: sides.map(corner).collect(),
    }];
    layers.extend(colored(desk, &p)?);
    let path = desk.folder(id)?.join(if close { "close.png" } else { "view.png" });
    let png = with_items(&layers, |items| draw(items, 1000, view)).map_err(broken)?;
    fs::write(&path, png).map_err(broken)?;
    Ok(path)
}

fn with_items<T>(layers: &[Layer], f: impl FnOnce(&[Item]) -> T) -> T {
    let faces: Vec<_> = layers.iter().map(Layer::faces).collect();
    let items: Vec<Item> = layers
        .iter()
        .zip(&faces)
        .enumerate()
        .map(|(i, (l, f))| Item {
            points: &l.points,
            faces: f,
            name: format!("Color {}", i + 1),
            color: l.color.clone(),
            piece: String::new(),
        })
        .collect();
    f(&items)
}

/// One object as a file for another screen, at its size and the way it was made.
pub fn as_upload(desk: &Desk, id: &str, object: &str) -> Res<String> {
    let p = desk.load(id)?;
    let o = one(&p, object)?;
    let uploads = desk.out.join("_uploads");
    if let Some(u) = o.upload.as_ref().filter(|u| !u.is_empty())
        && o.size == ONE
        && uploads.join(u).is_file()
    {
        return Ok(u.clone());
    }
    let (mut points, mut faces) = (vec![], vec![]);
    for q in &o.parts {
        let (m, n) = (desk.mesh(q)?, points.len() as i64);
        points.extend(m.points().map(|p| [0, 1, 2].map(|k| p[k] * o.size[k])));
        faces.extend(m.f.iter().map(|f| {
            let [a, b, c] = f.map(|i| i64::from(i) + n);
            if o.mirrored() { [c, b, a] } else { [a, b, c] }
        }));
    }
    let item = Item {
        points: &points,
        faces: &faces,
        name: String::new(),
        color: String::new(),
        piece: String::new(),
    };
    fs::create_dir_all(&uploads).map_err(broken)?;
    let base = slugify(&o.name);
    let mut name = format!("{base}.stl");
    let mut n = 1;
    while uploads.join(&name).exists() {
        n += 1;
        name = format!("{base}-{n}.stl");
    }
    fs::write(uploads.join(&name), stl(&[&item])).map_err(broken)?;
    Ok(name)
}

/// `f"{x:.7g}"`
fn seven(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let sci = format!("{x:.6e}");
    let power: i32 = sci.rsplit_once('e').and_then(|(_, p)| p.parse().ok()).unwrap_or(0);
    let s = format!("{x:.*}", (6 - power).max(0) as usize);
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').into()
    } else {
        s
    }
}

fn safe(s: &str) -> String {
    let s = s
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    // a control character has no place in XML at all
    s.chars().filter(|c| !c.is_control()).collect()
}

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/></Types>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;
const MODEL: &str = r#"<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><resources>"#;

/// The plate as Bambu Studio's kind of 3MF, painted triangles and all. Returns its filaments, in order.
fn write_3mf(desk: &Desk, p: &Plate, path: &Path) -> Res<Vec<Value>> {
    if p.objects.is_empty() {
        return no("there is nothing on the plate");
    }
    let (mut used, mut painted) = (BTreeSet::new(), HashMap::new());
    for q in p.objects.iter().flat_map(|o| &o.parts) {
        let Some(paint) = q.paint.as_ref().filter(|k| !k.is_empty()) else {
            used.insert(q.color);
            continue;
        };
        let key = (q.shape.clone(), paint.clone());
        if !painted.contains_key(&key) {
            painted.insert(key.clone(), desk.mesh(q)?.painter(ONE, &desk.paint(q)?)?);
        }
        let areas = painted[&key].areas();
        let there = areas.iter().enumerate().filter(|(_, a)| **a > 0.0);
        used.extend(there.map(|(n, _)| if n == 0 { q.color } else { n }));
    }
    if used.last().is_none_or(|n| *n > p.colors.len()) || used.contains(&0) {
        return no(NOT_HERE);
    }
    let order: Vec<usize> = used.into_iter().collect();
    let number = |c: usize| order.iter().position(|o| *o == c).map_or(0, |i| i + 1);
    let to: Vec<u8> = (0..=p.colors.len()).map(|c| number(c) as u8).collect();
    let texts: HashMap<_, String> = painted
        .into_iter()
        .map(|(k, mut b)| {
            b.swap(&to);
            (k, b.save())
        })
        .collect();

    let how = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut z = ZipWriter::new(File::create(path).map_err(broken)?);
    let start = |z: &mut ZipWriter<File>, name: &str| {
        z.start_file(name, how).map_err(broken)?;
        z.write_all(HEAD.as_bytes()).map_err(broken)
    };
    start(&mut z, "[Content_Types].xml")?;
    z.write_all(TYPES.as_bytes()).map_err(broken)?;
    start(&mut z, "_rels/.rels")?;
    z.write_all(RELS.as_bytes()).map_err(broken)?;
    start(&mut z, "3D/3dmodel.model")?;
    z.write_all(MODEL.as_bytes()).map_err(broken)?;
    let (mut items, mut settings, mut id) = (String::new(), String::new(), 0);
    let or_first = |c: usize| number(c).max(1);
    for o in &p.objects {
        let (mut inside, mut parts) = (String::new(), String::new());
        for q in &o.parts {
            let m = desk.mesh(q)?;
            id += 1;
            let mut out = format!(r#"<object id="{id}" type="model"><mesh><vertices>"#);
            for [x, y, z] in &m.v {
                write!(out, r#"<vertex x="{x:.5}" y="{y:.5}" z="{z:.5}"/>"#).map_err(broken)?;
            }
            out += "</vertices><triangles>";
            let key = (q.shape.clone(), q.paint.clone().unwrap_or_default());
            let paint = texts.get(&key).map_or("", String::as_str);
            let marks = [desk.paint_in(&q.supports)?, desk.paint_in(&q.seam)?];
            let marks = [codes(&marks[0], m.f.len())?, codes(&marks[1], m.f.len())?];
            for (i, ([a, b, c], k)) in m.f.iter().zip(codes(paint, m.f.len())?).enumerate() {
                write!(out, r#"<triangle v1="{a}" v2="{b}" v3="{c}""#).map_err(broken)?;
                if !k.is_empty() {
                    write!(out, r#" paint_color="{k}""#).map_err(broken)?;
                }
                for (name, all) in MARKS.iter().zip(&marks) {
                    if !all[i].is_empty() {
                        write!(out, r#" paint_{name}="{}""#, all[i]).map_err(broken)?;
                    }
                }
                out += "/>";
            }
            out += "</triangles></mesh></object>";
            z.write_all(out.as_bytes()).map_err(broken)?;
            write!(inside, r#"<component objectid="{id}"/>"#).map_err(broken)?;
            let name = if q.name.is_empty() { &o.name } else { &q.name };
            write!(
                parts,
                r#"<part id="{id}" subtype="normal_part"><metadata key="name" value="{}"/><metadata key="extruder" value="{}"/></part>"#,
                safe(name),
                or_first(q.color)
            )
            .map_err(broken)?;
        }
        id += 1;
        let whole = format!(r#"<object id="{id}" type="model"><components>{inside}</components></object>"#);
        z.write_all(whole.as_bytes()).map_err(broken)?;
        let m = desk.matrix(o)?;
        let place: Vec<String> = (0..4).flat_map(|c| m.map(|r| seven(r[c]))).collect();
        write!(
            items,
            r#"<item objectid="{id}" transform="{}" printable="1"/>"#,
            place.join(" ")
        )
        .map_err(broken)?;
        write!(
            settings,
            r#"<object id="{id}"><metadata key="name" value="{}"/><metadata key="extruder" value="{}"/>{parts}</object>"#,
            safe(&o.name),
            or_first(first_color(o))
        )
        .map_err(broken)?;
    }
    let end = format!("</resources><build>{items}</build></model>");
    z.write_all(end.as_bytes()).map_err(broken)?;
    start(&mut z, "Metadata/model_settings.config")?;
    z.write_all(format!("<config>{settings}</config>").as_bytes())
        .map_err(broken)?;
    z.start_file("Metadata/project_settings.config", how).map_err(broken)?;
    let kept: Vec<_> = order.iter().map(|c| &p.colors[c - 1]).collect();
    let hues: Vec<&str> = kept.iter().map(|c| c.color.as_str()).collect();
    z.write_all(json!({"filament_colour": hues}).to_string().as_bytes())
        .map_err(broken)?;
    z.finish().map_err(broken)?;
    let row = |c: &&crate::store::Color| json!({"color": c.color, "material": c.material, "filament": c.filament, "slot": c.slot});
    Ok(kept.iter().map(row).collect())
}

fn first_color(o: &Object) -> usize {
    o.parts.first().map_or(1, |q| q.color)
}

/// The settings a ready-made design asks for, under whatever the person chose.
fn designed_for(desk: &Desk, source: &str, changes: &Value) -> Res<Value> {
    let [made, _, _] = crate::add::locate(desk, source)?;
    let tool = made["design"]["tool"].as_str().unwrap_or_default();
    let tool = studio3d_designs::tool(desk.ctx, tool)?;
    let Some(t) = tool.filter(|t| !t.print_with.is_empty() && desk.ctx.bambu.is_some()) else {
        return Ok(changes.clone());
    };
    let mut all: Obj = changes.as_object().cloned().unwrap_or_default();
    let mut process = t.print_with.clone();
    let own = all.get("process").and_then(Value::as_object).cloned();
    process.extend(own.unwrap_or_default());
    all.insert("process".into(), process.into());
    Ok(all.into())
}

/// The plate as a file, and what is needed to slice it. Never prints.
pub fn to_slice(desk: &Desk, id: &str, changes: &Value) -> Res {
    let _one = hold();
    let p = desk.load(id)?;
    let said = desk.problems(&p)?;
    if !said.is_empty() {
        return no(said.join(" "));
    }
    let path = desk.folder(id)?.join("plate.3mf");
    let filaments = write_3mf(desk, &p, &path)?;
    let into = p
        .job
        .clone()
        .filter(|j| !j.is_empty() && desk.out.join(j).join("plan.json").is_file());
    let mut changes = changes.clone();
    if into.is_none()
        && let Some(from) = p.from.as_ref().filter(|f| !f.is_empty())
    {
        changes = match designed_for(desk, from, &changes) {
            Ok(c) => c,
            Err(_) => changes, // what it was started from is gone
        };
    }
    if !truthy(&changes) {
        changes = Value::Null;
    }
    let mut own = vec![];
    for o in &p.objects {
        let mut here = false;
        for q in o.parts.iter().filter(|q| q.supports.is_some()) {
            let b = desk.mesh(q)?.painter(ONE, &desk.paint_in(&q.supports)?)?;
            here |= b.areas().get(1).is_some_and(|a| *a > 0.0);
        }
        let mut one = json!({"process": o.settings, "supports": here});
        if let Some(how) = &o.layers {
            one["layers"] = how.clone().into();
        }
        own.push(one);
    }
    let plain = |o: &Value| o["supports"] == false && !truthy(&o["process"]) && o["layers"].is_null();
    let own = if own.iter().all(plain) { Value::Null } else { own.into() };
    let mut out = json!({"plate": p, "path": path, "filaments": filaments, "into": into, "changes": changes});
    if !own.is_null() {
        out["objects"] = own;
    }
    Ok(out)
}

/// The print that came of it: its picture and colored model show the paint exactly, and it knows its plate.
pub fn sliced(desk: &Desk, p: &Plate, job: &str) -> Res<()> {
    let d = desk.out.join(job);
    if p.objects
        .iter()
        .flat_map(|o| &o.parts)
        .any(|q| q.paint.as_ref().is_some_and(|k| !k.is_empty()))
    {
        let mut by: Vec<Layer> = vec![];
        for l in colored(desk, p)? {
            match by.iter_mut().find(|b| b.color == l.color) {
                Some(b) => b.points.extend(l.points),
                None => by.push(l),
            }
        }
        let (model, png) = with_items(&by, |items| (glb(items), draw(items, 720, (-62.0, 38.0))));
        fs::write(d.join("print.glb"), model).map_err(broken)?;
        fs::write(d.join("preview.png"), png.map_err(broken)?).map_err(broken)?;
    }
    let from = json!({"plate": p.id, "rev": p.rev}).to_string();
    keep::write(&d.join("from-plate.json"), from, keep::USUAL).map_err(broken)?;
    let _one = hold();
    let mut now = desk.load(&p.id)?;
    now.job = Some(job.into());
    desk.save(now).map(drop)
}
