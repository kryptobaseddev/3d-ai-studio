//! Models into the Library and out of it. Twin of shelf/__init__.py.

use crate::{Draft, Me, broken, json_of, list, origin, picture, spaced};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, PoisonError},
};
use studio3d_find as find;
use studio3d_job::{keep_laid, laid_out};
use studio3d_prints::{EXTS, origin as noted};
use studio3d_shelf as shelf;
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{Obj, at, or_text, round, text, truthy},
};
use zip::ZipArchive;

/// What a 3MF may hold, unpacked.
const BIG: u64 = 2 << 30;
/// How many files a zip may hold.
const MANY: usize = 500;

/// Room for two at a time: drawing the pictures of a whole folder must not starve a print being made ready.
struct Turn;
static BUSY: Mutex<u32> = Mutex::new(0);
static FREE: Condvar = Condvar::new();

impl Turn {
    fn wait() -> Self {
        let busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        let mut busy = FREE
            .wait_while(busy, |n| *n >= 2)
            .unwrap_or_else(PoisonError::into_inner);
        *busy += 1;
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *BUSY.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
        FREE.notify_one();
    }
}

/// The ending of a model's file, with its dot. None for anything else, and for a sliced plate.
fn ending(name: &str) -> Option<&'static str> {
    let low = name.to_lowercase();
    let known = EXTS.iter().copied().find(|e| low.ends_with(e));
    known.filter(|_| !low.ends_with(".gcode.3mf"))
}

/// A file's name as words.
pub fn title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let words: Vec<String> = stem
        .replace(['_', '-', '+'], " ")
        .split_whitespace()
        .map(String::from)
        .collect();
    let name: String = words.join(" ").chars().take(80).collect();
    if name.is_empty() { "Model".into() } else { name }
}

/// The folder a file was in, as words: "Hooks/Small" stays, "../" and hidden folders don't.
pub fn collection(folder: &str) -> String {
    let folder = folder.replace('\\', "/");
    let parts: Vec<&str> = folder
        .split('/')
        .filter(|p| !p.trim_matches(['.', ' ']).is_empty())
        .collect();
    parts.join("/").chars().take(120).collect()
}

/// Keeps a model file. One they already have is not kept twice.
pub fn add_model(ctx: &Ctx, a: &Obj) -> Res {
    let v = |k: &str| at(a, k);
    let (who, path) = (or_text(v("who")), PathBuf::from(or_text(v("path"))));
    let Some(end) = ending(&path.to_string_lossy()) else {
        return no(format!("use one of {}", EXTS.join(", ")));
    };
    let sha: Value = noted::digest(&path)
        .map_err(|_| Fail::NoFile("that file is gone".into()))?
        .into();
    let had = shelf::same(ctx, &who, &sha)?;
    if let Some(id) = had.as_str() {
        let d = shelf::get(ctx, &who, id, false)?;
        return Ok(json!({"id": id, "name": d["name"], "kind": "model", "had": true}));
    }
    let _turn = Turn::wait();
    not_a_bomb(&path, end)?;
    let (mesh, notes) = studio3d_job::load(&path)?;
    let mut card = find::describe(&path, "library").map_err(broken)?.unwrap_or_default();
    for (k, v) in v("source").as_object().into_iter().flatten().filter(|(_, v)| truthy(v)) {
        if !card.is_object() {
            card = json!({});
        }
        card[k] = v.clone();
    }
    let draft = Draft::new()?;
    let file = format!("model{end}");
    let to = draft.join(&file);
    fs::copy(&path, &to).map_err(broken)?;
    if laid_out(&path) {
        keep_laid(&to).map_err(broken)?;
    }
    let made = v("made").as_object().filter(|m| !m.is_empty()).cloned();
    let made = made.or_else(|| noted::of(&path));
    origin::note(&to, made.as_ref())?;
    if let Some(p) = drawn(&path, end, &mesh) {
        fs::write(draft.join("picture.webp"), p).map_err(broken)?;
    }
    let me = Me {
        id: who.clone(),
        name: or_text(v("creator")),
    };
    let (lo, hi) = mesh.size();
    let size = [0, 1, 2].map(|i| round(hi[i] - lo[i], 1));
    let mut about =
        json!({"size_mm": size, "notes": notes, "adjustable": origin::adjustable(ctx, &me, made)?, "type": end[1..]});
    for k in ["creator", "licence", "site", "page"] {
        if truthy(&card[k]) {
            about[k] = card[k].clone();
        }
    }
    let shared = truthy(v("shared"));
    let allowed = about["licence"]["share"] != false;
    let name = Some(or_text(v("name")))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| title(&path));
    let row = json!({"kind": "model", "name": name, "draft": draft.0, "creator": me.name, "file": file, "sha": sha, "about": about,
                     "collection": collection(&or_text(v("folder"))), "shared": shared && allowed});
    let id = shelf::add(ctx, &who, row.as_object().unwrap_or(&Obj::new()))?;
    let d = shelf::get(ctx, &who, &text(&id), false)?;
    let mut out = json!({"id": id, "name": d["name"], "kind": "model"});
    if shared && !allowed {
        out["kept_private"] = true.into();
    }
    Ok(out)
}

fn not_a_bomb(path: &Path, end: &str) -> Res<()> {
    if end != ".3mf" {
        return Ok(());
    }
    let file = File::open(path).map_err(broken)?;
    let Ok(mut z) = ZipArchive::new(BufReader::new(file)) else {
        return no("that file is damaged");
    };
    let sizes = (0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|f| f.size()));
    if sizes.fold(0u64, u64::saturating_add) > BIG {
        return no("that model is too big");
    }
    Ok(())
}

/// The picture a slicer or site put in the file, or one of the shape. A model without one is still a model.
fn drawn(path: &Path, end: &str, mesh: &studio3d_ready::solid::Solid) -> Option<Vec<u8>> {
    let kept = (end == ".3mf").then(|| find::picture_in(path).ok()).flatten();
    let kept = kept.and_then(|b| picture::small(&b).ok());
    kept.or_else(|| {
        let made = picture::of_solid(mesh);
        made.inspect_err(|e| eprintln!("no picture for a model: {e}")).ok()
    })
}

/// What is worth taking out of a zip, by the names inside it.
pub fn models_in(path: &Path) -> Res<Vec<String>> {
    let mut z = opened(path)?;
    let mut names = vec![];
    for i in 0..z.len() {
        let Ok(f) = z.by_index_raw(i) else { continue };
        let Ok(name) = f.name() else { continue };
        let known = ending(&name).is_some() || name.to_lowercase().ends_with(".template");
        let hidden = name.rsplit('/').next().unwrap_or_default().starts_with('.');
        if known && !hidden && !name.contains("__MACOSX") {
            names.push(name.into_owned());
        }
    }
    if names.len() > MANY {
        return no(format!(
            "that zip holds more than {MANY} models. Unpack it and add the folder"
        ));
    }
    Ok(names)
}

fn opened(path: &Path) -> Res<ZipArchive<BufReader<File>>> {
    let file = File::open(path).map_err(broken)?;
    ZipArchive::new(BufReader::new(file)).map_err(|_| Fail::Value("that zip is damaged or not finished".into()))
}

/// One file out of a zip, counted while it unpacks because the size a zip claims can be a lie.
pub fn take_out(path: &Path, inside: &str, folder: &Path) -> Res<PathBuf> {
    let to = folder.join(find::clean(inside));
    let mut z = opened(path)?;
    let bad = || Fail::Value("that zip is damaged or not finished".into());
    let f = z.by_name(inside).map_err(|_| bad())?;
    let mut out = File::create(&to).map_err(broken)?;
    let size = io::copy(&mut f.take(find::MAX_INSIDE + 1), &mut out).map_err(|_| bad())?;
    if size > find::MAX_INSIDE {
        return no("that model is too big");
    }
    Ok(to)
}

/// Copies a model to where printing and editing read from. Gives back its name there.
pub fn use_(ctx: &Ctx, who: &str, id: &str, uploads: &Path) -> Res<String> {
    let (d, path) = (shelf::get(ctx, who, id, false)?, shelf::path(ctx, who, id)?);
    let end = ending(&path.to_string_lossy()).unwrap_or_default();
    let name = find::copy(&path, uploads, &format!("{}{end}", text(&d["name"])))?;
    let to = uploads.join(&name);
    if laid_out(&path) {
        keep_laid(&to).map_err(broken)?;
    }
    let made = noted::of(&path);
    let open = d["mine"] == true || harmless(ctx, who, made.as_ref())?;
    origin::note(&to, made.as_ref().filter(|_| open))?;
    Ok(name)
}

/// Whether someone else may open these settings. Never a script, nor a design that reads the maker's own files.
fn harmless(ctx: &Ctx, who: &str, made: Option<&Obj>) -> Res<bool> {
    let me = Me {
        id: who.into(),
        name: String::new(),
    };
    let design = made.map_or(&Value::Null, |m| at(m, "design"));
    let Some(tool) = design["tool"].as_str() else {
        return Ok(false);
    };
    let t = match list::get(ctx, &me, tool) {
        Ok(t) => t,
        Err(Fail::Value(_)) => return Ok(false),
        Err(e) => return Err(e),
    };
    let mut files = t
        .params
        .iter()
        .filter(|p| list::files_of(p).is_some() || list::kind_of(p) == "items");
    Ok(!files.any(|p| truthy(&design["params"][list::name_of(p)])))
}

/// Somebody's shared item as one of their own. Credit stays with it.
pub fn copy(ctx: &Ctx, who: &str, creator: &str, id: &str) -> Res {
    let d = shelf::get(ctx, who, id, false)?;
    if d["mine"] == true {
        return no("that one is yours already");
    }
    let kind = text(&d["kind"]);
    let from = shelf::folder(ctx, who, id, &Value::Null)?;
    let from = from.ok_or_else(|| Fail::NoFile("the files of that one are missing".into()))?;
    let draft = Draft::new()?;
    let v = draft.join("v");
    shelf::files::copy(&from, &v).map_err(broken)?;
    let mut about = d["about"].clone();
    let new = shelf::new_id(&kind);
    if kind == "model" {
        let file = v.join(text(&d["file"]));
        if !harmless(ctx, who, noted::of(&file).as_ref())? {
            origin::note(&file, None)?;
            about["adjustable"] = false.into();
        }
    } else {
        let path = v.join("template.json");
        let mut data = json_of(&path)?;
        data.insert("id".into(), new.clone().into());
        fs::write(&path, spaced(&data.into(), " ")?).map_err(broken)?;
    }
    if !truthy(&about["by"]) {
        about["by"] = d["creator"].clone();
    }
    let row = json!({"kind": kind, "name": d["name"], "draft": v, "iid": new, "creator": creator, "note": d["note"],
                     "file": d["file"], "sha": d["sha"], "about": about, "copy_of": id});
    let id = shelf::add(ctx, who, row.as_object().unwrap_or(&Obj::new()))?;
    Ok(json!({"id": id, "name": d["name"]}))
}
