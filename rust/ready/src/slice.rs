//! Slicing with Bambu Studio, without its window, and reading what came out.

use crate::{
    colors::{room, tower_in},
    plate::Plate,
    program::{run, tail},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::HashMap,
    env,
    f64::consts::PI,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf, absolute},
    process::Command,
    sync::LazyLock,
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, float, int, round, text, truthy},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const SLICE_INFO: &str = "Metadata/slice_info.config";
const MOST_INFO: u64 = 5_000_000;
/// grams in a cubic centimeter
const WEIGHS: [(&str, f64); 7] = [
    ("PLA", 1.24),
    ("PETG", 1.27),
    ("ABS", 1.04),
    ("ASA", 1.07),
    ("TPU", 1.21),
    ("NYLON", 1.14),
    ("RESIN", 1.10),
];

/// Like PLA when it isn't known.
pub fn weight(material: &str) -> f64 {
    let material = material.to_uppercase();
    WEIGHS.iter().find(|(m, _)| *m == material).map_or(1.24, |w| w.1)
}

fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

/// Bambu Studio on this computer, or the copy inside the container.
pub fn studio(ctx: &Ctx) -> Option<PathBuf> {
    let exe = env::var_os("STUDIO3D_BAMBU").filter(|v| !v.is_empty()).map_or_else(
        || PathBuf::from("/Applications/BambuStudio.app/Contents/MacOS/BambuStudio"),
        PathBuf::from,
    );
    (ctx.bambu.is_some() && exe.exists()).then_some(exe)
}

fn no_slicer() -> Value {
    let why = if Path::new("/.dockerenv").exists() {
        "This machine can't make the final print file, because Bambu Lab has no Bambu Studio for its processor."
    } else {
        "Bambu Studio was not found on this computer."
    };
    json!({"sliced": false, "reason": why})
}

/// The printer's instructions in a sliced file; nothing when there are none.
pub fn gcode(path: &Path) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Metadata/plate_\d+\.gcode$").expect("a pattern"));
    let read = || -> Option<Vec<u8>> {
        let mut z = ZipArchive::new(File::open(path).ok()?).ok()?;
        let name = z.file_names().flatten().find(|n| NAME.is_match(n)).map(String::from)?;
        let mut all = vec![];
        z.by_name(&name).ok()?.read_to_end(&mut all).ok()?;
        Some(all)
    };
    let all = read().unwrap_or_default();
    String::from_utf8(all)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).replace(char::REPLACEMENT_CHARACTER, ""))
}

/// Print time and filament, from what the slicer wrote about them. Each slicer says it another way.
pub fn said(text: &str, material: &str) -> Obj {
    static GRAMS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        [
            r"total filament weight \[g\]\s*[:=]\s*([\d., ]+)",
            r"filament used \[g\]\s*[:=]\s*([\d., ]+)",
            r"(?:total filament length \[mm\]|filament used \[mm\])\s*[:=]\s*([\d., ]+)",
        ]
        .map(|p| Regex::new(p).expect("a pattern"))
    });
    static TIME: LazyLock<[Regex; 4]> = LazyLock::new(|| {
        [
            r"estimated printing time \(normal mode\)\s*=\s*(.+)",
            r"total estimated time:\s*(.+?)[;\n]", // with heating and preparation, as Bambu Studio shows it
            r"model printing time:\s*(.+?)[;\n]",
            r";TIME:(\d+)",
        ]
        .map(|p| Regex::new(p).expect("a pattern"))
    });
    // one number for each color
    let total = |p: &Regex| -> Option<f64> {
        let all = p.captures(text)?;
        let each = all[1].split([',', ' ']).filter_map(|n| n.parse::<f64>().ok());
        Some(each.fold(0.0, |a, b| a + b))
    };
    let mut out = Obj::new();
    // the weight is 0 when the slicer doesn't know how heavy the filament is; its length is known then
    if let Some(g) = GRAMS[..2].iter().filter_map(total).find(|g| *g > 0.0) {
        out.insert("filament_g".into(), json!(round(g, 2)));
    } else if let Some(mm) = total(&GRAMS[2]) {
        let weighs = weight(material);
        let across: f64 = 1.75 / 2.0;
        out.insert(
            "filament_g".into(),
            json!(round(mm * PI * across.powi(2) / 1000.0 * weighs, 2)),
        );
    }
    if let Some(c) = TIME.iter().find_map(|p| p.captures(text)) {
        let v = c[1].trim();
        let v = match v.parse::<u64>() {
            Ok(n) if v.bytes().all(|b| b.is_ascii_digit()) => format!("{n} s"),
            _ => v.into(),
        };
        out.insert("print_time".into(), json!(v));
    }
    out
}

/// Filament a sliced file will use: `[{filament, material, color, grams}]`, from the slicer's own numbers.
pub fn usage(path: &Path, plate: i64) -> Res<Vec<Value>> {
    let file = File::open(path).map_err(|e| Fail::NoFile(format!("{}: {e}", path.display())))?;
    let mut z = ZipArchive::new(file).map_err(broken)?;
    let Ok(f) = z.by_name(SLICE_INFO) else {
        return no("that file has not been sliced");
    };
    if f.size() > MOST_INFO {
        return no("that file's slice information is too big to be real");
    }
    let mut info = String::new();
    f.take(MOST_INFO).read_to_string(&mut info).map_err(broken)?;
    if info.contains("<!DOCTYPE") || info.contains("<!ENTITY") {
        return no("that file's slice information is not from a slicer");
    }
    let doc = roxmltree::Document::parse(&info).map_err(broken)?;
    for p in doc.descendants().filter(|n| n.has_tag_name("plate")) {
        let index = p
            .descendants()
            .find(|m| m.has_tag_name("metadata") && m.attribute("key") == Some("index"));
        if index.map_or(Some("1"), |m| m.attribute("value")) != Some(&plate.to_string()) {
            continue;
        }
        return p
            .descendants()
            .filter(|n| n.has_tag_name("filament"))
            .map(|f| {
                let used = f.attribute("used_g").filter(|v| !v.is_empty()).unwrap_or("0");
                match (f.attribute("id").and_then(|v| int(&json!(v))), float(&json!(used))) {
                    (Some(n), Some(g)) => Ok(json!({"filament": n, "material": f.attribute("type"), "color": f.attribute("color"), "grams": g})),
                    _ => no("that file's slice information can't be read"),
                }
            })
            .collect();
    }
    no(format!("that file has no sliced plate {plate}"))
}

fn inside(path: &Path, name: &str) -> Option<String> {
    let mut z = ZipArchive::new(File::open(path).ok()?).ok()?;
    let f = z.by_name(name).ok().filter(|f| f.size() <= MOST_INFO)?;
    let mut out = String::new();
    f.take(MOST_INFO).read_to_string(&mut out).ok()?;
    Some(out)
}

/// What stands on the plate of a sliced file, by the numbers the printer knows each model by, so one can be left out while it
/// prints: `[{id, name, box}]`. Nothing when the print has one model, or too many for the printer to tell apart.
/// The printer goes by the labels in the G-code. The box list beside it has the names but numbers of its own, so the two are
/// matched by where each model is printed.
pub fn objects(path: &Path) -> Vec<Value> {
    labels(path).unwrap_or_default()
}

fn labels(path: &Path) -> Option<Vec<Value>> {
    let flat: Value = serde_json::from_str(&inside(path, "Metadata/plate_1.json")?).ok()?;
    let mut z = ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut lines = BufReader::new(z.by_name("Metadata/plate_1.gcode").ok()?).lines().map_while(Result::ok);
    let ids: Vec<i64> = lines
        .by_ref()
        .take(200)
        .find_map(|l| l.strip_prefix("; model label id:").map(str::to_string))?
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    if ids.len() < 2 {
        return None;
    }
    // where each one is first laid down: [left, front, right, back]
    let mut at: HashMap<i64, [f64; 4]> = HashMap::new();
    let (mut now, mut x, mut y, mut layers) = (None, 0.0, 0.0, 0);
    for l in lines {
        if let Some(id) = l.strip_prefix("; start printing object, unique label id:") {
            now = id.trim().parse::<i64>().ok();
        } else if l.starts_with("; stop printing object") {
            now = None;
        } else if l.starts_with("; CHANGE_LAYER") {
            layers += 1;
            if layers > 1 && at.len() == ids.len() {
                break;
            }
        } else if ["G0 ", "G1 ", "G2 ", "G3 "].iter().any(|g| l.starts_with(g)) {
            let mut lays = false;
            for w in l.split(';').next().unwrap_or_default().split_whitespace().skip(1) {
                let n = w.get(1..).and_then(|n| n.parse::<f64>().ok());
                match (w.as_bytes()[0], n) {
                    (b'X', Some(n)) => x = n,
                    (b'Y', Some(n)) => y = n,
                    (b'E', Some(n)) => lays = n > 0.0,
                    _ => {}
                }
            }
            if let (Some(id), true) = (now, lays) {
                let b = at.entry(id).or_insert([x, y, x, y]);
                *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            }
        }
    }
    let boxes = flat["bbox_objects"].as_array()?;
    let middle = |b: &[f64]| ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let mut out = vec![];
    for id in ids {
        let Some(b) = at.get(&id) else { continue };
        let (mx, my) = middle(b);
        let near = boxes
            .iter()
            .filter_map(|o| {
                let v: Vec<f64> = o["bbox"].as_array()?.iter().filter_map(Value::as_f64).collect();
                let (ox, oy) = (v.len() == 4).then(|| middle(&v))?;
                Some(((ox - mx).hypot(oy - my), o))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        out.push(json!({"id": id, "name": near.1["name"], "box": near.1["bbox"]}));
    }
    Some(out)
}

/// Bambu Studio's command line leaves the printer model blank in the file; its window fills it in. So do we.
pub fn name_printer(path: &Path, code: &str) -> Res<()> {
    let blank = r#"key="printer_model_id" value=""#;
    let empty = format!("{blank}\"");
    let mut z = ZipArchive::new(File::open(path).map_err(broken)?).map_err(broken)?;
    let mut info = vec![];
    if let Ok(mut f) = z.by_name(SLICE_INFO) {
        f.read_to_end(&mut info).map_err(broken)?;
    }
    let info = String::from_utf8_lossy(&info);
    if code.is_empty() || !info.contains(&empty) {
        return Ok(());
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let mut out = ZipWriter::new(File::create(&new).map_err(broken)?);
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(broken)?;
        if f.name().is_ok_and(|n| n == SLICE_INFO) {
            drop(f);
            out.start_file(SLICE_INFO, SimpleFileOptions::default())
                .map_err(broken)?;
            out.write_all(info.replace(&empty, &format!("{blank}{code}\"")).as_bytes())
                .map_err(broken)?;
        } else {
            out.raw_copy_file(f).map_err(broken)?;
        }
    }
    out.finish().map_err(broken)?.sync_all().map_err(broken)?;
    fs::rename(&new, path).map_err(broken)
}

/// What one run of the slicer is about.
pub struct Job<'a> {
    pub ctx: &'a Ctx,
    pub dir: &'a Path,
    pub printer: &'a Value,
    pub seconds: f64,
}

struct Slicer {
    exe: PathBuf,
    dir: PathBuf,
    machine: String,
    process: String,
    /// How its last run ended, for the activity log.
    exit: Cell<i32>,
}

impl Slicer {
    fn failed(&self, why: &str) -> Value {
        json!({"sliced": false, "reason": why, "exit": self.exit.get()})
    }

    /// Gives back the instructions it made. Our own way up is kept.
    fn go(&self, model: &Path, filaments: &[String], to: &Path, arrange: &str, seconds: f64) -> Result<String, String> {
        fs::remove_file(to).ok(); // never take an old one for the new one
        let mut cmd = Command::new(&self.exe);
        cmd.args(["--load-settings", &format!("{};{}", self.machine, self.process)]);
        cmd.args(["--load-filaments", &filaments.join(";")]);
        cmd.args(["--arrange", arrange, "--orient", "0", "--slice", "0", "--export-3mf"])
            .arg(to)
            .arg(model);
        cmd.current_dir(&self.dir); // it drops a result.json where it runs
        let (exit, last) = run(&mut cmd, seconds);
        self.exit.set(exit);
        let text = gcode(to);
        if text.is_empty() {
            fs::remove_file(to).ok();
            let last = if last.is_empty() {
                "Bambu Studio made no print file."
            } else {
                &last
            };
            return Err(tail(last, 500).into());
        }
        Ok(text)
    }

    /// Asks for the small tower at this place.
    fn tower_at(&self, at: [f64; 2]) -> Res<()> {
        let raw = fs::read(&self.process).map_err(broken)?;
        let mut d: Obj = serde_json::from_slice(&raw).map_err(broken)?;
        for (k, v) in ["wipe_tower_x", "wipe_tower_y"].iter().zip(at) {
            d.insert((*k).into(), json!([format!("{v:.1}")]));
        }
        fs::write(&self.process, Value::from(d).to_string()).map_err(broken)
    }
}

/// Its settings, written for the slicer, and the filament file. None when there is no slicer here.
fn ready(job: &Job, preset: &Value) -> Res<Option<(Slicer, String)>> {
    let Some(exe) = studio(job.ctx) else {
        return Ok(None);
    };
    let dir = absolute(job.dir).map_err(broken)?;
    let asked = json!({"printer_key": job.printer, "preset": preset, "out_dir": dir});
    let at = studio3d_settings::call(
        job.ctx,
        "settings.write_slicer_profiles",
        asked.as_object().expect("made here"),
    )?;
    let slicer = Slicer {
        exe,
        dir,
        machine: text(&at["machine"]),
        process: text(&at["process"]),
        exit: Cell::new(0),
    };
    Ok(Some((slicer, text(&at["filament"]))))
}

fn name(job: &Job, out: &Path) -> Res<()> {
    let asked = json!({"printer_key": job.printer});
    let code = studio3d_settings::call(job.ctx, "settings.model_id", asked.as_object().expect("made here"))?;
    name_printer(out, code.as_str().unwrap_or_default())
}

/// Slices the job's one model in one filament.
pub fn one(job: &Job, preset: &Value) -> Res {
    let Some((slicer, filament)) = ready(job, preset)? else {
        return Ok(no_slicer());
    };
    let out = slicer.dir.join("print.gcode.3mf");
    let text = match slicer.go(&slicer.dir.join("print.stl"), &[filament], &out, "1", job.seconds) {
        Ok(text) => text,
        Err(why) => return Ok(slicer.failed(&why)),
    };
    name(job, &out)?;
    let mut made = Obj::new();
    made.insert("sliced".into(), json!(true));
    made.extend(said(&text, preset["material"].as_str().unwrap_or_default()));
    Ok(made.into())
}

/// `boxes` are the places of the parts, `spot` the free one for the small tower that keeps the colors clean.
pub struct Colored<'a> {
    pub main: &'a Value,
    pub presets: &'a Value,
    pub hues: &'a Value,
    pub boxes: Vec<Vec<f64>>,
    pub spot: Option<[f64; 2]>,
    /// the settings of each thing on the plate, where it has its own
    pub own: &'a [Obj],
}

/// Slices the job's plate in several colors, exactly as laid out. Then once more in one color, to say what the colors cost.
pub fn colored(job: &Job, c: &Colored) -> Res {
    let Some((slicer, _)) = ready(job, c.main)? else {
        return Ok(no_slicer());
    };
    let asked = json!({"presets": c.presets, "colors": c.hues, "out_dir": slicer.dir});
    let each = studio3d_settings::call(
        job.ctx,
        "settings.write_filaments",
        asked.as_object().expect("made here"),
    )?;
    let each: Vec<String> = each.as_array().into_iter().flatten().map(text).collect();
    let bed = studio3d_settings::bed(job.ctx, job.printer)?;
    let (plate, out) = (slicer.dir.join("plate.3mf"), slicer.dir.join("print.gcode.3mf"));
    let numbers = |v: &Value| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(float).collect() };
    let slice = |at: Option<[f64; 2]>| -> Res<Result<(String, Vec<f64>), String>> {
        if let Some(at) = at {
            slicer.tower_at(at)?;
        }
        Ok(match slicer.go(&plate, &each, &out, "0", job.seconds) {
            Ok(text) => Ok((text, numbers(&tower_in(&out)?))),
            Err(why) => Err(why),
        })
    };
    let sliced = slice(c.spot)?;
    let sliced = match sliced {
        Ok((_, tower)) if touches(&tower, &c.boxes, &bed) => {
            // it came out bigger than the spot
            let size = [tower[2] - tower[0] + 8.0, tower[3] - tower[1] + 8.0];
            match room(&c.boxes, &bed, &size, 6.0)? {
                None => Err("There is no room left for the small tower that keeps the colors clean. Make space on the plate.".into()),
                again => match slice(again)? {
                    Ok((_, tower)) if touches(&tower, &c.boxes, &bed) => {
                        Err("The small tower that keeps the colors clean doesn't fit beside the parts. Make space on the plate.".into())
                    }
                    other => other,
                },
            }
        }
        other => other,
    };
    let (text, tower) = match sliced {
        Ok(done) => done,
        Err(why) => {
            fs::remove_file(&out).ok();
            return Ok(slicer.failed(&why));
        }
    };
    name(job, &out)?;
    let material = c.main["material"].as_str().unwrap_or_default();
    let mut made = Obj::new();
    made.insert("sliced".into(), json!(true));
    made.extend(said(&text, material));
    let grams = usage(&out, 1)?;
    let grams = grams.iter().map(|u| {
        (
            u["filament"].to_string(),
            json!(round(float(&u["grams"]).unwrap_or(0.0), 2)),
        )
    });
    made.insert("grams".into(), grams.collect::<Obj>().into());
    if let [x, y, x2, y2] = tower[..] {
        made.insert(
            "tower".into(),
            json!({"x": x, "y": y, "width": round(x2 - x, 1), "depth": round(y2 - y, 1)}),
        );
        let mut cost = Obj::new();
        cost.insert("changes".into(), json!(text.matches("\n; CP TOOLCHANGE START").count()));
        // without it the print is ready all the same; only the comparison is missing
        if let Some((minutes, grams)) = plain(&slicer, &plate, c.own, &each, material).and_then(|p| more(&made, &p)) {
            cost.insert("minutes".into(), json!(minutes));
            cost.insert("grams".into(), json!(grams));
        }
        made.insert("cost".into(), cost.into());
    }
    for f in each {
        fs::remove_file(f).ok();
    }
    Ok(made.into())
}

/// The same plate in the first filament only.
fn plain(slicer: &Slicer, plate: &Path, own: &[Obj], each: &[String], material: &str) -> Option<Obj> {
    let (one, to) = (slicer.dir.join("one-color.3mf"), slicer.dir.join("one-color.gcode.3mf"));
    let wrote = Plate::read(plate).and_then(|mut p| {
        p.settings = own.to_vec();
        p.write(&one, [0.0; 3], true)
    });
    let text = wrote
        .ok()
        .and_then(|()| slicer.go(&one, &each[..1], &to, "0", 120.0).ok());
    fs::remove_file(one).ok();
    fs::remove_file(to).ok();
    text.map(|t| said(&t, material))
}

fn more(made: &Obj, plain: &Obj) -> Option<(i64, f64)> {
    let time = |d: &Obj| d.get("print_time").and_then(Value::as_str).map(seconds);
    let grams = |d: &Obj| d.get("filament_g").and_then(Value::as_f64);
    let minutes = (time(made)? - time(plain)?) as f64 / 60.0;
    Some((minutes.round_ties_even() as i64, round(grams(made)? - grams(plain)?, 1)))
}

/// "1h 5m 3s" as seconds
fn seconds(said: &str) -> i64 {
    static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+)\s*([dhms])").expect("a pattern"));
    let each = PART.captures_iter(said).map(|c| {
        let one = match &c[2] {
            "d" => 86400,
            "h" => 3600,
            "m" => 60,
            _ => 1,
        };
        c[1].parse::<i64>().unwrap_or(0) * one
    });
    each.sum()
}

/// The tower stands on a part, or over the edge. No tower touches nothing.
fn touches(t: &[f64], boxes: &[Vec<f64>], bed: &[f64]) -> bool {
    let [x, y, x2, y2] = *t else { return false };
    x < 0.0
        || y < 0.0
        || x2 > bed[0]
        || y2 > bed[1]
        || boxes.iter().any(|b| x < b[2] && x2 > b[0] && y < b[3] && y2 > b[1])
}

/// Runs one of these by its Python name.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Option<Res> {
    let get = |k: &str| studio3d_spools::py::at(a, k);
    let numbers = |v: &Value| -> Vec<f64> { v.as_array().into_iter().flatten().filter_map(float).collect() };
    let path = |k| PathBuf::from(text(get(k)));
    let dir = path("job");
    let job = Job {
        ctx,
        dir: &dir,
        printer: get("printer"),
        seconds: float(get("timeout")).unwrap_or(300.0),
    };
    Some(match name {
        "pipeline.slice_job" => one(&job, get("preset")),
        "pipeline.slice_plate" => {
            let spot = get("spot");
            let c = Colored {
                own: &[],
                main: get("main"),
                presets: get("presets"),
                hues: get("hues"),
                boxes: get("boxes").as_array().into_iter().flatten().map(numbers).collect(),
                spot: truthy(spot).then(|| numbers(spot)).and_then(|s| s.try_into().ok()),
            };
            colored(&job, &c)
        }
        "pipeline._name_printer" => {
            name_printer(&path("path"), get("code").as_str().unwrap_or_default()).map(|()| Value::Null)
        }
        "slicer._parse_gcode_text" => Ok(said(&text(get("text")), &text(get("material"))).into()),
        "api.usage_in_file" => usage(&path("path"), int(get("plate")).unwrap_or(1)).map(Value::from),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_are_known_by_the_labels_in_the_gcode() {
        let path = env::temp_dir().join(format!("labels-{}.3mf", std::process::id()));
        let mut z = ZipWriter::new(File::create(&path).unwrap());
        for (name, body) in [
            (
                "Metadata/plate_1.json",
                r#"{"bbox_objects":[{"id":37,"name":"Left","bbox":[0,0,10,10]},{"id":38,"name":"Right","bbox":[50,0,60,10]}]}"#,
            ),
            (
                "Metadata/plate_1.gcode",
                "; model label id: 8,12\n; CHANGE_LAYER\n\
                 ; start printing object, unique label id: 8\nG1 X51 Y1 F9\nG1 X59 Y9 E.2\n; stop printing object, unique label id: 8\n\
                 G1 X0 Y0 E1\n\
                 ; start printing object, unique label id: 12\nG1 X1 Y1\nG1 X9 Y9 E.2\n; stop printing object, unique label id: 12\n",
            ),
        ] {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        let found = objects(&path);
        fs::remove_file(&path).unwrap();
        assert_eq!(found[0]["id"], 8);
        assert_eq!(found[0]["name"], "Right");
        assert_eq!(found[1]["id"], 12);
        assert_eq!(found[1]["box"], json!([0, 0, 10, 10]));
    }
}
