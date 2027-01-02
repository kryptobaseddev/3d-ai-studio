//! Bambu Studio's own profiles, and the tables of ours that go on top (data/print_tables.json and its neighbors).

use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};
use studio3d_spools::{
    Ctx, Fail, Res, catalog,
    py::{self, Obj, at, text, truthy},
};

/// The tables, as data.
pub struct Tables {
    pub print: Value,
    /// {"process": {key: entry}, "filament": {...}, "fins": {...}}
    pub all: Value,
    /// What OrcaSlicer calls these settings, and which version and printers it is used with (data/slicers.json).
    pub orca: Value,
}

type Stamp = Vec<Option<SystemTime>>;
static TABLES: Mutex<Option<(PathBuf, Stamp, Arc<Tables>)>> = Mutex::new(None);

pub fn tables(ctx: &Ctx) -> Res<Arc<Tables>> {
    let dir = ctx.data.join("data");
    let files = [
        "print_tables.json",
        "bambu_settings.json",
        "fin_settings.json",
        "slicers.json",
    ]
    .map(|f| dir.join(f));
    let stamp: Stamp = files
        .iter()
        .map(|f| fs::metadata(f).and_then(|m| m.modified()).ok())
        .collect();
    let mut last = TABLES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((d, s, t)) = &*last
        && *d == dir
        && *s == stamp
    {
        return Ok(t.clone());
    }
    let [mut print, mut all, fins, mut slicers] =
        [read(&files[0])?, read(&files[1])?, read(&files[2])?, read(&files[3])?];
    // settings Bambu Studio has outside its list of print settings
    for (to, from) in [(&mut all, "more"), (&mut print["easy"], "easy")] {
        for (kind, entries) in slicers[from].as_object().into_iter().flatten() {
            for (k, e) in entries.as_object().into_iter().flatten() {
                to[kind][k] = e.clone();
            }
        }
    }
    let mut ours = Obj::new();
    for (k, e) in fins.as_object().into_iter().flatten() {
        let mut entry = Obj::from_iter([("group".into(), json!("Fins")), ("level".into(), json!(1))]);
        entry.extend(e.as_object().cloned().unwrap_or_default());
        ours.insert(k.clone(), entry.into());
    }
    all["fins"] = ours.into();
    let orca = slicers["orcaslicer"].take();
    let t = Arc::new(Tables { print, all, orca });
    *last = Some((dir, stamp, t.clone()));
    Ok(t)
}

pub fn read(p: &Path) -> Res {
    let raw = fs::read(p).map_err(|e| Fail::NoFile(format!("{}: {e}", p.display())))?;
    serde_json::from_slice(&raw).map_err(|e| Fail::Value(format!("{} is not valid JSON: {e}", p.display())))
}

impl Tables {
    /// The printer's short name and its row.
    pub fn printer(&self, key: &Value) -> Res<(&str, &Value)> {
        let all = self.print["printers"].as_object();
        let name = py::or_text(key).to_lowercase().replace("bambu", "").replace("lab", "");
        let name = name.trim_matches([' ', '-', '_']);
        all.and_then(|p| p.get_key_value(name))
            .map(|(k, v)| (k.as_str(), v))
            .map_or_else(
                || {
                    studio3d_spools::no(format!(
                        "unknown printer {}; choose one of {}",
                        py::repr(key),
                        names(&self.print["printers"])
                    ))
                },
                Ok,
            )
    }
}

/// The keys in order, in square brackets and single quotes
pub fn names(d: &Value) -> String {
    let mut k: Vec<Value> = d.as_object().into_iter().flatten().map(|(k, _)| json!(k)).collect();
    k.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
    text(&json!(k))
}

type Flat = HashMap<(PathBuf, String, String), Arc<Obj>>;
static FLAT: Mutex<Option<Flat>> = Mutex::new(None);

/// A stock profile with everything it inherits or includes. Kept, because Bambu Studio's files don't change while we run.
pub fn stock(base: &Path, kind: &str, name: &str) -> Res<Arc<Obj>> {
    let key = (base.to_path_buf(), kind.to_string(), name.to_string());
    if let Some(d) = FLAT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .get(&key)
    {
        return Ok(d.clone());
    }
    let d = Arc::new(flatten(base, kind, name, 0)?);
    FLAT.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .insert(key, d.clone());
    Ok(d)
}

fn flatten(base: &Path, kind: &str, name: &str, depth: u8) -> Res<Obj> {
    if depth > 12 {
        return studio3d_spools::no(format!("profile inheritance loop at {}", py::repr(&json!(name))));
    }
    let file = format!("{name}.json");
    let mut path = base.join(kind).join(&file);
    if !path.exists() {
        path = base.join(kind).join("P1P").join(&file); // Bambu keeps that printer's in a folder of their own
    }
    let d = read(&path)?;
    let d = d.as_object().cloned().unwrap_or_default();
    let mut out = match at(&d, "inherits").as_str() {
        Some(parent) if !parent.is_empty() => flatten(base, kind, parent, depth + 1)?,
        _ => Obj::new(),
    };
    for inc in at(&d, "include").as_array().into_iter().flatten() {
        out.extend(flatten(base, kind, &text(inc), depth + 1)?);
    }
    out.extend(d);
    out.shift_remove("inherits");
    out.shift_remove("include");
    Ok(out)
}

/// Bambu's own filaments with a profile for one printer.
pub struct Own {
    /// the name in words -> the profile
    by_words: Map<String, Value>,
    /// Bambu's number for the filament -> its name
    pub by_id: Map<String, Value>,
}

type Owns = HashMap<(PathBuf, String), Arc<Own>>;
static OWN: Mutex<Option<Owns>> = Mutex::new(None);

/// `also`: the printer whose profiles this one shares, where it has none of its own.
pub fn own(base: &Path, tag: &str, also: Option<&str>) -> Res<Arc<Own>> {
    let key = (base.to_path_buf(), tag.to_string());
    if let Some(o) = OWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .get(&key)
    {
        return Ok(o.clone());
    }
    let dir = base.join("filament");
    let mut files: Vec<String> = fs::read_dir(&dir)
        .map_err(|e| Fail::NoFile(format!("{}: {e}", dir.display())))?
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    // the one made for a 0.4 nozzle wins
    files.sort_by_key(|f| (f.contains("0.4 nozzle"), f.clone()));
    let mut by_words = Map::new();
    let tags: Vec<&str> = also.into_iter().chain([tag]).collect();
    for tag in &tags {
        for f in &files {
            let profile = f.strip_suffix(".json").unwrap_or(f);
            if let Some(n) = tagged(tag, profile).filter(|n| n.starts_with("Bambu ") && !n.contains("Support")) {
                by_words.insert(catalog::words(n), json!(profile));
            }
        }
    }
    let mut by_id = Map::new();
    for profile in by_words.values().filter_map(Value::as_str) {
        let name = tags.iter().find_map(|t| tagged(t, profile));
        if let (Ok(d), Some(n)) = (flatten(base, "filament", profile, 0), name) {
            by_id.insert(text(at(&d, "filament_id")), json!(n));
        }
    }
    let o = Arc::new(Own { by_words, by_id });
    OWN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .insert(key, o.clone());
    Ok(o)
}

/// "Bambu PLA Basic @BBL H3C 0.4 nozzle" -> "Bambu PLA Basic"
fn tagged<'a>(tag: &str, name: &'a str) -> Option<&'a str> {
    let name = name.strip_suffix(" 0.4 nozzle").unwrap_or(name);
    name.strip_suffix(tag)?.strip_suffix(" @BBL ").filter(|n| !n.is_empty())
}

impl Own {
    /// Bambu's profile for a filament named in words. The brand alone means its plain or basic one.
    pub fn profile(&self, name: &str, material: &str) -> Option<&str> {
        let words = catalog::words(name);
        if !words.starts_with("bambu") {
            return None;
        }
        let get = |k: &str| self.by_words.get(k).and_then(Value::as_str);
        get(&words).or_else(|| {
            let plain = format!("bambu {}", catalog::words(material));
            get(&plain)
                .or_else(|| get(&format!("{plain} basic")))
                .filter(|_| words == "bambu")
        })
    }
}

/// Bambu's profile for a printer, from a name without one: "Generic PLA" is "Generic PLA @BBL H3C" there, and "Generic PLA" alone on
/// a P1S. None: this printer has none, as for ABS on an A1 mini.
pub fn named(base: Option<&Path>, kind: &str, p: &Value, name: &str) -> Option<String> {
    let tag = text(&p["tag"]);
    let usual = format!("{name} @BBL {tag}");
    let Some(base) = base else { return Some(usual) };
    let also = p["alias"].as_str();
    let of = |t: &str| [format!("{name} @BBL {t}"), format!("{name} @BBL {t} 0.4 nozzle")];
    let all = of(&tag)
        .into_iter()
        .chain(also.into_iter().flat_map(of))
        .chain([name.into()]);
    let fits = |n: &String| {
        stock(base, kind, n).is_ok_and(|d| {
            at(&d, "compatible_printers")
                .as_array()
                .is_none_or(|all| all.contains(&p["machine"]))
        })
    };
    all.into_iter().find(fits)
}

/// The first of a list, or the value itself.
pub fn first(v: &Value) -> &Value {
    v.as_array().filter(|a| !a.is_empty()).map_or(v, |a| &a[0])
}

pub fn given(v: &Value) -> Option<&Value> {
    Some(v).filter(|v| truthy(v))
}
