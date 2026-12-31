//! Mesh work every model in a chat goes through: load, make solid, check, draw and keep. Twin of maker/shape.py; the mending and
//! drawing themselves are in rust/shape.

use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use serde_json::{Value, json};
use std::{fs, path::Path};
use studio3d_ready::{
    open,
    solid::{self, Solid},
};
use studio3d_shape as shape;
use studio3d_spools::{Ctx, Fail, Res, no, py::round};
use studio3d_tools::files::{Item, glb, stl};

pub fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

/// glTF is Y-up, printing is Z-up.
pub fn load(path: &Path) -> Res<Solid> {
    let mut s = open::open(path).map_err(Fail::Value)?;
    if path.to_string_lossy().to_lowercase().ends_with(".glb") {
        s.points.iter_mut().for_each(|p| *p = [p[0], -p[2], p[1]]);
    }
    Ok(s)
}

pub fn extents(s: &Solid) -> [f64; 3] {
    let (lo, hi) = s.size();
    [0, 1, 2].map(|i| hi[i] - lo[i])
}

/// In the middle of the plate, standing on it.
pub fn on_bed(s: &mut Solid) {
    let (lo, hi) = s.size();
    let by = [-(lo[0] + hi[0]) / 2.0, -(lo[1] + hi[1]) / 2.0, -lo[2]];
    s.points.iter_mut().for_each(|p| *p = [0, 1, 2].map(|i| p[i] + by[i]));
}

pub fn resize(s: &mut Solid, longest: f64) -> Res<()> {
    if !(1.0..=2000.0).contains(&longest) {
        return no("the longest side must be between 1 and 2000 mm");
    }
    let k = longest / extents(s).into_iter().fold(0.0, f64::max);
    s.points.iter_mut().flatten().for_each(|x| *x *= k);
    Ok(())
}

/// Repairs it where that is needed, and says so.
pub fn make_solid(s: Solid) -> Res<(Solid, Option<String>)> {
    Ok(match shape::make_solid(&s).map_err(Fail::Value)? {
        Some((s, said)) => (s, Some(said)),
        None => (s, None),
    })
}

pub fn one_piece(s: Solid) -> Res<(Solid, Option<String>)> {
    Ok(shape::one_piece(&s).map_err(Fail::Value)?.unwrap_or((s, None)))
}

/// What the page and Claude are told about a shape: does it print, how big is it, what is wrong.
pub fn check(s: &Solid, bed: &Value, material: &str, pieces: i64) -> Res {
    if s.faces.is_empty() || s.points.iter().flatten().any(|x| !x.is_finite()) {
        return no("that model has no usable shape");
    }
    let ask = solid::Ask {
        profile: "fdm_0.4".into(),
        min_wall: 0.8,
        overhang: 50.0,
        material: material.to_uppercase(),
        multicolor: false,
        bed: bed.as_array().cloned().unwrap_or_default(),
        repair: false,
        pieces,
        sliced: None,
    };
    let r = Value::from(solid::check(&mut s.clone(), &ask));
    let k = &r["metrics"]["kernel_metrics"];
    Ok(json!({
        "ready": r["print_ready"], "problems": r["issues"], "warnings": r["warnings"], "tips": r["suggestions"],
        "pieces": k["n_components"], "thinnest_wall_mm": k["wall_p05_mm"], "steepest_overhang_deg": k["steepest_overhang_deg"],
        "size_mm": extents(s).map(|x| round(x, 1)), "solid_weight_g": r["metrics"]["est_mass_g_solid"],
    }))
}

// ---- pictures

const VIEWS: [(f64, f64); 4] = [(-90.0, 8.0), (0.0, 8.0), (-90.0, 89.9), (-55.0, 28.0)];

pub fn png(rgb: &[u8], w: usize, h: usize) -> Res<Vec<u8>> {
    let mut out = vec![];
    PngEncoder::new(&mut out)
        .write_image(rgb, w as u32, h as u32, ExtendedColorType::Rgb8)
        .map_err(broken)?;
    Ok(out)
}

struct Page {
    px: usize,
    rgb: Vec<u8>,
}

impl Page {
    fn put(&mut self, x: usize, y: usize, share: f64, color: f64) {
        for c in &mut self.rgb[(y * self.px + x) * 3..][..3] {
            *c = (f64::from(*c) * (1.0 - share) + color * share).round() as u8;
        }
    }

    /// Words with their left end here, their middle this far down.
    fn write(&mut self, fonts: &Path, words: &str, x: f64, y: f64) {
        const FINE: usize = 4;
        let Ok(lines) = studio3d_tools::label(fonts, words, 9.0) else {
            return; // a picture without its label is still a picture
        };
        let left = lines.iter().flatten().fold(f64::INFINITY, |m, p| m.min(p[0]));
        let lines: Vec<Vec<[f64; 2]>> = lines
            .iter()
            .map(|l| l.iter().map(|p| [p[0] - left + x, y - p[1]]).collect())
            .collect();
        let far =
            |k: usize, start: f64, pick: fn(f64, f64) -> f64| lines.iter().flatten().fold(start, |m, p| pick(m, p[k]));
        let rows =
            far(1, f64::INFINITY, f64::min).max(0.0) as usize..=(far(1, 0.0, f64::max) as usize).min(self.px - 1);
        let wide = (far(0, 0.0, f64::max) as usize + 2).min(self.px);
        for row in rows {
            let mut ink = vec![0u32; wide];
            for part in 0..FINE {
                let at = row as f64 + (part as f64 + 0.5) / FINE as f64;
                let mut cuts: Vec<f64> = lines
                    .iter()
                    .flat_map(|l| l.iter().zip(l.iter().cycle().skip(1)))
                    .filter(|(a, b)| (a[1] <= at) != (b[1] <= at))
                    .map(|(a, b)| a[0] + (at - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
                    .collect();
                cuts.sort_by(f64::total_cmp);
                for c in cuts.as_chunks::<2>().0 {
                    let from = (c[0] * FINE as f64).round().max(0.0) as usize;
                    for i in from..(c[1] * FINE as f64).round().max(0.0) as usize {
                        if let Some(n) = ink.get_mut(i / FINE) {
                            *n += 1;
                        }
                    }
                }
            }
            for (x, n) in ink.iter().enumerate().filter(|(_, n)| **n > 0) {
                self.put(x, row, f64::from(*n) / (FINE * FINE) as f64, 0.0);
            }
        }
    }
}

/// Four labeled views in one picture, for Claude to look at.
fn sheet(s: &Solid, fonts: &Path) -> Res<Vec<u8>> {
    const PX: usize = 480;
    let [x, y, z] = extents(s);
    let words = [
        format!("front  {x:.0} wide x {z:.0} tall mm"),
        format!("right side  {y:.0} deep mm"),
        format!("top  {x:.0} x {y:.0} mm"),
        "corner".into(),
    ];
    let mut page = Page {
        px: 2 * PX,
        rgb: vec![255; 12 * PX * PX],
    };
    for (i, ((turn, lift), words)) in VIEWS.iter().zip(&words).enumerate() {
        let (left, top) = (PX * (i % 2), PX * (i / 2));
        let one = shape::picture(s, *turn, *lift, PX);
        for (row, line) in one.as_chunks::<{ 3 * PX }>().0.iter().enumerate() {
            page.rgb[((top + row) * 2 * PX + left) * 3..][..3 * PX].copy_from_slice(line);
        }
        page.write(fonts, words, left as f64 + 8.0, top as f64 + 13.0);
    }
    for i in 0..2 * PX {
        page.put(PX, i, 1.0, 204.0);
        page.put(i, PX, 1.0, 204.0);
    }
    png(&page.rgb, 2 * PX, 2 * PX)
}

/// Puts it on the bed and writes its files and pictures.
pub fn save(ctx: &Ctx, s: &mut Solid, folder: &Path) -> Res<()> {
    on_bed(s);
    fs::create_dir_all(folder)?;
    let item = Item {
        points: &s.points,
        faces: &s.faces,
        name: "model".into(),
        color: "#b7c0cb".into(),
        piece: "main".into(),
    };
    fs::write(folder.join("model.stl"), stl(&[&item]))?;
    fs::write(folder.join("model.glb"), glb(&[item]))?;
    let (turn, lift) = VIEWS[3];
    fs::write(
        folder.join("preview.png"),
        png(&shape::picture(s, turn, lift, 720), 720, 720)?,
    )?;
    fs::write(folder.join("views.png"), sheet(s, &ctx.data.join("tools/data/fonts"))?)?;
    Ok(())
}
