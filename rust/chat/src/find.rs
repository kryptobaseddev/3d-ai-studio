//! Models on other sites, for the chat. Twin of the last part of maker/incoming.py; the sites themselves are in rust/find.

use crate::work::Work;
use serde_json::{Value, json};
use std::path::Path;
use studio3d_find::{Place, attach, run, sites};
use studio3d_spools::{
    Res, no,
    py::{or_text, truthy},
};

fn some<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a[k].as_str().filter(|s| !s.is_empty())
}

fn few(x: &Value, keys: &[&str]) -> Value {
    Value::Object(keys.iter().map(|k| ((*k).to_string(), x[*k].clone())).collect())
}

fn card(m: &Value) -> Value {
    let keys = [
        "site", "id", "title", "creator", "page", "picture", "likes", "makes", "licence",
    ];
    let mut c = few(m, &keys);
    c["can_import"] = true.into();
    c
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

pub fn search(w: &Work, a: &Value) -> Res {
    let words = or_text(&a["words"]);
    let brief: String = words.chars().take(200).collect();
    w.doing("Looking for models");
    let page = a["page"].as_i64().unwrap_or(1);
    let ask = json!({"query": words, "page": page, "sort": some(a, "sort").unwrap_or("relevant")});
    let r = run(&w.ctx, &Place::new(w.out(), None), "search", &ask)?;
    if r.get("site").is_some() {
        // a pasted address
        let m = &r["model"];
        if truthy(m) {
            let mut c = card(m);
            w.emit(json!({"type": "found", "words": m["title"], "results": [c], "sites": []}));
            c["license"] = m["licence"]["plain"].clone();
            c["files"] = list(&m["files"])
                .take(60)
                .map(|f| few(f, &["id", "name", "size"]))
                .collect();
            return Ok(c);
        }
        if r["can_import"] == true {
            return Ok(
                json!({"link": r["page"], "can_import": true, "next": "get_model with this link. It works if it is the address of a file"}),
            );
        }
        let site = json!({"name": r["name"], "url": r["page"], "tip": r["tip"]});
        w.emit(json!({"type": "found", "words": brief, "results": [], "sites": [site]}));
        return Ok(json!({"link": r["page"], "site": r["name"], "can_import": false, "they_do": r["tip"]}));
    }
    let hits: Vec<&Value> = list(&r["results"]).take(12).collect();
    if !hits.is_empty() {
        let cards: Vec<Value> = hits.iter().map(|x| card(x)).collect();
        w.emit(json!({"type": "found", "words": brief, "results": cards, "sites": []}));
    }
    let one = |x: &&Value| {
        let mut c = few(x, &["site", "id", "title", "creator", "page", "makes"]);
        c["can_import"] = true.into();
        c["license"] = x["licence"]["plain"].clone();
        c
    };
    let pages = list(&r["sites"]).filter(|s| truthy(&s["searches"]));
    let pages: serde_json::Map<String, Value> = pages.map(|s| (or_text(&s["name"]), s["url"].clone())).collect();
    let mut out = json!({"results": hits.iter().map(one).collect::<Vec<_>>(), "more": r["more"], "problem": r["problem"], "search_pages": pages});
    if r["connected"] != true {
        out["note"] =
            "Thingiverse isn't connected, so it gave nothing. Connecting it once, in Settings, is free.".into();
    }
    Ok(out)
}

/// Brings one in: its name in `_uploads`, or what there is to choose from.
pub fn fetch(w: &Work, a: &Value) -> Res {
    let (link, file) = (some(a, "link"), some(a, "file"));
    let mut model = some(a, "model").map(String::from);
    if let (Some(link), Some(_), None) = (link, file, &model) {
        model = sites::read_link(link)?["id"].as_str().map(String::from); // a page, and the file they chose on it
    }
    let ask = match (&model, file, link) {
        (Some(m), Some(f), _) => json!({"model": m, "file": f}),
        (_, _, Some(link)) => json!({"link": link}),
        _ => return no("give a link, or model and file"),
    };
    w.doing("Getting the model");
    let r = run(&w.ctx, &Place::new(w.out(), None), "import", &ask)?;
    if truthy(&r["choose"]) {
        choose(&w.desk.root, &r["choose"])
    } else {
        Ok(r["upload"].clone())
    }
}

/// A page with several files, or a zip with several models: what the person can pick from, and how to go on then.
fn choose(root: &Path, c: &Value) -> Res {
    if c.get("files").is_some() {
        let files: Vec<Value> = list(&c["files"]).take(60).map(|f| few(f, &["id", "name"])).collect();
        return Ok(json!({"choose": files, "model": c["model"], "next": "get_model with model and file"}));
    }
    let kept = attach::point(
        root,
        &json!({"name": c["file"], "zip": c["file"], "inside": c["inside"]}),
    )?;
    let inside: Vec<&Value> = list(&c["inside"]).take(60).collect();
    Ok(json!({"choose": inside, "file": kept["attachment"], "next": "use_file with file and inside"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same from a real address can't be tried: only public ones are fetched.
    #[test]
    fn a_zip_is_kept_until_one_of_its_models_is_picked() {
        let root = std::env::temp_dir().join(format!("chat-{}", uuid::Uuid::new_v4().simple()));
        let c = choose(&root, &json!({"file": "set.zip", "inside": ["a.stl", "b.stl"]}));
        let c = c.unwrap_or_default();
        let kept = attach::read(&root, c["file"].as_str().unwrap_or_default());
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(c["choose"], json!(["a.stl", "b.stl"]));
        assert!(kept.is_ok_and(|k| k.is_some_and(|k| k["zip"] == "set.zip" && k["inside"][1] == "b.stl")));
        let c = choose(
            &root,
            &json!({"model": "7", "files": [{"id": 1, "name": "x.stl", "size": 5}]}),
        );
        assert!(c.is_ok_and(|c| c["choose"] == json!([{"id": 1, "name": "x.stl"}]) && c["model"] == "7"));
    }
}
