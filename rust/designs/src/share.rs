//! Templates as a file to pass on, and out of one that somebody made. Twin of `share` and `bring_in` in templates/__init__.py.

use crate::{
    Draft, Me, broken, list, picture,
    templates::{self, Whose, is_file},
};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::Path,
    sync::LazyLock,
};
use studio3d_spools::{
    Ctx, Fail, Res, no,
    py::{at, repr, text},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const END: &str = ".template";
const MAX_FILE: u64 = 60 << 20;
const MAX_ALL: u64 = 150 << 20;
const MAX_PICTURE: u64 = 8 << 20;
const MAX_WORDS: u64 = 256_000;
const MOST: usize = 200;
const MOST_THINGS: usize = 2000;
/// The kinds of files a template can hold.
const KINDS: [&str; 5] = ["image", "svg", "logo", "audio", "model"];

type Zip = ZipArchive<BufReader<File>>;

/// Writes one file with these templates in it. `all_mine` leaves out the ones that can't be shared. Gives back its name.
pub fn pack(ctx: &Ctx, me: &Me, ids: &[String], all_mine: bool, to: &Path) -> Res<String> {
    let mut z = ZipWriter::new(File::create(to).map_err(broken)?);
    let mut names: HashSet<String> = HashSet::new();
    let (mut last, mut count, mut done) = (String::new(), 0, HashSet::new());
    for id in ids.iter().filter(|id| done.insert(*id)) {
        let Some((dir, whose)) = templates::folder(ctx, me, id)? else {
            return no(if list::tool(ctx, id)?.is_some() {
                "built-in templates come with every copy of the app; save one as your own to share it".into()
            } else {
                format!("there is no template called {}", repr(&id.as_str().into()))
            });
        };
        let d = templates::details(ctx, me, id)?;
        if d["shareable"] != true {
            if all_mine {
                continue;
            }
            return no(
                "a template made from a chat model only works in this app. Share its STL, or ask Bambuly to write it as a recipe",
            );
        }
        let stem = match whose {
            Whose::Shipped => id.clone(),
            _ => studio3d_job::slugify(&text(&d["name"])),
        };
        last = if names.contains(&stem) {
            format!("{stem}-{}", names.len())
        } else {
            stem
        };
        names.insert(last.clone());
        count += put(&mut z, &dir, &last)?;
    }
    z.finish().map_err(broken)?;
    if ids.is_empty() {
        return no("pick a template to share");
    }
    if count == 0 {
        return no(
            "none of your templates can be shared as a file: they were made from chat models, which only work in this app",
        );
    }
    Ok(if ids.len() == 1 { last } else { "templates".into() } + END)
}

/// The known files of one template. Gives back how many.
fn put(z: &mut ZipWriter<File>, dir: &Path, name: &str) -> Res<usize> {
    let mut all = vec!["template.json".to_string(), "picture.webp".into()];
    let mut files: Vec<String> = fs::read_dir(dir.join("files"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| format!("files/{}", e.file_name().to_string_lossy()))
        .filter(|n| is_file(n))
        .collect();
    files.sort_unstable();
    all.extend(files);
    all.retain(|n| dir.join(n).is_file());
    for n in &all {
        z.start_file(format!("{name}/{n}"), SimpleFileOptions::default())
            .map_err(broken)?;
        z.write_all(&fs::read(dir.join(n)).map_err(broken)?).map_err(broken)?;
    }
    Ok(all.len())
}

/// One template in the file: its folder there, and its files by name with their places in the zip.
struct Found {
    key: String,
    files: Vec<(String, usize)>,
}

/// Only known names, kinds and sizes get past. Everything else in the zip is ignored, whatever its name.
fn look(z: &mut Zip) -> Vec<Found> {
    static NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
        let known = r"template\.json|picture\.(?:webp|png|jpe?g)|files/[a-z0-9][a-z0-9._-]{0,80}";
        Regex::new(&format!(r"\A(?:([^/\\]{{1,80}})/)?({known})\z")).ok()
    });
    let mut all: Vec<Found> = vec![];
    for i in 0..z.len() {
        let name = z
            .by_index_raw(i)
            .ok()
            .and_then(|f| f.name().ok().map(|n| n.into_owned()));
        let Some(m) = NAME.as_ref().zip(name.as_deref()).and_then(|(r, n)| r.captures(n)) else {
            continue;
        };
        let (key, file) = (m.get(1).map_or("", |k| k.as_str()), m[2].to_string());
        let n = all.iter().position(|f| f.key == key).unwrap_or(all.len());
        if n == all.len() {
            all.push(Found {
                key: key.into(),
                files: vec![],
            });
        }
        all[n].files.retain(|(k, _)| *k != file);
        all[n].files.push((file, i));
    }
    all.retain(|f| f.files.iter().any(|(k, _)| k == "template.json"));
    all
}

/// Takes the templates out of a file somebody made and keeps them.
pub fn unpack(ctx: &Ctx, who: &Me, path: &Path, shared: bool) -> Res {
    let file = File::open(path).map_err(broken)?;
    let Ok(mut z) = ZipArchive::new(BufReader::new(file)) else {
        return no("that isn't a template file");
    };
    if z.file_names()
        .filter(|n| !n.as_ref().is_ok_and(|n| n.ends_with('/')))
        .count()
        > MOST_THINGS
    {
        return no("that file holds too many things");
    }
    let found = look(&mut z);
    if found.is_empty() {
        return no("there is no template in that file");
    }
    if found.len() > MOST {
        return no(format!("that file has more than {MOST} templates"));
    }
    let mut left = MAX_ALL;
    let (mut added, mut failed) = (vec![], vec![]);
    for f in found {
        let mut name = if f.key.is_empty() {
            "template".into()
        } else {
            f.key.clone()
        };
        match take(ctx, who, &mut z, &f, &mut left, &mut name, shared) {
            Ok(d) => added.push(d),
            Err(Fail::Value(why)) => failed.push(json!({"name": name, "why": why})),
            Err(e) => return Err(e),
        }
    }
    if added.is_empty() {
        return no(text(&failed[0]["why"]));
    }
    Ok(json!({"added": added, "failed": failed}))
}

fn take(ctx: &Ctx, who: &Me, z: &mut Zip, f: &Found, left: &mut u64, name: &mut String, shared: bool) -> Res {
    let draft = Draft::new()?;
    let mut read = |i: usize, most: u64| {
        let most = most.min(*left);
        let damaged = || Fail::Value("that template file is damaged".into());
        let mut body = vec![];
        // the size the zip claims is never trusted
        let entry = z.by_index(i).map_err(|_| damaged())?;
        entry.take(most + 1).read_to_end(&mut body).map_err(|_| damaged())?;
        if body.len() as u64 > most {
            return no("something in that template file is too big");
        }
        *left -= body.len() as u64;
        Ok(body)
    };
    let at_ = |n: &str| f.files.iter().find(|(k, _)| k == n).map(|(_, i)| *i);
    let body = read(at_("template.json").unwrap_or_default(), MAX_WORDS)?;
    let Ok(d) = serde_json::from_slice::<Value>(&body) else {
        return no("its template.json can't be read");
    };
    if let Some(n) = d["name"].as_str() {
        *name = n.chars().take(60).collect();
    }
    let known = |n: &str| {
        let mut ends = KINDS.iter().filter_map(|k| studio3d_tools::forms::endings(k)).flatten();
        ends.any(|e| n.ends_with(e))
    };
    for (n, i) in f.files.iter().filter(|(n, _)| n.starts_with("files/") && known(n)) {
        fs::create_dir_all(draft.join("files")).map_err(broken)?;
        fs::write(draft.join(n), read(*i, MAX_FILE)?).map_err(broken)?;
    }
    if let Some((_, i)) = f.files.iter().find(|(n, _)| n.starts_with("picture.")) {
        // a bad picture is only a missing picture
        if let Some(p) = read(*i, MAX_PICTURE).ok().and_then(|b| picture::small(&b).ok()) {
            fs::write(draft.join("picture.webp"), p).map_err(broken)?;
        }
    }
    let (d, made) = templates::check(ctx, &d, &draft.0, false)?;
    let used: Vec<&str> = at(&d, "values")
        .as_object()
        .into_iter()
        .flat_map(|v| v.values())
        .filter_map(Value::as_str)
        .collect();
    for e in fs::read_dir(draft.join("files")).into_iter().flatten().flatten() {
        if !used.contains(&&*format!("files/{}", e.file_name().to_string_lossy())) {
            fs::remove_file(e.path()).map_err(broken)?;
        }
    }
    let id = templates::settle(ctx, who, &draft.0, d, made.as_ref(), None, shared)?;
    templates::details(ctx, who, &id)
}
