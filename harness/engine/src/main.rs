//! bambuly-engine make <template.json> [--set '{"width": 90}'] [--out folder]
use bambuly_engine::{Limit, build, files, font_folder, settings};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Instant};

fn run() -> Result<Value, String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| a.iter().position(|x| x == flag).and_then(|i| a.get(i + 1));
    let [make, file, ..] = a.as_slice() else {
        return Err("use: bambuly-engine make template.json [--set '{...}'] [--out folder]".into());
    };
    if make != "make" {
        return Err(format!("unknown command {make:?}"));
    }
    let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let t: Value = serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))?;
    let given: Value = serde_json::from_str(after("--set").map_or("{}", String::as_str))
        .map_err(|e| format!("--set: {e}"))?;
    let clock = Instant::now();
    let limit = Limit::seconds(20.0);
    let d = build(
        &t["recipe"],
        settings(&t, given.as_object().ok_or("--set needs {...}")?)?,
        &limit.ctx,
        &font_folder(),
    )?;
    let built = clock.elapsed();
    let tris = d
        .parts
        .iter()
        .map(|p| files::triangles(&limit.ctx, &p.solid, 0.01))
        .collect::<Result<Vec<_>, _>>()?;
    let parts: Vec<Value> = d.parts.iter().zip(&tris).map(|(p, m)| {
        let b = springrep::measure::bbox(&p.solid);
        json!({
            "name": p.name, "piece": p.piece, "color": p.color, "faces": p.solid.face_count(), "volume": springrep::measure::volume(&p.solid),
            "box": [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z], "triangles": m.faces.len(), "mesh_volume": m.volume(),
            "sound": springrep::check::check(&p.solid).is_empty() && m.closed(),
        })
    }).collect();
    let mut out = json!({"parts": parts, "notes": d.notes, "warnings": d.warnings, "build_ms": built.as_secs_f64() * 1000.0});
    if let Some(folder) = after("--out") {
        let name = t["id"]
            .as_str()
            .filter(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            .unwrap_or("design");
        let folder = PathBuf::from(folder);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for (ext, bytes) in [
            ("step", files::step(&d.parts, &[], name)?.into_bytes()),
            ("3mf", files::three_mf(&d.parts, &tris, name)?),
            ("stl", files::stl(&tris)),
        ] {
            let path = folder.join(format!("{name}.{ext}"));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            out["files"][ext] = json!(path);
        }
    }
    out["all_ms"] = json!(clock.elapsed().as_secs_f64() * 1000.0);
    Ok(out)
}

fn main() {
    match run() {
        Ok(x) => println!("{x}"),
        Err(e) => {
            println!("{}", json!({"error": e}));
            std::process::exit(1);
        }
    }
}
