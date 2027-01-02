//! Searching what is known, by its words. It needs no network.

use crate::{list, read};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};
use studio3d_spools::{
    Ctx, Res,
    known::kept,
    machines::machine,
    py::{or_text, round, text, truthy},
};

const SKIP: [&str; 23] = [
    "the", "a", "an", "and", "or", "to", "of", "in", "is", "it", "for", "on", "with", "as", "by", "be", "are", "at",
    "so", "if", "not", "this", "that",
];
/// letters of a text that are given back
const LONG: usize = 1200;

struct Page {
    title: String,
    source: String,
    text: String,
    words: HashMap<String, f64>,
    long: f64,
}

struct Book {
    pages: Vec<Page>,
    /// on how many pages a word is
    on: HashMap<String, f64>,
}

fn words(s: &str) -> impl Iterator<Item = String> {
    let all: Vec<String> = s
        .to_lowercase()
        .split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit())
        .filter(|w| w.len() > 1 && !SKIP.contains(w))
        .map(String::from)
        .collect();
    all.into_iter()
}

impl Page {
    fn new(title: &str, source: &str, said: String) -> Self {
        let mut counts = HashMap::new();
        let mut long = 0.0;
        for w in words(&format!("{title} {said}")) {
            *counts.entry(w).or_insert(0.0) += 1.0;
            long += 1.0;
        }
        Self {
            title: title.into(),
            source: source.into(),
            text: said,
            words: counts,
            long,
        }
    }
}

/// The name of a heading, for a line that is one of the first three kinds.
fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    let deep = line.len() - rest.len();
    ((1..=3).contains(&deep) && rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

fn chapters(body: &str, source: &str, out: &mut Vec<Page>) {
    let (mut title, mut lines) = (source.to_string(), vec![]);
    let mut close = |title: &str, lines: &[&str]| {
        let said = lines.join("\n").trim().to_string();
        if !said.is_empty() {
            out.push(Page::new(title, source, said));
        }
    };
    for line in body.lines() {
        if let Some(name) = heading(line) {
            close(&title, &lines);
            (title, lines) = (name.into(), vec![]);
        } else {
            lines.push(line);
        }
    }
    close(&title, &lines);
}

fn guides(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            guides(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

/// The knowledge as short texts with a title.
fn known(ctx: &Ctx, out: &mut Vec<Page>) -> Res<()> {
    let sources = read(ctx, "sources")?;
    let from = |x: &Value| {
        let names: Vec<String> = list(&x["sources"])
            .map(|s| or_text(&sources[s.as_str().unwrap_or_default()]["name"]))
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!(" Sources: {}.", names.join("; "))
        }
    };
    let mut add = |title: String, said: String| out.push(Page::new(&title, "print knowledge", said));
    let know = read(ctx, "materials")?;
    let w = |x: &Value, k: &str| or_text(&x[k]);
    for m in list(&know["materials"]) {
        let traits = m["traits"].as_object().into_iter().flatten();
        let good: Vec<String> = traits
            .filter(|(_, n)| n.as_f64().is_some_and(|n| n >= 2.0))
            .map(|(t, _)| w(&know["traits"], t))
            .collect();
        let ams = if truthy(&m["ams"]) {
            "Works in an AMS."
        } else {
            "Not for the AMS."
        };
        let hard = if truthy(&m["hard_nozzle"]) {
            " Needs a hardened nozzle."
        } else {
            ""
        };
        add(
            format!("Filament: {}", text(&m["id"])),
            format!(
                "{} {} Goes soft at about {} °C. Good at: {}. {ams}{hard} {}{}",
                w(m, "good_for"),
                w(m, "watch_out"),
                text(&m["softens_c"]),
                good.join(", "),
                w(m, "door"),
                from(m)
            ),
        );
    }
    for k in list(&know["kinds"]) {
        add(format!("Filament kind: {}", w(k, "match")), w(k, "say"));
    }
    for p in list(&read(ctx, "pairs")?) {
        let said = ["join", "how", "measured"].map(|k| w(p, k)).join(" ");
        add(
            format!("{} and {} together in one print", w(p, "a"), w(p, "b")),
            format!("{} To join them: {said}{}", w(p, "say"), from(p)),
        );
    }
    for g in list(&read(ctx, "guide")?) {
        let keys: Vec<String> = list(&g["keys"]).map(or_text).collect();
        let keys = if keys.is_empty() {
            String::new()
        } else {
            format!(" Settings: {}.", keys.join(", "))
        };
        add(
            format!("{}: {}", w(g, "group"), w(g, "name")),
            format!("{} {}{keys}{}", w(g, "do"), w(g, "why"), from(g)),
        );
    }
    for p in list(&read(ctx, "problems")?) {
        let steps = list(&p["steps"])
            .enumerate()
            .map(|(i, s)| format!("{}. {} {}", i + 1, w(s, "do"), w(s, "why")));
        let also: Vec<String> = list(&p["words"]).map(or_text).collect();
        add(
            format!("Problem: {}", w(p, "name")),
            format!(
                "{} ({}) Try in this order: {}{}",
                w(p, "looks"),
                also.join(", "),
                steps.collect::<Vec<_>>().join(" "),
                from(p)
            ),
        );
    }
    let on = |x: &Value| {
        let names: Vec<&str> = list(&x["printers"])
            .filter_map(|k| machine(k.as_str()?))
            .map(|m| m.name)
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!(" For: {}.", names.join(", "))
        }
    };
    for c in list(&read(ctx, "care")?) {
        add(
            format!("Looking after a printer: {}", w(c, "name")),
            format!("{} {}{}{}", w(c, "do"), w(c, "why"), on(c), from(c)),
        );
    }
    for p in list(&read(ctx, "printers")?) {
        let Some(m) = machine(&w(p, "id")) else { continue };
        let feeds: Vec<String> = list(&p["feeds"]).map(or_text).collect();
        add(
            format!("Printer: Bambu Lab {}", m.name),
            format!(
                "{} Good for: {} {} Nozzle up to {} °C, plate up to {} °C. {}. Filament from: {}.{}",
                w(p, "about"),
                w(p, "good_for"),
                w(p, "watch_out"),
                m.nozzle_max,
                m.bed_max,
                w(p, "moves"),
                feeds.join(", "),
                from(p)
            ),
        );
    }
    for p in list(&read(ctx, "parts")?) {
        add(
            format!("Part of a printer: {}", w(p, "name")),
            format!("{}{}", w(p, "say"), from(p)),
        );
    }
    Ok(())
}

fn made(ctx: &Ctx) -> Res<Book> {
    let mut files = vec![];
    guides(&ctx.data.join("data/kb"), &mut files);
    let top = ctx.data.parent().and_then(Path::parent).unwrap_or(&ctx.data);
    guides(&top.join("registry/skills"), &mut files);
    files.sort();
    let mut pages = vec![];
    for p in files {
        if let Ok(body) = fs::read_to_string(&p) {
            let name = match p.strip_prefix(top.join("harness")) {
                Ok(p) => p.display().to_string(),
                Err(_) => format!("../{}", p.strip_prefix(top).unwrap_or(&p).display()),
            };
            chapters(&body, &name, &mut pages);
        }
    }
    known(ctx, &mut pages)?;
    let mut on = HashMap::new();
    for w in pages.iter().flat_map(|p| p.words.keys()) {
        *on.entry(w.clone()).or_insert(0.0) += 1.0;
    }
    Ok(Book { pages, on })
}

/// Made once, and again when newer knowledge came in.
fn book(ctx: &Ctx) -> Res<Arc<Book>> {
    type Stamp = (PathBuf, PathBuf, Option<SystemTime>);
    static LAST: Mutex<Option<(Stamp, Arc<Book>)>> = Mutex::new(None);
    let at = kept(ctx);
    let when = fs::metadata(&at).and_then(|m| m.modified()).ok();
    let stamp = (ctx.data.clone(), at, when);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, b)) = last.as_ref().filter(|(s, _)| *s == stamp) {
        return Ok(b.clone());
    }
    let b = Arc::new(made(ctx)?);
    *last = Some((stamp, b.clone()));
    Ok(b)
}

/// The pages that fit a question best.
pub fn search(ctx: &Ctx, query: &str, most: usize) -> Res {
    const K: f64 = 1.5;
    const B: f64 = 0.75;
    let asked: Vec<String> = words(query).collect();
    let book = book(ctx)?;
    if asked.is_empty() || book.pages.is_empty() {
        return Ok(json!([]));
    }
    let n = book.pages.len() as f64;
    let usual = book.pages.iter().map(|p| p.long).sum::<f64>() / n;
    let score = |p: &Page| {
        let title: HashSet<String> = words(&p.title).collect();
        let each = asked.iter().map(|w| {
            let Some(here) = p.words.get(w) else { return 0.0 };
            let on = book.on.get(w).copied().unwrap_or(0.0);
            let rare = (1.0 + (n - on + 0.5) / (on + 0.5)).ln();
            rare * here * (K + 1.0) / (here + K * (1.0 - B + B * p.long / usual))
        });
        each.sum::<f64>() + 0.5 * asked.iter().filter(|w| title.contains(*w)).count() as f64
    };
    let mut hits: Vec<(f64, &Page)> = book
        .pages
        .iter()
        .map(|p| (score(p), p))
        .filter(|(s, _)| *s > 0.0)
        .collect();
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let row = |(s, p): &(f64, &Page)| {
        let said: String = p.text.chars().take(LONG).collect();
        json!({"title": p.title, "source": p.source, "score": round(*s, 3), "text": said})
    };
    Ok(hits.iter().take(most).map(row).collect())
}
