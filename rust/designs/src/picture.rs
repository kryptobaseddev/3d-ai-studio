//! The small pictures on the cards. Twin of `small_picture` in templates/__init__.py.

use image::{ImageReader, Rgba, RgbaImage, imageops};
use std::io::Cursor;
use studio3d_ready::solid::Solid;
use studio3d_tools::{
    Part,
    files::{self, Item},
};

type Said<T> = Result<T, String>;

const WIDE: u32 = 320;
const HIGH: u32 = 240;
const MOST: u64 = 40_000_000;
const QUALITY: f32 = 80.0;
/// Where our own pictures are drawn from, in degrees.
const VIEW: (f64, f64) = (-62.0, 38.0);

/// Any picture to the one the screens show. Redrawn, so nothing but the picture survives.
pub fn small(body: &[u8]) -> Said<Vec<u8>> {
    let bad = |e: &dyn std::fmt::Display| format!("that picture can't be read ({e})");
    let open = || {
        ImageReader::new(Cursor::new(body))
            .with_guessed_format()
            .map_err(|e| bad(&e))
    };
    let (w, h) = open()?.into_dimensions().map_err(|e| bad(&e))?;
    if u64::from(w) * u64::from(h) > MOST {
        return Err("that picture is too big".into());
    }
    let mut im = open()?.decode().map_err(|e| bad(&e))?.into_rgba8();
    // the flat gray behind our own previews
    let paper = |p: &Rgba<u8>| p[3] < 8 || p.0[..3].iter().map(|c| c.abs_diff(246) as u32).sum::<u32>() <= 12;
    if im.pixels().next().is_some_and(paper) && !im.pixels().all(paper) {
        let (mut lo, mut hi) = ([u32::MAX; 2], [0; 2]);
        for (x, y, p) in im.enumerate_pixels_mut() {
            if paper(p) {
                p[3] = 0;
            } else {
                lo = [lo[0].min(x), lo[1].min(y)];
                hi = [hi[0].max(x), hi[1].max(y)];
            }
        }
        im = imageops::crop_imm(&im, lo[0], lo[1], hi[0] - lo[0] + 1, hi[1] - lo[1] + 1).to_image();
    }
    let (w, h) = fit(im.dimensions(), (290.0, 210.0));
    let im = if (w, h) == im.dimensions() {
        im
    } else {
        smaller(im, w, h)
    };
    let mut out = RgbaImage::new(WIDE, HIGH);
    imageops::replace(&mut out, &im, i64::from((WIDE - w) / 2), i64::from((HIGH - h) / 2));
    let made = webp::Encoder::from_rgba(out.as_raw(), WIDE, HIGH).encode(QUALITY);
    Ok(made.to_vec())
}

/// As big as it can be in this room, in the same shape. Never bigger than it was.
fn fit((w, h): (u32, u32), (most_w, most_h): (f64, f64)) -> (u32, u32) {
    let (fw, fh) = (f64::from(w), f64::from(h));
    let k = (most_w / fw).min(most_h / fh);
    if k >= 1.0 {
        return (w, h);
    }
    ((fw * k).round().max(1.0) as u32, (fh * k).round().max(1.0) as u32)
}

/// Colors count as much as they can be seen, so that no edge gets the color of what is see-through beside it.
fn smaller(im: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut deep = image::Rgba32FImage::new(im.width(), im.height());
    for (to, p) in deep.pixels_mut().zip(im.pixels()) {
        let a = f32::from(p[3]) / 255.0;
        let c = |v: u8| f32::from(v) / 255.0 * a; // from 0 to 1, or the resizing cuts it off there
        *to = Rgba([c(p[0]), c(p[1]), c(p[2]), a]);
    }
    let deep = imageops::resize(&deep, w, h, imageops::FilterType::Lanczos3);
    let mut out = RgbaImage::new(w, h);
    for (to, p) in out.pixels_mut().zip(deep.pixels()) {
        let a = p[3].clamp(0.0, 1.0);
        if a > 0.0 {
            let c = |v: f32| (v / a * 255.0).round().clamp(0.0, 255.0) as u8;
            *to = Rgba([c(p[0]), c(p[1]), c(p[2]), (a * 255.0).round() as u8]);
        }
    }
    out
}

pub fn of_parts(parts: &[Part]) -> Said<Vec<u8>> {
    let bare: Vec<_> = parts.iter().map(|p| p.solid.mesh()).collect();
    let items = parts.iter().zip(&bare).map(|(p, (points, faces))| Item {
        points,
        faces,
        name: p.name.clone(),
        color: p.color.clone(),
        piece: p.piece.clone(),
    });
    small(&files::picture(&items.collect::<Vec<_>>(), 640, VIEW)?)
}

pub fn of_solid(s: &Solid) -> Said<Vec<u8>> {
    let item = Item {
        points: &s.points,
        faces: &s.faces,
        name: "model".into(),
        color: "#3a86ff".into(),
        piece: "main".into(),
    };
    small(&files::picture(&[item], 640, VIEW)?)
}
