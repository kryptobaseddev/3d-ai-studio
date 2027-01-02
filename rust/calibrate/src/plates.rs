//! The test prints, drawn here. Each is a plate of things with settings of their own, or one thing that changes on its way up.

use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path};
use studio3d_spools::{Fail, Res};
use studio3d_tools::{
    kit::{C, M, bx, circle, cone, cyl, join, poly, rect},
    text,
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// One thing on the plate.
pub struct Thing {
    pub name: String,
    pub solid: M,
    /// its own print settings
    pub process: Value,
}

/// A test, ready to become a print.
pub struct Test {
    pub things: Vec<Thing>,
    /// settings of the whole print, as changes: {process, filament}
    pub changes: Value,
    /// what changes on the way up, as `by_height` of pipeline.prepare_plate
    pub by_height: Value,
}

/// How high one floor of a tower is.
pub const FLOOR: f64 = 8.0;
const BASE: f64 = 1.0;

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

pub struct Draw<'a> {
    pub fonts: &'a Path,
    pub bed: [f64; 2],
}

impl Draw<'_> {
    fn words(&self, words: &str, tall: f64, wide: f64) -> Res<C> {
        text::text(self.fonts, words, tall, "bold", wide, tall * 1.3).map_err(Fail::Broken)
    }

    /// Lettering that stands out from a front wall, its middle at this place.
    fn on_front(&self, words: &str, tall: f64, wide: f64, at: [f64; 3]) -> Res<M> {
        Ok(self
            .words(words, tall, wide)?
            .ext(0.6 + 0.3)
            .stand()
            .at(at[0], at[1] + 0.3, at[2]))
    }

    /// Floors, each with a gap to bridge, a slope that hangs over and two towers for strings to hang between.
    pub fn tower(&self, labels: &[String], name: &str) -> Res<Thing> {
        let mut all = vec![bx(46.0, 16.0, BASE, 2.0)];
        for (i, label) in labels.iter().enumerate() {
            let z = BASE + FLOOR * i as f64;
            let (left, right) = (
                bx(14.0, 10.0, FLOOR, 0.0).at(-14.0, 0.0, z),
                bx(8.0, 10.0, FLOOR, 0.0).at(12.0, 0.0, z),
            );
            let roof = bx(40.0, 10.0, 1.2, 0.0).at(-1.0, 0.0, z + FLOOR - 1.2);
            // 45 degrees, out to the right
            let slope = poly(&[(0.0, 0.0), (5.0, 5.0), (5.0, 6.8), (0.0, 6.8)])
                .ext(10.0)
                .stand()
                .at(16.0, 5.0, z);
            all.extend([
                left,
                right,
                roof,
                slope,
                self.on_front(label, 4.2, 12.0, [-14.0, -5.0, z + FLOOR / 2.0 - 0.4])?,
            ]);
        }
        Ok(Thing {
            name: name.into(),
            solid: join(all),
            process: json!({}),
        })
    }

    /// Flat tiles with a label beside each, in rows on the middle of the plate.
    pub fn tiles(&self, all: &[(String, Value)], side: f64, high: f64) -> Res<Vec<Thing>> {
        let mut out = vec![];
        for (label, process) in all {
            let tab = bx(side * 0.7, 9.0, high * 0.6, 0.0).at(0.0, -side / 2.0 - 4.4, 0.0);
            let words = self
                .words(label, 5.0, side * 0.62)?
                .ext_at(0.6 + 0.1, high * 0.6 - 0.1)
                .at(0.0, -side / 2.0 - 4.6, 0.0);
            out.push(Thing {
                name: label.clone(),
                solid: bx(side, side, high, 2.0) + tab + words,
                process: process.clone(),
            });
        }
        self.in_rows(out, 5.0)
    }

    /// Walls only, one frame for each setting, with its number on the front.
    pub fn frames(&self, all: &[(String, Value)], size: [f64; 3]) -> Res<Vec<Thing>> {
        let [w, d, h] = size;
        let mut out = vec![];
        for (label, process) in all {
            // a notch in the back gives extra corners, where ripples show
            let shape = rect(w, d, 0.0) - rect(w / 5.0, d / 2.0, 0.0).at(0.0, d / 2.0);
            let number = self.on_front(label, h.min(8.0) * 0.6, w * 0.5, [0.0, -d / 2.0, h / 2.0])?;
            out.push(Thing {
                name: label.clone(),
                solid: shape.ext(h) + number,
                process: process.clone(),
            });
        }
        self.in_rows(out, 8.0)
    }

    /// One layer, at places all over the plate.
    pub fn patches(&self, few: bool) -> Vec<Thing> {
        let [w, d] = self.bed;
        let (x, y) = (w / 2.0 - 37.0, d / 2.0 - 37.0); // clear of the corner some printers wipe in
        let corners = [
            ("Front left", -x, -y),
            ("Front right", x, -y),
            ("Back left", -x, y),
            ("Back right", x, y),
            ("Middle", 0.0, 0.0),
        ];
        let edges = [
            ("Front", 0.0, -y),
            ("Back", 0.0, y),
            ("Left", -x, 0.0),
            ("Right", x, 0.0),
        ];
        let all = corners.iter().chain(edges.iter().filter(|_| !few));
        all.map(|(name, x, y)| Thing {
            name: (*name).into(),
            solid: bx(32.0, 32.0, 0.2, 3.0).at(*x, *y, 0.0),
            process: json!({}),
        })
        .collect()
    }

    /// A block to measure: 40 mm wide, with a 12 mm hole.
    pub fn block(&self) -> Thing {
        let solid = (rect(40.0, 30.0, 0.0) - circle(12.0)).ext(10.0);
        Thing {
            name: "Block to measure".into(),
            solid,
            process: json!({}),
        }
    }

    /// Thin posts that stand apart, so the nozzle keeps crossing open air.
    pub fn posts(&self) -> Thing {
        let post = |x: f64, y: f64| cyl(8.0, 2.0).at(x, y, 0.0) + cone(6.0, 30.0, 3.0).at(x, y, 1.0);
        let spots = [(-30.0, -10.0), (0.0, -10.0), (30.0, -10.0), (-15.0, 15.0), (15.0, 15.0)];
        let base = bx(74.0, 38.0, 0.8, 4.0).at(0.0, 2.5, 0.0);
        Thing {
            name: "Posts".into(),
            solid: join(spots.map(|(x, y)| post(x, y))) + base,
            process: json!({}),
        }
    }

    /// Slopes from steep to nearly flat, and bridges from short to long.
    pub fn slopes_and_bridges(&self, angles: &[f64], spans: &[f64]) -> Res<Vec<Thing>> {
        let mut slopes = vec![];
        for (i, a) in angles.iter().enumerate() {
            let (high, thick) = (16.0, 1.6);
            let rise = a.to_radians().tan();
            let out = f64::min(12.0, (high - thick - 1.0) / rise);
            let under = high - thick;
            let side = poly(&[
                (0.0, 0.0),
                (6.0, 0.0),
                (6.0, under - out * rise),
                (6.0 + out, under),
                (6.0 + out, high),
                (0.0, high),
            ]);
            let label = self
                .words(&format!("{a:.0}"), 5.0, 8.0)?
                .turn(90.0)
                .ext_at(0.7, high - 0.1)
                .at(4.0, 0.0, 0.0);
            slopes.push((side.ext(12.0).stand().at(0.0, 6.0, 0.0) + label).at(-9.0, 12.0 * i as f64, 0.0));
        }
        let mut bridges = vec![];
        for (i, s) in spans.iter().enumerate() {
            let y = 10.0 * i as f64;
            let end = |x: f64| bx(8.0, 8.0, 10.0, 0.0).at(x, y, 0.0);
            let (l, r) = (-(s / 2.0 + 4.0), s / 2.0 + 4.0);
            let label = self.words(&format!("{s:.0}"), 4.0, 6.5)?.ext_at(0.7, 9.9).at(l, y, 0.0);
            bridges.push(end(l) + end(r) + bx(s + 16.0, 8.0, 1.0, 0.0).at(0.0, y, 9.0) + label);
        }
        let things = vec![
            Thing {
                name: "Slopes".into(),
                solid: join(slopes),
                process: json!({}),
            },
            Thing {
                name: "Bridges".into(),
                solid: join(bridges),
                process: json!({}),
            },
        ];
        self.in_rows(things, 10.0)
    }

    /// Side by side in rows that fit, around the middle.
    fn in_rows(&self, things: Vec<Thing>, gap: f64) -> Res<Vec<Thing>> {
        let most = (self.bed[0] - 30.0).min(190.0);
        let mut rows: Vec<Vec<Thing>> = vec![];
        let mut x = f64::MAX;
        for t in things {
            let w = t.solid.size()[0];
            if x + w > most {
                rows.push(vec![]);
                x = 0.0;
            }
            x += w + gap;
            if let Some(row) = rows.last_mut() {
                row.push(t);
            }
        }
        let deep = |r: &Vec<Thing>| r.iter().map(|t| t.solid.size()[1]).fold(0.0, f64::max);
        let all: f64 = rows.iter().map(deep).sum::<f64>() + gap * (rows.len().max(1) - 1) as f64;
        if all > self.bed[1] - 20.0 {
            return Err(Fail::Broken("the test doesn't fit on this plate".into()));
        }
        let (mut out, mut y) = (vec![], all / 2.0);
        for row in rows {
            let (d, w) = (
                deep(&row),
                row.iter().map(|t| t.solid.size()[0]).sum::<f64>() + gap * (row.len() - 1) as f64,
            );
            let mut x = -w / 2.0;
            for t in row {
                let [w, _, _] = t.solid.size();
                let [x0, y0, ..] = t.solid.bounds();
                out.push(Thing {
                    solid: t.solid.at(x - x0, y - d - y0, 0.0),
                    ..t
                });
                x += w + gap;
            }
            y -= d + gap;
        }
        Ok(out)
    }
}

/// Writes the things as a 3MF, around the middle of a plate this big. What each needs for itself goes with the call that slices it.
pub fn write(things: &[Thing], bed: [f64; 2], to: &Path) -> Res<()> {
    const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
    let mut out = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><model unit="millimeter" xml:lang="en-US" xmlns="{CORE}"><resources>"#
    );
    let mut names = String::from(r#"<?xml version="1.0" encoding="UTF-8"?><config>"#);
    for (i, t) in things.iter().enumerate() {
        let (points, faces) = t.solid.mesh();
        out += &format!(r#"<object id="{}" type="model"><mesh><vertices>"#, i + 1);
        for [x, y, z] in points {
            out += &format!(r#"<vertex x="{x:.4}" y="{y:.4}" z="{z:.4}"/>"#);
        }
        out += "</vertices><triangles>";
        for [a, b, c] in faces {
            out += &format!(r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#);
        }
        out += "</triangles></mesh></object>";
        names += &format!(
            r#"<object id="{}"><metadata key="name" value="{}"/><metadata key="extruder" value="1"/></object>"#,
            i + 1,
            t.name
        );
    }
    out += "</resources><build>";
    let [x, y] = bed.map(|n| n / 2.0);
    for i in 1..=things.len() {
        out += &format!(r#"<item objectid="{i}" transform="1 0 0 0 1 0 0 0 1 {x} {y} 0"/>"#);
    }
    out += "</build></model>";
    names += "</config>";
    let mut z = ZipWriter::new(File::create(to).map_err(broken)?);
    for (name, text) in [("3D/3dmodel.model", out), ("Metadata/model_settings.config", names)] {
        z.start_file(name, SimpleFileOptions::default()).map_err(broken)?;
        z.write_all(text.as_bytes()).map_err(broken)?;
    }
    z.finish().map(drop).map_err(broken)
}
