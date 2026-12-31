//! Files that are whole at every moment, whatever stops the app or the power (`harness/studio3d/keep.py`).

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    process,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

/// Only this person may read it.
pub const PRIVATE: u32 = 0o600;
pub const USUAL: u32 = 0o666;

/// Writes beside the old file, flushes it to the disk, and only then gives it the name.
pub fn write(path: &Path, data: impl AsRef<[u8]>, mode: u32) -> io::Result<()> {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let mut new = path.as_os_str().to_owned();
    new.push(format!(".{}-{}.new", process::id(), TURN.fetch_add(1, Relaxed)));
    let new = Path::new(&new);
    fs::remove_file(new).ok(); // left by a crash of an earlier program with our number
    let done = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(new)
        .and_then(|mut f| {
            f.write_all(data.as_ref())?;
            f.sync_all()?;
            fs::rename(new, path)
        });
    if done.is_err() {
        fs::remove_file(new).ok();
    }
    // the new name itself; not every system lets a folder be flushed
    if let Some(Ok(d)) = path.parent().map(File::open) {
        d.sync_all().ok();
    }
    done
}
