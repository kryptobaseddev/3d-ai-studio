//! The design tools (rust/tools) for the parts of the app that are still Python.

use numpy::{IntoPyArray, PyArray2};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;
use studio3d_tools as tools;

/// name, color, piece, corners, faces
type Part = (String, String, String, Py<PyArray2<f64>>, Py<PyArray2<i64>>);

/// The tools that are here.
#[pyfunction]
pub fn tool_ids() -> Vec<&'static str> {
    tools::known()
}

/// (parts, notes, warnings) of one design. `given` is every setting it has, as JSON.
#[pyfunction]
pub fn tool(py: Python<'_>, id: &str, given: &str, fonts: PathBuf) -> PyResult<(Vec<Part>, Vec<String>, Vec<String>)> {
    let bad = |e: String| PyValueError::new_err(e);
    let given = serde_json::from_str(given).map_err(|e| bad(e.to_string()))?;
    let made = py.detach(|| {
        let b = tools::build(
            id,
            &tools::P {
                given: &given,
                fonts: &fonts,
            },
        )?;
        let parts: Vec<_> = b
            .parts
            .into_iter()
            .map(|p| (p.name, p.color, p.piece, p.solid.mesh()))
            .collect();
        Ok((parts, b.notes, b.warnings))
    });
    let (parts, notes, warnings) = made.map_err(bad)?;
    let parts = parts
        .into_iter()
        .map(|(name, color, piece, (v, f))| (name, color, piece, table(py, v), table(py, f)))
        .collect();
    Ok((parts, notes, warnings))
}

fn table<T: numpy::Element + Copy>(py: Python<'_>, rows: Vec<[T; 3]>) -> Py<PyArray2<T>> {
    let n = rows.len();
    numpy::ndarray::Array2::from_shape_vec((n, 3), rows.into_flattened())
        .unwrap_or_else(|_| numpy::ndarray::Array2::from_shape_simple_fn((0, 3), || unreachable!()))
        .into_pyarray(py)
        .unbind()
}
