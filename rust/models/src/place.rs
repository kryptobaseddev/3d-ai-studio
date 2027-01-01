//! Where the app's own files, its settings and Bambu Studio are.

use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use studio3d_ready::slice;
use studio3d_spools::{Ctx, Res, no};

fn set(name: &str) -> Option<PathBuf> {
    env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The folder with `harness` in it: named, or above this program.
pub fn root() -> Option<PathBuf> {
    let is = |d: &Path| d.join("harness/studio3d/data").is_dir();
    let exe = env::current_exe().and_then(fs::canonicalize).ok();
    set("STUDIO3D_HOME")
        .into_iter()
        .chain(exe.iter().flat_map(|e| e.ancestors()).map(Path::to_path_buf))
        .find(|d| is(d))
}

fn config() -> PathBuf {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    let base = set("STUDIO3D_CONFIG").unwrap_or_else(|| {
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            set("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"))
        }
    });
    base.join("studio3d")
}

pub fn ctx() -> Res<Ctx> {
    let Some(root) = root() else {
        return no("the app's own files were not found. Set STUDIO3D_HOME to the folder that has `harness` in it");
    };
    let config = config();
    fs::create_dir_all(config.join("profiles"))?;
    let bambu = [
        set("STUDIO3D_BBL_PROFILES"),
        Some("/Applications/BambuStudio.app/Contents/Resources/profiles/BBL".into()),
    ];
    Ok(Ctx {
        db: set("STUDIO3D_SPOOLS_DB").unwrap_or_else(|| config.join("spools.db")),
        data: root.join("harness/studio3d"),
        bambu: bambu.into_iter().flatten().find(|d| d.is_dir()),
        config,
    })
}

pub fn read(path: &Path) -> Res {
    let body = fs::read(path)?;
    serde_json::from_slice(&body).or_else(|e| no(format!("{} can't be read: {e}", path.display())))
}

/// The first of these programs that is installed.
pub fn program(names: &[&str]) -> Option<PathBuf> {
    let dirs = env::var_os("PATH").unwrap_or_default();
    names
        .iter()
        .find_map(|n| env::split_paths(&dirs).map(|d| d.join(n)).find(|p| p.is_file()))
}

/// A Mac's `open`, which can name the app to open a file with. Linux may have one too, which is xdg-open under another name and can't.
pub fn opener() -> Option<PathBuf> {
    program(&["open"]).filter(|p| {
        p.canonicalize()
            .is_ok_and(|real| !["xdg-open", "run-mailcap"].iter().any(|n| real.ends_with(n)))
    })
}

/// Bambu Studio, where the app itself would use it.
pub fn studio(ctx: &Ctx) -> Option<PathBuf> {
    slice::studio(ctx)
}

pub fn words(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
