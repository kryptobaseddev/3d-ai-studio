//! Whether a print is Custom (it has settings to change) or Fixed (a finished shape). See harness/studio3d/origin.py.

use crate::{Desk, json_file};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::LazyLock,
};
use studio3d_spools::py::{Obj, at, truthy};

/// A finished 3D file kept as a template. It can be resized, but it has no settings of its own.
const SHAPE: &str = "any_model";

fn beside(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".origin");
    p.into()
}

pub fn digest(path: &Path) -> io::Result<String> {
    let (mut file, mut sum, mut chunk) = (fs::File::open(path)?, Sha256::new(), vec![0; 1 << 16]);
    loop {
        match file.read(&mut chunk)? {
            0 => break,
            n => sum.update(&chunk[..n]),
        }
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// How a model file was made, unless there is a new file under the old name.
pub fn of(path: &Path) -> Option<Obj> {
    let mut d = json_file(&beside(path))?;
    let sum = d.shift_remove("of")?;
    (sum.as_str()? == digest(path).ok()?).then_some(d)
}

/// The tools built into the app, as scripts/print_tables.py last listed them. Any other one is a template, or newer than the list.
fn built_in(desk: &Desk, tool: &str) -> bool {
    static NAMES: LazyLock<std::sync::Mutex<Option<HashSet<String>>>> = LazyLock::new(Default::default);
    let mut names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    names
        .get_or_insert_with(|| {
            fs::read(desk.data.join("data").join("tool_names.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default()
        })
        .contains(tool)
}

/// None: it was made with a template from the library, which Python looks up.
pub fn custom(desk: &Desk, made: Option<Obj>) -> Option<bool> {
    let mut made = made;
    // the model itself, under any words and pictures that were added to it
    for _ in 0..50 {
        let Some(m) = &made else { return Some(false) };
        let design = at(m, "design");
        if !truthy(design) {
            let start = at(m, "start").as_str().filter(|s| !s.is_empty());
            let whole = truthy(at(m, "script")) && start.is_none_or(|s| Path::new(s).exists());
            return Some(whole && truthy(at(m, "sliders")));
        }
        let tool = design["tool"].as_str()?;
        if tool == "add_to_model" {
            made = of(Path::new(design["params"]["model"].as_str()?));
            continue;
        }
        if built_in(desk, tool) {
            return Some(tool != SHAPE);
        }
        return shipped(desk, tool).map(|base| base != SHAPE);
    }
    None
}

/// What a template that comes with the app is made of.
fn shipped(desk: &Desk, id: &str) -> Option<Value> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    let folder = desk.data.join("templates").join("shipped").join(id);
    Some(at(&json_file(&folder.join("template.json"))?, "base").clone())
}
