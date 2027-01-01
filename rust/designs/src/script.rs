//! Runs a model script from the chat: Python, in a program of its own that can't touch the computer. Twin of `run_script_text` in
//! harness/studio3d/sandbox.py, which also has what runs inside (`job`) and decides what a script may use.

use crate::{Draft, broken};
use serde_json::Value;
use std::{env, fs, path::Path, process::Command};
use studio3d_ready::{open::open, program, solid::Solid};
use studio3d_spools::{Ctx, Fail, Res};

/// What a script made: the shape, and its parts with their colors when it kept those apart.
pub struct Made {
    pub shape: Solid,
    pub parts: Vec<(Solid, String, String)>,
}

fn stop<T>(why: String) -> Res<T> {
    Err(Fail::Runtime(why))
}

pub fn run(ctx: &Ctx, script: &str, params: &Value, seconds: f64, cpu: u32) -> Res<Made> {
    let d = Draft::new()?;
    let home = ctx.data.parent().unwrap_or(&ctx.data);
    fs::write(d.join("model.py"), script).map_err(broken)?;
    fs::write(d.join("params.json"), params.to_string()).map_err(broken)?;
    let python = ctx.python.as_deref().unwrap_or(Path::new("python3"));
    let mut c = Command::new(python);
    let secret = |k: &str| ["KEY", "TOKEN", "SECRET", "PASSWORD"].iter().any(|w| k.contains(w));
    c.env_clear()
        .envs(env::vars_os().filter(|(k, _)| !secret(&k.to_string_lossy().to_uppercase())))
        .env("PYTHONPATH", home)
        .env("MPLBACKEND", "Agg")
        .env("HOME", &d.0)
        .env("TMPDIR", &d.0)
        .envs(["OMP", "OPENBLAS", "MKL", "NUMEXPR"].map(|n| (format!("{n}_NUM_THREADS"), "1")))
        .current_dir(&d.0)
        .args([
            "-c",
            "import sys; from studio3d.sandbox import job; job(sys.argv[1], int(sys.argv[2]))",
        ])
        .arg(&d.0)
        .arg(cpu.to_string());
    let Some(r) = program::ask(&mut c, None, seconds).map_err(broken)? else {
        return stop(format!("authored script exceeded {seconds}s wall-clock timeout"));
    };
    let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    let (out, err) = (said(&r.out), said(&r.err));
    if r.code != 0 || !out.contains("STUDIO3D_OK") {
        let why = [err, out].into_iter().find(|w| !w.is_empty());
        return stop(format!(
            "authored script failed:\n{}",
            why.as_deref().unwrap_or("no output")
        ));
    }
    let read =
        |name: &str| open(&d.join(name)).map_err(|_| Fail::Runtime("authored script did not produce a mesh".into()));
    let shape = read("model.ply")?;
    let list = fs::read(d.join("parts.json")).ok();
    let list = list
        .and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok())
        .unwrap_or_default();
    let mut parts = vec![];
    for (i, p) in list.iter().enumerate() {
        let word = |k: &str| p[k].as_str().unwrap_or_default().to_string();
        parts.push((read(&format!("part_{i}.ply"))?, word("color"), word("name")));
    }
    Ok(Made { shape, parts })
}
