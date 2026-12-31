//! What the tools are called, what they take and what Claude is told, kept as data in maker/chat.json. Written by scripts/print_tables.py
//! while the Python definitions are still there.

use crate::shape::broken;
use serde_json::Value;
use std::{fs, sync::OnceLock};
use studio3d_spools::{Ctx, Res};

pub fn chat(ctx: &Ctx) -> Res<&'static Value> {
    static ALL: OnceLock<Value> = OnceLock::new();
    if let Some(all) = ALL.get() {
        return Ok(all);
    }
    let body = fs::read(ctx.data.join("maker/chat.json"))?;
    let all = serde_json::from_slice(&body).map_err(broken)?;
    Ok(ALL.get_or_init(|| all))
}

/// What Meshy takes for one of these, in credits.
pub fn cost(ctx: &Ctx, what: &str) -> Res<i64> {
    Ok(chat(ctx)?["cost"][what].as_i64().unwrap_or_default())
}
