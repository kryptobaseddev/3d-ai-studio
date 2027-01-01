//! Bambuly's model engine. A template file goes in as data; exact solids come out.
pub mod files;
pub mod flat;
pub mod shapes;
pub mod sums;

use files::Made;
use flat::R;
use serde_json::Value;
use springrep::ctx::Ctx;
use std::path::{Path, PathBuf};
use std::time::Duration;
use sums::{Names, Val, fill_in, work_out};

pub struct Design {
    pub parts: Vec<Made>,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

fn list<'a>(d: &'a Value, key: &str, most: usize) -> R<&'a [Value]> {
    match d.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) if a.len() <= most => Ok(a),
        _ => Err(format!("{key} must be a list of at most {most}")),
    }
}

/// The settings of a template with the person's values over the defaults, each within its limits.
pub fn settings(template: &Value, given: &serde_json::Map<String, Value>) -> R<Names> {
    let params = list(template, "params", 60)?;
    if let Some(k) = given
        .keys()
        .find(|k| !params.iter().any(|p| p["name"] == **k))
    {
        return Err(format!("this template has no setting {k:?}"));
    }
    params
        .iter()
        .map(|p| {
            let name = p["name"].as_str().ok_or("a setting has no name")?;
            let label = p["label"].as_str().unwrap_or(name);
            let v = given.get(name).or(p.get("default")).unwrap_or(&Value::Null);
            let v = match p["type"].as_str() {
                Some(kind @ ("number" | "integer")) => {
                    let x = v.as_f64().ok_or(format!("{label}: write a number"))?;
                    let (lo, hi) = (
                        p["min"].as_f64().unwrap_or(f64::MIN),
                        p["max"].as_f64().unwrap_or(f64::MAX),
                    );
                    if !(lo..=hi).contains(&x) {
                        return Err(format!("{label}: use a number from {lo} to {hi}"));
                    }
                    Val::Num(if kind == "integer" { x.round() } else { x })
                }
                Some("bool") => Val::Bool(v.as_bool().unwrap_or(false)),
                _ => match v {
                    Value::Number(n) => Val::Num(n.as_f64().unwrap_or(0.0)),
                    v => Val::Text(
                        v.as_str()
                            .unwrap_or("")
                            .chars()
                            .take(p["max"].as_u64().unwrap_or(300) as usize)
                            .collect(),
                    ),
                },
            };
            Ok((name.to_string(), v))
        })
        .collect()
}

/// Stops the work when the time is up, also in the middle of one shape. Dropping it ends the watch.
pub struct Limit {
    pub ctx: Ctx,
    _done: std::sync::mpsc::Sender<()>,
}

impl Limit {
    pub fn seconds(n: f64) -> Limit {
        let ctx = Ctx::new();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let watched = ctx.clone();
        std::thread::spawn(move || {
            if wait.recv_timeout(Duration::from_secs_f64(n))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                watched.cancel();
            }
        });
        Limit { ctx, _done: done }
    }
}

/// The lettering that ships with the app, or the folder in BAMBULY_FONTS.
pub fn font_folder() -> PathBuf {
    std::env::var_os("BAMBULY_FONTS").map_or_else(
        || concat!(env!("CARGO_MANIFEST_DIR"), "/../studio3d/tools/data/fonts").into(),
        PathBuf::from,
    )
}

pub fn build(recipe: &Value, names: Names, ctx: &Ctx, fonts: &Path) -> R<Design> {
    shapes::calmly(|| make(recipe, names, ctx, fonts)).map_err(|e| {
        if ctx.is_canceled() {
            TOO_MUCH.into()
        } else {
            e
        }
    })
}

pub const TOO_MUCH: &str =
    "those settings make this template too much work; use fewer or bigger parts";

fn make(recipe: &Value, mut names: Names, ctx: &Ctx, fonts: &Path) -> R<Design> {
    let known = ["parts", "notes", "warnings", "checks", "sums"];
    if recipe
        .as_object()
        .ok_or("a recipe is missing")?
        .keys()
        .any(|k| !known.contains(&k.as_str()))
    {
        return Err("a recipe holds only parts, sums, checks, notes and warnings".into());
    }
    let mut warnings = vec![];
    let word = |k: &str, most: usize| {
        k.len() <= most
            && k.starts_with(|c: char| c.is_ascii_lowercase())
            && k.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    if recipe.get("sums").is_some_and(|s| {
        s.as_object()
            .is_none_or(|s| s.len() > 60 || s.keys().any(|k| !word(k, 31)))
    }) {
        return Err("a recipe has at most 60 sums, each with a short lowercase name".into());
    }
    for (k, v) in recipe
        .get("sums")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let x = shapes::Run::new(names.clone(), ctx, fonts, &mut warnings).val(v)?;
        names.insert(k.clone(), x);
    }
    for c in list(recipe, "checks", 30)? {
        if c.as_object()
            .is_none_or(|c| c.len() != 2 || !c.contains_key("if") || !c.contains_key("say"))
        {
            return Err("a check needs if and say".into());
        }
        if work_out(c["if"].as_str().ok_or("a check needs an if")?, &names)?.yes() {
            return Err(fill_in(
                c["say"].as_str().unwrap_or("Those settings don't work."),
                &names,
            )?);
        }
    }
    let mut parts = vec![];
    let mut run = shapes::Run::new(names.clone(), ctx, fonts, &mut warnings);
    for (i, p) in list(recipe, "parts", 60)?.iter().enumerate() {
        let known = ["name", "color", "piece", "shape", "repeat"];
        if p.as_object().is_none_or(|p| {
            !p.contains_key("shape") || p.keys().any(|k| !known.contains(&k.as_str()))
        }) {
            return Err("a part has a name, a color, a piece and a shape".into());
        }
        let count = if p.get("repeat").is_some() {
            run.num(p, "repeat", 0.0, 60.0)? as usize
        } else {
            1
        };
        for k in 0..count {
            run.names = names.clone();
            run.names.insert("part".into(), Val::Num(k as f64));
            let word = |key: &str, other: &str| {
                fill_in(
                    p.get(key).and_then(Value::as_str).unwrap_or(other),
                    &run.names,
                )
            };
            let more = if p.get("repeat").is_some() {
                format!(" {}", k + 1)
            } else {
                String::new()
            };
            let (name, color, piece) = (
                word("name", &format!("part {}", i + 1))? + &more,
                word("color", "#3a86ff")?,
                word("piece", "main")? + &more,
            );
            if color.len() != 7
                || !color.starts_with('#')
                || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(format!("{color:?} is not a color"));
            }
            if let Some(solid) = run.shape(&p["shape"], 0)? {
                parts.push(Made {
                    name,
                    color,
                    piece,
                    solid,
                });
            }
        }
    }
    if parts.is_empty() {
        return Err("a recipe needs at least one part".into());
    }
    let say = |key| {
        list(recipe, key, 8)?
            .iter()
            .map(|x| fill_in(x.as_str().unwrap_or(""), &names))
            .collect::<R<Vec<_>>>()
    };
    warnings.extend(say("warnings")?);
    Ok(Design {
        parts,
        notes: say("notes")?,
        warnings,
    })
}
