//! Measuring, comparing, mending and drawing shapes (rust/shape) for the parts of the app that are still Python.

use crate::{in_range, rows};
use numpy::{IntoPyArray, PyArray1, PyReadonlyArray2};
use pyo3::{exceptions::PyValueError, prelude::*};
use std::path::{Path, PathBuf};
use studio3d_ready::solid::Solid;
use studio3d_shape::{self as shape, fins};

type Corners<'py> = PyReadonlyArray2<'py, f64>;
type Faces<'py> = PyReadonlyArray2<'py, i64>;
type Shape = (Vec<[f64; 3]>, Vec<[i64; 3]>);
/// a new shape, when there is one, and what the person is told about it
type Changed = (Option<Shape>, Option<String>);

fn solid(v: &Corners, f: &Faces) -> PyResult<Solid> {
    let (v, f) = (rows(v, "corners")?, rows(f, "faces")?);
    in_range(f, v.len())?;
    if f.is_empty() || v.iter().flatten().any(|x| !x.is_finite()) {
        return Err(PyValueError::new_err("that model has no usable shape"));
    }
    Ok(Solid {
        points: v.to_vec(),
        faces: f.to_vec(),
    })
}

fn shape_of(s: Solid) -> Shape {
    (s.points, s.faces)
}

/// Its sizes, as JSON.
#[pyfunction]
#[pyo3(signature = (vertices, faces, at=None))]
pub fn measure(py: Python<'_>, vertices: Corners, faces: Faces, at: Option<f64>) -> PyResult<String> {
    let s = solid(&vertices, &faces)?;
    let r = py.detach(|| shape::sizes(&s, at)).map_err(PyValueError::new_err)?;
    Ok(r.to_string())
}

/// How close two shapes are and where they differ, as JSON.
#[pyfunction]
pub fn compare(py: Python<'_>, v1: Corners, f1: Faces, v2: Corners, f2: Faces) -> PyResult<String> {
    let (a, b) = (solid(&v1, &f1)?, solid(&v2, &f2)?);
    let r = py.detach(|| shape::compare(&a, &b)).map_err(PyValueError::new_err)?;
    Ok(r.to_string())
}

#[pyfunction]
pub fn make_solid(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Changed> {
    let s = solid(&vertices, &faces)?;
    let r = py.detach(|| shape::make_solid(&s)).map_err(PyValueError::new_err)?;
    Ok(r.map_or((None, None), |(s, note)| (Some(shape_of(s)), Some(note))))
}

#[pyfunction]
pub fn one_piece(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Changed> {
    let s = solid(&vertices, &faces)?;
    let r = py.detach(|| shape::one_piece(&s)).map_err(PyValueError::new_err)?;
    Ok(r.map_or((None, None), |(s, note)| (Some(shape_of(s)), note)))
}

#[pyfunction]
pub fn join_up(py: Python<'_>, parts: Vec<(Corners, Faces)>) -> PyResult<(Shape, Option<String>)> {
    let parts = parts.iter().map(|(v, f)| solid(v, f)).collect::<PyResult<Vec<_>>>()?;
    let (s, note) = py.detach(|| shape::join(parts)).map_err(PyValueError::new_err)?;
    Ok((shape_of(s), note))
}

#[pyfunction]
pub fn rebuild(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Shape> {
    let s = solid(&vertices, &faces)?;
    py.detach(|| shape::rebuild(&s))
        .map(shape_of)
        .map_err(PyValueError::new_err)
}

/// `px` by `px` pixels, three bytes each, seen from `turn` and `lift` degrees.
#[pyfunction]
pub fn picture<'py>(
    py: Python<'py>,
    vertices: Corners,
    faces: Faces,
    turn: f64,
    lift: f64,
    px: usize,
) -> PyResult<Bound<'py, PyArray1<u8>>> {
    if !(1..=4000).contains(&px) {
        return Err(PyValueError::new_err("that picture size can't be drawn"));
    }
    let s = solid(&vertices, &faces)?;
    Ok(py.detach(|| shape::picture(&s, turn, lift, px)).into_pyarray(py))
}

fn engine_with<T>(
    choices: &str,
    at: &(PathBuf, PathBuf, PathBuf),
    layer: f64,
    material: &str,
    go: impl FnOnce(&fins::Engine) -> T,
) -> PyResult<T> {
    let choices = serde_json::from_str(choices).map_err(|e| PyValueError::new_err(e.to_string()))?;
    let (node, script, names) = at;
    Ok(go(&fins::Engine {
        node,
        script,
        names,
        layer,
        material,
        choices: &choices,
    }))
}

/// Snap-off fins: (the numbers as JSON, the part if it was changed, the fins). `at`: Node, the engine, our names for its settings.
#[pyfunction]
pub fn fins_best(
    py: Python<'_>,
    vertices: Corners,
    faces: Faces,
    layer: f64,
    material: &str,
    choices: &str,
    at: (PathBuf, PathBuf, PathBuf),
) -> PyResult<(String, Option<Shape>, Option<Shape>)> {
    let s = solid(&vertices, &faces)?;
    let made = py.detach(|| engine_with(choices, &at, layer, material, |e| fins::best(&s, e)))?;
    let made = made.map_err(|e| match e {
        fins::Fail::No(why) => PyValueError::new_err(why),
        fins::Fail::Engine(why) => pyo3::exceptions::PyRuntimeError::new_err(why),
    })?;
    Ok((
        made.facts.to_string(),
        made.part.map(shape_of),
        made.walls.map(shape_of),
    ))
}

/// One fin under each line, as JSON.
#[pyfunction]
pub fn fins_draw(
    py: Python<'_>,
    part: &str,
    lines: Vec<[[f64; 3]; 2]>,
    layer: f64,
    material: &str,
    choices: &str,
    at: (PathBuf, PathBuf, PathBuf),
) -> PyResult<String> {
    let made = py.detach(|| {
        engine_with(choices, &at, layer, material, |e| {
            fins::draw(Path::new(part), &lines, e)
        })
    })?;
    Ok(serde_json::Value::from(made.map_err(PyValueError::new_err)?).to_string())
}

/// How much hangs over the air, in mm².
#[pyfunction]
pub fn overhang(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<f64> {
    let s = solid(&vertices, &faces)?;
    Ok(py.detach(|| fins::overhang(&s)))
}

/// Bodies that touch made into one. None: it stays as it is.
#[pyfunction]
pub fn joined(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Option<Shape>> {
    let s = solid(&vertices, &faces)?;
    Ok(py.detach(|| fins::joined(&s)).map(shape_of))
}

/// A lighter copy for the fin engine. None: it is light enough.
#[pyfunction]
pub fn lighter(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Option<Shape>> {
    let s = solid(&vertices, &faces)?;
    Ok(py.detach(|| fins::lighter(&s)).map(shape_of))
}

/// An opened model with holes, mended as well as it goes.
#[pyfunction]
pub fn heal(py: Python<'_>, vertices: Corners, faces: Faces) -> PyResult<Shape> {
    let mut s = solid(&vertices, &faces)?;
    py.detach(|| fins::heal(&mut s));
    Ok(shape_of(s))
}
