//! Model files recently downloaded on this computer.

use serde_json::{Value, json};
use std::{
    env, fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const KINDS: [&str; 5] = [".stl", ".3mf", ".obj", ".ply", ".glb"];

fn secs(t: SystemTime) -> f64 {
    t.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// The newest first. A folder that can't be read has none.
pub fn recent_downloads(folder: Option<&str>, days: f64, most: usize) -> Value {
    let folder = folder.filter(|f| !f.is_empty()).map(PathBuf::from);
    let Some(folder) = folder.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join("Downloads"))) else {
        return json!([]);
    };
    let since = secs(SystemTime::now()) - days * 86400.0;
    let mut found: Vec<(f64, Value)> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let small = name.to_lowercase();
            if !KINDS.iter().any(|k| small.ends_with(k)) || small.ends_with(".gcode.3mf") {
                return None;
            }
            let about = fs::metadata(e.path()).ok().filter(fs::Metadata::is_file)?;
            let at = secs(about.modified().ok()?);
            let whole = e.path().to_str()?.to_string();
            (at > since).then(|| (at, json!({"name": name, "path": whole, "modified": at})))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(most).map(|(_, v)| v).collect()
}
