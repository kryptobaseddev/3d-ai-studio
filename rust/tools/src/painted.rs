//! Reading a 3MF someone painted in Bambu Studio, Orca or Prusa, and the skins its colors make.

use crate::{Said, kit::M, space::V};
use roxmltree::{Document, Node};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
};
use zip::ZipArchive;

const BIGGEST: u64 = 800_000_000;
const PALETTE: [&str; 8] = [
    "#cccccc", "#e63946", "#457b9d", "#f4a261", "#2a9d8f", "#6a4c93", "#ffd166", "#111111",
];

pub struct Painted {
    pub points: Vec<V>,
    pub faces: Vec<[i64; 3]>,
    /// of each face
    pub colors: Vec<String>,
}

fn bad() -> String {
    "that 3MF could not be read".into()
}

/// How much of a triangle each filament covers. The code is read from its end, four bits at a time.
fn shares(code: &str) -> Option<Vec<(usize, f64)>> {
    fn walk(next: &mut impl Iterator<Item = u32>, share: f64, out: &mut Vec<(usize, f64)>) {
        let mut put = |state: usize| match out.iter_mut().find(|s| s.0 == state) {
            Some(s) => s.1 += share,
            None => out.push((state, share)),
        };
        let Some(q) = next.next() else { return put(0) };
        match (q & 3, q >> 2) {
            (0, 3) => put(3 + next.next().unwrap_or(0) as usize),
            (0, state) => put(state as usize),
            (cuts, _) => (0..=cuts).for_each(|_| walk(next, share / f64::from(cuts + 1), out)),
        }
    }
    let bits: Option<Vec<u32>> = code.chars().rev().map(|c| c.to_digit(16)).collect();
    let mut out = vec![];
    walk(&mut bits?.into_iter(), 1.0, &mut out);
    Some(out)
}

fn text(z: &mut ZipArchive<File>, name: &str) -> Said<String> {
    let mut raw = vec![];
    let f = z.by_name(name).map_err(|_| bad())?;
    f.take(BIGGEST).read_to_end(&mut raw).map_err(|_| bad())?;
    let text = String::from_utf8(raw).map_err(|_| bad())?;
    Ok(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

fn short(color: &str) -> String {
    color.chars().take(7).collect::<String>().to_lowercase()
}

/// Every body in the file that has triangles.
pub fn read(path: &str) -> Said<Vec<Painted>> {
    let mut z = ZipArchive::new(File::open(path).map_err(|_| bad())?).map_err(|_| bad())?;
    let mut size = 0_u64;
    for i in 0..z.len() {
        size = size.saturating_add(z.by_index_raw(i).map_err(|_| bad())?.size());
    }
    if size > BIGGEST {
        return Err("that 3MF is too large".into());
    }
    let names: Vec<String> = z.file_names().flatten().map(String::from).collect();
    let has = |name: &str| names.iter().any(|n| n == name);
    let mut palette = PALETTE.map(String::from).to_vec();
    palette.resize(32, "#888888".into());
    let project = "Metadata/project_settings.config";
    if has(project) {
        let set: Value = serde_json::from_str(&text(&mut z, project)?).unwrap_or_default();
        let colors = set["filament_colour"].as_array();
        for (to, c) in palette.iter_mut().zip(colors.into_iter().flatten().take(16)) {
            let c = short(c.as_str().unwrap_or_default());
            if c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit()) {
                *to = c;
            }
        }
    }
    let mut filament = HashMap::new();
    let model = "Metadata/model_settings.config";
    if has(model) {
        let raw = text(&mut z, model)?;
        let d = Document::parse(&raw).map_err(|_| bad())?;
        for el in d
            .descendants()
            .filter(|n| n.has_tag_name("object") || n.has_tag_name("part"))
        {
            for md in el.children().filter(|n| n.has_tag_name("metadata")) {
                if let (Some("extruder"), Some(id)) = (md.attribute("key"), el.attribute("id")) {
                    let which: usize = md.attribute("value").unwrap_or("1").trim().parse().map_err(|_| bad())?;
                    filament.insert(id.to_string(), which);
                }
            }
        }
    }
    let mut out = vec![];
    for name in names.iter().filter(|n| n.to_lowercase().ends_with(".model")) {
        let raw = text(&mut z, name)?;
        let d = Document::parse(&raw).map_err(|_| bad())?;
        let tag = |n: &Node, name: &str| n.is_element() && n.tag_name().name() == name;
        let mut groups: HashMap<&str, Vec<String>> = HashMap::new();
        for g in d
            .descendants()
            .filter(|n| tag(n, "colorgroup") || tag(n, "basematerials"))
        {
            let one = |c: Node| {
                short(
                    c.attribute("color")
                        .or(c.attribute("displaycolor"))
                        .unwrap_or("#cccccc"),
                )
            };
            let all = g.children().filter(Node::is_element).map(one).collect();
            groups.insert(g.attribute("id").unwrap_or_default(), all);
        }
        let pick = |group: Option<&str>, i: &str| -> Option<Said<String>> {
            let group = groups.get(group?)?;
            Some(
                i.parse::<usize>()
                    .ok()
                    .and_then(|i| group.get(i).cloned())
                    .ok_or_else(bad),
            )
        };
        for ob in d.descendants().filter(|n| tag(n, "object")) {
            let Some(mesh) = ob.children().find(|n| tag(n, "mesh")) else {
                continue;
            };
            let list = |name: &str| mesh.children().find(|n| tag(n, name)).ok_or_else(bad);
            let mut m = Painted {
                points: vec![],
                faces: vec![],
                colors: vec![],
            };
            for v in list("vertices")?.children().filter(Node::is_element) {
                let at = |k| {
                    v.attribute(k)
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .ok_or_else(bad)
                };
                m.points.push([at("x")?, at("y")?, at("z")?]);
            }
            let own = filament
                .get(ob.attribute("id").unwrap_or_default())
                .copied()
                .unwrap_or(1);
            let pid = ob.attribute("pid");
            let base = match pick(pid, ob.attribute("pindex").unwrap_or("0")) {
                Some(color) => color?,
                None => palette.get(own.max(1) - 1).cloned().ok_or_else(bad)?,
            };
            for t in list("triangles")?.children().filter(Node::is_element) {
                let at = |k| v_index(t.attribute(k), m.points.len());
                m.faces.push([at("v1")?, at("v2")?, at("v3")?]);
                let paint = t
                    .attributes()
                    .filter(|a| a.name() == "paint_color" || a.name().ends_with("mmu_segmentation"));
                let paint = paint.map(|a| a.value()).find(|v| !v.is_empty());
                let color = if let Some(code) = paint {
                    let all = shares(code).ok_or_else(bad)?;
                    let most = all
                        .into_iter()
                        .reduce(|a, b| if b.1 > a.1 { b } else { a })
                        .map_or(0, |s| s.0);
                    if most == 0 {
                        base.clone()
                    } else {
                        palette.get(most - 1).cloned().ok_or_else(bad)?
                    }
                } else {
                    let own = t.attribute("p1").and_then(|i| pick(t.attribute("pid").or(pid), i));
                    own.unwrap_or_else(|| Ok(base.clone()))?
                };
                m.colors.push(color);
            }
            if !m.faces.is_empty() {
                out.push(m);
            }
        }
    }
    if out.is_empty() {
        Err("there are no models in that 3MF".into())
    } else {
        Ok(out)
    }
}

fn v_index(v: Option<&str>, many: usize) -> Said<i64> {
    let i = v.and_then(|v| v.trim().parse::<usize>().ok()).filter(|i| *i < many);
    i.map(|i| i as i64).ok_or_else(bad)
}

fn edges(f: &[i64; 3]) -> [(i64, i64); 3] {
    [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])]
}

impl Painted {
    /// The areas of one color, each a list of faces that touch along an edge.
    pub fn patches(&self, color: &str) -> Vec<Vec<[i64; 3]>> {
        let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            for (a, b) in edges(f) {
                at.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let mut left: Vec<bool> = self.colors.iter().map(|c| c == color).collect();
        let mut out = vec![];
        for i in 0..self.faces.len() {
            let mut next = vec![i];
            let mut patch = vec![];
            while let Some(i) = next.pop() {
                if !std::mem::take(&mut left[i]) {
                    continue;
                }
                patch.push(self.faces[i]);
                for (a, b) in edges(&self.faces[i]) {
                    let near = &at[&(a.min(b), a.max(b))];
                    next.extend(near.iter().filter(|_| near.len() == 2));
                }
            }
            if !patch.is_empty() {
                out.push(patch);
            }
        }
        out
    }
}

/// A patch of surface as a body, from a hair above it to `depth` below.
pub fn thick(points: &[V], patch: &[[i64; 3]], normals: &[V], depth: f64) -> Said<M> {
    let mut used: Vec<i64> = patch.iter().flatten().copied().collect();
    used.sort_unstable();
    used.dedup();
    let n = used.len() as u64;
    let new: HashMap<i64, u64> = used.iter().copied().zip(0..).collect();
    let all: HashSet<(i64, i64)> = patch.iter().flat_map(edges).collect();
    let mut faces: Vec<[u64; 3]> = vec![];
    let mut starts = HashSet::new();
    for f in patch {
        let [a, b, c] = f.map(|i| new[&i]);
        faces.extend([[a, b, c], [c + n, b + n, a + n]]);
        for (a, b) in edges(f).into_iter().filter(|(a, b)| !all.contains(&(*b, *a))) {
            if !starts.insert(a) {
                return Err("pinched edge".into());
            }
            let (a, b) = (new[&a], new[&b]);
            faces.extend([[b, a, a + n], [b, a + n, b + n]]);
        }
    }
    let off = |by: f64| {
        let one = move |i: &i64| {
            let (p, n) = (points[*i as usize], normals[*i as usize]);
            [0, 1, 2].map(|k| p[k] + n[k] * by)
        };
        used.iter().map(one)
    };
    let corners: Vec<V> = off(0.02).chain(off(-depth)).collect();
    M::from_mesh(&corners, faces)
}
