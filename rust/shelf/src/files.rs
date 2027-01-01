//! The files of the items: library/<id>/v<version>/. A version is written once and never changed.

use crate::broken;
use std::{
    fs::{self, File, FileTimes},
    io,
    path::{Path, PathBuf},
};
use studio3d_spools::{Ctx, Res};

fn home(ctx: &Ctx, id: &str) -> PathBuf {
    ctx.config.join("library").join(id)
}

pub fn version(ctx: &Ctx, id: &str, version: i64) -> PathBuf {
    home(ctx, id).join(format!("v{version}"))
}

/// The versions whose files are here, newest first.
pub fn versions(ctx: &Ctx, id: &str) -> Vec<u32> {
    let names = fs::read_dir(home(ctx, id)).into_iter().flatten().flatten();
    let mut all: Vec<u32> = names
        .filter_map(|e| {
            let n = e.file_name().into_string().ok()?;
            let n = n.strip_prefix('v')?;
            n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())?
        })
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all
}

pub fn remove(ctx: &Ctx, id: &str) {
    fs::remove_dir_all(home(ctx, id)).ok();
}

pub fn size(dir: &Path) -> io::Result<u64> {
    let mut all = 0;
    for e in fs::read_dir(dir)? {
        let e = e?;
        all += if e.file_type()?.is_dir() {
            size(&e.path())?
        } else {
            fs::metadata(e.path())?.len()
        };
    }
    Ok(all)
}

pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for e in fs::read_dir(from)? {
        let (a, b) = (e?.path(), to);
        let b = b.join(a.file_name().unwrap_or_default());
        let about = fs::metadata(&a)?;
        if about.is_dir() {
            copy(&a, &b)?;
        } else {
            fs::copy(&a, &b)?;
            if let Ok(t) = about.modified() {
                File::open(&b)?.set_times(FileTimes::new().set_modified(t)).ok();
            }
        }
    }
    Ok(())
}

/// Copies next to the final place first, so a full disk or a power cut never leaves half an item there.
pub fn place(ctx: &Ctx, draft: &Path, id: &str, n: i64) -> Res<()> {
    let home = home(ctx, id);
    fs::create_dir_all(&home).map_err(broken)?;
    let part = home.join(format!(".part-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
    let done = copy(draft, &part).and_then(|()| fs::rename(&part, version(ctx, id, n)));
    fs::remove_dir_all(&part).ok();
    done.map_err(broken)
}
