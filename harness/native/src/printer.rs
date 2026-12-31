//! The live connection to a printer (rust/printers) for the parts of the app that are still Python.

use pyo3::{
    exceptions::{PyRuntimeError, PyValueError},
    prelude::*,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use studio3d_printers::{
    camera::{self, Pictures},
    ftp,
    link::{Link, Printer},
    report,
    saved::Printers,
    storage::Store,
    tls::{Identity, Save},
};

use studio3d_spools::{Ctx, Fail};

fn why(e: impl ToString) -> PyErr {
    PyRuntimeError::new_err(e.to_string())
}

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(if s.is_finite() { s.clamp(0.0, 3600.0) } else { 0.0 })
}

/// One printer. Everything that goes in or comes out as a dictionary is JSON.
#[pyclass(frozen, module = "studio3d_native")]
pub struct Connection(Arc<Link>);

/// The app's one connection to a saved printer, opened when it isn't yet.
#[pyfunction]
pub fn link(py: Python<'_>, places: &str, name: &str) -> PyResult<Connection> {
    let ctx = serde_json::from_str(places).ok().and_then(|v| Ctx::from_json(&v));
    let ctx = ctx.ok_or_else(|| why("bad request"))?;
    match py.detach(|| Printers::of(&ctx).link(name)) {
        Ok(l) => Ok(Connection(l)),
        Err(Fail::Value(e)) => Err(PyValueError::new_err(e)),
        Err(Fail::Printer(e)) => Err(why(e)),
        Err(e) => Err(why(format!("{e:?}"))),
    }
}

#[pymethods]
impl Connection {
    /// Connects and waits for the first report. `save` gets the remembered certificates when a new one is added.
    #[new]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        host: String,
        serial: String,
        code: String,
        ports: BTreeMap<u16, u16>,
        pins: BTreeMap<String, String>,
        save: Option<Py<PyAny>>,
        timeout: f64,
    ) -> PyResult<Self> {
        let save = save.map(|f| -> Save {
            Box::new(move |pins| {
                Python::try_attach(|py| {
                    if let Err(e) = f.call1(py, (pins.clone(),)) {
                        e.print(py);
                    }
                });
            })
        });
        let ident = Identity::new(&serial, pins, save);
        let printer = Printer {
            host,
            serial,
            code,
            ident,
            ports: ports.into_iter().collect(),
        };
        py.detach(|| Link::open(printer, secs(timeout)))
            .map(|l| Self(Arc::new(l)))
            .map_err(why)
    }

    /// The same for every handle on one connection.
    #[getter]
    fn id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    fn close(&self, py: Python<'_>) {
        py.detach(|| self.0.close());
    }

    #[getter]
    fn online(&self, py: Python<'_>) -> bool {
        py.detach(|| self.0.online())
    }

    #[getter]
    fn version(&self, py: Python<'_>) -> u64 {
        py.detach(|| self.0.version())
    }

    fn raw(&self, py: Python<'_>) -> String {
        py.detach(|| self.0.raw().to_string())
    }

    /// The raw report with everything personal left out.
    fn report(&self, py: Python<'_>) -> String {
        let p = self.0.printer();
        py.detach(|| report::safe(&self.0.raw(), &[&p.serial, &p.code, &p.host]))
    }

    fn summary(&self, py: Python<'_>) -> String {
        py.detach(|| self.0.summary().to_string())
    }

    fn wait_change(&self, py: Python<'_>, version: i64, timeout: f64) -> u64 {
        py.detach(|| self.0.wait_change(version, secs(timeout)))
    }

    fn command(&self, py: Python<'_>, kind: &str, command: &str, body: &str, timeout: f64) -> PyResult<String> {
        let Ok(Value::Object(body)) = serde_json::from_str(body) else {
            return Err(why("bad request"));
        };
        py.detach(|| self.0.command(kind, command, &body, secs(timeout)))
            .map(|v| v.to_string())
            .map_err(why)
    }

    /// Sends a file to the USB drive or memory card.
    fn upload(&self, py: Python<'_>, path: &str, remote: &str) -> PyResult<()> {
        py.detach(|| ftp::upload(self.0.printer(), path, remote)).map_err(why)
    }

    /// Sends a file to the printer's built-in storage.
    fn keep(&self, py: Python<'_>, path: &str, name: &str) -> PyResult<()> {
        py.detach(|| Store::open(self.0.printer())?.upload(path, name))
            .map_err(why)
    }

    /// The printer's storages, and the files in its own.
    fn stored(&self, py: Python<'_>) -> PyResult<String> {
        py.detach(|| {
            let mut s = Store::open(self.0.printer())?;
            Ok::<_, String>(json!({"places": s.places()?, "files": s.files()?}).to_string())
        })
        .map_err(why)
    }

    fn pictures(&self, py: Python<'_>, model: &str) -> PyResult<Camera> {
        py.detach(|| camera::open(&self.0, model))
            .map(|p| Camera(Mutex::new(Some(p))))
            .map_err(why)
    }
}

#[pyclass(frozen, module = "studio3d_native")]
pub struct Camera(Mutex<Option<Pictures>>);

#[pymethods]
impl Camera {
    /// The next picture.
    fn picture(&self, py: Python<'_>) -> PyResult<Vec<u8>> {
        py.detach(|| match self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            Some(p) => p.picture(),
            None => Err("the camera is closed".into()),
        })
        .map_err(why)
    }

    fn close(&self, py: Python<'_>) {
        py.detach(|| drop(self.0.lock().unwrap_or_else(|e| e.into_inner()).take()));
    }
}
