//! Model files the person downloaded or added, with where they came from when the file says so.
//!
//! Nothing is guessed: the site comes from the address the browser stored with the download, and the title, creator and
//! license from the 3MF itself (MakerWorld writes them in).

use crate::{EXTS, Place, broken, licenses, sites};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process,
    sync::{
        LazyLock, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};
use studio3d_spools::{Fail, Res, no};
use zip::{ZipArchive, result::ZipError};

pub const DAYS: f64 = 14.0;
pub const SHOWN: usize = 12;
/// The biggest file a person can send.
pub const MAX_BODY: u64 = 200 << 20;
pub const MAX_INSIDE: u64 = 200 << 20;
const MAX_PICTURE: u64 = 8_000_000;
const PICTURES: [&str; 4] = [
    "Auxiliaries/.thumbnails/thumbnail_3mf.png",
    "Auxiliaries/.thumbnails/thumbnail_middle.png",
    "Metadata/plate_1.png",
    "Metadata/thumbnail.png",
];

type Zip = ZipArchive<io::BufReader<File>>;
type Known = HashMap<(PathBuf, u128, u64), Value>;
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

fn folder(given: Option<&Path>) -> PathBuf {
    given
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| {
            env::var_os("STUDIO3D_DOWNLOADS")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| env::home_dir().unwrap_or_default().join("Downloads"))
}

/// The name and its ending, with the dot. A name that only starts with a dot has no ending.
fn split(name: &str) -> (&str, &str) {
    let start = name.len() - name.trim_start_matches('.').len();
    match name[start..].rfind('.') {
        Some(i) => name.split_at(start + i),
        None => (name, ""),
    }
}

fn ends_with_model(name: &str) -> bool {
    EXTS.iter().any(|e| name.ends_with(e))
}

pub fn wanted(name: &str) -> bool {
    let n = name.to_lowercase();
    !n.starts_with('.') && !n.ends_with(".gcode.3mf") && (ends_with_model(&n) || n.ends_with(".zip"))
}

/// The addresses a browser stored with the file: Safari and Chrome on a Mac, Chrome on Linux.
fn addresses(path: &Path) -> Vec<String> {
    let read = |k: &str| xattr::get(path, k).ok().flatten();
    if cfg!(target_os = "macos") {
        return read("com.apple.metadata:kMDItemWhereFroms").map_or_else(Vec::new, |b| mac_addresses(&b));
    }
    ["user.xdg.referrer.url", "user.xdg.origin.url"]
        .iter()
        .filter_map(|k| Some(String::from_utf8_lossy(&read(k)?).into_owned()))
        .collect()
}

fn mac_addresses(note: &[u8]) -> Vec<String> {
    let list = plist::Value::from_reader(io::Cursor::new(note)).ok();
    list.and_then(plist::Value::into_array)
        .unwrap_or_default()
        .into_iter()
        .filter_map(plist::Value::into_string)
        .collect()
}

/// Fills in the site, and the model's page when one of the addresses is one.
fn origin(card: &mut Value, addresses: &[String]) {
    for a in addresses {
        let Some(site) = sites::site_of(a) else { continue };
        if card["site"].is_null() {
            card["site"] = json!(site);
        }
        if let Ok(link) = sites::read_link(a)
            && !link["id"].is_null()
        {
            card["site"] = json!(site);
            card["page"] = link["page"].clone();
            return;
        }
    }
}

fn open(path: &Path) -> io::Result<Option<Zip>> {
    match ZipArchive::new(io::BufReader::new(File::open(path)?)) {
        Ok(z) => Ok(Some(z)),
        Err(ZipError::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied => Err(e),
        Err(_) => Ok(None), // still downloading, or broken
    }
}

/// Title, creator and license from a 3MF's first lines. The geometry after them can be huge, so it is not read.
fn written_inside(z: &mut Zip, card: &mut Value) {
    static TAG: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#"<metadata\s+name="([^"]+)"[^>]*>([^<]*)</metadata>"#).ok());
    let mut head = Vec::new();
    let Ok(f) = z.by_name("3D/3dmodel.model") else { return };
    if f.take(400_000).read_to_end(&mut head).is_err() {
        return;
    }
    let head = String::from_utf8_lossy(&head);
    let head = head.split("<resources").next().unwrap_or("");
    let Some(tag) = TAG.as_ref() else { return };
    let mut tags = HashMap::new();
    for m in tag.captures_iter(head) {
        // written twice over by MakerWorld
        let said = htmlize::unescape(&m[2]).into_owned();
        let said: String = htmlize::unescape(&said).trim().chars().take(300).collect();
        tags.insert(m[1].to_owned(), said);
    }
    for (k, tag) in [("title", "Title"), ("creator", "Designer")] {
        if let Some(v) = tags.get(tag).filter(|v| !v.is_empty()) {
            card[k] = json!(v);
        }
    }
    card["licence"] = licenses::explain(tags.get("License").map_or("", String::as_str));
}

fn models_in(z: &mut Zip) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..z.len() {
        let Ok(f) = z.by_index_raw(i) else { continue };
        let (Ok(name), size) = (f.name(), f.size()) else {
            continue;
        };
        if ends_with_model(&name.to_lowercase())
            && (1..=MAX_INSIDE).contains(&size)
            && !name.contains("__MACOSX")
            && !name.rsplit('/').next().unwrap_or("").starts_with('.')
        {
            out.push(name.into_owned());
        }
        if out.len() == 200 {
            break;
        }
    }
    out
}

fn since_1970(t: SystemTime) -> std::time::Duration {
    t.duration_since(UNIX_EPOCH).unwrap_or_default()
}

fn seconds(t: SystemTime) -> f64 {
    let d = since_1970(t);
    d.as_secs() as f64 + 1e-9 * f64::from(d.subsec_nanos())
}

/// One card for the screen, or None for a zip with no models in it, or a file that isn't whole.
pub fn describe(path: &Path, from: &str) -> io::Result<Option<Value>> {
    let st = fs::metadata(path)?;
    let modified = st.modified()?;
    let key = (path.to_path_buf(), since_1970(modified).as_nanos(), st.len());
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(card) = known().get(&key) {
        return Ok(Some(card.clone()));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut card = json!({"file": name, "where": from, "modified": seconds(modified), "title": split(&name).0.replace(['+', '_'], " "),
                          "site": null, "page": null, "creator": null, "licence": null, "picture": false, "inside": []});
    let lower = name.to_lowercase();
    if lower.ends_with(".zip") || lower.ends_with(".3mf") {
        let Some(mut z) = open(path)? else { return Ok(None) };
        if lower.ends_with(".zip") {
            let inside = models_in(&mut z);
            if inside.is_empty() {
                return Ok(None);
            }
            card["inside"] = json!(inside);
        } else {
            written_inside(&mut z, &mut card);
            card["picture"] = json!(PICTURES.iter().any(|p| z.index_for_name(p).is_some()));
        }
    }
    origin(&mut card, &addresses(path));
    let mut all = known();
    if all.len() > 500 {
        all.clear();
    }
    all.insert(key, card.clone());
    Ok(Some(card))
}

/// {watching, files, why}: the newest models in the person's downloads folder.
pub fn recent(downloads: Option<&Path>, days: f64, limit: usize) -> Value {
    let listed = fs::read_dir(folder(downloads)).and_then(|all| {
        let mut files = Vec::new();
        for e in all {
            let path = e?.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if wanted(name)
                && let Ok(st) = fs::metadata(&path)
                && st.is_file()
            {
                files.push((st.modified()?, path));
            }
        }
        Ok(files)
    });
    let mut files = match listed {
        Ok(files) => files,
        Err(e) => {
            let why = if e.kind() == io::ErrorKind::PermissionDenied {
                "This computer hasn't let the app look in Downloads. Add the file here instead."
            } else {
                "The app can't see a Downloads folder where it runs. Add the file here instead."
            };
            return json!({"watching": false, "files": [], "why": why});
        }
    };
    files.sort_unstable_by(|a, b| b.cmp(a));
    let oldest = seconds(SystemTime::now()) - days * 86400.0;
    let cards: Vec<_> = files
        .iter()
        .take_while(|(modified, _)| seconds(*modified) >= oldest)
        .filter_map(|(_, path)| describe(path, "downloads").ok().flatten())
        .take(limit)
        .collect();
    json!({"watching": true, "files": cards})
}

/// The only way a name becomes a path: it must be a model file directly inside one of two folders.
pub fn locate(place: &Place, from: &str, name: &str) -> Res<PathBuf> {
    let base = match from {
        "downloads" => Some(folder(place.downloads.as_deref())),
        "added" => Some(place.added.clone()),
        _ => None,
    };
    base.filter(|_| !name.contains(['/', '\0']) && wanted(name))
        .map(|b| b.join(name))
        .filter(|p| p.is_file())
        .ok_or_else(|| Fail::NoFile("that file is gone".into()))
}

pub fn picture(path: &Path) -> Res<Vec<u8>> {
    let none = || Fail::NoFile("no picture".into());
    let mut z = open(path).map_err(broken)?.ok_or_else(none)?;
    for p in PICTURES {
        if let Ok(f) = z.by_name(p)
            && f.size() < MAX_PICTURE
        {
            let mut out = Vec::new();
            f.take(MAX_PICTURE).read_to_end(&mut out).map_err(broken)?;
            return Ok(out);
        }
    }
    Err(none())
}

/// A file being written. It gets its real name when it is whole, and is gone if that never happens.
pub struct Part {
    folder: PathBuf,
    path: PathBuf,
    file: File,
}

impl Part {
    pub fn new(folder: &Path) -> io::Result<Self> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(folder)?;
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = folder.join(format!(
            ".part-{}-{}-{n}",
            process::id(),
            since_1970(SystemTime::now()).as_nanos()
        ));
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self {
            folder: folder.into(),
            path,
            file,
        })
    }

    /// Keep it under exactly this name, in place of what was there.
    pub fn replace(mut self, name: &str) -> io::Result<()> {
        self.file.flush()?;
        fs::rename(&self.path, self.folder.join(name))
    }

    /// Keep it under `name`, unless another model already has that one. Returns the name it got.
    pub fn keep(mut self, name: &str) -> Res<String> {
        self.file.flush().map_err(broken)?;
        let name = clean(name);
        let (stem, ext) = split(&name);
        for n in 1..1000 {
            let free = if n > 1 {
                format!("{stem}-{n}{ext}")
            } else {
                name.clone()
            };
            let to = self.folder.join(&free);
            if !to.exists() || same(&to, &self.path).map_err(broken)? {
                fs::rename(&self.path, &to).map_err(broken)?;
                return Ok(free);
            }
        }
        no("too many files with that name")
    }
}

impl Write for Part {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.file.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path); // already renamed when it was kept
    }
}

fn same(a: &Path, b: &Path) -> io::Result<bool> {
    let (a, b) = (File::open(a)?, File::open(b)?);
    let size = a.metadata()?.len();
    if size != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (
        io::BufReader::with_capacity(1 << 20, a),
        io::BufReader::with_capacity(1 << 20, b),
    );
    let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    let mut left = size;
    while left > 0 {
        let n = usize::try_from(left).unwrap_or(usize::MAX).min(x.len());
        a.read_exact(&mut x[..n])?;
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

/// Copy a model, or one model out of a zip, to where printing reads from. Returns its new name.
pub fn bring_in(path: &Path, inside: Option<&str>, uploads: &Path) -> Res<String> {
    let whole = path.to_string_lossy();
    if !whole.to_lowercase().ends_with(".zip") {
        let mut part = Part::new(uploads).map_err(broken)?;
        io::copy(&mut File::open(path).map_err(broken)?, &mut part).map_err(broken)?;
        return part.keep(&whole);
    }
    let Some(mut z) = open(path).map_err(broken)? else {
        return no("that zip is damaged or not finished");
    };
    let names = models_in(&mut z);
    let which = match (inside, names.as_slice()) {
        (Some(i), _) if names.iter().any(|n| n == i) => i,
        (None, [one]) => one,
        _ => return no("choose which model you want from the zip"),
    };
    let odd = |e: ZipError| match e {
        ZipError::Io(e) => broken(e),
        e if e.to_string().to_lowercase().contains("password") => {
            Fail::Runtime("that zip has a password, which the app can't open".into())
        }
        _ => Fail::Runtime("that zip is packed in a way the app can't open".into()),
    };
    let mut part = Part::new(uploads).map_err(broken)?;
    let f = z.by_name(which).map_err(odd)?;
    // its own word for how big it is can be a lie
    let size = io::copy(&mut f.take(MAX_INSIDE + 1), &mut part)
        .map_err(|_| Fail::Runtime("that zip is damaged or not finished".into()))?;
    if size > MAX_INSIDE {
        return no("that model is too big");
    }
    part.keep(which)
}

/// Copies a file to a folder under this name, or the next free one. Returns the name it got.
pub fn copy(path: &Path, folder: &Path, name: &str) -> Res<String> {
    let mut part = Part::new(folder).map_err(broken)?;
    io::copy(&mut File::open(path).map_err(broken)?, &mut part).map_err(broken)?;
    part.keep(name)
}

/// A safe file name out of whatever a site or zip called it.
pub fn clean(name: &str) -> String {
    static ODD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}_ .()+-]").ok());
    let (stem, ext) = split(name.rsplit(['/', '\\']).next().unwrap_or(""));
    let stem = ODD
        .as_ref()
        .map_or_else(|| "model".into(), |r| r.replace_all(stem, "_"));
    let stem: String = stem.trim_matches([' ', '.']).chars().take(120).collect();
    let stem = if stem.is_empty() { "model" } else { &stem };
    stem.to_owned() + &ext.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        for (from, to) in [
            ("../../stand v2.STL", "stand v2.stl"),
            ("a\\b\\c.3MF", "c.3mf"),
            (".stl", "stl"),
            ("a<b>|c?.stl", "a_b__c_.stl"),
            ("Größe 日本.stl", "Größe 日本.stl"),
            (" . .stl", "model.stl"),
        ] {
            assert_eq!(clean(from), to);
        }
    }

    #[test]
    fn a_mac_note_says_which_site() {
        let mut note = Vec::new();
        let list = [
            "https://files.example/a.stl",
            "https://www.printables.com/model/781165-box",
        ]
        .map(plist::Value::from);
        plist::Value::Array(list.into()).to_writer_binary(&mut note).unwrap();
        let mut card = json!({"site": null, "page": null});
        origin(&mut card, &mac_addresses(&note));
        assert_eq!(
            card,
            json!({"site": "printables", "page": "https://www.printables.com/model/781165-box"})
        );
        assert!(mac_addresses(b"nonsense").is_empty());
    }
}
