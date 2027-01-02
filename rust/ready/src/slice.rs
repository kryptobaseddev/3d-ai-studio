//! Slicing with Bambu Studio or OrcaSlicer, without their windows, and reading what came out.

use crate::{
    colors::{room, tower_in},
    orca,
    plate::Plate,
    program::{ask, run, tail},
    steps::{self, Step, Turn},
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
    sync::{LazyLock, Mutex, PoisonError},
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, float, int, round, text, truthy},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(crate) const SLICE_INFO: &str = "Metadata/slice_info.config";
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

pub(crate) fn broken(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

/// The slicers the app works with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bambu,
    Orca,
}

impl Kind {
    /// From what was asked for, which may be nothing.
    pub fn named(v: &Value) -> Res<Option<Self>> {
        if !truthy(v) {
            return Ok(None);
        }
        match text(v).to_lowercase().replace(['-', '_', ' '], "").as_str() {
            "bambustudio" => Ok(Some(Self::Bambu)),
            "orcaslicer" => Ok(Some(Self::Orca)),
            _ => no("the slicer is bambustudio or orcaslicer"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Bambu => "bambustudio",
            Self::Orca => "orcaslicer",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Bambu => "Bambu Studio",
            Self::Orca => "OrcaSlicer",
        }
    }

    pub fn exe(self, ctx: &Ctx) -> Option<PathBuf> {
        match self {
            Self::Bambu => studio(ctx),
            Self::Orca => orca::exe(ctx),
        }
    }
}

/// Which version of a slicer this is, as it says itself. Asked once.
pub fn version(exe: &Path) -> Option<String> {
    static KNOWN: Mutex<Vec<(PathBuf, String)>> = Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, v)) = known.iter().find(|(p, _)| p == exe) {
        return Some(v.clone());
    }
    let said = ask(Command::new(exe).arg("--help"), None, 20.0).ok()??;
    let said = String::from_utf8_lossy(&said.out).into_owned();
    let (_, v) = said.lines().next()?.trim_end_matches(':').rsplit_once('-')?;
    let v = Some(v)
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))?
        .to_string();
    known.push((exe.into(), v.clone()));
    Some(v)
}

/// Bambu Studio on this computer, or the copy inside the container.
pub fn studio(ctx: &Ctx) -> Option<PathBuf> {
    let exe = env::var_os("STUDIO3D_BAMBU").filter(|v| !v.is_empty()).map_or_else(
        || PathBuf::from("/Applications/BambuStudio.app/Contents/MacOS/BambuStudio"),
        PathBuf::from,
    );
    (ctx.bambu.is_some() && exe.exists()).then_some(exe)
}

fn no_slicer(kind: Kind) -> Value {
    let why = if kind == Kind::Orca {
        "OrcaSlicer is not set up on this computer."
    } else if Path::new("/.dockerenv").exists() {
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
pub fn objects(path: &Path, plate: i64) -> Vec<Value> {
    labels(path, plate).unwrap_or_default()
}

fn labels(path: &Path, plate: i64) -> Option<Vec<Value>> {
    let flat: Value = serde_json::from_str(&inside(path, &format!("Metadata/plate_{plate}.json"))?).ok()?;
    let mut z = ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut lines = BufReader::new(z.by_name(&format!("Metadata/plate_{plate}.gcode")).ok()?)
        .lines()
        .map_while(Result::ok);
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
    drop(z);
    let named = info.replace(&empty, &format!("{blank}{code}\""));
    replace(path, |name, out| {
        if name == SLICE_INFO {
            out.write_all(named.as_bytes())?;
        }
        Ok(name == SLICE_INFO)
    })
}

/// Writes a zip again with some of its files new. `with` says whether it wrote one; the others are copied as they are.
pub(crate) fn replace(path: &Path, with: impl Fn(&str, &mut dyn Write) -> std::io::Result<bool>) -> Res<()> {
    let mut z = ZipArchive::new(File::open(path).map_err(broken)?).map_err(broken)?;
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let mut out = ZipWriter::new(File::create(&new).map_err(broken)?);
    for i in 0..z.len() {
        let f = z.by_index_raw(i).map_err(broken)?;
        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
        let mut text = vec![];
        if with(&name, &mut text).map_err(broken)? {
            drop(f);
            out.start_file(name, SimpleFileOptions::default()).map_err(broken)?;
            out.write_all(&text).map_err(broken)?;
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
    pub with: Kind,
}

struct Slicer {
    kind: Kind,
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
        let result = self.dir.join("result.json"); // it drops this where it runs
        fs::remove_file(to).ok(); // never take an old one for the new one
        fs::remove_file(&result).ok();
        let mut cmd = Command::new(&self.exe);
        if self.kind == Kind::Orca {
            // its own folder, so it reads nothing of a person's setup, and needs none
            cmd.arg("--datadir").arg(env::temp_dir().join("bambuly-orcaslicer"));
        }
        cmd.args(["--load-settings", &format!("{};{}", self.machine, self.process)]);
        cmd.args(["--load-filaments", &filaments.join(";")]);
        cmd.args(["--arrange", arrange, "--orient", "0", "--slice", "0", "--export-3mf"])
            .arg(to)
            .arg(model);
        cmd.current_dir(&self.dir);
        let (exit, last) = run(&mut cmd, seconds);
        self.exit.set(exit);
        if self.kind == Kind::Orca {
            fs::remove_file(self.dir.join("00000.log")).ok();
        }
        let text = gcode(to);
        if text.is_empty() {
            fs::remove_file(to).ok();
            let said = fs::read(&result).ok().and_then(|b| serde_json::from_slice(&b).ok());
            return Err(why_not(self.kind, exit, &said.unwrap_or_default(), &last));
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

impl Slicer {
    /// Which slicer and version made this file, and what the time goes to, for the ones that say so.
    fn did(&self, out: &Path, colors: bool) -> Obj {
        let mut made = Obj::new();
        let name = self.kind.name();
        let by = version_in(out, self.kind).map_or_else(|| name.into(), |v| format!("{name} {v}"));
        made.insert("slicer".into(), by.into());
        let said = fs::read(self.dir.join("result.json")).ok();
        let said: Value = said.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let parts = time_parts(&said["sliced_plates"][0]["feature_type_times"], colors);
        if !parts.is_empty() {
            made.insert("time_parts".into(), parts.into());
        }
        made
    }
}

/// The version a sliced file says it was made with.
fn version_in(path: &Path, kind: Kind) -> Option<String> {
    let key = match kind {
        Kind::Bambu => "X-BBL-Client-Version",
        Kind::Orca => "OrcaSlicer-Version",
    };
    let mut z = ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut info = String::new();
    let f = z.by_name(SLICE_INFO).ok()?;
    f.take(MOST_INFO).read_to_string(&mut info).ok()?;
    let doc = roxmltree::Document::parse(&info).ok()?;
    let said = doc.descendants().find(|n| n.attribute("key") == Some(key))?;
    Some(said.attribute("value")?.into())
}

/// What the print time goes to, longest first: `[{what, seconds}]`. `colors`: it has more than one.
fn time_parts(said: &Value, colors: bool) -> Vec<Value> {
    let mut all: Vec<(&str, f64)> = vec![];
    for (k, v) in said.as_object().into_iter().flatten() {
        let what = match k.as_str() {
            "Travel" => continue, // counted a second time, under Undefined and Custom
            "Inner wall" | "Outer wall" | "Overhang wall" => "Walls",
            "Sparse infill" => "Infill",
            "Bottom surface"
            | "Top surface"
            | "Internal solid infill"
            | "Gap infill"
            | "Bridge"
            | "Internal Bridge" => "Solid layers",
            "Support" | "Support interface" | "Support transition" => "Supports",
            "Ironing" | "Support ironing" => "Ironing",
            "Flush" | "Prime tower" if colors => "Color changes",
            "Custom" | "Flush" => "Start and finish",
            "Undefined" => "Moving",
            "Skirt" | "Brim" => "Brim",
            _ => "Other",
        };
        let s = v.as_f64().unwrap_or(0.0);
        match all.iter_mut().find(|(w, _)| *w == what) {
            Some(x) => x.1 += s,
            None => all.push((what, s)),
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    let all = all.into_iter().filter(|(_, s)| *s >= 1.0);
    all.map(|(what, s)| json!({"what": what, "seconds": round(s, 0)}))
        .collect()
}

/// Why it made no file, in words a person can use. Both slicers give the same numbers; `said` is their result.json.
fn why_not(kind: Kind, exit: i32, said: &Value, last: &str) -> String {
    let name = kind.name();
    let code = match said["return_code"].as_i64() {
        Some(c) if c != 0 => c as i32,
        _ if (128..256).contains(&exit) => exit - 256,
        _ => exit,
    };
    // what it says itself; for these it is about the model, and not only the name of the error
    let own = said["error_string"].as_str().unwrap_or_default().trim();
    let own = own.split("\n").next().unwrap_or_default();
    // a failed slice is only called that there; what was wrong is the last plain line it wrote
    let line = last.lines().map(str::trim).rfind(|l| {
        let noise = ["[", "run found error", "error: XDG", "Error: XDG"];
        !l.is_empty() && !noise.iter().any(|n| l.starts_with(n))
    });
    let own = line.filter(|_| code == -100).unwrap_or(own);
    let known = match code {
        -14 => "This print needs more memory than there is. Make it smaller or simpler.",
        -17 | -61 => "These settings or this filament don't go with this printer and its plate.",
        -21 => "The parts don't all fit on the plate.",
        -50 => {
            "There is nothing to print on the plate. The model may be too small or too thin, or lie outside the plate."
        }
        -52 => "Part of the model is outside the area this printer can reach. Move it or make it smaller.",
        -58 | -59 => "This model has too much detail to slice. Simplify it first.",
        -62 => "These filaments need heat that is too different. Use one kind of filament.",
        -63 | -64 => "The nozzle would hit a part that is already printed. Leave more room between the parts.",
        -65 => "Vase needs 1 wall, 0% infill, 0 top layers and no supports.",
        -68..=-66 => "These filaments can't be printed together on this printer.",
        -101 => "Two parts of the print run into each other. Leave more room between them.",
        -102 => "Some of it would be printed where the nozzle can't reach. Move it to the middle of the plate.",
        -51 | -100 if !own.is_empty() && exit >= 0 => return format!("{name} can't slice this: {own}"),
        _ => "",
    };
    // below zero the system ended it, and those numbers mean something else
    if [-11, -8, -6, -4].contains(&exit) {
        return format!("{name} stopped by itself while slicing. Try again, or repair or simplify the model.");
    }
    if !known.is_empty() && exit >= 0 {
        return known.into();
    }
    let last = last.replace(
        "the memory Bambu Studio was given",
        &format!("the memory {name} was given"),
    );
    if last.is_empty() {
        format!("{name} made no print file.")
    } else {
        tail(&last, 500).into()
    }
}

/// Its settings, written for the slicer, and the filament file. None when there is no slicer here.
fn ready(job: &Job, preset: &Value) -> Res<Option<(Slicer, String)>> {
    let Some(exe) = job.with.exe(job.ctx) else {
        return Ok(None);
    };
    let dir = absolute(job.dir).map_err(broken)?;
    let asked = json!({"printer_key": job.printer, "preset": preset, "out_dir": dir, "orca": job.with == Kind::Orca});
    let at = studio3d_settings::call(
        job.ctx,
        "settings.write_slicer_profiles",
        asked.as_object().expect("made here"),
    )?;
    let slicer = Slicer {
        kind: job.with,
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

/// Slices the job's one model, which is this file, in one filament.
pub fn one(job: &Job, model: &Path, preset: &Value) -> Res {
    let Some((slicer, filament)) = ready(job, preset)? else {
        return Ok(no_slicer(job.with));
    };
    let out = slicer.dir.join("print.gcode.3mf");
    let text = match slicer.go(&absolute(model).map_err(broken)?, &[filament], &out, "1", job.seconds) {
        Ok(text) => text,
        Err(why) => return Ok(slicer.failed(&why)),
    };
    name(job, &out)?;
    steps::put(&out, &advance(job, preset).into_iter().collect::<Vec<_>>())?;
    let mut made = Obj::new();
    made.insert("sliced".into(), json!(true));
    made.extend(said(&text, preset["material"].as_str().unwrap_or_default()));
    made.extend(slicer.did(&out, false));
    Ok(made.into())
}

/// Bambu Studio's command line leaves a person's own flow dynamics number out of the file. OrcaSlicer writes it itself.
fn advance(job: &Job, preset: &Value) -> Option<Step> {
    let f = &preset["filament"];
    let n = |k: &str| float(f[k].get(0).unwrap_or(&f[k]));
    (job.with != Kind::Orca && n("enable_pressure_advance") == Some(1.0)).then_some(())?;
    Some(Step {
        from: 0.0,
        turn: Turn::Advance(n("pressure_advance")?),
    })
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
    /// what a test print changes on its way up
    pub steps: &'a [Step],
}

/// Slices the job's plate in several colors, exactly as laid out. Then once more in one color, to say what the colors cost.
pub fn colored(job: &Job, c: &Colored) -> Res {
    let Some((slicer, _)) = ready(job, c.main)? else {
        return Ok(no_slicer(job.with));
    };
    let asked = json!({"presets": c.presets, "colors": c.hues, "out_dir": slicer.dir, "orca": job.with == Kind::Orca});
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
    let used = usage(&out, 1)?;
    // one number holds for the whole file, so not with several filaments
    let first = advance(job, c.main).filter(|_| {
        used.len() == 1
            && !c
                .steps
                .iter()
                .any(|s| s.from == 0.0 && matches!(s.turn, Turn::Advance(_)))
    });
    steps::put(
        &out,
        &first.into_iter().chain(c.steps.iter().copied()).collect::<Vec<_>>(),
    )?;
    let material = c.main["material"].as_str().unwrap_or_default();
    let mut made = Obj::new();
    made.insert("sliced".into(), json!(true));
    made.extend(said(&text, material));
    made.extend(slicer.did(&out, !tower.is_empty()));
    let grams = used.iter().map(|u| {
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

/// Runs one of these by its name.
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
        with: Kind::named(get("slicer")).ok().flatten().unwrap_or(Kind::Bambu),
    };
    Some(match name {
        "pipeline.slice_job" => one(&job, &dir.join("print.stl"), get("preset")),
        "pipeline.slice_plate" => {
            let spot = get("spot");
            let c = Colored {
                own: &[],
                main: get("main"),
                presets: get("presets"),
                hues: get("hues"),
                boxes: get("boxes").as_array().into_iter().flatten().map(numbers).collect(),
                spot: truthy(spot).then(|| numbers(spot)).and_then(|s| s.try_into().ok()),
                steps: &[],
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
        let found = objects(&path, 1);
        fs::remove_file(&path).unwrap();
        assert_eq!(found[0]["id"], 8);
        assert_eq!(found[0]["name"], "Right");
        assert_eq!(found[1]["id"], 12);
        assert_eq!(found[1]["box"], json!([0, 0, 10, 10]));
    }

    #[test]
    fn reasons() {
        let said = json!({"return_code": -50, "error_string": "Nothing."});
        assert!(why_not(Kind::Bambu, 206, &said, "run found error").starts_with("There is nothing to print"));
        let said = json!({"return_code": -51, "error_string": "The prime tower is too tall.\nMore"});
        let want = "OrcaSlicer can't slice this: The prime tower is too tall.";
        assert_eq!(why_not(Kind::Orca, 205, &said, ""), want);
        assert_eq!(
            why_not(Kind::Bambu, 1, &Value::Null, ""),
            "Bambu Studio made no print file."
        );
        assert_eq!(why_not(Kind::Bambu, 1, &Value::Null, "its own words"), "its own words");
        assert!(why_not(Kind::Orca, -11, &Value::Null, "x").starts_with("OrcaSlicer stopped by itself"));
    }

    #[test]
    fn where_the_time_goes() {
        let said = json!({"Inner wall": 60.0, "Outer wall": 40.4, "Flush": 200.0, "Prime tower": 50.0, "Custom": 30.0, "Travel": 99.0, "Skirt": 0.2});
        let want = json!([{"what": "Color changes", "seconds": 250.0}, {"what": "Walls", "seconds": 100.0}, {"what": "Start and finish", "seconds": 30.0}]);
        assert_eq!(json!(time_parts(&said, true)), want);
        assert_eq!(
            time_parts(&said, false)[0],
            json!({"what": "Start and finish", "seconds": 230.0})
        );
    }

    #[test]
    fn names() {
        assert_eq!(Kind::named(&json!("OrcaSlicer")).ok(), Some(Some(Kind::Orca)));
        assert_eq!(Kind::named(&Value::Null).ok(), Some(None));
        assert!(Kind::named(&json!("cura")).is_err());
    }
}
