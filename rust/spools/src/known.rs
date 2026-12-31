//! What the app knows about printing, as JSON: the files in docs/knowledge that ship with it, or a newer version of them that the
//! web server took in through AKB (web/src/server/knowledge) and wrote down for us. harness/studio3d/know.py reads it the same way.

use crate::{Ctx, Fail, Res};
use serde_json::Value;
use std::{fs, path::PathBuf};

/// The newer version, where there is one.
pub fn kept(ctx: &Ctx) -> PathBuf {
    ctx.config.join("knowledge").join("system.json")
}

pub fn shipped(ctx: &Ctx, name: &str) -> PathBuf {
    ctx.data.join("../../docs/knowledge").join(format!("{name}.json"))
}

/// One part of it: rules, materials, pairs, guide, sources or lines.
pub fn known(ctx: &Ctx, name: &str) -> Res<Value> {
    if let Some(mut k) = fs::read(kept(ctx)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        && number(&k["version"]) >= number(&read(ctx, "about")?["news"][0]["version"])
        && !k["files"][name].is_null()
    {
        return Ok(k["files"][name].take());
    }
    read(ctx, name)
}

fn read(ctx: &Ctx, name: &str) -> Res<Value> {
    let path = shipped(ctx, name);
    let said = fs::read(&path).map_err(|e| Fail::NoFile(format!("{}: {e}", path.display())))?;
    serde_json::from_slice(&said).map_err(|e| Fail::Broken(format!("{name}.json: {e}")))
}

/// "2026.12.31.2" as numbers to compare.
fn number(v: &Value) -> Vec<u32> {
    let parts = v.as_str().unwrap_or_default().split('.');
    parts.map(|x| x.parse().unwrap_or(0)).collect()
}
