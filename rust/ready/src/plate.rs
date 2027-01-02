//! Models in more than one color. The file is Bambu Studio's own kind of 3MF: a filament number on each part, and paint on
//! single triangles. Here it is read, set on the plate and written again without anything that isn't shape or color.

use crate::{
    colors::clean,
    open::{MOST as MOST_CORNERS, MOST_USES},
};
use roxmltree::{Document, Node};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashMap},
    fs::File,
    io::{Read, Write},
    ops::Range,
    path::Path,
};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, or_text},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const PRODUCTION: &str = "http://schemas.microsoft.com/3dmanufacturing/production/2015/06";
const MODEL: &str = "3D/3dmodel.model";
const PARTS: &str = "Metadata/model_settings.config";
const MAIN: &str = "Metadata/project_settings.config";
/// the colors, for files we write; Bambu Studio leaves it alone
const OURS: &str = "Metadata/bambuly.config";
/// an AMS 3H holds nine spools
const MOST: i64 = 9;
const BIGGEST: u64 = 400_000_000;
/// how often one triangle may be cut into smaller ones, and how deep parts may hold parts
const CUTS: usize = 500;
const DEPTH: usize = 8;

/// Rows of a 3 by 4 matrix; the last row is always 0 0 0 1.
type Place = [[f64; 4]; 3];
const HERE: Place = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

const TOO_BIG: &str = "that 3MF is too big";

fn damaged<T>() -> Res<T> {
    no("that 3MF is damaged")
}

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

fn xml(text: &str) -> Res<Document<'_>> {
    if text.contains("<!DOCTYPE") || text.contains("<!ENTITY") {
        return no("that 3MF is not from a slicer");
    }
    Document::parse(text).map_err(|_| Fail::Value("that 3MF is damaged".into()))
}

/// How much of a triangle has which filament, 0 being the part's own, in the order they come. Written from the last digit to
/// the first.
fn paint(code: &str) -> Res<Vec<(i64, f64)>> {
    fn walk(
        d: &mut impl Iterator<Item = Option<u32>>,
        share: f64,
        deep: usize,
        out: &mut Vec<(i64, f64)>,
    ) -> Option<()> {
        let n = d.next()??;
        let cuts = n & 3;
        if cuts > 0 {
            // into 2, 3 or 4 smaller ones
            let share = share / f64::from(cuts + 1);
            return (0..=cuts).try_for_each(|_| {
                if deep < CUTS {
                    walk(d, share, deep + 1, out)
                } else {
                    None
                }
            });
        }
        let mut state = i64::from(n >> 2);
        if state == 3 {
            let mut more = d.next()??;
            while more == 15 {
                state += 15;
                more = d.next()??;
            }
            state += i64::from(more);
        }
        match out.iter_mut().find(|(s, _)| *s == state) {
            Some((_, all)) => *all += share,
            None => out.push((state, share)),
        }
        Some(())
    }
    let mut out = vec![];
    match walk(&mut code.chars().rev().map(|c| c.to_digit(16)), 1.0, 0, &mut out) {
        Some(()) => Ok(out),
        None => no("the paint in that 3MF can't be read"),
    }
}

fn matrix(text: Option<&str>) -> Res<Place> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(HERE);
    };
    let all: Result<Vec<f64>, _> = text.split_whitespace().map(str::parse).collect();
    match all.ok().and_then(|a| <[f64; 12]>::try_from(a).ok()) {
        Some(a) => Ok([0, 1, 2].map(|r| [0, 1, 2, 3].map(|c| a[c * 3 + r]))),
        None => damaged(),
    }
}

/// First `b`, then `a`.
fn both(a: &Place, b: &Place) -> Place {
    a.map(|r| {
        [0, 1, 2, 3].map(|c| {
            let own = if c == 3 { r[3] } else { 0.0 };
            r[0] * b[0][c] + r[1] * b[1][c] + r[2] * b[2][c] + own
        })
    })
}

/// The way back of a place.
fn back(m: &Place) -> Option<Place> {
    let [a, b, c] = m;
    let cross = |u: &[f64; 4], v: &[f64; 4]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let (x, y, z) = (cross(b, c), cross(c, a), cross(a, b));
    let all = a[0] * x[0] + a[1] * x[1] + a[2] * x[2];
    (all.abs() > 1e-12).then(|| {
        [0, 1, 2].map(|i| {
            let r = [x[i] / all, y[i] / all, z[i] / all];
            [r[0], r[1], r[2], -(r[0] * a[3] + r[1] * b[3] + r[2] * c[3])]
        })
    })
}

/// Where another component can be put in.
fn components(o: &Node) -> Option<usize> {
    let all = o.children().find(core("components"))?;
    let end = all.range().end - "</components>".len();
    all.document().input_text()[end..]
        .starts_with("</components>")
        .then_some(end)
}

fn most(d: &Document) -> u64 {
    d.descendants()
        .filter(core("object"))
        .filter_map(|o| o.attribute("id")?.parse().ok())
        .max()
        .unwrap_or(0)
}

fn mirrors(m: &Place) -> bool {
    let [a, b, c] = m;
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]) < 0.0
}

fn meta<'a>(o: Node<'a, '_>, key: &str) -> Option<&'a str> {
    let it = o
        .children()
        .find(|m| m.has_tag_name("metadata") && m.attribute("key") == Some(key));
    it.and_then(|m| m.attribute("value"))
}

fn filament(text: Option<&str>, other: i64) -> i64 {
    let digits = |t: &&str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    text.filter(digits)
        .and_then(|t| t.parse().ok())
        .filter(|n| *n > 0)
        .unwrap_or(other)
}

/// One solid, where it stands on the plate.
pub struct Part {
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[i64; 3]>,
    /// the filament of each face
    pub which: Vec<i64>,
}

/// Something on the plate, and where its tag stands in the file.
struct Item {
    id: String,
    place: Place,
    /// the text of its transform, or where one can be put
    at: Range<usize>,
    has: bool,
}

pub struct Plate {
    /// the shape files as they came, in their order
    files: Vec<(String, String)>,
    pub colors: Vec<String>,
    pub plates: usize,
    pub parts: Vec<Part>,
    /// which parts each thing on the plate has
    pub groups: Vec<Range<usize>>,
    /// the filaments that are somewhere on it
    pub used: BTreeSet<i64>,
    /// a thing's name and filament, then those of its parts
    own: HashMap<String, Thing>,
    items: Vec<Item>,
    /// what stands on the plate in the file but is not printed
    gone: Vec<Range<usize>>,
    /// print settings for each thing on the plate, by their place in it; none are taken from a file
    pub settings: Vec<Obj>,
    /// layer heights that follow the shape, for each thing on the plate that has them
    pub heights: Vec<crate::layers::Heights>,
    /// fins that stand under the things on the plate
    pub fins: Vec<Fin>,
}

/// A shape that prints with a thing on the plate, in that thing's filament.
pub struct Fin {
    pub under: usize,
    /// where it stands on the plate
    pub solid: crate::solid::Solid,
    /// the edge that holds it to the plate, and no fin
    pub brim: bool,
    id: u64,
}

struct Thing {
    name: Option<String>,
    filament: i64,
    parts: Vec<(String, i64)>,
}

struct Reader<'a> {
    shapes: HashMap<(&'a str, &'a str), Node<'a, 'a>>,
    own: &'a HashMap<String, Thing>,
    parts: Vec<Part>,
    used: BTreeSet<i64>,
    /// how many shapes were looked at, and the corners and triangles so far: a small file can use one shape a million times over
    seen: [usize; 3],
}

fn core(tag: &str) -> impl Fn(&Node) -> bool + '_ {
    move |n| n.is_element() && n.tag_name().name() == tag && n.tag_name().namespace() == Some(CORE)
}

impl<'a> Reader<'a> {
    fn add(&mut self, file: &str, id: &str, place: &Place, top: &str, part: Option<&str>, deep: usize) -> Res<()> {
        let file = file.trim_start_matches('/');
        let Some(o) = self.shapes.get(&(file, id)).copied().filter(|_| deep <= DEPTH) else {
            return damaged();
        };
        self.seen[0] += 1;
        if self.seen[0] > MOST_USES {
            return no(TOO_BIG);
        }
        for c in o.descendants().filter(core("component")) {
            let Some(id) = c.attribute("objectid") else {
                return damaged();
            };
            let to = both(place, &matrix(c.attribute("transform"))?);
            let from = c
                .attribute((PRODUCTION, "path"))
                .filter(|p| !p.is_empty())
                .unwrap_or(file);
            self.add(from, id, &to, top, part.or(Some(id)), deep + 1)?;
        }
        let Some(mesh) = o.children().find(core("mesh")) else {
            return Ok(());
        };
        let thing = self.own.get(top);
        let own = thing.and_then(|t| t.parts.iter().find(|(p, _)| Some(p.as_str()) == part).map(|(_, n)| *n));
        let own = own.or(thing.map(|t| t.filament)).unwrap_or(1);
        let mut made = Part {
            points: vec![],
            faces: vec![],
            which: vec![],
        };
        for n in mesh.descendants() {
            if core("vertex")(&n) {
                let v = ["x", "y", "z"].map(|k| n.attribute(k).and_then(|v| v.trim().parse::<f64>().ok()));
                let [Some(x), Some(y), Some(z)] = v else {
                    return damaged();
                };
                made.points.push(place.map(|r| r[0] * x + r[1] * y + r[2] * z + r[3]));
            } else if core("triangle")(&n) {
                let f = ["v1", "v2", "v3"].map(|k| n.attribute(k).and_then(|v| v.trim().parse::<i64>().ok()));
                let [Some(a), Some(b), Some(c)] = f else {
                    return damaged();
                };
                made.faces.push(if mirrors(place) { [c, b, a] } else { [a, b, c] });
                let shares = match n.attribute("paint_color").filter(|c| !c.is_empty()) {
                    Some(code) => paint(code)?,
                    None => vec![(0, 1.0)],
                };
                let real = |s: i64| if s == 0 { own } else { s };
                self.used.extend(shares.iter().map(|(s, _)| real(*s)));
                let mut most = shares[0];
                for s in &shares[1..] {
                    if s.1 > most.1 {
                        most = *s;
                    }
                }
                made.which.push(real(most.0));
            }
        }
        let many = made.points.len() as i64;
        if made.faces.iter().flatten().any(|i| !(0..many).contains(i)) {
            return damaged();
        }
        self.seen[1] += made.points.len();
        self.seen[2] += made.faces.len();
        if self.seen[1..].iter().any(|n| *n > MOST_CORNERS) {
            return no(TOO_BIG);
        }
        self.parts.push(made);
        Ok(())
    }
}

fn read_in(z: &mut ZipArchive<File>, name: &str) -> Res<Option<Vec<u8>>> {
    let mut out = vec![];
    match z.by_name(name) {
        Ok(f) => f.take(BIGGEST).read_to_end(&mut out).or_else(|_| damaged())?,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return damaged(),
    };
    Ok(Some(out))
}

fn text(raw: Vec<u8>) -> Res<String> {
    let text = String::from_utf8(raw).or_else(|_| damaged())?;
    Ok(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

/// The colors a file names; none when it doesn't.
fn colors(z: &mut ZipArchive<File>) -> Res<Vec<String>> {
    for (name, key) in [(OURS, "colors"), (MAIN, "filament_colour")] {
        let Some(raw) = read_in(z, name)? else { continue };
        let d: Value = serde_json::from_slice(&raw).unwrap_or_default();
        let all = d[key]
            .as_array()
            .map(|all| all.iter().map(clean).collect::<Res<Vec<_>>>());
        if let Some(Ok(all)) = all {
            return Ok(all);
        }
    }
    Ok(vec![])
}

fn open(path: &Path) -> Res<ZipArchive<File>> {
    ZipArchive::new(File::open(path).map_err(broken)?).or_else(|_| no("that is not a 3MF model"))
}

impl Plate {
    pub fn read(path: &Path) -> Res<Self> {
        let mut z = open(path)?;
        let names: Vec<String> = z.file_names().flatten().map(String::from).collect();
        let mut size = 0u64;
        for i in 0..z.len() {
            size = size.saturating_add(z.by_index_raw(i).or_else(|_| damaged())?.size());
        }
        if size > BIGGEST {
            return no(TOO_BIG);
        }
        if !names.iter().any(|n| n == MODEL) {
            return no("that is not a 3MF model");
        }
        let mut files = vec![];
        for n in names.iter().filter(|n| n.starts_with("3D/")) {
            // pictures and the like are never written again
            if n.ends_with(".model") || n.ends_with(".rels") {
                files.push((n.clone(), text(read_in(&mut z, n)?.unwrap_or_default())?));
            }
        }
        let settings = read_in(&mut z, PARTS)?.map_or_else(|| Ok("<config/>".into()), text)?;
        let colors = colors(&mut z)?;
        drop(z);

        let settings = xml(&settings)?;
        let own = things(settings.root_element())?;
        let plates = settings
            .root_element()
            .children()
            .filter(|n| n.has_tag_name("plate"))
            .count();

        let mut docs = vec![];
        for (n, t) in files.iter().filter(|(n, _)| n.ends_with(".model")) {
            docs.push((n.as_str(), xml(t)?));
        }
        let mut shapes = HashMap::new();
        for (n, d) in &docs {
            for o in d.descendants().filter(core("object")) {
                shapes.insert((*n, o.attribute("id").unwrap_or("")), o);
            }
        }
        let main = docs.iter().find(|(n, _)| *n == MODEL).map(|(_, d)| d);
        let Some(main) = main else { return damaged() };
        let mut r = Reader {
            shapes,
            own: &own,
            parts: vec![],
            used: BTreeSet::new(),
            seen: [0; 3],
        };
        let (mut items, mut groups) = (vec![], vec![]);
        let printed = |i: &Node| core("item")(i) && i.attribute("printable") != Some("0");
        for i in main.descendants().filter(printed) {
            let Some(id) = i.attribute("objectid") else {
                return damaged();
            };
            let place = matrix(i.attribute("transform"))?;
            let start = r.parts.len();
            r.add(
                i.attribute((PRODUCTION, "path")).unwrap_or(MODEL),
                id,
                &place,
                id,
                None,
                0,
            )?;
            groups.push(start..r.parts.len());
            let was = i
                .attributes()
                .find(|a| a.name() == "transform" && a.namespace().is_none());
            let end = after_name(main.input_text(), i.range().start);
            items.push(Item {
                id: id.into(),
                place,
                has: was.is_some(),
                at: was.map_or(end..end, |a| a.range()),
            });
        }
        if r.parts.is_empty() {
            return no("no printable shape was found in that file");
        }
        let build = main.root_element().children().find(core("build"));
        let gone = build
            .into_iter()
            .flat_map(|b| b.children())
            .filter(|n| n.is_element() && !printed(n));
        let gone = gone.map(|n| n.range()).collect();
        let (parts, used) = (r.parts, r.used);
        drop(docs);
        Ok(Self {
            files,
            colors,
            plates,
            parts,
            groups,
            used,
            own,
            items,
            gone,
            settings: vec![],
            heights: vec![],
            fins: vec![],
        })
    }

    /// Lets a shape print as one with a thing on the plate. Not for a file that is built another way than Bambu Studio's own.
    pub fn stand(&mut self, under: usize, solid: crate::solid::Solid, brim: bool) -> bool {
        let Some((_, text)) = self.files.iter().find(|(n, _)| n == MODEL) else {
            return false;
        };
        let item = &self.items[under];
        let Ok(doc) = xml(text) else { return false };
        let objects: Vec<Node> = doc.descendants().filter(core("object")).collect();
        let plain = |o: &&Node| {
            o.attribute("id") == Some(&item.id) && text[o.range()].starts_with("<object") && components(o).is_some()
        };
        let alone = self.items.iter().filter(|i| i.id == item.id).count() == 1;
        if !alone || !objects.iter().any(|o| plain(&o)) || back(&item.place).is_none() {
            return false;
        }
        let last = self
            .files
            .iter()
            .filter_map(|(_, t)| xml(t).ok().map(|d| most(&d)))
            .max()
            .unwrap_or(0);
        let id = self.fins.last().map_or(last, |f| f.id) + 1;
        self.fins.push(Fin { under, solid, brim, id });
        true
    }

    /// The fins as shapes of the file, each part of its thing.
    fn standing(&self, text: &str) -> Res<Vec<(Range<usize>, String)>> {
        let doc = xml(text)?;
        let mut edits = vec![];
        for f in &self.fins {
            let item = &self.items[f.under];
            let object = doc
                .descendants()
                .filter(core("object"))
                .find(|o| o.attribute("id") == Some(&item.id));
            let (Some(o), Some(m)) = (object, back(&item.place)) else {
                return damaged();
            };
            let mut shape = format!(r#"<object id="{}" type="model"><mesh><vertices>"#, f.id);
            for p in &f.solid.points {
                let [x, y, z] = m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3]);
                shape += &format!(r#"<vertex x="{x:.5}" y="{y:.5}" z="{z:.5}"/>"#);
            }
            shape += "</vertices><triangles>";
            for [a, b, c] in &f.solid.faces {
                let (b, c) = if mirrors(&item.place) { (c, b) } else { (b, c) };
                shape += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
            }
            shape += "</triangles></mesh></object>";
            // a shape stands in the file before what it is part of
            edits.push((o.range().start..o.range().start, shape));
            let Some(end) = components(&o) else { return damaged() };
            edits.push((end..end, format!(r#"<component objectid="{}"/>"#, f.id)));
        }
        Ok(edits)
    }

    /// Only shapes, places and colors, moved on the plate. With `one`, all in the first filament, to compare.
    pub fn write(&self, path: &Path, by: [f64; 3], one: bool) -> Res<()> {
        let mut to = HERE;
        (to[0][3], to[1][3], to[2][3]) = (by[0], by[1], by[2]);
        let mut z = ZipWriter::new(File::create(path).map_err(broken)?);
        let how = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(false);
        let mut put = |name: &str, text: &str| -> Res<()> {
            z.start_file(name, how).map_err(broken)?;
            z.write_all(text.as_bytes()).map_err(broken)
        };
        put("[Content_Types].xml", TYPES)?;
        put("_rels/.rels", RELS)?;
        for (name, text) in &self.files {
            let mut edits: Vec<(Range<usize>, String)> = vec![];
            if name == MODEL {
                for i in &self.items {
                    let m = both(&to, &i.place);
                    let all: Vec<String> = (0..4).flat_map(|c| m.map(|r| format!("{:.6}", r[c]))).collect();
                    let gap = if i.has { "" } else { " " };
                    edits.push((i.at.clone(), format!("{gap}transform=\"{}\"", all.join(" "))));
                }
                edits.extend(self.gone.iter().map(|g| (g.clone(), String::new())));
                edits.extend(self.standing(text)?);
            }
            if one && name.ends_with(".model") {
                let doc = xml(text)?;
                for t in doc.descendants().filter(core("triangle")) {
                    let paint = t
                        .attributes()
                        .find(|a| a.name() == "paint_color" && a.namespace().is_none());
                    edits.extend(paint.map(|a| (a.range(), String::new())));
                }
            }
            put(name, &changed(text, edits))?;
        }
        put(PARTS, &self.config(one))?;
        if let Some(heights) = crate::layers::file(self) {
            put("Metadata/layer_heights_profile.txt", &heights)?;
        }
        z.finish().map(drop).map_err(broken)
    }

    fn config(&self, one: bool) -> String {
        let pick = |n: i64| if one { 1 } else { n };
        let mut out = format!("{HEAD}<config>");
        let mut done = BTreeSet::new();
        for (at, id) in self.items.iter().map(|i| &i.id).enumerate() {
            if !done.insert(id) {
                continue;
            }
            let t = self.own.get(id);
            let name = t
                .and_then(|t| t.name.as_deref())
                .filter(|n| !n.is_empty())
                .unwrap_or("Part");
            let own = pick(t.map_or(1, |t| t.filament));
            out += &format!(
                r#"<object id="{}"><metadata key="name" value="{}"/><metadata key="extruder" value="{own}"/>"#,
                safe(id),
                safe(name)
            );
            for (k, v) in self.settings.get(at).into_iter().flatten() {
                out += &format!(r#"<metadata key="{}" value="{}"/>"#, safe(k), safe(&or_text(v)));
            }
            for (p, n) in t.into_iter().flat_map(|t| &t.parts) {
                let (p, n) = (safe(p), pick(*n));
                out +=
                    &format!(r#"<part id="{p}" subtype="normal_part"><metadata key="extruder" value="{n}"/></part>"#);
            }
            for f in self.fins.iter().filter(|f| f.under == at) {
                // one line around the brim: with more, its points would be lost
                let (name, how) = if f.brim {
                    (
                        BRIM,
                        r#"<metadata key="wall_loops" value="1"/><metadata key="sparse_infill_density" value="100%"/>"#,
                    )
                } else {
                    (FINS, "")
                };
                out += &format!(
                    r#"<part id="{}" subtype="normal_part"><metadata key="name" value="{name}"/><metadata key="extruder" value="{own}"/>{how}</part>"#,
                    f.id
                );
            }
            out += "</object>";
        }
        out + "</config>"
    }
}

/// What our own parts are called in the file, so they are known when it is opened again.
pub const FINS: &str = "Snap-off fins";
pub const BRIM: &str = "Peel-off brim";

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/><Default Extension="config" ContentType="application/octet-stream"/></Types>"#;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#;

fn safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\n' | '\r' | '\t' => out += &format!("&#{};", u32::from(c)),
            _ => out.push(c),
        }
    }
    out
}

/// The end of a tag's name, where an attribute can be put.
fn after_name(text: &str, tag: usize) -> usize {
    let name = text[tag..].find(|c: char| c.is_whitespace() || c == '/' || c == '>');
    tag + name.unwrap_or(0)
}

fn changed(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(at, _)| at.start);
    let (mut out, mut done) = (String::with_capacity(text.len()), 0);
    for (at, new) in edits.iter().filter(|(at, _)| at.end <= text.len()) {
        if at.start < done {
            continue; // inside something that was taken out
        }
        out += &text[done..at.start];
        out += new;
        done = at.end;
    }
    out + &text[done..]
}

fn things(settings: Node) -> Res<HashMap<String, Thing>> {
    let mut own = HashMap::new();
    for o in settings.children().filter(|n| n.has_tag_name("object")) {
        let filament_ = filament(meta(o, "extruder"), 1);
        let mut parts = vec![];
        for p in o.children().filter(|n| n.has_tag_name("part")) {
            if p.attribute("subtype").unwrap_or("normal_part") != "normal_part" {
                return no("that 3MF has cut-outs or special areas, which only Bambu Studio can print");
            }
            let (id, n) = (
                p.attribute("id").unwrap_or(""),
                filament(meta(p, "extruder"), filament_),
            );
            match parts.iter_mut().find(|(known, _): &&mut (String, i64)| known == id) {
                Some((_, old)) => *old = n,
                None => parts.push((id.to_string(), n)),
            }
        }
        let name = meta(o, "name").map(String::from);
        own.insert(
            o.attribute("id").unwrap_or("").to_string(),
            Thing {
                name,
                filament: filament_,
                parts,
            },
        );
    }
    Ok(own)
}

/// The colors in this file, if it can be printed in them from here. Otherwise None, and it prints in one color as before.
pub fn several(path: &str) -> Option<Vec<String>> {
    if !path.to_lowercase().ends_with(".3mf") {
        return None;
    }
    let path = Path::new(path);
    if colors(&mut open(path).ok()?).ok()?.len() < 2 {
        return None;
    }
    let p = Plate::read(path).ok()?;
    let most = MOST.min(p.colors.len() as i64);
    (p.used.len() > 1 && *p.used.last()? <= most && p.plates < 2).then_some(p.colors)
}
