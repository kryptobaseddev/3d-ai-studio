//! Only the app behind the web server, for the tests: `cargo build --example engine`. It writes the port it got as its first line, and
//! ends when its input closes. With ENGINE_ASK it answers single questions instead, one line of JSON each. tests/tapes.mjs runs it.

use std::{env, io::Read, path::Path};
use studio3d_app::{App, features_start, serve};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let said = |e: studio3d_spools::Fail| e.words().to_string();
    let ctx = studio3d_models::place::ctx().map_err(said)?;
    let out = env::var("ENGINE_OUT")?;
    let downloads = env::var_os("ENGINE_DOWNLOADS").map(Into::into);
    let number = |k| env::var(k).ok()?.parse::<u64>().ok();
    if let Some(ms) = number("ENGINE_HOLD") {
        studio3d_app::agents::HOLD.store(ms, std::sync::atomic::Ordering::Relaxed);
    }
    let log = env::var_os("ENGINE_LOG").is_some();
    if log {
        studio3d_app::log::begin(&ctx);
    }
    let open = || App::new(ctx, Path::new(&out), downloads, env::var("ENGINE_SECRET").ok()).map_err(said);
    if env::var_os("ENGINE_ASK").is_some() {
        return questions(open);
    }
    let app = open()?;
    let door = serve::Door::open(app.clone(), number("ENGINE_PORT").unwrap_or(0) as u16)?;
    println!("{}", door.port);
    if env::var_os("ENGINE_START").is_some() {
        features_start(&app);
    }
    std::io::stdin().read_to_end(&mut vec![])?;
    app.end(true);
    Ok(())
}

type Opened = std::sync::Arc<App>;

fn questions(open: impl FnOnce() -> Result<Opened, String>) -> Result<(), Box<dyn std::error::Error>> {
    let (mut open, mut app) = (Some(open), None); // the app itself is needed for few of them
    for line in std::io::stdin().lines() {
        let q: serde_json::Value = serde_json::from_str(&line?)?;
        let given = q["given"].as_array().cloned().unwrap_or_default();
        let began = std::time::Instant::now();
        if let Some(name) = q["call"].as_str() {
            println!("{}", called(name, &q));
            continue;
        }
        if let Some(what) = q["shape"].as_str() {
            println!(
                "{}",
                shape(what, &q).unwrap_or_else(|why| serde_json::json!({"wrong": why}))
            );
            continue;
        }
        if let (Some(name), Some(at)) = (q["note"].as_str(), q["at"].as_str()) {
            // where a browser writes down which page a download came from
            let is: Vec<u8> = serde_json::from_value(q["is"].clone())?;
            rustix::fs::setxattr(at, name, &is, rustix::fs::XattrFlags::empty())?;
            println!("{{}}");
            continue;
        }
        if let Some(open) = open.take() {
            app = Some(open()?);
        }
        let Some(app) = &app else { continue };
        let mut said = match studio3d_app::probe::probe(app, q["ask"].as_str().unwrap_or_default(), &given) {
            Ok(v) => serde_json::json!({"said": v}),
            Err(e) => {
                serde_json::json!({"wrong": e.words(), "kind": if matches!(e, studio3d_spools::Fail::Value(_)) { "value" } else { "runtime" }})
            }
        };
        said["took"] = began.elapsed().as_secs_f64().into();
        println!("{said}");
    }
    Ok(())
}

/// One of the app's own functions by its name, as a saved test asks for it.
fn called(name: &str, q: &serde_json::Value) -> serde_json::Value {
    use studio3d_spools::{Ctx, Fail};
    let (Some(ctx), Some(given)) = (Ctx::from_json(&q["places"]), q["given"].as_object()) else {
        return serde_json::json!({"wrong": ["value", "bad request"]});
    };
    let (kind, why) = match studio3d_chat::call(&ctx, name, given) {
        Ok(v) => return serde_json::json!({"said": v}),
        Err(Fail::Value(why)) => ("value", why),
        Err(Fail::Missing(why)) => ("missing", why),
        Err(Fail::NoFile(why)) => ("no file", why),
        Err(Fail::Runtime(why)) => ("runtime", why),
        Err(Fail::Printer(why)) => ("printer", why),
        Err(Fail::Denied(why)) => ("denied", why),
        Err(Fail::Broken(why)) => ("broken", why),
    };
    serde_json::json!({"wrong": [kind, why]})
}

/// One thing the app does with shapes, on the model files in `files`. What comes out is told by its sizes, so that it can be compared.
fn shape(what: &str, q: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::json;
    use studio3d_ready::{open::open, solid::Solid, strength};
    use studio3d_shape::{compare, fins, join, make_solid, one_piece, sizes, together};
    let given = &q["given"];
    let number = |k: &str| given[k].as_f64();
    let at = |k: &str| {
        let v: Vec<f64> = given[k]
            .as_array()?
            .iter()
            .filter_map(serde_json::Value::as_f64)
            .collect();
        v.try_into().ok()
    };
    let word = |k: &str| given[k].as_str().unwrap_or_default();
    let all = q["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str());
    let all = all
        .map(|f| open(Path::new(f)))
        .collect::<Result<Vec<Solid>, String>>()?;
    let told = |s: &Solid| {
        let (low, high) = s.size();
        json!({"points": s.points.len(), "faces": s.faces.len(), "low": low, "high": high, "volume": s.volume(), "closed": s.closed().0, "pieces": s.pieces()})
    };
    let one = |s: Option<Solid>| s.map_or(serde_json::Value::Null, |s| told(&s));
    let s = all.first().ok_or("no file")?;
    Ok(match what {
        "open" => told(s),
        "sizes" => sizes(s, number("at"))?,
        "compare" => compare(s, all.get(1).ok_or("one file")?)?,
        "mend" => make_solid(s)?.map_or(serde_json::Value::Null, |(s, why)| json!([told(&s), why])),
        "one piece" => one_piece(&together(&all))?.map_or(serde_json::Value::Null, |(s, why)| json!([told(&s), why])),
        "join" => join(all).map(|(s, why)| json!([told(&s), why]))?,
        "one body" => one(fins::joined(&together(&all))),
        "heal" => {
            let mut s = s.clone();
            fins::heal(&mut s);
            told(&s)
        }
        "overhang" => json!(fins::overhang(s)),
        "lay" => {
            let c = strength::choose(
                &s.points,
                &s.faces,
                at("bed").ok_or("no bed")?,
                at("pull"),
                word("goal"),
                50.0,
            );
            let c = c.map_err(|e| e.words().to_string())?;
            let best = &c.rows[c.best];
            json!({"score": best.score, "pull": c.pull, "source": c.source, "tried": c.rows.len()})
        }
        "fins" => {
            let choices = serde_json::from_value(given["choices"].clone()).map_err(|e| e.to_string())?;
            let (node, script, names) = (word("node"), word("script"), word("names"));
            let engine = fins::Engine {
                node: Path::new(node),
                script: Path::new(script),
                names: Path::new(names),
                layer: 0.2,
                material: word("material"),
                choices: &choices,
            };
            match fins::best(s, &engine) {
                Ok(m) => json!({"facts": m.facts, "part": one(m.part), "walls": one(m.walls)}),
                Err(fins::Fail::No(why) | fins::Fail::Engine(why)) => return Err(why),
            }
        }
        _ => return Err(format!("nothing is called {what}")),
    })
}
