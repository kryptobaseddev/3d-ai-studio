//! Every part of the app that is in Rust, by the name of its Python function, for the parts that are still Python.

use pyo3::{exceptions::PyValueError, prelude::*};
use serde_json::Value;
use studio3d_spools::{Ctx, Fail};

/// What it has to say to the activity log since the last time: (code, printer, kind of error).
#[pyfunction]
pub fn noted() -> Vec<studio3d_spools::journal::Line> {
    studio3d_spools::journal::take()
}

/// Run one of its functions. `places` and `args` are JSON. Gives back ("", the answer as JSON), or what went wrong and why.
#[pyfunction]
pub fn run(py: Python<'_>, places: &str, name: &str, args: &str) -> PyResult<(&'static str, String)> {
    let read = |s: &str| serde_json::from_str::<Value>(s).map_err(|e| PyValueError::new_err(e.to_string()));
    let args = read(args)?;
    let (Some(ctx), Some(args)) = (Ctx::from_json(&read(places)?), args.as_object()) else {
        return Err(PyValueError::new_err("bad request"));
    };
    Ok(match py.detach(|| studio3d_chat::call(&ctx, name, args)) {
        Ok(v) => ("", v.to_string()),
        Err(Fail::Value(why)) => ("value", why),
        Err(Fail::Missing(what)) => ("missing", what),
        Err(Fail::NoFile(why)) => ("no file", why),
        Err(Fail::Runtime(why)) => ("runtime", why),
        Err(Fail::Printer(why)) => ("printer", why),
        Err(Fail::Denied(why)) => ("denied", why),
        Err(Fail::Broken(why)) => ("broken", why),
    })
}
