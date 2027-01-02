//! Any model a plate can take, as objects made of parts. Everything in mm.

use crate::{
    paint::{short, turned_over},
    place::V,
};
use regex::Regex;
use roxmltree::{Document, Node};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
    sync::{Arc, LazyLock},
};
use studio3d_designs::Me;
use studio3d_ready::{
    open::{MOST, MOST_USES},
    plate,
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, or_text},
};
use zip::ZipArchive;

const BIG: u64 = 800_000_000;
const DEEP: usize = 8;

#[derive(Default)]
pub struct Part {
    pub name: String,
    pub v: Vec<V>,
    pub f: Vec<[u32; 3]>,
    /// "#rrggbb", or nothing when the file doesn't say
    pub color: Option<String>,
    pub paint: String,
    /// where supports and the seam go
    pub marks: [String; 2],
    /// one color for each triangle, the way other programs write it
    pub shown: Arc<Vec<Option<String>>>,
}

#[derive(Default)]
pub struct Thing {
    pub name: String,
    pub parts: Vec<Part>,
    /// the colors the numbers in paint stand for
    pub palette: Vec<String>,
    /// print settings of its own, as the file has them
    pub settings: Obj,
    /// which plate of its file it stands on
    pub plate: usize,
}

pub fn read(path: &Path) -> Res<Vec<Thing>> {
    if path.to_string_lossy().to_lowercase().ends_with(".3mf") {
        return read_3mf(path, None);
    }
    let (s, _) = studio3d_job::load(path)?;
    let part = Part {
        v: s.points,
        f: s.faces.iter().map(|f| f.map(|i| i as u32)).collect(),
        ..Part::default()
    };
    Ok(vec![Thing {
        parts: vec![part],
        ..Thing::default()
    }])
}

/// A design made again, so every part keeps the color it was given. None if it can't be.
pub fn of_design(ctx: &Ctx, me: &Me, made: &Value) -> Res<Option<Vec<Thing>>> {
    let d = &made["design"];
    let (Some(tool), Some(params)) = (d["tool"].as_str(), d["params"].as_object()) else {
        return Ok(None);
    };
    let b = match studio3d_designs::build(ctx, me, tool, params) {
        Ok((_, _, studio3d_designs::Made::Model(b))) => b,
        _ => return Ok(None),
    };
    let mut out: Vec<(String, Thing)> = vec![];
    for x in b.parts {
        let (v, f) = x.solid.mesh();
        let part = Part {
            name: x.name,
            v,
            f: f.iter().map(|f| f.map(|i| i as u32)).collect(),
            color: Some(x.color).filter(|c| !c.is_empty()),
            ..Part::default()
        };
        let at = out.iter().position(|(p, _)| *p == x.piece).unwrap_or_else(|| {
            let name = if x.piece == "main" {
                String::new()
            } else {
                x.piece.clone()
            };
            out.push((
                x.piece.clone(),
                Thing {
                    name,
                    ..Thing::default()
                },
            ));
            out.len() - 1
        });
        out[at].1.parts.push(part);
    }
    Ok(Some(out.into_iter().map(|(_, t)| t).collect()))
}

type Move = [[f64; 4]; 3];
const HERE: Move = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

fn bad() -> Fail {
    Fail::Value("that 3MF could not be read".into())
}

fn too_large<T>() -> Res<T> {
    no("that 3MF is too large")
}

/// 3MF writes a move as 12 numbers, column by column.
fn matrix(text: Option<&str>) -> Res<Move> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(HERE);
    };
    let n: Vec<f64> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if n.len() != 12 || n.iter().any(|x: &f64| !x.is_finite()) || text.split_whitespace().count() != 12 {
        return no("bad transform");
    }
    Ok([0, 1, 2].map(|r| [0, 1, 2, 3].map(|c| n[c * 3 + r])))
}

fn then(a: &Move, b: &Move) -> Move {
    a.map(|r| {
        [0, 1, 2, 3].map(|c| {
            let own = if c == 3 { r[3] } else { 0.0 };
            r[0] * b[0][c] + r[1] * b[1][c] + r[2] * b[2][c] + own
        })
    })
}

fn det([a, b, c]: &Move) -> f64 {
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
}

fn is(tag: &str) -> impl Fn(&Node) -> bool + '_ {
    move |n| n.is_element() && n.tag_name().name() == tag
}

/// `posixpath.normpath`, from the top of the file.
fn plain(path: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(out.pop()),
            p => out.push(p),
        }
    }
    out.join("/")
}

fn number(n: &Node, k: &str) -> Res<usize> {
    n.attribute(k).and_then(|x| x.trim().parse().ok()).ok_or_else(bad)
}

/// Colors by the number of their group.
type Groups<'a> = HashMap<&'a str, Vec<String>>;
/// (an object's id, the id of one of its parts)
type Key = (String, Option<String>);

struct Shape {
    v: Vec<V>,
    f: Vec<[u32; 3]>,
    paint: String,
    marks: [String; 2],
    shown: Arc<Vec<Option<String>>>,
}

struct Reader<'a> {
    objects: HashMap<(&'a str, &'a str), Node<'a, 'a>>,
    groups: Groups<'a>,
    palette: Vec<String>,
    filament: HashMap<Key, usize>,
    called: HashMap<Key, String>,
    settings: HashMap<String, Obj>,
    /// not printed themselves: they change how other parts print
    modifiers: HashSet<Key>,
    /// each shape is read once, however often it is used
    shapes: HashMap<(String, String), Arc<Shape>>,
    uses: usize,
    points: usize,
    faces: usize,
}

impl Reader<'_> {
    fn shape(&mut self, file: &str, id: &str, ob: Node, mesh: Node) -> Res<Arc<Shape>> {
        let key = (file.to_string(), id.to_string());
        if let Some(s) = self.shapes.get(&key) {
            return Ok(s.clone());
        }
        let inside = |tag: &str| mesh.children().find(is(tag)).ok_or_else(bad);
        let mut v = vec![];
        for e in inside("vertices")?.children().filter(Node::is_element) {
            let at = ["x", "y", "z"].map(|k| e.attribute(k).and_then(|x| x.trim().parse::<f64>().ok()));
            let [Some(x), Some(y), Some(z)] = at else {
                return Err(bad());
            };
            v.push([x, y, z]);
        }
        let own = ob.attribute("pid");
        let (mut f, mut codes, mut shown) = (vec![], vec![], vec![]);
        let mut marks = [vec![], vec![]];
        for t in inside("triangles")?.children().filter(Node::is_element) {
            f.push([
                number(&t, "v1")? as u32,
                number(&t, "v2")? as u32,
                number(&t, "v3")? as u32,
            ]);
            let paint = |a: &roxmltree::Attribute| matches!(a.name(), "paint_color" | "mmu_segmentation");
            let code = t.attributes().filter(paint).map(|a| a.value()).find(|c| !c.is_empty());
            codes.push(code.unwrap_or_default().to_uppercase());
            for (m, name) in marks.iter_mut().zip(["paint_supports", "paint_seam"]) {
                m.push(t.attribute(name).unwrap_or_default().to_uppercase());
            }
            let group = t.attribute("pid").or(own).and_then(|g| self.groups.get(g));
            shown.push(match group.filter(|_| t.has_attribute("p1")) {
                Some(g) => Some(g.get(number(&t, "p1")?).ok_or_else(bad)?.clone()),
                None => None,
            });
        }
        let wrong = f.iter().flatten().any(|i| *i as usize >= v.len());
        if !f.is_empty() && (wrong || v.iter().flatten().any(|x| !x.is_finite())) {
            return no("bad mesh");
        }
        if shown.iter().all(Option::is_none) {
            shown = vec![];
        }
        let made = Arc::new(Shape {
            v,
            f,
            paint: short(codes),
            marks: marks.map(short),
            shown: Arc::new(shown),
        });
        self.shapes.insert(key, made.clone());
        Ok(made)
    }

    fn color(&self, n: usize) -> Option<String> {
        self.palette.get(n.checked_sub(1)?).cloned().filter(|c| !c.is_empty())
    }

    #[expect(clippy::too_many_arguments, reason = "one step down the tree")]
    fn walk(
        &mut self,
        file: &str,
        id: &str,
        place: &Move,
        top: &str,
        part: Option<&str>,
        deep: usize,
        out: &mut Vec<Part>,
    ) -> Res<()> {
        self.uses += 1;
        if self.uses > MOST_USES {
            return too_large();
        }
        let ob = *self.objects.get(&(file, id)).ok_or_else(bad)?;
        let key = (top.to_string(), part.map(String::from));
        if deep > DEEP || self.modifiers.contains(&key) {
            return Ok(());
        }
        if let Some(mesh) = ob.children().find(is("mesh")) {
            let s = self.shape(file, id, ob, mesh)?;
            let color = match ob.attribute("pid").and_then(|g| self.groups.get(g)) {
                Some(g) => {
                    let at = match ob.attribute("pindex").filter(|x| !x.is_empty()) {
                        Some(_) => number(&ob, "pindex")?,
                        None => 0,
                    };
                    Some(g.get(at).ok_or_else(bad)?.clone())
                }
                None => {
                    let set = |k: &Key| self.filament.get(k).copied().filter(|n| *n > 0);
                    self.color(set(&key).or_else(|| set(&(top.into(), None))).unwrap_or(1))
                }
            };
            if s.f.is_empty() {
                return Ok(());
            }
            self.points += s.v.len();
            self.faces += s.f.len();
            if self.points > MOST || self.faces > MOST {
                return too_large();
            }
            let v: Vec<V> = s.v.iter().map(|p| crate::place::put(place, p)).collect();
            let mut marks = s.marks.clone();
            if det(place) < 0.0 {
                for m in &mut marks {
                    *m = turned_over(&v, &s.f, std::mem::take(m))?.1;
                }
            }
            let (f, paint) = if det(place) < 0.0 {
                turned_over(&v, &s.f, s.paint.clone())?
            } else {
                (s.f.clone(), s.paint.clone())
            };
            out.push(Part {
                name: self.called.get(&key).cloned().unwrap_or_default(),
                v,
                f,
                color,
                paint,
                marks,
                shown: s.shown.clone(),
            });
            return Ok(());
        }
        let parts = ob.children().find(is("components"));
        for c in parts.iter().flat_map(|p| p.children()).filter(Node::is_element) {
            let to = c.attributes().find(|a| a.name() == "path" && a.namespace().is_some());
            let to = to
                .filter(|a| !a.value().is_empty())
                .map_or_else(|| file.to_string(), |a| plain(a.value()));
            let id = c.attribute("objectid").ok_or_else(bad)?;
            let place = then(place, &matrix(c.attribute("transform"))?);
            self.walk(&to, id, &place, top, part.or(Some(id)), deep + 1, out)?;
        }
        Ok(())
    }
}

fn body(z: &mut ZipArchive<File>, name: &str) -> Res<Vec<u8>> {
    let mut out = vec![];
    let f = z.by_name(name).map_err(|_| bad())?;
    f.take(BIG).read_to_end(&mut out).map_err(|_| bad())?;
    Ok(out)
}

fn words(raw: Vec<u8>) -> Res<String> {
    let t = String::from_utf8(raw).map_err(|_| bad())?;
    Ok(t.strip_prefix('\u{feff}').map(String::from).unwrap_or(t))
}

fn seven(c: &str) -> String {
    c.chars().take(7).collect()
}

/// The colors a settings file names. None when it has no such list.
fn colors(z: &mut ZipArchive<File>, names: &[String], file: &str, key: &str) -> Option<Vec<String>> {
    names.iter().any(|n| n == file).then_some(())?;
    let d: Value = serde_json::from_slice(&body(z, file).ok()?).ok()?;
    let all: Option<Vec<String>> = d.get(key)?.as_array()?.iter().map(|c| c.as_str().map(seven)).collect();
    all.filter(|a| !a.is_empty())
}

pub fn read_3mf(path: &Path, palette: Option<Vec<String>>) -> Res<Vec<Thing>> {
    let gone = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => Fail::NoFile("that model is gone".into()),
        _ => Fail::Broken(e.to_string()),
    };
    let mut z = ZipArchive::new(File::open(path).map_err(gone)?).map_err(|_| bad())?;
    let mut size = 0u64;
    let mut names = vec![];
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(|_| bad())?;
        size = size.saturating_add(f.size());
        names.push(f.name().map_err(|_| bad())?.to_string());
    }
    if size > BIG {
        return too_large();
    }
    let palette = palette.unwrap_or_else(|| {
        // files this app writes name their colors in a file of their own
        colors(&mut z, &names, "Metadata/bambuly.config", "colors")
            .or_else(|| colors(&mut z, &names, "Metadata/project_settings.config", "filament_colour"))
            .unwrap_or_default()
    });
    let settings = "Metadata/model_settings.config";
    let settings = match names.iter().any(|n| n == settings) {
        true => words(body(&mut z, settings)?)?,
        false => "<config/>".into(),
    };
    let model = |n: &&String| n.to_lowercase().ends_with(".model");
    let main = names.iter().find(|n| n.to_lowercase() == "3d/3dmodel.model");
    let main = main.or_else(|| names.iter().find(model)).ok_or_else(bad)?;
    let mut texts = vec![];
    for n in names.iter().filter(model) {
        texts.push((n.as_str(), words(body(&mut z, n)?)?));
    }
    drop(z);

    let settings = Document::parse(&settings).map_err(|_| bad())?;
    // a damaged one only matters when something in it is used
    let docs: Vec<(&str, Document)> = texts
        .iter()
        .filter_map(|(n, t)| Some((*n, Document::parse(t).ok()?)))
        .collect();
    let top = docs.iter().find(|(n, _)| n == main).ok_or_else(bad)?.1.root_element();
    let mut r = Reader {
        objects: HashMap::new(),
        groups: HashMap::new(),
        palette,
        filament: HashMap::new(),
        called: HashMap::new(),
        settings: HashMap::new(),
        modifiers: HashSet::new(),
        shapes: HashMap::new(),
        uses: 0,
        points: 0,
        faces: 0,
    };
    for ob in settings.descendants().filter(|n| n.has_tag_name("object")) {
        let id = ob.attribute("id").unwrap_or_default().to_string();
        for el in ob.descendants().filter(|n| *n == ob || n.has_tag_name("part")) {
            let part = (el != ob).then(|| el.attribute("id").unwrap_or_default().to_string());
            let key = (id.clone(), part);
            if el.attribute("subtype").is_some_and(|s| s != "normal_part") {
                r.modifiers.insert(key.clone());
            }
            for m in el.children().filter(|n| n.has_tag_name("metadata")) {
                let value = m.attribute("value").unwrap_or_default();
                match m.attribute("key") {
                    Some("extruder") => {
                        let n = if value.is_empty() {
                            0
                        } else {
                            value.trim().parse().map_err(|_| bad())?
                        };
                        r.filament.insert(key.clone(), n);
                    }
                    Some("name") if el != ob && [plate::FINS, plate::BRIM].contains(&value) => {
                        // made for that one print; the next makes its own
                        r.modifiers.insert(key.clone());
                        if value == plate::BRIM {
                            let own = r.settings.entry(id.clone()).or_default();
                            own.insert("brim_type".into(), "outer_only".into());
                        }
                    }
                    Some("name") => drop(r.called.insert(key.clone(), value.into())),
                    Some(k) if el == ob => {
                        let own = r.settings.entry(id.clone()).or_default();
                        own.insert(k.into(), value.into());
                    }
                    _ => {}
                }
            }
        }
    }
    for g in top.descendants() {
        if is("colorgroup")(&g) || is("basematerials")(&g) {
            let color = |c: Node| {
                let named = |k: &str| c.attribute(k).filter(|c| !c.is_empty());
                seven(named("color").or_else(|| named("displaycolor")).unwrap_or("#cccccc"))
            };
            let all = g.children().filter(Node::is_element).map(color).collect();
            r.groups.insert(g.attribute("id").unwrap_or_default(), all);
        }
    }
    for (n, d) in &docs {
        for o in d.descendants().filter(is("object")) {
            r.objects.insert((*n, o.attribute("id").unwrap_or_default()), o);
        }
    }

    let mut on: HashMap<String, usize> = HashMap::new();
    for (n, plate) in settings.descendants().filter(|n| n.has_tag_name("plate")).enumerate() {
        let held = plate
            .children()
            .filter(|c| c.has_tag_name("model_instance"))
            .flat_map(|c| c.children());
        for m in held.filter(|m| m.attribute("key") == Some("object_id")) {
            on.entry(m.attribute("value").unwrap_or_default().into()).or_insert(n);
        }
    }
    let mut out = vec![];
    for it in top.descendants().filter(is("item")) {
        if it.attribute("printable") == Some("0") {
            continue;
        }
        let id = it.attribute("objectid").ok_or_else(bad)?;
        let mut parts = vec![];
        let place = matrix(it.attribute("transform"))?;
        r.walk(main, id, &place, id, None, 0, &mut parts)?;
        if parts.is_empty() {
            continue;
        }
        let called = r.called.get(&(id.to_string(), None)).filter(|n| !n.is_empty()).cloned();
        let own = || r.objects.get(&(main.as_str(), id)).and_then(|o| o.attribute("name"));
        out.push(Thing {
            name: called.unwrap_or_else(|| own().unwrap_or_default().into()),
            parts,
            palette: r.palette.clone(),
            settings: r.settings.get(id).cloned().unwrap_or_default(),
            plate: on.get(id).copied().unwrap_or(0),
        });
    }
    if out.is_empty() {
        return no("there are no models in that 3MF");
    }
    let unit = match top.attribute("unit") {
        Some("micron") => 0.001,
        Some("centimeter") => 10.0,
        Some("inch") => 25.4,
        Some("foot") => 304.8,
        Some("meter") => 1000.0,
        _ => return Ok(out),
    };
    for p in out.iter_mut().flat_map(|o| &mut o.parts) {
        p.v.iter_mut().flatten().for_each(|x| *x *= unit);
    }
    Ok(out)
}

/// The colors of a print, which it keeps beside its file and not in it.
pub fn job_colors(plan: &Obj) -> Option<Vec<String>> {
    let all = plan.get("asked")?.get("filaments")?.as_array()?;
    all.iter().map(|f| f.get("color").map(or_text)).collect()
}

/// A name for people, from the name of a file or whatever was typed.
pub fn tidy_name(name: &str) -> String {
    static KIND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\.(stl|3mf|obj|ply|glb|step|stp)$").expect("a pattern"));
    let last = name.rsplit('/').next().unwrap_or_default();
    let last = KIND.replace(last, "").replace('_', " ");
    let mut out = last.split_whitespace().collect::<Vec<_>>().join(" ");
    if !out.contains(' ') {
        // a file name: words with dashes
        out = out.replace('-', " ").trim().into();
    }
    out.chars().take(60).collect()
}
