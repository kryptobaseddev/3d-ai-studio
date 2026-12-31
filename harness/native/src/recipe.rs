//! Template recipes, built by the exact engine in harness/engine.

use bambuly_engine::{Limit, TOO_MUCH, build, files, sums};
use numpy::{IntoPyArray, PyArray2, ndarray::Array2};
use pyo3::prelude::*;
use serde_json::Value;
use std::path::PathBuf;

/// The settings as the app has already read them.
fn names(values: &str) -> Result<sums::Names, String> {
    let v: serde_json::Map<String, Value> = serde_json::from_str(values).map_err(|e| e.to_string())?;
    v.into_iter()
        .map(|(k, v)| {
            let v = match v {
                Value::Bool(b) => sums::Val::Bool(b),
                Value::Number(n) => sums::Val::Num(n.as_f64().ok_or("a number is too big")?),
                Value::String(s) => sums::Val::Text(s),
                Value::Null => sums::Val::Text(String::new()),
                _ => return Err(format!("{k} is not a word or a number")),
            };
            Ok((k, v))
        })
        .collect()
}

type Part<'py> = (
    String,
    String,
    String,
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<i64>>,
);
type Answer<'py> = (Vec<Part<'py>>, Vec<String>, Vec<String>);

/// (problem or None, (parts, notes, warnings)). Triangles stay within `fine` mm of the true shape.
#[pyfunction]
pub fn recipe<'py>(
    py: Python<'py>,
    recipe: &str,
    values: &str,
    fonts: PathBuf,
    fine: f64,
    seconds: f64,
    most: usize,
) -> (Option<String>, Answer<'py>) {
    let done = py.detach(|| -> Result<_, String> {
        let limit = Limit::seconds(seconds);
        let r: Value = serde_json::from_str(recipe).map_err(|e| e.to_string())?;
        let d = build(&r, names(values)?, &limit.ctx, &fonts)?;
        let mut left = most;
        let mut parts = vec![];
        for p in d.parts {
            let t = files::triangles(&limit.ctx, &p.solid, fine)
                .map_err(|e| if limit.ctx.is_canceled() { TOO_MUCH.into() } else { e })?;
            left = left
                .checked_sub(t.faces.len())
                .ok_or("those settings make this template too detailed; use fewer or bigger parts")?;
            let v = Array2::from_shape_vec((t.points.len(), 3), t.points.into_iter().flatten().collect())
                .map_err(|e| e.to_string())?;
            let f = Array2::from_shape_vec(
                (t.faces.len(), 3),
                t.faces.into_iter().flatten().map(i64::from).collect(),
            )
            .map_err(|e| e.to_string())?;
            parts.push((p.name, p.color, p.piece, v, f));
        }
        Ok((parts, d.notes, d.warnings))
    });
    match done {
        Ok((parts, notes, warnings)) => {
            let parts = parts
                .into_iter()
                .map(|(n, c, p, v, f)| (n, c, p, v.into_pyarray(py), f.into_pyarray(py)))
                .collect();
            (None, (parts, notes, warnings))
        }
        Err(e) => (Some(e), Default::default()),
    }
}

/// The recipe as triangles from the start, for what the exact engine can't build: (parts, notes, warnings).
#[pyfunction]
pub fn recipe_older<'py>(py: Python<'py>, recipe: &str, values: &str, fonts: PathBuf) -> PyResult<Answer<'py>> {
    let bad = pyo3::exceptions::PyValueError::new_err::<String>;
    let done = py.detach(|| -> Result<_, String> {
        let r: Value = serde_json::from_str(recipe).map_err(|e| e.to_string())?;
        let b = studio3d_tools::older::build(&r, names(values)?, &fonts)?;
        let one = |p: studio3d_tools::Part| (p.name, p.color, p.piece, p.solid.mesh());
        Ok((b.parts.into_iter().map(one).collect::<Vec<_>>(), b.notes, b.warnings))
    });
    let (parts, notes, warnings) = done.map_err(bad)?;
    let one = |(name, color, piece, (v, f)): (String, String, String, (Vec<[f64; 3]>, Vec<[i64; 3]>))| {
        let v = Array2::from_shape_vec((v.len(), 3), v.into_flattened()).map_err(|e| bad(e.to_string()))?;
        let f = Array2::from_shape_vec((f.len(), 3), f.into_flattened()).map_err(|e| bad(e.to_string()))?;
        Ok((name, color, piece, v.into_pyarray(py), f.into_pyarray(py)))
    };
    Ok((parts.into_iter().map(one).collect::<PyResult<_>>()?, notes, warnings))
}

/// The same recipe as a STEP file, each part moved to its place on the plate. (problem or None, text)
#[pyfunction]
pub fn recipe_step(
    py: Python<'_>,
    recipe: &str,
    values: &str,
    fonts: PathBuf,
    moves: Vec<[f64; 3]>,
    name: &str,
    seconds: f64,
) -> (Option<String>, String) {
    let done = py.detach(|| -> Result<_, String> {
        let limit = Limit::seconds(seconds);
        let r: Value = serde_json::from_str(recipe).map_err(|e| e.to_string())?;
        let d = build(&r, names(values)?, &limit.ctx, &fonts)?;
        if d.parts.len() != moves.len() {
            return Err("the parts and their places don't match".into());
        }
        files::step(&d.parts, &moves, name)
    });
    done.map_or_else(|e| (Some(e), String::new()), |s| (None, s))
}
