//! The files of a finished design: an STL for each piece, a color 3MF for Bambu Studio, a GLB for the screen and a picture.
//! Twin of `tools/export.py`.

use crate::{
    Said,
    photo::{Mix, Photo},
    space::{V, cross, dot, len, sub, times},
};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    io::{Seek, Write},
    path::Path,
};
use studio3d_shape::raster::Canvas;
use zip::{ZipWriter, write::SimpleFileOptions};

/// A mesh in its place on the plate.
pub struct Item<'a> {
    pub points: &'a [V],
    pub faces: &'a [[i64; 3]],
    pub name: String,
    pub color: String,
    pub piece: String,
}

impl Item<'_> {
    fn corners(&self, f: &[i64; 3]) -> [V; 3] {
        f.map(|i| self.points[i as usize])
    }
}

fn faces_of([a, b, c]: [V; 3]) -> V {
    let n = cross(sub(b, a), sub(c, a));
    let long = len(n);
    if long > 1e-12 { times(n, 1.0 / long) } else { [0.0; 3] }
}

fn broken(e: impl std::fmt::Display) -> String {
    format!("the file could not be written ({e})")
}

/// Red, green and blue of "#rrggbb"; a soft gray for anything else.
fn rgb(color: &str) -> [u8; 3] {
    let h = color.trim_start_matches('#');
    let long: String = if h.len() == 3 {
        h.chars().flat_map(|c| [c, c]).collect()
    } else {
        h.into()
    };
    let known = (long.len() == 6 || long.len() == 8) && long.chars().all(|c| c.is_ascii_hexdigit());
    let n = if known {
        u32::from_str_radix(&long[..6], 16).unwrap_or(0x9a_a7b2)
    } else {
        0x9a_a7b2
    };
    let [_, r, g, b] = n.to_be_bytes();
    [r, g, b]
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The meshes as one binary STL.
pub fn stl(items: &[&Item]) -> Vec<u8> {
    let many: usize = items.iter().map(|x| x.faces.len()).sum();
    let mut out = Vec::with_capacity(84 + 50 * many);
    out.resize(80, 0);
    out.extend((many as u32).to_le_bytes());
    for x in items {
        for f in x.faces {
            let t = x.corners(f);
            for v in [faces_of(t)].iter().chain(&t).flatten() {
                out.extend((*v as f32).to_le_bytes());
            }
            out.extend([0, 0]);
        }
    }
    out
}

/// glTF wants linear light, not the usual screen values; without this colors look washed out.
fn linear(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Every item by name, in its color. A GLB has y up.
pub fn glb(items: &[Item]) -> Vec<u8> {
    let (mut data, mut views, mut access) = (Vec::<u8>::new(), vec![], vec![]);
    let (mut meshes, mut looks, mut nodes) = (vec![], vec![], vec![]);
    let mut put = |bytes: &mut dyn Iterator<Item = [u8; 4]>| {
        let from = data.len();
        data.extend(bytes.flatten());
        views.push(json!({"buffer": 0, "byteOffset": from, "byteLength": data.len() - from}));
        views.len() - 1
    };
    for (i, x) in items.iter().enumerate() {
        let name = format!("{} {}", i + 1, x.name);
        let faces = put(&mut x.faces.iter().flatten().map(|i| (*i as u32).to_le_bytes()));
        let points = put(&mut x.points.iter().flatten().map(|v| (*v as f32).to_le_bytes()));
        let edge = |pick: fn(f32, f32) -> f32| {
            let all = x.points.iter().map(|p| p.map(|v| v as f32));
            all.reduce(|a, b| [0, 1, 2].map(|k| pick(a[k], b[k])))
                .unwrap_or_default()
        };
        access.push(json!({"componentType": 5125, "type": "SCALAR", "bufferView": faces, "count": x.faces.len() * 3}));
        access.push(
            json!({"componentType": 5126, "type": "VEC3", "bufferView": points, "count": x.points.len(),
            "min": edge(f32::min), "max": edge(f32::max)}),
        );
        let [r, g, b] = rgb(&x.color).map(linear);
        meshes.push(json!({"name": name, "primitives": [{"attributes": {"POSITION": 2 * i + 1}, "indices": 2 * i, "mode": 4, "material": i}]}));
        looks.push(json!({"pbrMetallicRoughness": {"baseColorFactor": [r, g, b, 1.0], "roughnessFactor": 0.7, "metallicFactor": 0.0}}));
        nodes.push(json!({"name": name, "mesh": i,
            "matrix": [1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1]}));
    }
    let mut head = json!({
        "asset": {"version": "2.0", "generator": "studio3d"}, "scene": 0,
        "scenes": [{"nodes": (0..items.len()).collect::<Vec<_>>()}], "nodes": nodes, "meshes": meshes, "materials": looks,
        "accessors": access, "bufferViews": views, "buffers": [{"byteLength": data.len()}],
    })
    .to_string()
    .into_bytes();
    head.resize(head.len().next_multiple_of(4), b' ');
    let word = |n: usize| (n as u32).to_le_bytes();
    let mut out = Vec::with_capacity(28 + head.len() + data.len());
    out.extend(b"glTF");
    out.extend(word(2));
    out.extend(word(28 + head.len() + data.len()));
    out.extend(word(head.len()));
    out.extend(b"JSON");
    out.extend(head);
    out.extend(word(data.len()));
    out.extend(b"BIN\0");
    out.extend(data);
    out
}

/// The items of each piece, in the order the pieces first come.
fn pieces<'a, 'b>(items: &'a [Item<'b>]) -> Vec<(&'a str, Vec<&'a Item<'b>>)> {
    let mut out: Vec<(&str, Vec<&Item>)> = vec![];
    let mut at = HashMap::new();
    for x in items {
        let i = *at.entry(x.piece.as_str()).or_insert_with(|| {
            out.push((&x.piece, vec![]));
            out.len() - 1
        });
        out[i].1.push(x);
    }
    out
}

const TYPES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    "\n",
    r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
    r#"<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
    r#"<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>"#,
    r#"<Default Extension="config" ContentType="application/octet-stream"/></Types>"#
);
const RELS: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?>"#,
    "\n",
    r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    r#"<Relationship Target="/3D/3dmodel.model" Id="rel0" "#,
    r#"Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/></Relationships>"#
);

/// A 3MF for Bambu Studio and OrcaSlicer. Each piece is one object; its colors are parts inside it, so a raised letter
/// stays on top of its plate instead of dropping to the bed.
pub fn color_3mf(items: &[Item], title: &str, to: impl Write + Seek) -> Said<()> {
    let mut slots: Vec<&str> = vec![];
    for x in items.iter().filter(|x| !x.color.is_empty()) {
        if !slots.contains(&x.color.as_str()) {
            slots.push(&x.color);
        }
    }
    let slot = |x: &Item| slots.iter().position(|c| *c == x.color).unwrap_or(0) + 1;
    let all = pieces(items);
    let (mut model, mut build, mut set) = (String::new(), String::new(), String::new());
    let mut id = 0;
    // writing to a String can't fail
    for (piece, items) in &all {
        let (mut parts, mut inside) = (String::new(), String::new());
        for x in items {
            id += 1;
            let _ = write!(model, r#"<object id="{id}" type="model"><mesh><vertices>"#);
            for [x, y, z] in x.points {
                let _ = write!(model, r#"<vertex x="{x:.4}" y="{y:.4}" z="{z:.4}"/>"#);
            }
            model.push_str("</vertices><triangles>");
            for [a, b, c] in x.faces {
                let _ = write!(model, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
            }
            model.push_str("</triangles></mesh></object>");
            let _ = write!(inside, r#"<component objectid="{id}"/>"#);
            let _ = write!(
                parts,
                r#"<part id="{id}" subtype="normal_part"><metadata key="name" value="{}"/><metadata key="extruder" value="{}"/></part>"#,
                escaped(&x.name),
                slot(x)
            );
        }
        id += 1;
        let _ = write!(
            model,
            r#"<object id="{id}" type="model"><components>{inside}</components></object>"#
        );
        let _ = write!(build, r#"<item objectid="{id}" printable="1"/>"#);
        let name = if all.len() == 1 { title } else { piece };
        let _ = write!(
            set,
            r#"<object id="{id}"><metadata key="name" value="{}"/><metadata key="extruder" value="{}"/>{parts}</object>"#,
            escaped(name),
            slot(items[0])
        );
    }
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    let model = format!(
        r#"{head}<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02"><metadata name="Title">{}</metadata><metadata name="Application">studio3d</metadata><resources>{model}</resources><build>{build}</build></model>"#,
        escaped(title)
    );
    let mut z = ZipWriter::new(to);
    let how = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in [
        ("[Content_Types].xml", TYPES),
        ("_rels/.rels", RELS),
        ("3D/3dmodel.model", &model),
        (
            "Metadata/model_settings.config",
            &format!("{head}<config>{set}</config>"),
        ),
        // so they are still known when it is printed
        ("Metadata/bambuly.config", &json!({"colors": slots}).to_string()),
    ] {
        z.start_file(name, how.large_file(text.len() > 4_000_000_000))
            .map_err(broken)?;
        z.write_all(text.as_bytes()).map_err(broken)?;
    }
    z.finish().map(|_| ()).map_err(broken)
}

/// A shaded color picture as a PNG, seen from `view` (round and up, in degrees). Drawn at 1.6 times the size and made
/// smaller, for smooth edges.
pub fn picture(items: &[Item], width: usize, view: (f64, f64)) -> Said<Vec<u8>> {
    const LIGHT: V = [0.30, -0.45, 0.84];
    let ((sa, ca), (se, ce)) = (view.0.to_radians().sin_cos(), view.1.to_radians().sin_cos());
    let toward = [ce * ca, ce * sa, se];
    let right = [-sa, ca, 0.0];
    let up = cross(toward, right);
    let seen = |p: &V| [dot(*p, right), dot(*p, up), dot(*p, toward)];
    let mut points = items.iter().flat_map(|x| x.points.iter().map(seen));
    let first = points.next().ok_or("there is nothing to draw")?;
    let (lo, hi) = points.fold((first, first), |(a, b), p| {
        ([0, 1, 2].map(|k| a[k].min(p[k])), [0, 1, 2].map(|k| b[k].max(p[k])))
    });
    let big = (width as f64 * 1.6).floor();
    let k = 0.9 * big / (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let [w, h] = [0, 1].map(|i| (((hi[i] - lo[i]) * k).ceil() + 0.1 * big) as usize);
    let mut canvas = Canvas::new(w, h, 246);
    for x in items {
        let at = |p: V| {
            let p = seen(&p);
            [
                (p[0] - lo[0]) * k + 0.05 * big,
                (p[1] - lo[1]) * k + 0.05 * big,
                (p[2] - lo[2]) * k,
            ]
        };
        let color = rgb(&x.color).map(f64::from);
        for f in x.faces {
            let t = x.corners(f);
            let n = faces_of(t);
            if dot(n, toward) > 1e-6 {
                canvas.triangle(t.map(at), 0.42 + 0.58 * dot(n, LIGHT).clamp(0.0, 1.0), color);
            }
        }
    }
    let photo = Photo {
        wide: w,
        high: h,
        dots: canvas
            .rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|d| [d[0], d[1], d[2], 255])
            .collect(),
    };
    let [to_w, to_h] = [w, h].map(|v| (v as f64 / 1.6).round_ties_even() as usize);
    photo
        .resized(to_w, to_h, [0.0, 0.0, w as f64, h as f64], Mix::Lanczos)
        .png()
}

/// One shape in one color on white, as a PNG: the small picture of a print.
pub fn preview(points: &[V], faces: &[[i64; 3]], width: usize) -> Said<Vec<u8>> {
    const LIGHT: V = [0.35, -0.55, 0.76];
    let ((sa, ca), (se, ce)) = ((-55f64).to_radians().sin_cos(), 24f64.to_radians().sin_cos());
    let (toward, right) = ([ce * ca, ce * sa, se], [-sa, ca, 0.0]);
    let up = cross(toward, right);
    let seen: Vec<V> = points
        .iter()
        .map(|p| [dot(*p, right), dot(*p, up), dot(*p, toward)])
        .collect();
    let first = *seen.first().ok_or("there is nothing to draw")?;
    let (lo, hi) = seen.iter().fold((first, first), |(a, b), p| {
        ([0, 1, 2].map(|k| a[k].min(p[k])), [0, 1, 2].map(|k| b[k].max(p[k])))
    });
    let (wide, edge) = (width as f64, 0.06 * width as f64);
    let k = 0.88 * wide / (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-9);
    let [w, h] = [0, 1].map(|i| (((hi[i] - lo[i]) * k).ceil() + edge * 2.0) as usize);
    let mut canvas = Canvas::new(w, h, 255);
    for f in faces {
        let n = faces_of(f.map(|i| points[i as usize]));
        if dot(n, toward) > 0.0 {
            // pixel middles are half a pixel in
            let at = f
                .map(|i| seen[i as usize])
                .map(|p| [(p[0] - lo[0]) * k + edge - 0.5, (p[1] - lo[1]) * k + edge - 0.5, p[2]]);
            canvas.triangle(at, 0.35 + 0.65 * dot(n, LIGHT).clamp(0.0, 1.0), [255.0, 107.0, 53.0]);
        }
    }
    let dots = calm(&canvas.rgb, w, h);
    Photo { wide: w, high: h, dots }.png()
}

/// Each dot becomes the middle one of the 25 around it, which takes stray dots away and keeps edges.
fn calm(rgb: &[u8], w: usize, h: usize) -> Vec<[u8; 4]> {
    let dots = rgb.as_chunks::<3>().0;
    let row = |y: usize| {
        (0..w).map(move |x| {
            let mut near = [[0u8; 25]; 3];
            for (i, (dy, dx)) in (0..5).flat_map(|a| (0..5).map(move |b| (a, b))).enumerate() {
                let d = dots[(y + dy).saturating_sub(2).min(h - 1) * w + (x + dx).saturating_sub(2).min(w - 1)];
                (0..3).for_each(|c| near[c][i] = d[c]);
            }
            let [r, g, b] = near.map(|mut all| *all.select_nth_unstable(12).1);
            [r, g, b, 255]
        })
    };
    (0..h).into_par_iter().flat_map_iter(row).collect()
}

/// "The big lid!" to "the-big-lid".
fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() { "part".into() } else { out.into() }
}

/// Writes the files of a design into its folder and says which there are. `look` writes only what a screen needs, which is
/// many times quicker. `show` is drawn instead of the plate, on the screen and in the picture.
pub fn write(items: &[Item], folder: &Path, title: &str, look: bool, show: Option<&[Item]>) -> Said<Value> {
    let save = |name: &str, data: Vec<u8>| std::fs::write(folder.join(name), data).map_err(broken);
    let show = show.unwrap_or(items);
    save("model.glb", glb(show))?;
    let pieces = pieces(items);
    let mut files = json!({"glb": "model.glb"});
    let names: Vec<String> = pieces
        .iter()
        .enumerate()
        .map(|(i, (k, _))| format!("parts/{:02}-{}.stl", i + 1, slug(k)))
        .collect();
    if !look {
        files = json!({"stl": "model.stl", "3mf": "model.3mf", "preview": "preview.png", "glb": "model.glb"});
        save("model.stl", stl(&items.iter().collect::<Vec<_>>()))?;
        let to = File::create(folder.join("model.3mf")).map_err(broken)?;
        color_3mf(items, title, std::io::BufWriter::new(to))?;
        save("preview.png", picture(show, 900, (-62.0, 38.0))?)?;
        if pieces.len() > 1 {
            std::fs::create_dir_all(folder.join("parts")).map_err(broken)?;
            for (name, (_, items)) in names.iter().zip(&pieces) {
                save(name, stl(items))?;
            }
        }
    }
    if pieces.len() > 1 {
        files["pieces"] = json!(names);
    }
    Ok(files)
}
