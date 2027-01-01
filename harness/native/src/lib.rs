//! Python bindings. Every input is checked here, so the code behind it can index freely.

mod files;
mod mesh;
mod plate;
mod printer;
mod recipe;
mod records;
mod shape;
mod solid;
mod strength;
mod tools;

use numpy::{
    IntoPyArray, PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods,
};
use pyo3::{exceptions::PyValueError, prelude::*};
use rayon::prelude::*;
use studio3d_ready::strength as ready;

fn rows<'a, T: numpy::Element>(a: &'a PyReadonlyArray2<'_, T>, what: &str) -> PyResult<&'a [[T; 3]]> {
    let flat = a
        .as_slice()
        .map_err(|_| PyValueError::new_err(format!("{what} must be one block of memory")))?;
    let (out, rest) = flat.as_chunks::<3>();
    if a.shape()[1] != 3 || !rest.is_empty() {
        return Err(PyValueError::new_err(format!("{what} must have three columns")));
    }
    Ok(out)
}

fn line<'a>(a: &'a PyReadonlyArray1<'_, f64>, n: usize, what: &str) -> PyResult<&'a [f64]> {
    let s = a
        .as_slice()
        .map_err(|_| PyValueError::new_err(format!("{what} must be one block of memory")))?;
    if s.len() != n {
        return Err(PyValueError::new_err(format!("{what} must have one value per face")));
    }
    Ok(s)
}

fn in_range(faces: &[[i64; 3]], n: usize) -> PyResult<()> {
    if faces.iter().flatten().any(|&i| i < 0 || i as usize >= n) {
        return Err(PyValueError::new_err("a face points at a corner that does not exist"));
    }
    Ok(())
}

type Layer<'py> = (
    PyReadonlyArray2<'py, f64>,
    PyReadonlyArray2<'py, i64>,
    PyReadonlyArray1<'py, f64>,
    [f64; 3],
);

/// Draw layers of (corners on screen, faces, shade per face, colour). Returns height * width * 3 bytes.
#[pyfunction]
fn draw<'py>(
    py: Python<'py>,
    layers: Vec<Layer<'py>>,
    width: usize,
    height: usize,
    background: u8,
) -> PyResult<Bound<'py, PyArray1<u8>>> {
    if width == 0 || height == 0 || width.saturating_mul(height) > 100_000_000 {
        return Err(PyValueError::new_err("that picture size can't be drawn"));
    }
    let mut views = Vec::with_capacity(layers.len());
    for (v, f, s, color) in &layers {
        let (v, f) = (rows(v, "corners")?, rows(f, "faces")?);
        in_range(f, v.len())?;
        views.push((v, f, line(s, f.len(), "shade")?, *color));
    }
    let rgb = py.detach(|| {
        let mut c = studio3d_shape::raster::Canvas::new(width, height, background);
        for (v, f, s, color) in views {
            for (t, &shade) in f.iter().zip(s) {
                c.triangle(t.map(|i| v[i as usize]), shade, color);
            }
        }
        c.rgb
    });
    Ok(rgb.into_pyarray(py))
}

type Turned = ([f64; 3], [f64; 3], f64, f64);

/// For each rotation: (lowest corner, highest corner, area that needs support, area on the plate).
#[pyfunction]
fn score_turns(
    py: Python<'_>,
    vertices: PyReadonlyArray2<'_, f64>,
    faces: PyReadonlyArray2<'_, i64>,
    normals: PyReadonlyArray2<'_, f64>,
    areas: PyReadonlyArray1<'_, f64>,
    rotations: Vec<[[f64; 3]; 3]>,
    limit_deg: f64,
) -> PyResult<Vec<Turned>> {
    let (v, f, n) = (
        rows(&vertices, "corners")?,
        rows(&faces, "faces")?,
        rows(&normals, "normals")?,
    );
    in_range(f, v.len())?;
    let a = line(&areas, f.len(), "areas")?;
    if n.len() != f.len() {
        return Err(PyValueError::new_err("normals must have one row per face"));
    }
    Ok(py.detach(|| {
        rotations
            .par_iter()
            .map(|r| {
                let t = ready::turned(v, f, n, a, r, limit_deg);
                (t.lo, t.hi, t.overhang, t.contact)
            })
            .collect()
    }))
}

/// How many edges are not shared by exactly two faces.
#[pyfunction]
fn broken_edges(py: Python<'_>, faces: PyReadonlyArray2<'_, i64>) -> PyResult<usize> {
    let f = rows(&faces, "faces")?;
    Ok(py.detach(|| mesh::broken_edges(f)))
}

/// The <vertex> and <triangle> lines of a 3MF file.
#[pyfunction]
fn mesh_xml(
    py: Python<'_>,
    vertices: PyReadonlyArray2<'_, f64>,
    faces: PyReadonlyArray2<'_, i64>,
) -> PyResult<(String, String)> {
    let (v, f) = (rows(&vertices, "corners")?, rows(&faces, "faces")?);
    Ok(py.detach(|| mesh::xml(v, f)))
}

type Laid<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray1<bool>>,
    Bound<'py, PyArray1<f64>>,
);

/// Bend a flat drawing onto a model, around `at`. Returns its points, which of them met the model, and the thickness there.
#[pyfunction]
fn lay_on<'py>(
    py: Python<'py>,
    vertices: PyReadonlyArray2<'py, f64>,
    faces: PyReadonlyArray2<'py, i64>,
    at: [f64; 3],
    out: [f64; 3],
    up: [f64; 3],
    points: PyReadonlyArray2<'py, f64>,
) -> PyResult<Laid<'py>> {
    let (v, f, p) = (
        rows(&vertices, "corners")?,
        rows(&faces, "faces")?,
        rows(&points, "points")?,
    );
    in_range(f, v.len())?;
    if p.iter()
        .chain([&at, &out, &up])
        .flatten()
        .any(|x| !x.is_finite() || x.abs() > 1e5)
    {
        return Err(PyValueError::new_err("a point is too far away"));
    }
    let (place, hit, thick) = py.detach(|| studio3d_tools::lay::lay(v, f, at, out, up, p));
    let flat = place.concat().into_pyarray(py).reshape([p.len(), 3])?;
    Ok((flat, hit.into_pyarray(py), thick.into_pyarray(py)))
}

#[pymodule]
fn studio3d_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<printer::Connection>()?;
    m.add_class::<printer::Camera>()?;
    m.add_class::<plate::Plate>()?;
    m.add_class::<tools::Model>()?;
    m.add_function(wrap_pyfunction!(printer::link, m)?)?;
    m.add("VERSION", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(draw, m)?)?;
    m.add_function(wrap_pyfunction!(score_turns, m)?)?;
    m.add_function(wrap_pyfunction!(broken_edges, m)?)?;
    m.add_function(wrap_pyfunction!(solid::check, m)?)?;
    m.add_function(wrap_pyfunction!(files::open_model, m)?)?;
    m.add_function(wrap_pyfunction!(shape::fins_best, m)?)?;
    m.add_function(wrap_pyfunction!(shape::fins_draw, m)?)?;
    m.add_function(wrap_pyfunction!(shape::overhang, m)?)?;
    m.add_function(wrap_pyfunction!(shape::joined, m)?)?;
    m.add_function(wrap_pyfunction!(shape::lighter, m)?)?;
    m.add_function(wrap_pyfunction!(shape::heal, m)?)?;
    m.add_function(wrap_pyfunction!(strength::choose, m)?)?;
    m.add_function(wrap_pyfunction!(mesh_xml, m)?)?;
    m.add_function(wrap_pyfunction!(recipe::recipe, m)?)?;
    m.add_function(wrap_pyfunction!(recipe::recipe_step, m)?)?;
    m.add_function(wrap_pyfunction!(recipe::recipe_older, m)?)?;
    m.add_function(wrap_pyfunction!(lay_on, m)?)?;
    m.add_function(wrap_pyfunction!(shape::measure, m)?)?;
    m.add_function(wrap_pyfunction!(shape::compare, m)?)?;
    m.add_function(wrap_pyfunction!(shape::make_solid, m)?)?;
    m.add_function(wrap_pyfunction!(shape::one_piece, m)?)?;
    m.add_function(wrap_pyfunction!(shape::join_up, m)?)?;
    m.add_function(wrap_pyfunction!(shape::rebuild, m)?)?;
    m.add_function(wrap_pyfunction!(shape::picture, m)?)?;
    m.add_function(wrap_pyfunction!(tools::open_for_tools, m)?)?;
    m.add_function(wrap_pyfunction!(tools::tool_ids, m)?)?;
    m.add_function(wrap_pyfunction!(tools::answer_ids, m)?)?;
    m.add_function(wrap_pyfunction!(tools::answer, m)?)?;
    m.add_function(wrap_pyfunction!(tools::tool, m)?)?;
    m.add_function(wrap_pyfunction!(tools::read_params, m)?)?;
    m.add_function(wrap_pyfunction!(tools::read_item, m)?)?;
    m.add_function(wrap_pyfunction!(tools::look_onto, m)?)?;
    m.add_function(wrap_pyfunction!(files::lay_out, m)?)?;
    m.add_function(wrap_pyfunction!(files::design_files, m)?)?;
    m.add_function(wrap_pyfunction!(files::color_3mf, m)?)?;
    m.add_function(wrap_pyfunction!(files::model_picture, m)?)?;
    m.add_function(wrap_pyfunction!(records::noted, m)?)?;
    m.add_function(wrap_pyfunction!(records::run, m)?)?;
    Ok(())
}
