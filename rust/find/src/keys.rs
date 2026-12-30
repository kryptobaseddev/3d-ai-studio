//! The Thingiverse token, kept with the person's other keys. Python's maker/keys.py reads and writes the same file.

use serde_json::{Map, Value};
use std::{env, fs, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf};
use studio3d_spools::{Ctx, Fail, Res};

fn file(ctx: &Ctx) -> PathBuf {
    ctx.config.join("maker.json")
}

fn load(ctx: &Ctx) -> Res<Map<String, Value>> {
    let broken = |why: String| Fail::Broken(format!("the keys file: {why}"));
    match fs::read(file(ctx)) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| broken(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(broken(e.to_string())),
    }
}

pub fn get(ctx: &Ctx) -> Res<Option<String>> {
    let kept = load(ctx)?.get("thingiverse").and_then(Value::as_str).map(String::from);
    Ok(kept
        .filter(|k| !k.is_empty())
        .or_else(|| env::var("THINGIVERSE_TOKEN").ok().filter(|k| !k.is_empty())))
}

/// Store the token, or remove it when it is empty.
pub fn save(ctx: &Ctx, token: &str) -> Res<()> {
    let mut all = load(ctx)?;
    if token.is_empty() {
        all.shift_remove("thingiverse");
    } else {
        all.insert("thingiverse".into(), token.into());
    }
    let to = file(ctx);
    let part = ctx.config.join(format!(".maker-{}.part", std::process::id()));
    let put = || {
        fs::create_dir_all(&ctx.config)?;
        let _ = fs::remove_file(&part);
        // only this user may read it, from its first byte
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&part)?;
        f.write_all(serde_json::to_string_pretty(&all)?.as_bytes())?;
        f.sync_all()?;
        fs::rename(&part, &to)
    };
    put().map_err(|e: std::io::Error| Fail::Broken(format!("the keys file: {e}")))
}
