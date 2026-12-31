//! Laying a design out and writing its files (rust/tools), for the parts of the app that are still Python.

use crate::{in_range, rows};
use numpy::PyReadonlyArray2;
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::PathBuf;
use studio3d_tools::{files, rows as plate};

/// corners, faces, name, color, piece
type Item<'py> = (
    PyReadonlyArray2<'py, f64>,
    PyReadonlyArray2<'py, i64>,
    String,
    String,
    String,
);

fn items<'a>(all: &'a [Item<'_>]) -> PyResult<Vec<files::Item<'a>>> {
    let one = |(v, f, name, color, piece): &'a Item<'_>| {
        let (points, faces) = (rows(v, "corners")?, rows(f, "faces")?);
        in_range(faces, points.len())?;
        let (name, color, piece) = (name.clone(), color.clone(), piece.clone());
        Ok(files::Item {
            points,
            faces,
            name,
            color,
            piece,
        })
    };
    all.iter().map(one).collect()
}

/// How far each part moves to its place on the plate. A part is its piece and its bounding box.
#[pyfunction]
pub fn lay_out(parts: Vec<(String, [f64; 6])>, together: bool) -> Vec<[f64; 3]> {
    plate::lay_out(&parts, together)
}

/// Writes every file of a design into `folder`. Returns their names as JSON.
#[pyfunction]
pub fn design_files(
    py: Python<'_>,
    parts: Vec<Item<'_>>,
    folder: PathBuf,
    title: &str,
    look: bool,
    show: Option<Vec<Item<'_>>>,
) -> PyResult<String> {
    let parts = items(&parts)?;
    let show = show.as_deref().map(items).transpose()?;
    let made = py.detach(|| files::write(&parts, &folder, title, look, show.as_deref()));
    made.map(|v| v.to_string()).map_err(PyValueError::new_err)
}

/// Only the 3MF, at `path`.
#[pyfunction]
pub fn color_3mf(py: Python<'_>, parts: Vec<Item<'_>>, path: PathBuf, title: &str) -> PyResult<bool> {
    let parts = items(&parts)?;
    let to = std::io::BufWriter::new(std::fs::File::create(path)?);
    py.detach(|| files::color_3mf(&parts, title, to))
        .map_err(PyValueError::new_err)?;
    Ok(true)
}

/// Only the picture, as a PNG at `path`.
#[pyfunction]
pub fn model_picture(
    py: Python<'_>,
    parts: Vec<Item<'_>>,
    path: PathBuf,
    width: usize,
    view: (f64, f64),
) -> PyResult<bool> {
    let parts = items(&parts)?;
    if !(1..=4000).contains(&width) {
        return Err(PyValueError::new_err("that picture size can't be drawn"));
    }
    let png = py
        .detach(|| files::picture(&parts, width, view))
        .map_err(PyValueError::new_err)?;
    std::fs::write(path, png)?;
    Ok(true)
}

/// The shape in a model file: its corners and its triangles.
#[pyfunction]
pub fn open_model<'py>(
    py: Python<'py>,
    path: PathBuf,
) -> PyResult<(Bound<'py, numpy::PyArray2<f64>>, Bound<'py, numpy::PyArray2<i64>>)> {
    let bad = |e: String| pyo3::exceptions::PyValueError::new_err(e);
    let s = py.detach(|| studio3d_ready::open::open(&path)).map_err(bad)?;
    let (n, m) = (s.points.len(), s.faces.len());
    let v =
        numpy::ndarray::Array2::from_shape_vec((n, 3), s.points.into_flattened()).map_err(|e| bad(e.to_string()))?;
    let f = numpy::ndarray::Array2::from_shape_vec((m, 3), s.faces.into_flattened()).map_err(|e| bad(e.to_string()))?;
    Ok((
        numpy::IntoPyArray::into_pyarray(v, py),
        numpy::IntoPyArray::into_pyarray(f, py),
    ))
}
