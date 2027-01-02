//! A file that was sliced somewhere else: what it is for and what it needs, as its slicer wrote it down. Nothing in it is changed.

use crate::{colors, slice};
use md5::{Digest, Md5};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};
use studio3d_spools::{
    Fail, Res, no,
    py::{float, or_text, round, text},
};
use zip::ZipArchive;

const MOST_TEXT: u64 = 20_000_000;
const MOST_PICTURE: u64 = 10_000_000;
/// The longest list of moves that is still a real print.
const MOST_MOVES: u64 = 2_000_000_000;
/// How much of the moves is kept to read the settings written above them.
const HEAD: usize = 2_000_000;
type Zip = ZipArchive<File>;

/// Bambu Lab's own code for a printer, as a short name. None: not one this app knows.
pub fn model(code: &str) -> Option<&'static str> {
    match code {
        "N10" | "N10-V2" => Some("h3c"),
        "N2S" => Some("a1"),
        _ => None,
    }
}

fn open(path: &Path) -> Option<Zip> {
    ZipArchive::new(File::open(path).ok()?).ok()
}

fn bytes(z: &mut Zip, name: &str, most: u64) -> Option<Vec<u8>> {
    let f = z.by_name(name).ok().filter(|f| f.size() <= most)?;
    let mut out = vec![];
    f.take(most).read_to_end(&mut out).ok()?;
    Some(out)
}

fn words(z: &mut Zip, name: &str) -> Option<String> {
    String::from_utf8(bytes(z, name, MOST_TEXT)?).ok()
}

/// The numbers of the plates that were sliced.
fn plates(z: &Zip) -> Vec<i64> {
    let number = |n: &str| n.strip_prefix("Metadata/plate_")?.strip_suffix(".gcode")?.parse().ok();
    let mut all: Vec<i64> = z.file_names().flatten().filter_map(|n| number(&n)).collect();
    all.sort_unstable();
    all
}

/// Whether a 3MF holds printer instructions and no model. The name alone doesn't tell: browsers and phones change it.
pub fn is(path: &Path) -> bool {
    let Some(mut z) = open(path) else {
        return false;
    };
    !plates(&z).is_empty() && !words(&mut z, "3D/3dmodel.model").is_some_and(|m| m.contains("<object"))
}

/// What one plate of it needs. `which` is only asked for when the file has several.
pub fn read(path: &Path, which: Option<i64>) -> Res {
    let Some(mut z) = open(path) else {
        return no("that file can't be opened. Add it again, or save it again in the slicer");
    };
    let strange = |n: &str| n.starts_with('/') || n.contains(['\\', ':', '\0']) || n.split('/').any(|p| p == "..");
    if z.file_names().flatten().any(|n| strange(&n)) {
        return no("that file is put together in a way no slicer does, so it isn't used");
    }
    let all = plates(&z);
    let plate = match (which, &all[..]) {
        (_, []) => return no("that file is not sliced yet. Get it ready like any other model"),
        (None, [one]) => *one,
        (None, _) => return Ok(json!({"plates": all})),
        (Some(n), _) if all.contains(&n) => n,
        (Some(n), _) => return no(format!("that file has no sliced plate {n}")),
    };
    let about = |z: &mut Zip, name: &str| -> Value {
        let said = words(z, name);
        said.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    };
    let (set, flat) = (
        about(&mut z, "Metadata/project_settings.config"),
        about(&mut z, &format!("Metadata/plate_{plate}.json")),
    );
    let info = words(&mut z, slice::SLICE_INFO).unwrap_or_default();
    let doc = roxmltree::Document::parse(&info)
        .map_err(|_| Fail::Value("that file's slice information can't be read. Slice it again".into()))?;
    let mine = doc.descendants().find(|p| {
        let index = |m: &roxmltree::Node| m.attribute("key") == Some("index");
        p.has_tag_name("plate")
            && p.children().find(index).and_then(|m| m.attribute("value")) == Some(&plate.to_string())
    });
    let said = |k: &str| {
        let all = mine.iter().flat_map(|p| p.children());
        let hit = all
            .filter(|m| m.has_tag_name("metadata"))
            .find(|m| m.attribute("key") == Some(k));
        hit.and_then(|m| m.attribute("value")).unwrap_or_default().trim()
    };

    let moves = format!("Metadata/plate_{plate}.gcode");
    let (head, sum) = moves_of(&mut z, &moves)?;
    let kept = words(&mut z, &format!("{moves}.md5"));
    if kept.is_some_and(|k| !k.trim().eq_ignore_ascii_case(&sum)) {
        return no("that file was changed or damaged after it was sliced. Slice it again");
    }
    let wrote = |k: &str| {
        let mut lines = head.lines().filter_map(|l| l.strip_prefix("; ")?.split_once(" = "));
        lines.find(|(n, _)| *n == k).map_or("", |(_, v)| v.trim())
    };

    // The printer is named in three places. All must agree, and the moves themselves must say it.
    let code = said("printer_model_id");
    let named =
        [wrote("printer_model").to_string(), or_text(&set["printer_model"])].map(|n| n.replace("Bambu Lab ", ""));
    if named[0].is_empty() {
        return no("that file doesn't say which printer it was sliced for");
    }
    let short = |n: &String| Some(n.to_lowercase()).filter(|n| ["h3c", "a1"].contains(&n.as_str()));
    let Some(printer) = short(&named[0]) else {
        return no(format!(
            "that file was sliced for the {}. Bambuly prints on the H3C and the A1, and a sliced file only fits its own printer",
            named[0]
        ));
    };
    if (!code.is_empty() && model(code) != Some(&printer))
        || (!named[1].is_empty() && short(&named[1]).as_ref() != Some(&printer))
    {
        return no("that file names two different printers, so it isn't safe to print. Slice it again");
    }
    let sizes = [said("nozzle_diameters"), wrote("nozzle_diameter")];
    if let Some(other) = sizes
        .iter()
        .flat_map(|s| s.split(','))
        .map(str::trim)
        .find(|s| s.parse::<f64>().is_ok_and(|n| n != 0.4))
    {
        return no(format!(
            "that file was sliced for a {other} mm nozzle, and Bambuly prints with 0.4 mm"
        ));
    }

    let used = slice::usage(path, plate)?;
    let kinds: Vec<&str> = wrote("filament_type").split(';').collect();
    let mut colors = vec![];
    for f in &used {
        let material = or_text(&f["material"]).to_uppercase();
        if material.is_empty() {
            return no("that file doesn't say which filament it needs. Slice it again");
        }
        let at = f["filament"].as_i64().and_then(|n| usize::try_from(n - 1).ok());
        let moves = at
            .and_then(|n| kinds.get(n))
            .map(|m| m.trim_matches('"').to_uppercase());
        // a filament for supports is "PLA-S" in one place and "PLA" in the other
        if moves.is_some_and(|m| !material.starts_with(&m) && !m.starts_with(&material)) {
            return no(
                "that file names two different filaments for the same color, so it isn't safe to print. Slice it again",
            );
        }
        let color = colors::clean(&f["color"]).unwrap_or_else(|_| "#808080".into());
        colors.push(
            json!({"filament": f["filament"], "color": color, "material": material, "slot": null, "tuned_for": null,
                           "grams": round(float(&f["grams"]).unwrap_or(0.0), 2)}),
        );
    }
    if colors.is_empty() {
        return no("that file doesn't say which filament it needs. Slice it again");
    }
    let most = used.iter().filter_map(|f| f["filament"].as_i64()).max().unwrap_or(1);
    let known = set["filament_colour"].as_array().map_or(0, Vec::len) as i64;
    if !(1..=64).contains(&most) || used.iter().any(|f| f["filament"].as_i64().is_none_or(|n| n < 1)) {
        return no("that file's filament numbers can't be right. Slice it again");
    }

    let first = or_text(&colors[0]["material"]);
    let time = slice::said(&head, &first)
        .shift_remove("print_time")
        .or_else(|| Some(clock(said("prediction").parse().ok()?).into()));
    let grams: f64 = colors.iter().filter_map(|c| c["grams"].as_f64()).sum();

    let mut warnings = vec![];
    let bed = [wrote("curr_bed_type").to_string(), or_text(&set["curr_bed_type"])];
    let bed = bed.into_iter().find(|b| !b.is_empty()).unwrap_or_default();
    if !bed.is_empty() && !bed.to_lowercase().contains("textured pei") {
        warnings.push(format!(
            "This file was sliced for the {bed}, and Bambuly expects the textured PEI plate. Put the right one on, or slice it again."
        ));
    }
    let flow = mine
        .iter()
        .flat_map(|p| p.children())
        .filter(|f| f.has_tag_name("filament"));
    if flow
        .filter_map(|f| f.attribute("volume_type"))
        .any(|v| !v.is_empty() && v != "Standard")
    {
        warnings.push("This file was sliced for high flow hotends. Check that the printer has them in.".into());
    }
    let mut materials: Vec<String> = vec![];
    for c in &colors {
        let m = text(&c["material"]);
        if !materials.contains(&m) {
            materials.push(m);
        }
    }
    let picture =
        bytes(&mut z, &format!("Metadata/plate_{plate}.png"), MOST_PICTURE).filter(|p| p.starts_with(b"\x89PNG"));
    Ok(json!({
        "plate": plate, "plates": all, "printer": printer, "colors": colors, "filaments_in_file": most.max(known).min(64),
        "material": materials.join(" and "), "size_mm": size_of(&flat, &head),
        "slice": {"sliced": true, "filament_g": round(grams, 2), "print_time": time, "slicer": slicer(&doc)},
        "settings": {"process": or_text(&set["print_settings_id"]), "filament": names(&set["filament_settings_id"])},
        "warnings": warnings, "picture": picture.is_some(),
    }))
}

/// The start of the moves, and the sum of all of them. Reading it whole also finds a file cut short.
fn moves_of(z: &mut Zip, name: &str) -> Res<(String, String)> {
    let damaged =
        |_: io::Error| Fail::Value("that file is damaged, probably cut short on the way. Add it again".into());
    let mut f = z.by_name(name).map_err(|e| damaged(e.into()))?;
    if f.size() > MOST_MOVES {
        return no("that file is too big to be a real print");
    }
    let (mut head, mut sum, mut all, mut part) = (vec![], Md5::new(), 0_u64, vec![0; 1 << 16]);
    loop {
        let n = f.read(&mut part).map_err(damaged)?;
        if n == 0 {
            break;
        }
        all += n as u64;
        if all > MOST_MOVES {
            return no("that file is too big to be a real print");
        }
        sum.update(&part[..n]);
        head.extend_from_slice(&part[..n.min(HEAD - head.len().min(HEAD))]);
    }
    if all == 0 {
        return no("that file has no instructions for the printer in it. Slice it again");
    }
    let sum = sum.finalize().iter().map(|b| format!("{b:02X}")).collect();
    Ok((String::from_utf8_lossy(&head).into_owned(), sum))
}

/// The picture its slicer made of a plate.
pub fn picture(path: &Path, plate: i64) -> Option<Vec<u8>> {
    bytes(&mut open(path)?, &format!("Metadata/plate_{plate}.png"), MOST_PICTURE)
}

fn names(v: &Value) -> String {
    let all = v.as_array().into_iter().flatten().map(or_text);
    all.collect::<Vec<_>>().join(", ")
}

/// Width, depth and height of the models, without the tower that keeps colors clean.
fn size_of(flat: &Value, head: &str) -> Vec<f64> {
    let boxes = flat["bbox_objects"].as_array().into_iter().flatten();
    let boxes = boxes.filter(|o| o["name"] != "wipe_tower");
    let all: Vec<[f64; 4]> = boxes
        .filter_map(|o| serde_json::from_value(o["bbox"].clone()).ok())
        .collect();
    let high = head
        .lines()
        .find_map(|l| l.strip_prefix("; max_z_height:")?.trim().parse().ok());
    let (Some(high), false) = (high, all.is_empty()) else {
        return vec![];
    };
    let [l, f, r, b] = all.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |a, x| {
        [a[0].min(x[0]), a[1].min(x[1]), a[2].max(x[2]), a[3].max(x[3])]
    });
    [r - l, b - f, high].map(|n| round(n, 1)).into()
}

/// Who sliced it. OrcaSlicer also names the Bambu Studio version it behaves like.
fn slicer(doc: &roxmltree::Document) -> Value {
    let said = |k: &str| {
        let hit = doc
            .descendants()
            .find(|n| n.has_tag_name("header_item") && n.attribute("key") == Some(k));
        hit.and_then(|n| n.attribute("value"))
            .filter(|v| !v.is_empty() && v.len() < 40)
    };
    if let Some(v) = said("OrcaSlicer-Version") {
        return format!("OrcaSlicer {v}").into();
    }
    said("X-BBL-Client-Version").map_or(Value::Null, |v| format!("Bambu Studio {v}").into())
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s}s"),
        (h, m, s) => format!("{h}h {m}m {s}s"),
    }
}
