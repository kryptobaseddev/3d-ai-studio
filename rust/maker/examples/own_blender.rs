//! Tries the Blender parts by hand: `own_blender add-on`, `own_blender test`, `own_blender fetch`, or `own_blender TOOL '{…}'` on the open one.
use serde_json::Value;
use std::{env, fs, path::PathBuf};
use studio3d_maker::{blender, engines};
use studio3d_spools::Ctx;

fn main() {
    let word = |n| env::args().nth(n).unwrap_or_default();
    let ctx = Ctx {
        data: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../harness/studio3d")),
        config: env::var_os("STUDIO3D_CONFIG")
            .map(PathBuf::from)
            .expect("set STUDIO3D_CONFIG to a folder of its own"),
        db: PathBuf::new(),
        bambu: None,
        python: None,
    };
    let said = match word(1).as_str() {
        "add-on" => Ok(blender::add_on(&ctx)),
        "test" => Ok(blender::test(&ctx)),
        "fetch" => Ok(engines::set_up(&ctx, true)),
        tool => blender::call(&ctx, tool, &serde_json::from_str(&word(2)).unwrap_or_default(), true),
    };
    match said {
        Ok(mut v) => {
            if let Some(png) = v["content"][0]["data"].as_str() {
                use base64::Engine as _;
                let all = base64::engine::general_purpose::STANDARD
                    .decode(png)
                    .expect("a picture");
                fs::write(ctx.config.join("look.png"), all).expect("room for the picture");
                v["content"][0]["data"] = Value::from("look.png");
            }
            println!("{v}");
        }
        Err(e) => println!("ERR {}", e.words()),
    }
}
