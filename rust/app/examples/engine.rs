//! Only the app behind the web server, for the tests: `cargo build --example engine`. It writes the port it got as its first line, and
//! ends when its input closes.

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
    let app = App::new(ctx, Path::new(&out), downloads, env::var("ENGINE_SECRET").ok()).map_err(said)?;
    let door = serve::Door::open(app.clone(), number("ENGINE_PORT").unwrap_or(0) as u16)?;
    println!("{}", door.port);
    if env::var_os("ENGINE_START").is_some() {
        features_start(&app);
    }
    std::io::stdin().read_to_end(&mut vec![])?;
    app.end(true);
    Ok(())
}
