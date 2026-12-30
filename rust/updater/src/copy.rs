//! A full copy of the app's data before an update, and putting it back.

use crate::docker::Res;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

/// What was there, while the copy comes back: first being gathered, then complete. So it can be taken up again after a power cut.
const MOVING: &str = ".replaced-by-backup.part";
const ASIDE: &str = ".replaced-by-backup";

fn io(what: &str) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn size(d: &Path) -> std::io::Result<u64> {
    let mut n = 0;
    for e in fs::read_dir(d)? {
        let e = e?;
        let m = e.metadata()?;
        n += if m.is_dir() { size(&e.path())? } else { m.len() } + 1024;
    }
    Ok(n)
}

/// Is there room for a copy? Asked before anything is stopped.
pub fn room(data: &Path, backups: &Path) -> Res<()> {
    let need = size(data).map_err(io("the data can't be read"))?;
    let s = rustix::fs::statvfs(backups).map_err(|e| format!("the backup folder can't be used: {e}"))?;
    let free = s.f_bavail * s.f_frsize;
    if free < need + (200 << 20) {
        return Err(format!(
            "there isn't enough space for a backup: it needs {} GB and {} GB are free",
            need.div_ceil(1 << 30),
            free >> 30
        ));
    }
    Ok(())
}

/// Folders, files and links. Sockets and pipes mean nothing in a copy.
fn add<W: Write>(tar: &mut tar::Builder<W>, data: &Path, inside: &Path) -> std::io::Result<()> {
    for e in fs::read_dir(data.join(inside))? {
        let e = e?;
        let (name, kind) = (inside.join(e.file_name()), e.file_type()?);
        if name == Path::new(ASIDE) || name == Path::new(MOVING) {
            continue;
        }
        if kind.is_dir() {
            tar.append_dir(&name, e.path())?;
            add(tar, data, &name)?;
        } else if kind.is_file() || kind.is_symlink() {
            tar.append_path_with_name(e.path(), &name)?;
        }
    }
    Ok(())
}

pub fn save(data: &Path, to: &Path) -> Res<()> {
    let fail = io("the backup failed");
    let part = to.with_extension("part");
    let mut o = fs::OpenOptions::new();
    std::os::unix::fs::OpenOptionsExt::mode(o.write(true).create(true).truncate(true), 0o600);
    let file = o.open(&part).map_err(&fail)?;
    let mut tar = tar::Builder::new(GzEncoder::new(BufWriter::new(file), Compression::fast()));
    tar.follow_symlinks(false);
    add(&mut tar, data, Path::new("")).map_err(&fail)?;
    let mut out = tar.into_inner().and_then(GzEncoder::finish).map_err(&fail)?;
    out.flush().map_err(&fail)?;
    out.get_ref().sync_all().map_err(&fail)?;
    fs::rename(&part, to).map_err(&fail)
}

/// Everything in `data` becomes what it was. What was there is only deleted once the copy is back in full.
pub fn put_back(from: &Path, data: &Path) -> Res<()> {
    let fail = io("the backup could not be put back");
    let aside = data.join(ASIDE);
    if !aside.exists() {
        let moving = data.join(MOVING);
        fs::create_dir_all(&moving).map_err(&fail)?;
        for e in fs::read_dir(data).map_err(&fail)? {
            let e = e.map_err(&fail)?;
            if e.file_name() != MOVING {
                fs::rename(e.path(), moving.join(e.file_name())).map_err(&fail)?;
            }
        }
        fs::rename(&moving, &aside).map_err(&fail)?;
    }
    let mut tar = tar::Archive::new(GzDecoder::new(BufReader::new(File::open(from).map_err(&fail)?)));
    tar.set_preserve_permissions(true);
    tar.set_preserve_ownerships(true);
    tar.set_overwrite(true);
    tar.unpack(data).map_err(&fail)?;
    fs::remove_dir_all(&aside).map_err(&fail)
}

/// Keep the newest few.
pub fn tidy(backups: &Path, keep: usize) {
    let mut all: Vec<PathBuf> = fs::read_dir(backups)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("before-"))
        })
        .collect();
    all.sort();
    for old in all.iter().rev().skip(keep) {
        let _ = fs::remove_file(old);
    }
}
