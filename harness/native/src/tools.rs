//! The design tools (rust/tools) for the parts of the app that are still Python.

use crate::{in_range, rows};
use numpy::{IntoPyArray, PyArray2, PyReadonlyArray2};
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};
use std::{path::PathBuf, sync::Arc};
use studio3d_tools as tools;

/// name, color, piece, corners, faces
type Part = (String, String, String, Py<PyArray2<f64>>, Py<PyArray2<i64>>);

type Made = (Vec<Part>, Vec<String>, Vec<String>, bool, Vec<Part>);

/// A person's own model, opened once for the tools that change it.
#[pyclass(frozen)]
pub struct Model(Arc<tools::Model>);

#[pymethods]
impl Model {
    #[new]
    fn new(points: PyReadonlyArray2<'_, f64>, faces: PyReadonlyArray2<'_, i64>, notes: Vec<String>) -> PyResult<Self> {
        let (v, f) = (rows(&points, "corners")?, rows(&faces, "faces")?);
        in_range(f, v.len())?;
        tools::Model::new(v, f, notes)
            .map(|m| Self(m.into()))
            .map_err(PyValueError::new_err)
    }
}

/// The same from its file, mended where that is needed. The last few are kept.
#[pyfunction]
pub fn open_for_tools(py: Python<'_>, path: PathBuf) -> PyResult<Model> {
    let m = py.detach(|| studio3d_designs::open(&path));
    m.map(Model).map_err(|e| PyValueError::new_err(e.words().to_string()))
}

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

/// What was filled in, checked: every setting in `params` with its value. `name` is what the design is called.
#[pyfunction]
pub fn read_params(name: &str, params: &str, given: &str) -> PyResult<String> {
    let bad = |e: serde_json::Error| PyValueError::new_err(e.to_string());
    let params: Vec<_> = serde_json::from_str(params).map_err(bad)?;
    let given = serde_json::from_str(given).map_err(bad)?;
    let read = tools::forms::read_all(name, &params, &given).map_err(PyValueError::new_err)?;
    Ok(serde_json::Value::from(read).to_string())
}

/// One of the things to put on a model, checked.
#[pyfunction]
pub fn read_item(item: &str, name: &str) -> PyResult<String> {
    let item = serde_json::from_str(item).map_err(|e| PyValueError::new_err(e.to_string()))?;
    tools::forms::item(&item, name)
        .map(|v| v.to_string())
        .map_err(PyValueError::new_err)
}

/// What such a tool says, as JSON, and its picture as a JPEG file when it makes one.
#[pyfunction]
pub fn answer<'py>(py: Python<'py>, id: &str, given: &str) -> PyResult<(String, Option<Bound<'py, PyBytes>>)> {
    let bad = |e: String| PyValueError::new_err(e);
    let given = serde_json::from_str(given).map_err(|e| bad(e.to_string()))?;
    let p = tools::P {
        given: &given,
        data: std::path::Path::new(""),
        model: None,
    };
    let (said, photo) = py.detach(|| tools::answer(id, &p)).map_err(bad)?;
    Ok((said.to_string(), photo.map(|b| PyBytes::new(py, &b))))
}

/// (parts, notes, warnings, whether the parts lie where they print, parts to look at) of one design. `given` is every
/// setting it has, as JSON.
#[pyfunction]
#[pyo3(signature = (id, given, data, model=None))]
pub fn tool(py: Python<'_>, id: &str, given: &str, data: PathBuf, model: Option<&Bound<'_, Model>>) -> PyResult<Made> {
    let bad = |e: String| PyValueError::new_err(e);
    let given = serde_json::from_str(given).map_err(|e| bad(e.to_string()))?;
    let bare = |parts: Vec<tools::Part>| -> Vec<_> {
        let one = |p: tools::Part| (p.name, p.color, p.piece, p.solid.mesh());
        parts.into_iter().map(one).collect()
    };
    let model = model.map(|m| m.get().0.as_ref());
    let made = py.detach(|| {
        let p = tools::P {
            given: &given,
            data: &data,
            model,
        };
        let b = tools::build(id, &p)?;
        Ok((bare(b.parts), b.notes, b.warnings, b.laid, bare(b.show)))
    });
    let (parts, notes, warnings, laid, show) = made.map_err(bad)?;
    let solids = |parts: Vec<(String, String, String, _)>| -> Vec<Part> {
        let one = |(name, color, piece, (v, f))| (name, color, piece, table(py, v), table(py, f));
        parts.into_iter().map(one).collect()
    };
    Ok((solids(parts), notes, warnings, laid, solids(show)))
}

/// name, corners, faces
type Shape = (String, Py<PyArray2<f64>>, Py<PyArray2<i64>>);

/// What the editor for words and pictures shows: what there is to say about each of `items`, as JSON, and the shapes.
#[pyfunction]
pub fn look_onto(
    py: Python<'_>,
    model: &Bound<'_, Model>,
    items: &str,
    data: PathBuf,
    moving: bool,
) -> PyResult<(String, Vec<Shape>)> {
    let items: Vec<serde_json::Value> =
        serde_json::from_str(items).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let model = model.get();
    let (told, shapes) = py.detach(|| tools::look(&model.0, &items, &data.join("fonts"), moving));
    let shapes = shapes
        .into_iter()
        .map(|(name, (v, f))| (name, table(py, v), table(py, f)));
    Ok((serde_json::Value::from(told).to_string(), shapes.collect()))
}

fn table<T: numpy::Element + Copy>(py: Python<'_>, rows: Vec<[T; 3]>) -> Py<PyArray2<T>> {
    let n = rows.len();
    numpy::ndarray::Array2::from_shape_vec((n, 3), rows.into_flattened())
        .unwrap_or_else(|_| numpy::ndarray::Array2::from_shape_simple_fn((0, 3), || unreachable!()))
        .into_pyarray(py)
        .unbind()
}
