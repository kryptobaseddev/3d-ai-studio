//! Has a model script from the chat run, in a program of its own that can't touch the computer: `studio3d script-job FOLDER`, which is
//! rust/script. In Python: harness/studio3d/sandbox.py.

use crate::{Draft, broken};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use studio3d_ready::{program, solid::Solid};
use studio3d_spools::{Ctx, Fail, Res};

/// What a script made: the shape, and its parts with their colors when it kept those apart.
pub struct Made {
    pub shape: Solid,
    pub parts: Vec<(Solid, String, String)>,
}

fn stop<T>(why: String) -> Res<T> {
    Err(Fail::Runtime(why))
}

/// The program that runs scripts: this one, or the newest that is built here.
fn runner(ctx: &Ctx) -> Option<PathBuf> {
    let me = env::current_exe()
        .ok()
        .filter(|p| p.file_stem().is_some_and(|n| n == "studio3d"));
    me.or_else(|| {
        let target = ctx.data.ancestors().nth(2)?.join("rust/target");
        let built = ["release", "debug"].map(|d| target.join(d).join("studio3d"));
        let when = |p: &PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok();
        built.into_iter().filter(|p| p.is_file()).max_by_key(when)
    })
}

/// A shape as rust/script writes it: how many points, the points, the faces.
fn read(path: &Path) -> Option<Solid> {
    let raw = fs::read(path).ok()?;
    let (n, rest) = raw.split_first_chunk::<8>()?;
    let (points, faces) = rest.split_at_checked(usize::try_from(u64::from_le_bytes(*n)).ok()?.checked_mul(24)?)?;
    let points: Vec<f64> = points
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f64::from_le_bytes(*b))
        .collect();
    let faces: Vec<i64> = faces
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| i64::from_le_bytes(*b))
        .collect();
    Some(Solid {
        points: points.as_chunks::<3>().0.to_vec(),
        faces: faces.as_chunks::<3>().0.to_vec(),
    })
}

pub fn run(ctx: &Ctx, script: &str, params: &Value, seconds: f64, cpu: u32) -> Res<Made> {
    let d = Draft::new()?;
    let job = json!({"script": script, "params": params, "cpu": cpu, "plain": ctx.data.join("data/fonts/dejavu.ttf"),
                     "styles": ctx.data.join("tools/data/fonts")});
    fs::write(d.join("job.json"), job.to_string()).map_err(broken)?;
    let Some(runner) = runner(ctx) else {
        return stop("the program that runs model scripts is missing; build it with: cargo build --release --manifest-path rust/Cargo.toml".into());
    };
    let mut c = Command::new(runner);
    // it knows nothing of the app's keys, and keeps nothing
    c.env_clear()
        .env("HOME", &d.0)
        .env("STUDIO3D_HOME", ctx.data.ancestors().nth(2).unwrap_or(&ctx.data));
    c.current_dir(&d.0).arg("script-job").arg(&d.0);
    let Some(r) = program::ask(&mut c, None, seconds).map_err(broken)? else {
        return stop(format!("authored script exceeded {seconds}s wall-clock timeout"));
    };
    let said = fs::read(d.join("made.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let Some(said) = said else {
        let err = String::from_utf8_lossy(&r.err).trim().to_string();
        let why = if err.is_empty() {
            "it took too much time or memory, and was stopped"
        } else {
            &err
        };
        return stop(format!("authored script failed:\n{why}"));
    };
    if let Some(e) = said["wrong"].as_str() {
        return stop(format!("authored script failed:\n{e}"));
    }
    let shape = |name: &str| {
        let s = read(&d.join(name));
        s.ok_or_else(|| Fail::Runtime("authored script did not produce a mesh".into()))
    };
    let parts = said["parts"].as_array().into_iter().flatten().enumerate();
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let parts: Res<Vec<_>> = parts
        .map(|(i, p)| Ok((shape(&format!("part_{i}"))?, word(&p[0]), word(&p[1]))))
        .collect();
    Ok(Made {
        shape: shape("shape")?,
        parts: parts?,
    })
}
