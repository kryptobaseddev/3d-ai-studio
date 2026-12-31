//! The design tools (rust/tools) for the parts of the app that are still Python.

use numpy::{IntoPyArray, PyArray2};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;
use studio3d_tools as tools;

/// name, color, piece, corners, faces
type Part = (String, String, String, Py<PyArray2<f64>>, Py<PyArray2<i64>>);

type Made = (Vec<Part>, Vec<String>, Vec<String>, bool, Vec<Part>);

/// The tools that are here.
#[pyfunction]
pub fn tool_ids() -> Vec<&'static str> {
    tools::known()
}

/// The tools that give an answer and no model.
#[pyfunction]
pub fn answer_ids() -> Vec<&'static str> {
    tools::answers()
}

/// What such a tool says, as JSON.
#[pyfunction]
pub fn answer(id: &str, given: &str) -> PyResult<String> {
    let bad = |e: String| PyValueError::new_err(e);
    let given = serde_json::from_str(given).map_err(|e| bad(e.to_string()))?;
    let p = tools::P {
        given: &given,
        data: std::path::Path::new(""),
    };
    tools::answer(id, &p).map(|v| v.to_string()).map_err(bad)
}

/// (parts, notes, warnings, whether the parts lie where they print, parts to look at) of one design. `given` is every
/// setting it has, as JSON.
#[pyfunction]
pub fn tool(py: Python<'_>, id: &str, given: &str, data: PathBuf) -> PyResult<Made> {
    let bad = |e: String| PyValueError::new_err(e);
    let given = serde_json::from_str(given).map_err(|e| bad(e.to_string()))?;
    let bare = |parts: Vec<tools::Part>| -> Vec<_> {
        let one = |p: tools::Part| (p.name, p.color, p.piece, p.solid.mesh());
        parts.into_iter().map(one).collect()
    };
    let made = py.detach(|| {
        let p = tools::P {
            given: &given,
            data: &data,
        };
        let b = tools::build(id, &p)?;
        Ok((bare(b.parts), b.notes, b.warnings, b.laid, bare(b.show)))
    });
    let (parts, notes, warnings, laid, show) = made.map_err(bad)?;
    let rows = |parts: Vec<(String, String, String, _)>| -> Vec<Part> {
        let one = |(name, color, piece, (v, f))| (name, color, piece, table(py, v), table(py, f));
        parts.into_iter().map(one).collect()
    };
    Ok((rows(parts), notes, warnings, laid, rows(show)))
}

fn table<T: numpy::Element + Copy>(py: Python<'_>, rows: Vec<[T; 3]>) -> Py<PyArray2<T>> {
    let n = rows.len();
    numpy::ndarray::Array2::from_shape_vec((n, 3), rows.into_flattened())
        .unwrap_or_else(|_| numpy::ndarray::Array2::from_shape_simple_fn((0, 3), || unreachable!()))
        .into_pyarray(py)
        .unbind()
}
