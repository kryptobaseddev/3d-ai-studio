//! A print's folder: its name, the model it was made from, and what is in it.

use crate::{Ask, broken, object};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};
use studio3d_prints::{EXTS, about, json_file, origin};
use studio3d_ready::solid::Solid;
use studio3d_spools::{
    Res, keep, no,
    py::{Obj, at, or_text},
};
use studio3d_tools::files::{self, Item};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Where the print goes, what it was before, and its names.
pub struct Folder {
    pub slug: String,
    pub dir: PathBuf,
    /// its plan, when it is made again
    pub was: Obj,
    pub first: String,
    pub said: String,
}

pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            _ if out.is_empty() || out.ends_with('-') => {}
            _ => out.push('-'),
        }
    }
    let out = out.trim_end_matches('-');
    let out = if out.is_empty() { "model" } else { out };
    out[..out.len().min(48)].into()
}

fn marker(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".as-is");
    p.into()
}

/// A model that is already laid out for printing. A new file under the old name is not.
pub fn laid_out(path: &Path) -> bool {
    fs::read_to_string(marker(path)).is_ok_and(|was| origin::digest(path).is_ok_and(|now| now == was))
}

/// Mark a model that is already laid out for printing. Turning a hinge or a plate of loose pieces would spoil it.
pub fn keep_laid(path: &Path) -> std::io::Result<()> {
    fs::write(marker(path), origin::digest(path)?)
}

/// The copies of a model that a print keeps.
fn sources(job: &Path) -> Vec<PathBuf> {
    let known = |p: &Path| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.starts_with("source.") && EXTS.iter().any(|e| name.ends_with(e))
    };
    let all = fs::read_dir(job).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<PathBuf> = all.filter(|p| known(p)).collect();
    all.sort();
    all
}

/// Another model with the same file name must not replace a print. The same model again does.
fn free(out: &Path, slug: &str, path: &Path) -> Res<String> {
    for n in 1..1000 {
        let s = if n == 1 { slug.to_owned() } else { format!("{slug}-{n}") };
        let job = out.join(&s);
        let same = |p: &PathBuf| matches!((origin::digest(p), origin::digest(path)), (Ok(a), Ok(b)) if a == b);
        if !job.join("plan.json").is_file() || sources(&job).first().is_some_and(same) {
            return Ok(s);
        }
    }
    no("too many prints with that name")
}

impl Folder {
    /// One that never takes the place of another print, whatever its name.
    pub fn fresh(ask: &Ask) -> Res<Self> {
        let mut f = Self::of(ask)?;
        f.slug = free(&ask.out, &slugify(&f.said), &ask.path)?;
        f.dir = ask.out.join(&f.slug);
        Ok(f)
    }

    pub fn of(ask: &Ask) -> Res<Self> {
        let (into, name) = (or_text(ask.get("into")), or_text(ask.get("name")));
        let mut said = about::first_name(&ask.path, Some(&name));
        let mut slug = into.clone();
        if slug.is_empty() {
            slug = slugify(if name.is_empty() { &said } else { &name });
            if name.is_empty() {
                slug = free(&ask.out, &slug, &ask.path)?;
            }
        }
        let dir = ask.out.join(&slug);
        let mut first = ask.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let was = if into.is_empty() {
            None
        } else {
            json_file(&dir.join("plan.json"))
        };
        if let Some(was) = &was {
            first = Some(or_text(at(was, "source")))
                .filter(|s| !s.is_empty())
                .unwrap_or(first);
            said = about::kept_name(&slug, was);
        }
        let was = was.unwrap_or_default();
        Ok(Self {
            slug,
            dir,
            was,
            first,
            said,
        })
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// The print's own copy, so its choices can be changed whatever happens to the first file. An old slice is never left beside a
    /// new model.
    pub fn start(&self, path: &Path, stale: &[&str]) -> Res<()> {
        fs::create_dir_all(&self.dir).map_err(broken)?;
        let end = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let to = self.file(&format!("source.{end}"));
        let laid = laid_out(path);
        if path != to {
            let new = self.file(&format!("source.{end}.new"));
            fs::copy(path, &new).map_err(broken)?;
            for old in fs::read_dir(&self.dir).map_err(broken)?.flatten() {
                let name = old.file_name().to_string_lossy().into_owned();
                if name.starts_with("source.") && !name.ends_with(".new") {
                    fs::remove_file(old.path()).map_err(broken)?;
                }
            }
            fs::rename(new, &to).map_err(broken)?;
        }
        if laid {
            fs::write(marker(&to), origin::digest(&to).map_err(broken)?).map_err(broken)?;
        }
        for name in stale {
            match fs::remove_file(self.file(name)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(broken(e)),
                _ => {}
            }
        }
        Ok(())
    }

    pub fn stl(&self, name: &str, s: &Solid) -> Res<()> {
        fs::write(self.file(name), files::stl(&[&item(s, "", "")])).map_err(broken)
    }

    /// A zip that Bambu Studio's File > Import > Import Configs accepts.
    pub fn bundle(&self, name: &str, presets: &[&Obj]) -> Res<()> {
        let parts = presets.iter().flat_map(|p| [at(p, "process"), at(p, "filament")]);
        let all: std::collections::BTreeMap<String, &Value> = parts.map(|d| (or_text(&d["name"]), d)).collect();
        let mut z = ZipWriter::new(fs::File::create(self.file(name)).map_err(broken)?);
        for (name, d) in all {
            z.start_file(format!("{name}.json"), SimpleFileOptions::default())
                .map_err(broken)?;
            z.write_all(&spaced(d, b"    ")?).map_err(broken)?;
        }
        z.finish().map(|_| ()).map_err(broken)
    }

    /// Writes the plan down, and how the model was made. A remake from the print's own copy keeps what it has.
    pub fn finish(&self, path: &Path, plan: &Obj) -> Res<()> {
        if path.parent() != Some(&self.dir) {
            let to = self.file("origin.json");
            match origin::of(path) {
                Some(made) if !made.is_empty() => {
                    keep::write(&to, Value::from(made).to_string(), 0o666).map_err(broken)?
                }
                _ if to.exists() => fs::remove_file(to).map_err(broken)?,
                _ => {}
            }
        }
        keep::write(&self.file("plan.json"), spaced(&json!(plan), b"  ")?, 0o666).map_err(broken)
    }
}

fn spaced(v: &Value, by: &[u8]) -> Res<Vec<u8>> {
    let mut out = vec![];
    let look = serde_json::ser::PrettyFormatter::with_indent(by);
    serde::Serialize::serialize(v, &mut serde_json::Serializer::with_formatter(&mut out, look)).map_err(broken)?;
    Ok(out)
}

pub fn item<'a>(s: &'a Solid, name: &str, color: &str) -> Item<'a> {
    Item {
        points: &s.points,
        faces: &s.faces,
        name: name.into(),
        color: color.into(),
        piece: String::new(),
    }
}

/// What a print made again was asked for the last time.
pub fn asked(out: &Path, into: &str) -> Obj {
    let plan = json_file(&out.join(into).join("plan.json")).unwrap_or_default();
    object(at(&plan, "asked").clone())
}
