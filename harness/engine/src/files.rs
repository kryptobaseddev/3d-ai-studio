//! What a design is saved as: STEP (exact), 3MF and STL (triangles).
use crate::flat::R;
use springrep::ctx::{Ctx, mesh::tessellate};
use springrep::mesh::MeshOptions;
use springrep::step::{Instance, Part, write_assembly};
use springrep::{math::Transform, math::Vec3, topo::Brep};
use std::fmt::Write as _;
use std::io::Write as _;

pub struct Made {
    pub name: String,
    pub color: String,
    pub piece: String,
    pub solid: Brep,
}

pub struct Tris {
    pub points: Vec<[f64; 3]>,
    pub faces: Vec<[u32; 3]>,
}

/// Triangles that stay within `fine` mm of the true surface.
pub fn triangles(c: &Ctx, b: &Brep, fine: f64) -> R<Tris> {
    let m = tessellate(c, b, &MeshOptions::new(fine, 0.2)).map_err(|e| e.to_string())?;
    Ok(Tris {
        points: m.positions.iter().map(|p| [p.x, p.y, p.z]).collect(),
        faces: m.triangles,
    })
}

impl Tris {
    pub fn volume(&self) -> f64 {
        self.faces
            .iter()
            .map(|f| {
                let [a, b, c] = f.map(|i| self.points[i as usize]);
                (a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum()
    }
    /// Every edge is used once each way: the surface is closed.
    pub fn closed(&self) -> bool {
        let mut uses = std::collections::HashMap::new();
        for f in &self.faces {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                *uses.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
        uses.values().all(|&n| n == 0)
    }
}

/// `moves` is where each part goes on the plate; the parts stay as designed without it.
pub fn step(parts: &[Made], moves: &[[f64; 3]], name: &str) -> R<String> {
    let color = |c: &str| {
        let n = u32::from_str_radix(&c[1..], 16).ok()?;
        Some([n >> 16, n >> 8 & 255, n & 255].map(|x| x as f64 / 255.0))
    };
    let p: Vec<Part> = parts
        .iter()
        .map(|p| Part::new(&p.name, &p.solid, color(&p.color)))
        .collect();
    let i: Vec<Instance> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            Instance::new(
                &p.name,
                i,
                Transform::translation(
                    moves
                        .get(i)
                        .map_or(Vec3::ZERO, |m| Vec3::new(m[0], m[1], m[2])),
                ),
            )
        })
        .collect();
    write_assembly(name, &p, &i).map_err(|e| e.to_string())
}

pub fn stl(all: &[Tris]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out.extend((all.iter().map(|t| t.faces.len()).sum::<usize>() as u32).to_le_bytes());
    for t in all {
        for f in &t.faces {
            out.extend([0u8; 12]);
            f.iter()
                .flat_map(|&i| t.points[i as usize])
                .for_each(|x| out.extend((x as f32).to_le_bytes()));
            out.extend([0u8; 2]);
        }
    }
    out
}

fn plain(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A standard 3MF: one object made of colored parts, in millimeters.
pub fn three_mf(parts: &[Made], all: &[Tris], name: &str) -> R<Vec<u8>> {
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources><basematerials id=\"1\">",
    );
    for p in parts {
        write!(
            x,
            "<base name=\"{}\" displaycolor=\"{}\"/>",
            plain(&p.name),
            plain(&p.color)
        )
        .unwrap();
    }
    x += "</basematerials>";
    for (i, (p, t)) in parts.iter().zip(all).enumerate() {
        write!(x, "<object id=\"{}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{i}\"><mesh><vertices>", i + 2, plain(&p.name)).unwrap();
        t.points.iter().for_each(|p| {
            write!(
                x,
                "<vertex x=\"{:.5}\" y=\"{:.5}\" z=\"{:.5}\"/>",
                p[0], p[1], p[2]
            )
            .unwrap()
        });
        x += "</vertices><triangles>";
        t.faces.iter().for_each(|f| {
            write!(
                x,
                "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                f[0], f[1], f[2]
            )
            .unwrap()
        });
        x += "</triangles></mesh></object>";
    }
    let whole = parts.len() + 2;
    write!(
        x,
        "<object id=\"{whole}\" type=\"model\" name=\"{}\"><components>",
        plain(name)
    )
    .unwrap();
    (0..parts.len()).for_each(|i| write!(x, "<component objectid=\"{}\"/>", i + 2).unwrap());
    write!(
        x,
        "</components></object></resources><build><item objectid=\"{whole}\"/></build></model>"
    )
    .unwrap();
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let how = zip::write::SimpleFileOptions::default();
    for (file, body) in [
        (
            "[Content_Types].xml",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>",
        ),
        (
            "_rels/.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>",
        ),
        ("3D/3dmodel.model", x.as_str()),
    ] {
        z.start_file(file, how).map_err(|e| e.to_string())?;
        z.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}
