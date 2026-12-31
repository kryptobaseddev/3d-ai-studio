//! Colors as text, how alike they look, and the free spot for the small tower the slicer adds, where each color starts cleanly.

use serde_json::Value;
use std::{fs::File, io::Read, path::Path};
use studio3d_spools::{
    Fail, Res, no,
    py::{or_text, repr, round},
};

/// "#1b2a4a", from that with or without the #, in any case, and with or without two digits for see-through.
pub fn clean(color: &Value) -> Res<String> {
    let text = or_text(color);
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return no(format!("{} is not a color like #1b2a4a", repr(color)));
    }
    Ok(format!("#{}", hex[..6].to_lowercase()))
}

fn channels(color: &Value) -> Res<[f64; 3]> {
    let hex = clean(color)?;
    Ok([1, 3, 5].map(|i| f64::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0))))
}

/// How different two colors look, 0 to about 765.
pub fn far(a: &Value, b: &Value) -> Res<f64> {
    if or_text(a).is_empty() || or_text(b).is_empty() {
        return Ok(765.0);
    }
    let ([r, g, x], [s, h, y]) = (channels(a)?, channels(b)?);
    let m = (r + s) / 2.0;
    let square = |n: f64| n * n;
    Ok(((2.0 + m / 256.0) * square(r - s) + 4.0 * square(g - h) + (2.0 + (255.0 - m) / 256.0) * square(x - y)).sqrt())
}

/// The front left corner of a free spot, as near to the parts as it goes. Boxes are x0, y0, x1, y1.
pub fn room(boxes: &[Vec<f64>], bed: &[f64], size: &[f64], gap: f64) -> Res<Option<[f64; 2]>> {
    const EDGE: f64 = 8.0;
    const STEP: f64 = 4.0;
    let boxes: Option<Vec<[f64; 4]>> = boxes.iter().map(|b| b.first_chunk().copied()).collect();
    let (Some(boxes), &[across, deep, ..], &[w, d]) = (boxes, bed, size) else {
        return no("bad request");
    };
    let many = boxes.len() as f64;
    let middle = |i: usize| boxes.iter().map(|b| (b[i] + b[i + 2]) / 2.0).sum::<f64>() / many;
    let (mx, my) = (middle(0), middle(1));
    let spots = |most: f64| {
        let n = ((most - EDGE) / STEP).ceil().clamp(0.0, 10_000.0) as usize;
        (0..n).map(|i| EDGE + i as f64 * STEP)
    };
    let mut best: Option<(f64, [f64; 2])> = None;
    for x in spots(across - EDGE - w + 0.01) {
        for y in spots(deep - EDGE - d + 0.01) {
            let hits = |b: &[f64; 4]| x < b[2] + gap && x + w > b[0] - gap && y < b[3] + gap && y + d > b[1] - gap;
            if boxes.iter().any(hits) {
                continue;
            }
            let away = (x + w / 2.0 - mx).hypot(y + d / 2.0 - my);
            if best.is_none_or(|(b, _)| away < b) {
                best = Some((away, [x, y]));
            }
        }
    }
    Ok(best.map(|(_, at)| at))
}

/// Where the slicer really put it.
pub fn tower_in(path: &Path) -> Res {
    let broken = |e: &dyn std::fmt::Display| Fail::Broken(format!("the sliced file can't be read: {e}"));
    let mut z = zip::ZipArchive::new(File::open(path).map_err(|e| broken(&e))?).map_err(|e| broken(&e))?;
    let mut raw = vec![];
    if let Ok(f) = z.by_name("Metadata/plate_1.json") {
        f.take(50_000_000).read_to_end(&mut raw).map_err(|e| broken(&e))?;
    }
    let d: Value = serde_json::from_slice(&raw).unwrap_or_default();
    let all = d["bbox_objects"].as_array().map(Vec::as_slice).unwrap_or_default();
    let tower = all
        .iter()
        .find(|o| o["name"] == "wipe_tower")
        .and_then(|o| o["bbox"].as_array());
    Ok(tower.map_or(Value::Null, |b| {
        b.iter().map(|v| v.as_f64().map(|v| round(v, 1))).collect()
    }))
}
