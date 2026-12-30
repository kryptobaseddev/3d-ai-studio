//! A full copy of the app's data, before an update or while the app runs, and putting it back.

use crate::docker::Res;
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::{
    fs::{self, File},
    io::{self as stdio, BufReader, BufWriter, ErrorKind, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// What was there, while the copy comes back: first being gathered, then complete. So it can be taken up again after a power cut.
const MOVING: &str = ".replaced-by-backup.part";
const ASIDE: &str = ".replaced-by-backup";
/// The same when it is no longer needed. Deleting takes a while, and half of it must never pass for the whole.
const DONE: &str = ".replaced-by-backup.old";
/// While the app runs it puts copies of its databases here, under their own names, because one that is written to can't be copied as a file.
const STILL: &str = ".copy";
const OURS: [&str; 4] = [MOVING, ASIDE, DONE, STILL];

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

/// Something that went away between looking and copying, as happens while the app runs.
fn gone_is_fine(r: stdio::Result<()>) -> stdio::Result<()> {
    r.or_else(|e| {
        if e.kind() == ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    })
}

/// The database a file such as `a.db-wal` belongs to.
fn belongs_to(name: &Path) -> Option<PathBuf> {
    let n = name.to_str()?;
    ["-wal", "-shm", "-journal"]
        .iter()
        .find_map(|end| n.strip_suffix(end))
        .map(PathBuf::from)
}

/// One file. It may grow or shrink meanwhile, and the copy must stay readable: exactly as many bytes as it said at first.
fn add_file<W: Write>(tar: &mut tar::Builder<W>, file: &Path, name: &Path, still: Option<&Path>) -> stdio::Result<()> {
    let open = |p: &Path| {
        let flags = rustix::fs::OFlags::NOFOLLOW.bits().cast_signed();
        fs::OpenOptions::new().read(true).custom_flags(flags).open(p)
    };
    let from = open(file)?;
    let mut head = tar::Header::new_gnu();
    head.set_metadata(&from.metadata()?);
    let from = match still {
        Some(p) => open(p)?,
        None => from,
    };
    let size = from.metadata()?.len();
    head.set_size(size);
    tar.append_data(&mut head, name, from.take(size).chain(stdio::repeat(0)).take(size))
}

/// Folders, files and links. Sockets and pipes mean nothing in a copy.
fn add<W: Write>(tar: &mut tar::Builder<W>, data: &Path, inside: &Path, live: bool) -> stdio::Result<()> {
    for e in fs::read_dir(data.join(inside))? {
        let e = e?;
        let (name, kind) = (inside.join(e.file_name()), e.file_type()?);
        if OURS.iter().any(|x| name == Path::new(x)) {
            continue;
        }
        let still = |n: &Path| {
            Some(data.join(STILL).join(n)).filter(|p| live && fs::symlink_metadata(p).is_ok_and(|m| m.is_file()))
        };
        if kind.is_dir() {
            gone_is_fine(
                tar.append_dir(&name, e.path())
                    .and_then(|()| add(tar, data, &name, live)),
            )?;
        } else if kind.is_file() {
            if belongs_to(&name).and_then(|n| still(&n)).is_none() {
                gone_is_fine(add_file(tar, &e.path(), &name, still(&name).as_deref()))?;
            }
        } else if kind.is_symlink() {
            gone_is_fine(tar.append_path_with_name(e.path(), &name))?;
        }
    }
    Ok(())
}

/// `live`: the app keeps running, and has put its databases in `STILL`.
pub fn save(data: &Path, to: &Path, live: bool) -> Res<()> {
    let part = to.with_extension("part");
    let r = write(data, &part, live).and_then(|()| fs::rename(&part, to));
    r.map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("the backup failed: {e}")
    })
}

fn write(data: &Path, part: &Path, live: bool) -> stdio::Result<()> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(part)?;
    let mut tar = tar::Builder::new(GzEncoder::new(BufWriter::new(file), Compression::fast()));
    tar.follow_symlinks(false);
    add(&mut tar, data, Path::new(""), live)?;
    let mut out = tar.into_inner().and_then(GzEncoder::finish)?;
    out.flush()?;
    out.get_ref().sync_all()
}

fn open(from: &Path) -> stdio::Result<tar::Archive<GzDecoder<BufReader<File>>>> {
    Ok(tar::Archive::new(GzDecoder::new(BufReader::new(File::open(from)?))))
}

/// Reads a copy to its end, before anything is stopped for it: is it whole, and does it fit beside what is there now?
pub fn check(from: &Path, data: &Path) -> Res<()> {
    let bad = |e| format!("this backup can't be read: {e}");
    let mut need = 0;
    let mut tar = open(from).map_err(bad)?;
    for e in tar.entries().map_err(bad)? {
        need += e.map_err(bad)?.size() + 1024;
    }
    // the end of the packed file has its checksum
    stdio::copy(&mut tar.into_inner(), &mut stdio::sink()).map_err(bad)?;
    let s = rustix::fs::statvfs(data).map_err(|e| format!("the data can't be read: {e}"))?;
    let free = s.f_bavail * s.f_frsize;
    if free < need + (200 << 20) {
        return Err(format!(
            "there isn't enough space to restore: it needs {} GB and {} GB are free",
            need.div_ceil(1 << 30),
            free >> 30
        ));
    }
    Ok(())
}

fn others(data: &Path, but: &str) -> stdio::Result<Vec<PathBuf>> {
    let mut v = Vec::new();
    for e in fs::read_dir(data)? {
        let e = e?;
        if e.file_name() != but {
            v.push(e.path());
        }
    }
    Ok(v)
}

/// What an earlier try left half done.
fn clear(data: &Path) -> stdio::Result<()> {
    for p in others(data, ASIDE)? {
        if fs::symlink_metadata(&p)?.is_dir() {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
    }
    Ok(())
}

/// Everything in `data` becomes what it was. What was there is only deleted once the copy is back in full.
/// Stopped in the middle, it can simply be done again.
pub fn put_back(from: &Path, data: &Path) -> Res<()> {
    let go = || {
        let (aside, moving, done) = (data.join(ASIDE), data.join(MOVING), data.join(DONE));
        if aside.exists() {
            clear(data)?;
        } else {
            if done.exists() {
                fs::remove_dir_all(&done)?;
            }
            fs::create_dir_all(&moving)?;
            for p in others(data, MOVING)? {
                fs::rename(&p, moving.join(p.file_name().unwrap_or_default()))?;
            }
            fs::rename(&moving, &aside)?;
        }
        let mut tar = open(from)?;
        tar.set_preserve_permissions(true);
        tar.set_preserve_ownerships(true);
        tar.set_overwrite(true);
        tar.unpack(data)?;
        fs::rename(&aside, &done)?;
        fs::remove_dir_all(&done)
    };
    go().map_err(|e| format!("the backup could not be put back: {e}"))
}

/// A `put_back` that didn't get to its end is undone. False when there is none, so the data is what the copy held, or was never touched.
/// Stopped in the middle, it can simply be done again.
pub fn take_back(data: &Path) -> Res<bool> {
    let go = || {
        let (aside, moving) = (data.join(ASIDE), data.join(MOVING));
        if aside.exists() {
            clear(data)?;
            fs::rename(&aside, &moving)?;
        } else if !moving.exists() {
            return Ok(false);
        }
        for p in others(&moving, "")? {
            fs::rename(&p, data.join(p.file_name().unwrap_or_default()))?;
        }
        fs::remove_dir(&moving)?;
        Ok(true)
    };
    go().map_err(|e: stdio::Error| format!("the data could not be put back: {e}"))
}

pub struct Kept {
    pub name: String,
    pub at: u64,
    pub size: u64,
}

/// The copies there are, newest first. A name is `<kind>-<unix time>.tar.gz`.
pub fn kept(backups: &Path) -> Vec<Kept> {
    let mut all: Vec<Kept> = fs::read_dir(backups)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (kind, at) = name.strip_suffix(".tar.gz")?.split_once('-')?;
            let at = at.parse().ok().filter(|_| KINDS.contains(&kind))?;
            let size = e.metadata().ok()?.len();
            Some(Kept { name, at, size })
        })
        .collect();
    all.sort_by(|a, b| (b.at, &b.name).cmp(&(a.at, &a.name)));
    all
}

/// Before an update, made while the app ran, and before another was restored.
pub const KINDS: [&str; 3] = ["before", "copy", "undo"];

/// Keep the newest few of one kind, and nothing half written.
pub fn tidy(backups: &Path, kind: &str, keep: usize) {
    let mine = format!("{kind}-");
    for old in kept(backups).iter().filter(|k| k.name.starts_with(&mine)).skip(keep) {
        let _ = fs::remove_file(backups.join(&old.name));
    }
    for e in fs::read_dir(backups).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "part") {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(d: &Path, files: &[(&str, &str)]) {
        for (n, t) in files {
            fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
            fs::write(d.join(n), t).unwrap();
        }
    }

    fn all(d: &Path) -> Vec<(String, String)> {
        fn go(d: &Path, root: &Path, out: &mut Vec<(String, String)>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() {
                    go(&e.path(), root, out);
                } else {
                    let name = e.path().strip_prefix(root).unwrap().display().to_string();
                    out.push((name, fs::read_to_string(e.path()).unwrap()));
                }
            }
        }
        let mut v = Vec::new();
        go(d, d, &mut v);
        v.sort();
        v
    }

    struct Place(PathBuf);
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn place(name: &str) -> (Place, PathBuf, PathBuf) {
        let p = std::env::temp_dir().join(format!("updater-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("data")).unwrap();
        (Place(p.clone()), p.join("data"), p.join("copy-5.tar.gz"))
    }

    #[test]
    fn a_running_app_s_databases_come_from_where_it_put_them() {
        let (_p, d, to) = place("live");
        put(
            &d,
            &[
                ("c/a.db", "being written"),
                ("c/a.db-wal", "x"),
                ("c/b.db-wal", "kept"),
                ("w/m", "model"),
                (".copy/c/a.db", "whole"),
            ],
        );
        save(&d, &to, true).unwrap();
        check(&to, &d).unwrap();
        put(&d, &[("w/later", "new")]);
        put_back(&to, &d).unwrap();
        let want = [("c/a.db", "whole"), ("c/b.db-wal", "kept"), ("w/m", "model")];
        assert_eq!(all(&d), want.map(|(a, b)| (a.to_owned(), b.to_owned())));
        // stopped, its own files are the truth
        put(&d, &[(".copy/c/a.db", "old")]);
        save(&d, &to, false).unwrap();
        put_back(&to, &d).unwrap();
        assert_eq!(all(&d), want.map(|(a, b)| (a.to_owned(), b.to_owned())));
    }

    #[test]
    fn stopped_anywhere_it_can_finish_or_go_back() {
        let (_p, d, to) = place("cut");
        put(&d, &[("a", "old"), ("x/b", "old")]);
        save(&d, &to, false).unwrap();
        let old = all(&d);
        put(&d, &[("a", "new"), ("x/c", "new")]);
        let new = all(&d);
        assert!(!take_back(&d).unwrap());
        // half gathered
        let gather = || {
            fs::create_dir_all(d.join(MOVING)).unwrap();
            fs::rename(d.join("a"), d.join(MOVING).join("a")).unwrap();
        };
        gather();
        assert!(take_back(&d).unwrap());
        assert_eq!(all(&d), new);
        // half unpacked
        let unpack = || {
            gather();
            fs::rename(d.join("x"), d.join(MOVING).join("x")).unwrap();
            fs::rename(d.join(MOVING), d.join(ASIDE)).unwrap();
            put(&d, &[("a", "ha"), ("junk/z", "half")]);
        };
        unpack();
        assert!(take_back(&d).unwrap());
        assert_eq!(all(&d), new);
        unpack();
        put_back(&to, &d).unwrap();
        assert_eq!(all(&d), old);
        // back in full, and only deleting was left
        put(&d, &[(".replaced-by-backup.old/a", "new")]);
        assert!(!take_back(&d).unwrap());
        fs::write(&to, &fs::read(&to).unwrap()[..60]).unwrap();
        assert!(check(&to, &d).unwrap_err().contains("can't be read"));
    }

    #[test]
    fn keeps_the_newest_of_each_kind() {
        let (_p, d, _) = place("tidy");
        put(
            &d,
            &[
                ("copy-9.tar.gz", ""),
                ("copy-10.tar.gz", ""),
                ("copy-11.tar.gz", ""),
                ("before-1.tar.gz", ""),
                ("copy-8.tar.part", ""),
                ("state.json", "{}"),
                ("copy-x.tar.gz", ""),
            ],
        );
        tidy(&d, "copy", 2);
        let names: Vec<_> = kept(&d).into_iter().map(|k| k.name).collect();
        assert_eq!(names, ["copy-11.tar.gz", "copy-10.tar.gz", "before-1.tar.gz"]);
        assert!(d.join("state.json").exists() && !d.join("copy-8.tar.part").exists());
    }
}
