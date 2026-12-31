//! Photos and files a person adds. Twin of `attach` and `attachment` in maker/tools.py. A photo is shrunk and turned upright, and what
//! the camera wrote into it, such as the place, is gone.

use image::{
    DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, RgbaImage, codecs::jpeg::JpegEncoder, imageops::FilterType,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};
use studio3d_find::attach;
use studio3d_spools::{Fail, Res, no, py::repr};

const MOST: u32 = 1568;
/// The biggest photo that is opened, in dots: a small file can claim more than the memory there is. As Pillow does it.
const MOST_DOTS: u64 = 178_956_970;
const PHOTOS: [&str; 7] = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".heic", ".heif"];

/// The name without what could do harm in a list.
fn label(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or_default();
    let fine = |c: char| c.is_alphanumeric() || " _.()-".contains(c) || c.is_whitespace();
    base.chars().map(|c| if fine(c) { c } else { '_' }).take(80).collect()
}

fn ends(name: &str, with: &[&str]) -> bool {
    let name = name.to_lowercase();
    with.iter().any(|e| name.ends_with(e))
}

pub fn keep(root: &Path, name: &str, from: &Path) -> Res {
    if ends(name, &PHOTOS) {
        return photo(root, name, &fs::read(from)?);
    }
    if !ends(name, &studio3d_ready::open::KINDS) && !ends(name, &[".zip"]) {
        return no("Add a photo, or a model as STL, 3MF, OBJ, PLY, GLB or a zip of them.");
    }
    attach::take(root, &label(name), from)
}

/// Opens a photo of any usual kind, no longer than `most` on a side, and the right way up. None: it can't be read.
pub fn open(data: &[u8], most: u32, how: FilterType) -> Res<Option<DynamicImage>> {
    let small = |w: u32, h: u32| {
        if u64::from(w) * u64::from(h) > MOST_DOTS {
            return no("that picture is too large; save a smaller copy first");
        }
        Ok(())
    };
    let fit = |im: DynamicImage| {
        if im.width().max(im.height()) > most {
            im.resize(most, most, how)
        } else {
            im
        }
    };
    // iPhone photos, whatever they are called. The file itself says how it is turned, so what the camera wrote about it doesn't count.
    if data.get(4..8) == Some(b"ftyp") {
        let Ok(info) = heic_decoder::probe(data) else {
            return Ok(None);
        };
        small(info.width as u32, info.height as u32)?;
        let made = heic_decoder::decode(data).and_then(|im| Ok((im.width, im.height, im.to_rgba8()?.data)));
        let made = made
            .ok()
            .and_then(|(w, h, dots)| RgbaImage::from_raw(w as u32, h as u32, dots));
        return Ok(made.map(|im| fit(im.into())));
    }
    let Some(mut decoder) = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_decoder().ok())
    else {
        return Ok(None);
    };
    let (w, h) = decoder.dimensions();
    small(w, h)?;
    let Ok(turned) = decoder.orientation() else {
        return Ok(None);
    };
    Ok(DynamicImage::from_decoder(decoder).ok().map(|im| {
        let mut im = fit(im);
        im.apply_orientation(turned);
        im
    }))
}

pub fn photo(root: &Path, name: &str, data: &[u8]) -> Res {
    let Some(im) = open(data, MOST, FilterType::CatmullRom)? else {
        return no("that picture couldn't be opened");
    };
    let im = im.to_rgba8();
    let flat = RgbImage::from_fn(im.width(), im.height(), |x, y| {
        let [r, g, b, a] = im.get_pixel(x, y).0;
        let on_white = |c: u8| ((u32::from(c) * u32::from(a) + 255 * (255 - u32::from(a)) + 127) / 255) as u8;
        Rgb([r, g, b].map(on_white))
    });
    let folder = root.join("_attached");
    fs::create_dir_all(&folder)?;
    let id = uuid::Uuid::new_v4().simple().to_string()[20..].to_string();
    let mut out = vec![];
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&flat)
        .map_err(crate::shape::broken)?;
    fs::write(folder.join(format!("{id}.jpg")), out)?;
    Ok(json!({"attachment": id, "kind": "photo", "name": label(name)}))
}

/// The file an id stands for.
pub fn find(root: &Path, id: &str, inside: Option<&str>) -> Res<PathBuf> {
    if let Some(model) = attach::read(root, id)? {
        return attach::path(root, &model, inside);
    }
    let start = format!("{id}.");
    let all = fs::read_dir(root.join("_attached")).into_iter().flatten().flatten();
    all.map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&start)))
        .ok_or_else(|| Fail::Value(format!("no attachment {}", repr(&Value::from(id)))))
}
