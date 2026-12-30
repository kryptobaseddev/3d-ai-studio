//! The print direction (rust/ready) for the parts of the app that are still Python.

use crate::{in_range, rows};
use numpy::PyReadonlyArray2;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyDict};
use studio3d_ready::strength::{self, Row};
use studio3d_spools::Fail;

fn said<'py>(py: Python<'py>, r: &Row) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("score", r.score)?;
    d.set_item("transform", r.transform)?;
    d.set_item("fits", r.fits)?;
    d.set_item("overhang_mm2", r.overhang)?;
    d.set_item("contact_mm2", r.contact)?;
    d.set_item("height_mm", r.height)?;
    d.set_item("across_layers", r.across)?;
    d.set_item("as_is", r.as_is)?;
    Ok(d)
}

type Said<'py> = (
    Bound<'py, PyDict>,
    Bound<'py, PyDict>,
    usize,
    Option<[f64; 3]>,
    &'static str,
);

/// (the best way, the way it came, how many were tried, the pull, where that came from).
#[pyfunction]
pub fn choose<'py>(
    py: Python<'py>,
    vertices: PyReadonlyArray2<'py, f64>,
    faces: PyReadonlyArray2<'py, i64>,
    bed: [f64; 3],
    pull: Option<[f64; 3]>,
    goal: &str,
    limit_deg: f64,
) -> PyResult<Said<'py>> {
    let (v, f) = (rows(&vertices, "corners")?, rows(&faces, "faces")?);
    in_range(f, v.len())?;
    if f.is_empty() || v.iter().flatten().any(|x| !x.is_finite()) {
        return Err(PyValueError::new_err("that model has no usable shape"));
    }
    let c = py
        .detach(|| strength::choose(v, f, bed, pull, goal, limit_deg))
        .map_err(|e| match e {
            Fail::Value(why) => PyValueError::new_err(why),
            e => PyValueError::new_err(format!("{e:?}")),
        })?;
    Ok((
        said(py, &c.rows[c.best])?,
        said(py, &c.rows[0])?,
        c.rows.len(),
        c.pull,
        c.source,
    ))
}
