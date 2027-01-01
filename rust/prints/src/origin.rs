//! How a model file was made, kept beside it. Writing it, and whether its settings can still be changed, is in rust/designs.

use crate::json_file;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use studio3d_spools::py::Obj;

fn beside(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".origin");
    p.into()
}

pub fn digest(path: &Path) -> io::Result<String> {
    let (mut file, mut sum, mut chunk) = (fs::File::open(path)?, Sha256::new(), vec![0; 1 << 16]);
    loop {
        match file.read(&mut chunk)? {
            0 => break,
            n => sum.update(&chunk[..n]),
        }
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// How a model file was made, unless there is a new file under the old name.
pub fn of(path: &Path) -> Option<Obj> {
    let mut d = json_file(&beside(path))?;
    let sum = d.shift_remove("of")?;
    (sum.as_str()? == digest(path).ok()?).then_some(d)
}
