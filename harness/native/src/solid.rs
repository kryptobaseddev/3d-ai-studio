//! The model check (rust/ready) for the parts of the app that are still Python.

use crate::{in_range, rows};
use numpy::PyReadonlyArray2;
use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::Value;
use studio3d_ready::solid::{self, Ask, Solid};

/// Checks a shape. `ask` is JSON. Gives back (the report as JSON, the mended corners and faces when it had to be mended).
#[pyfunction]
pub fn check<'py>(
    py: Python<'py>,
    vertices: PyReadonlyArray2<'py, f64>,
    faces: PyReadonlyArray2<'py, i64>,
    ask: &str,
) -> PyResult<(String, Option<(Vec<[f64; 3]>, Vec<[i64; 3]>)>)> {
    let (v, f) = (rows(&vertices, "corners")?, rows(&faces, "faces")?);
    in_range(f, v.len())?;
    if f.is_empty() || v.iter().flatten().any(|x| !x.is_finite()) {
        return Err(PyValueError::new_err("that model has no usable shape"));
    }
    let d: Value = serde_json::from_str(ask).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let text = |k: &str| d[k].as_str().unwrap_or_default().to_owned();
    let ask = Ask {
        profile: text("profile"),
        min_wall: d["min_wall"].as_f64().unwrap_or(0.8),
        overhang: d["overhang"].as_f64().unwrap_or(50.0),
        material: text("material"),
        multicolor: d["multicolor"] == true,
        bed: d["bed"].as_array().cloned().unwrap_or_default(),
        repair: d["repair"] == true,
        pieces: d["pieces"].as_i64().unwrap_or(1),
        sliced: d["sliced"].as_object().cloned(),
    };
    Ok(py.detach(|| {
        let mut s = Solid {
            points: v.to_vec(),
            faces: f.to_vec(),
        };
        let report = solid::check(&mut s, &ask);
        let mended = s.points != v || s.faces != f;
        (Value::from(report).to_string(), mended.then_some((s.points, s.faces)))
    }))
}
