//! Runs the scripts that shape a model in the chat. They are written in the words of words.py, and run by RustPython, which is built
//! here without its way to the computer: no files, no internet, no other programs. It happens in a program of its own (`studio3d
//! script-job FOLDER`) with limits on its time and memory, so that a mistake in a script can't stop the app.

mod shapes;

use rustix::process::{Resource, Rlimit, setrlimit};
use rustpython_vm::{
    AsObject, Interpreter, PyObject, PyObjectRef, PyResult, Settings, VirtualMachine,
    builtins::{PyFloat, PyInt, PyList, PyStr, PyTuple},
    compiler::Mode,
    function::FuncArgs,
};
use serde_json::{Value, json};
use shapes::{Said, Shapes};
use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
    thread,
};
use studio3d_ready::solid::Solid;

const WORDS: &str = include_str!("words.py");
const MEMORY: u64 = 6 << 30;
/// Room for functions that call themselves.
const STACK: usize = 512 << 20;

thread_local! {
    static SHAPES: RefCell<Shapes> = RefCell::default();
}

/// What a script made: the shape, and its parts with their colors when it kept those apart.
pub struct Made {
    pub shape: Solid,
    pub parts: Vec<(Solid, String, String)>,
}

fn object(v: &Value, vm: &VirtualMachine) -> PyObjectRef {
    match v {
        Value::Null => vm.ctx.none(),
        Value::Bool(b) => vm.ctx.new_bool(*b).into(),
        Value::Number(n) => match n.as_i64() {
            Some(n) => vm.ctx.new_int(n).into(),
            None => vm.ctx.new_float(n.as_f64().unwrap_or(0.0)).into(),
        },
        Value::String(s) => vm.ctx.new_str(s.as_str()).into(),
        Value::Array(a) => vm.ctx.new_list(a.iter().map(|x| object(x, vm)).collect()).into(),
        Value::Object(o) => {
            let d = vm.ctx.new_dict();
            for (k, x) in o {
                let _ = d.set_item(k.as_str(), object(x, vm), vm);
            }
            d.into()
        }
    }
}

/// Numbers, words, yes or no, and lists of them. Anything else is said by its kind, which no shape takes.
fn value(o: &PyObject, vm: &VirtualMachine) -> Value {
    if vm.is_none(o) {
        Value::Null
    } else if o.is(&vm.ctx.true_value) || o.is(&vm.ctx.false_value) {
        json!(o.is(&vm.ctx.true_value))
    } else if let Some(x) = o.downcast_ref::<PyFloat>() {
        let x = x.to_f64();
        if x.is_finite() { json!(x) } else { json!(x.to_string()) }
    } else if let Some(x) = o.downcast_ref::<PyInt>() {
        let s = x.to_str_radix_10();
        s.parse::<i64>()
            .map_or_else(|_| json!(s.parse::<f64>().unwrap_or(0.0)), |n| json!(n))
    } else if let Some(s) = o.downcast_ref::<PyStr>() {
        json!(s.to_string_lossy())
    } else if let Some(l) = o.downcast_ref::<PyList>() {
        l.borrow_vec().iter().map(|x| value(x, vm)).collect()
    } else if let Some(t) = o.downcast_ref::<PyTuple>() {
        t.as_slice().iter().map(|x| value(x, vm)).collect()
    } else {
        json!(o.class().name().to_string())
    }
}

fn geo(given: FuncArgs, vm: &VirtualMachine) -> PyResult {
    let given: Vec<Value> = given.args.iter().map(|x| value(x, vm)).collect();
    let said = SHAPES.with_borrow_mut(|s| s.answer(&given));
    said.map(|v| object(&v, vm)).map_err(|e| vm.new_value_error(e))
}

/// Runs a script here. `fonts`: the file for plain lettering, and the folder with the app's styles.
pub fn run(code: &str, params: &Value, fonts: [PathBuf; 2]) -> Said<Made> {
    SHAPES.set(Shapes::new(fonts));
    let new = Interpreter::builder(Settings::default());
    let own = rustpython_stdlib::stdlib_module_defs(&new.ctx);
    let new = new
        .add_native_modules(&own)
        .add_frozen_modules(rustpython_pylib::FROZEN_STDLIB);
    let made = new.build().enter(|vm| {
        let go = || -> PyResult<Value> {
            let all = vm.new_scope_with_builtins();
            all.globals.set_item("_geo", vm.new_function("_geo", geo).into(), vm)?;
            let words = vm.compile(WORDS, Mode::Exec, "words.py".to_string());
            vm.run_code_obj(words.map_err(|e| vm.new_runtime_error(e.to_string()))?, all.clone())?;
            let run = all.globals.get_item("_run", vm)?;
            let made = run.call((code.to_string(), object(params, vm)), vm)?;
            Ok(value(&made, vm))
        };
        go().map_err(|e| {
            let mut s = String::new();
            let _ = vm.write_exception(&mut s, &e);
            s
        })
    })?;
    if let Some(wrong) = made.as_str() {
        return Err(wrong.into());
    }
    let solid = |v: &Value| SHAPES.with_borrow(|s| s.solid(v.as_i64().unwrap_or(-1)).cloned());
    let shape = solid(&made[0])?;
    if shape.faces.is_empty() {
        return Err("the model is empty: nothing is left of it".into());
    }
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let parts = made[1].as_array().into_iter().flatten();
    let parts: Said<Vec<_>> = parts.map(|p| Ok((solid(&p[0])?, word(&p[1]), word(&p[2])))).collect();
    Ok(Made { shape, parts: parts? })
}

// ---- the program of its own

fn write(s: &Solid, path: &Path) -> io::Result<()> {
    let mut out = Vec::with_capacity(16 + 24 * (s.points.len() + s.faces.len()));
    out.extend((s.points.len() as u64).to_le_bytes());
    out.extend(s.points.iter().flatten().flat_map(|x| x.to_le_bytes()));
    out.extend(s.faces.iter().flatten().flat_map(|i| i.to_le_bytes()));
    fs::write(path, out)
}

/// The work that rust/designs/src/script.rs left in the folder: job.json in, made.json and the shapes out. That side reads them again.
pub fn job(folder: &Path) -> io::Result<()> {
    let j: Value = serde_json::from_slice(&fs::read(folder.join("job.json"))?)?;
    let cpu = j["cpu"].as_u64().unwrap_or(80);
    let limit = |n| Rlimit {
        current: Some(n),
        maximum: Some(n),
    };
    setrlimit(Resource::Cpu, limit(cpu * 4)).ok(); // joining shapes uses every core
    setrlimit(Resource::As, limit(MEMORY)).ok();
    let word = |k: &str| j[k].as_str().unwrap_or_default();
    let fonts = [word("plain"), word("styles")].map(Into::into);
    let work = || run(word("script"), &j["params"], fonts);
    let made =
        thread::scope(|s| Ok::<_, io::Error>(thread::Builder::new().stack_size(STACK).spawn_scoped(s, work)?.join()))?;
    let said = match made.unwrap_or_else(|_| Err("the script could not be finished".into())) {
        Err(e) => json!({"wrong": e}),
        Ok(m) => {
            write(&m.shape, &folder.join("shape"))?;
            for (i, (s, _, _)) in m.parts.iter().enumerate() {
                write(s, &folder.join(format!("part_{i}")))?;
            }
            json!({"parts": m.parts.iter().map(|(_, c, n)| json!([c, n])).collect::<Vec<_>>()})
        }
    };
    fs::write(folder.join("made.json"), said.to_string())
}
