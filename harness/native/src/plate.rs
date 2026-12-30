//! A model in several colors (rust/ready) for the parts of the app that are still Python.

use numpy::{IntoPyArray, PyArray1, PyArray2, PyArrayMethods};
use pyo3::{
    exceptions::{PyOSError, PyValueError},
    prelude::*,
};
use std::path::PathBuf;
use studio3d_ready::plate;
use studio3d_spools::Fail;

fn said(e: Fail) -> PyErr {
    match e {
        Fail::Value(why) => PyValueError::new_err(why),
        e => PyOSError::new_err(format!("{e:?}")),
    }
}

type Shape<'py> = (
    Bound<'py, PyArray2<f64>>,
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<i64>>,
);

#[pyclass(frozen)]
pub struct Plate(plate::Plate);

#[pymethods]
impl Plate {
    #[new]
    fn new(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        py.detach(|| plate::Plate::read(&path)).map(Self).map_err(said)
    }

    #[getter]
    fn colors(&self) -> Vec<String> {
        self.0.colors.clone()
    }

    #[getter]
    fn plates(&self) -> usize {
        self.0.plates
    }

    #[getter]
    fn used(&self) -> Vec<i64> {
        self.0.used.iter().copied().collect()
    }

    /// First and last part of each thing on the plate.
    #[getter]
    fn groups(&self) -> Vec<(usize, usize)> {
        self.0.groups.iter().map(|g| (g.start, g.end)).collect()
    }

    /// (corners, faces, filament of each face) for each part.
    fn parts<'py>(&self, py: Python<'py>) -> PyResult<Vec<Shape<'py>>> {
        let each = |p: &plate::Part| {
            let points = p
                .points
                .as_flattened()
                .to_vec()
                .into_pyarray(py)
                .reshape([p.points.len(), 3])?;
            let faces = p
                .faces
                .as_flattened()
                .to_vec()
                .into_pyarray(py)
                .reshape([p.faces.len(), 3])?;
            Ok((points, faces, p.which.clone().into_pyarray(py)))
        };
        self.0.parts.iter().map(each).collect()
    }

    fn write(&self, py: Python<'_>, path: PathBuf, by: [f64; 3], one: bool) -> PyResult<()> {
        py.detach(|| self.0.write(&path, by, one)).map_err(said)
    }
}
