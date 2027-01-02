//! What test prints found out: for a printer whatever is in it, and for one filament on one printer. It goes on top of what the maker and
//! Bambu say, and under what a person chooses for a print. Kept in measured.json, for everyone who uses this app. docs/CALIBRATE.md

use crate::{
    build::Ask,
    options::{self, Setup, name_of},
    profiles::{Tables, given},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, at, or_text, truthy},
};

/// How many earlier answers can be put back.
const BEFORE: usize = 10;
const KINDS: [&str; 2] = ["process", "filament"];
static ONE: Mutex<()> = Mutex::new(());

fn path(ctx: &Ctx) -> PathBuf {
    ctx.config.join("measured.json")
}

fn read(ctx: &Ctx) -> Res<Obj> {
    match fs::read(path(ctx)) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| {
            Fail::Value(format!(
                "what was measured can't be read ({e}): {}",
                path(ctx).display()
            ))
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Obj::new()),
        Err(e) => Err(Fail::Broken(e.to_string())),
    }
}

fn write(ctx: &Ctx, all: Obj) -> Res<()> {
    fs::create_dir_all(&ctx.config)
        .and_then(|()| keep::write(&path(ctx), Value::from(all).to_string(), keep::USUAL))
        .map_err(|e| Fail::Broken(format!("what was measured could not be saved: {e}")))
}

/// "SUNLU PETG, spool 7" is measured once, whatever spool of it is in.
fn plain(name: &str) -> String {
    let name = name.split(", spool ").next().unwrap_or_default();
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Under which name a result is kept. Without a filament it is the printer's own. A filament nobody named gets none: its result would be
/// used for every other spool of that material.
fn key(printer: &str, material: &str, filament: &str) -> String {
    let name = plain(filament);
    if name.is_empty() {
        printer.into()
    } else {
        format!("{printer}|{}|{name}", material.to_uppercase())
    }
}

/// What to put into a print: the printer's own, then the filament's, which wins.
pub fn of(ctx: &Ctx, printer: &str, material: &str, filament: &str) -> Res<Obj> {
    let all = read(ctx)?;
    let mut out = Obj::new();
    let mut keys = vec![key(printer, material, "")];
    if !plain(filament).is_empty() {
        keys.push(key(printer, material, filament));
    }
    for k in keys {
        for kind in KINDS {
            for (name, v) in at(&all, &k)["set"][kind].as_object().into_iter().flatten() {
                out.entry(kind).or_insert_with(|| json!({}))[name] = v.clone();
            }
        }
    }
    Ok(out)
}

/// Everything measured, with the settings in words.
pub fn all(ctx: &Ctx, t: &Tables) -> Res {
    let all = read(ctx)?.into_iter().map(|(k, v)| {
        let mut said = vec![];
        for kind in KINDS {
            for (name, n) in v["set"][kind].as_object().into_iter().flatten() {
                said.push(json!({"name": name_of(t, kind, name), "value": n, "unit": t.all[kind][name]["unit"]}));
            }
        }
        json!({"key": k, "printer": v["printer"], "material": v["material"], "filament": v["filament"], "at": v["at"], "settings": said,
               "facts": v["facts"], "undo": v["before"].as_array().is_some_and(|b| !b.is_empty())})
    });
    Ok(all.collect())
}

fn now() -> f64 {
    std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs_f64()
}

/// Adds to what was measured. The numbers are checked as if a person had typed them.
/// `a`: {printer, material, filament or null, set: {process, filament}, facts}
pub fn keep(ctx: &Ctx, t: &Tables, a: &Obj) -> Res {
    let (printer, _) = t.printer(at(a, "printer"))?;
    let (material, filament) = (or_text(at(a, "material")), or_text(at(a, "filament")));
    let usual = json!("everyday");
    let ask = Ask {
        printer: at(a, "printer"),
        material: at(a, "material"),
        goal: &usual,
        brand: at(a, "filament"),
    };
    let set = options::cleaned(&Setup::new(ctx, t, ask)?, at(a, "set"))?;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = read(ctx)?;
    let k = key(printer, &material, &filament);
    let name = filament.split(", spool ").next().unwrap_or_default();
    let mut new = all.get(&k).cloned().unwrap_or_else(
        || json!({"printer": printer, "material": if name.is_empty() { Value::Null } else { json!(material.to_uppercase()) }, "filament": given(&json!(name)), "set": {}, "facts": {}, "before": []}),
    );
    let was = json!({"set": new["set"], "facts": new["facts"], "at": new["at"]});
    for kind in KINDS {
        for (k, v) in set[kind].as_object().into_iter().flatten() {
            new["set"][kind][k] = v.clone();
        }
    }
    for (k, v) in at(a, "facts").as_object().into_iter().flatten() {
        new["facts"][k] = v.clone();
    }
    if let Some(before) = new["before"].as_array_mut() {
        before.push(was);
        let extra = before.len().saturating_sub(BEFORE);
        before.drain(..extra);
    }
    new["at"] = json!(now());
    all.insert(k.clone(), new);
    write(ctx, all)?;
    Ok(json!({"key": k, "set": set}))
}

fn missing<T>() -> Res<T> {
    no("nothing was measured there")
}

/// Puts back what was there before the last answer.
pub fn undo(ctx: &Ctx, key: &Value) -> Res {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut all, key) = (read(ctx)?, or_text(key));
    let Some(now) = all.get_mut(&key) else { return missing() };
    let Some(was) = now["before"].as_array_mut().and_then(Vec::pop) else {
        return no("there is nothing to put back");
    };
    for k in ["set", "facts", "at"] {
        now[k] = was[k].clone();
    }
    let empty = !KINDS.iter().any(|k| truthy(&now["set"][*k])) && !truthy(&now["facts"]);
    if empty {
        all.shift_remove(&key);
    }
    write(ctx, all)?;
    Ok(json!({"undone": true}))
}

pub fn forget(ctx: &Ctx, key: &Value) -> Res {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = read(ctx)?;
    if all.shift_remove(&or_text(key)).is_none() {
        return missing();
    }
    write(ctx, all)?;
    Ok(json!({"forgotten": true}))
}
