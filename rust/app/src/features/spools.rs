//! Filament: what you own, where it is, how much is left.

use super::word;
use crate::{
    Request, Said,
    agents::{Call, Out},
    each, file_name, gone,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, imageops::FilterType};
use rxing::BarcodeFormat;
use serde_json::{Value, json};
use std::{io::Cursor, path::PathBuf};
use studio3d_printers::saved::Printers;
use studio3d_spools::{
    Ctx, Fail, Res, catalog, journal, no,
    py::{Obj, at, or_text, text, truthy},
    read, store, web,
};

/// The largest side of a photo that is looked at.
const SIDE: u32 = 2600;

/// What the followers of the printers have to say to the activity log.
pub fn write_down(lines: &Value) {
    for x in each(lines) {
        let mut facts = x[1].clone();
        let printer = or_text(&facts["printer"]);
        if let Some(f) = facts.as_object_mut() {
            f.shift_remove("printer");
        }
        journal::of_printer(&or_text(&x[0]), &printer, &facts);
    }
}

fn ask(ctx: &Ctx, name: &str, a: Value) -> Res {
    studio3d_chat::call(ctx, name, a.as_object().unwrap_or(&Obj::new()))
}

/// What the printer says is in it, kept.
pub fn sync(ctx: &Ctx, printer: Option<&str>) -> Res {
    let saved = Printers::of(ctx);
    let one = |name: &str| {
        let link = saved.link(name)?;
        let a = json!({"name": name, "raw": link.raw(), "now": link.summary(), "away": super::notices::AWAY});
        write_down(&ask(ctx, "track._look", a)?[0]);
        ask(ctx, "store.sync", json!({"printer": name, "report": link.raw()}))
    };
    if let Some(name) = printer {
        return one(name);
    }
    let (mut done, mut wrong) = (vec![], vec![]);
    for p in each(&ask(ctx, "printer.list_printers", json!({}))?) {
        match one(&or_text(&p["name"])) {
            Ok(v) => done.push(v),
            Err(e) => wrong.push(json!({"printer": p["name"], "problem": e.words()})),
        }
    }
    Ok(json!({"refreshed": done, "problems": wrong}))
}

/// Takes what a finished print used from the spools that fed it. `slots`: which slot fed each filament in the file, {"1": "32:0"}.
pub fn use_file(ctx: &Ctx, d: &Obj) -> Res {
    let file = PathBuf::from(or_text(at(d, "file")));
    let number = |k: &str, usual: f64| match at(d, k) {
        Value::Null => Ok(usual),
        v => or_text(v)
            .parse::<f64>()
            .or_else(|_| no(format!("{k} is not a number"))),
    };
    let used = studio3d_ready::slice::usage(&file, number("plate", 1.0)? as i64)?;
    let slots = at(d, "slots");
    let slot = |u: &Value| slots[text(&u["filament"])].clone();
    let missing: Vec<String> = used
        .iter()
        .filter(|u| slot(u).is_null())
        .map(|u| text(&u["filament"]))
        .collect();
    if !missing.is_empty() {
        return no(format!("say which slot fed filament {}", missing.join(", ")));
    }
    let Some(printer) = d.get("printer") else {
        return no("missing printer");
    };
    let usage: Vec<Value> = used
        .iter()
        .map(|u| json!({"slot": slot(u), "grams": u["grams"]}))
        .collect();
    let job = match at(d, "job") {
        j if truthy(j) => j.clone(),
        _ => file_name(&file).into(),
    };
    ask(
        ctx,
        "store.use_slots",
        json!({"printer": printer, "job": job, "usage": usage, "done": number("done", 1.0)?}),
    )
}

/// One of the screen's actions, or an agent's.
pub fn run(ctx: &Ctx, action: &str, d: &Obj) -> Res {
    let printer = at(d, "printer");
    let done = match action {
        "sync" => sync(ctx, truthy(printer).then(|| text(printer)).as_deref()),
        "use-file" => use_file(ctx, d),
        _ => web(ctx, action, d).unwrap_or_else(|| gone("not found")),
    };
    done.map_err(|e| match e {
        Fail::Missing(what) => Fail::Value(format!("missing '{}'", what.trim_matches('\''))),
        e => e,
    })
}

// ---- a photo of a box

/// Every barcode or QR code in a photo, shop barcodes first.
pub fn read_photo(data: &[u8]) -> Res<Vec<String>> {
    if data.len() > 25_000_000 {
        return no("that photo is too big");
    }
    let open = || {
        let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
        let mut most = Limits::default();
        most.max_image_width = Some(20_000);
        most.max_image_height = Some(20_000);
        reader.limits(most);
        let mut decoder = reader.into_decoder().ok()?;
        let turned = decoder.orientation().ok()?;
        let mut im = DynamicImage::from_decoder(decoder).ok()?;
        if im.width().max(im.height()) > SIDE {
            im = im.resize(SIDE, SIDE, FilterType::Triangle);
        }
        im.apply_orientation(turned);
        Some(im.into_luma8())
    };
    let Some(im) = open() else {
        return no("that file is not a photo the app can read");
    };
    let (w, h) = im.dimensions();
    let look = |hard| {
        let mut how = rxing::DecodeHints {
            TryHarder: Some(hard),
            AlsoInverted: Some(true),
            ..Default::default()
        };
        rxing::helpers::detect_multiple_in_luma_with_hints(im.as_raw().clone(), w, h, &mut how).unwrap_or_default()
    };
    let mut found = look(false);
    if found.is_empty() {
        found = look(true);
    }
    let shop = |f: &BarcodeFormat| {
        matches!(
            f,
            BarcodeFormat::EAN_13 | BarcodeFormat::EAN_8 | BarcodeFormat::UPC_A | BarcodeFormat::UPC_E
        )
    };
    let mut all: Vec<(bool, String)> = vec![];
    for b in &found {
        let mut said = b.getText().trim().to_string();
        if *b.getBarcodeFormat() == BarcodeFormat::UPC_A && said.len() == 12 {
            said.insert(0, '0'); // the same code as in the rest of the world, and as it is kept
        }
        if !said.is_empty() && !all.iter().any(|(_, t)| *t == said) {
            all.push((!shop(b.getBarcodeFormat()), said));
        }
    }
    all.sort_by_key(|(other, _)| *other);
    Ok(all.into_iter().map(|(_, t)| t).collect())
}

/// Which filament the code on this photo stands for.
fn find_photo(ctx: &Ctx, data: &[u8]) -> Res {
    let codes = read_photo(data)?;
    if codes.is_empty() {
        return no("no barcode found in that photo; get closer, with the whole code in the picture and in focus");
    }
    let mut every = codes
        .iter()
        .filter(|c| c.chars().count() <= 300)
        .map(|c| store::find(ctx, &json!(c)))
        .collect::<Res<Vec<_>>>()?;
    every.sort_by_key(|f| !truthy(&f["sure"]));
    // a web address is printed on every box of a brand, so it says nothing about one filament
    let tells = |f: &Value| {
        let code = or_text(&f["code"]);
        (4..=40).contains(&catalog::code_key(&code).chars().count()) && !code.contains("://")
    };
    let hit = every.iter().find(|f| truthy(&f["found"]) || truthy(&f["spool"]));
    let hit = hit.or_else(|| every.iter().find(|f| tells(f))).cloned();
    Ok(hit.unwrap_or_else(|| json!({"code": null, "found": [], "spool": null, "sure": false})))
}

pub fn route(r: &Request, _: &str, private: bool) -> Said {
    let path = r.path.as_str();
    if private || (path != "/api/spools" && !path.starts_with("/api/spools/")) {
        return None;
    }
    let ctx = r.desk.ctx();
    let action = path.strip_prefix("/api/spools/").unwrap_or_default();
    let done = match (r.method.as_str(), action) {
        ("GET" | "HEAD", _) => read(ctx, path).unwrap_or_else(|| gone("not found")),
        (_, "photo") => find_photo(ctx, &r.body),
        (_, "use-file") => gone("not found"), // it takes a path, so it stays off the web
        _ => r
            .json()
            .and_then(|d| run(ctx, action, d.as_object().unwrap_or(&Obj::new()))),
    };
    Some(done.map(Into::into))
}

// ---- for agents

/// Types of a brand, and the colors of the ones asked for, so an answer stays small.
fn sold(ctx: &Ctx, a: &Obj) -> Res {
    let all = ask(ctx, "catalog.public", json!({}))?;
    let same =
        |k: &str, v: &Value| at(a, k).is_null() || !truthy(at(a, k)) || catalog::vkey(at(a, k)) == catalog::vkey(v);
    let (line, color, material) = (at(a, "line"), at(a, "color"), at(a, "material"));
    let mut out = vec![];
    for b in each(&all["brands"]).filter(|b| same("brand", &b["brand"])) {
        for x in each(&b["lines"]) {
            if !same("line", &x["line"]) || (truthy(material) && !store::same_kind(&x["material"], material)) {
                continue;
            }
            let has = |c: &&Value| !truthy(color) || catalog::vkey(&c["name"]).contains(&catalog::vkey(color));
            let colors: Vec<&Value> = each(&x["colors"]).filter(has).collect();
            if truthy(color) && colors.is_empty() {
                continue;
            }
            let shown = if truthy(line) || truthy(color) {
                json!(colors)
            } else {
                json!(colors.len())
            };
            out.push(json!({"brand": b["brand"], "line": x["line"], "material": x["material"], "finish": x["finish"], "print": x["print"],
                            "colors": shown}));
        }
    }
    Ok(json!({"types": out}))
}

fn advice(c: &Call, a: &Obj) -> Res {
    studio3d_chat::shop::advice(&c.desk.work()?, &a.clone().into())
}

fn done(c: &Call, a: &Obj) -> Res {
    let (job, file) = (at(a, "job"), at(a, "file"));
    if job.is_null() == file.is_null() {
        return no("give either job or file");
    }
    let path = if job.is_null() {
        c.file(&text(file))?
    } else {
        c.desk.job_dir(&text(job))?.join("print.gcode.3mf")
    };
    if !path.is_file() {
        return gone("that job has not been sliced");
    }
    let mut d = a.clone();
    let name = [at(a, "run"), job, file].into_iter().find(|v| truthy(v)).cloned();
    d.shift_remove("run");
    d.insert("file".into(), json!(path));
    d.insert("job".into(), name.unwrap_or_default());
    use_file(c.desk.ctx(), &d)
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let ctx = c.desk.ctx();
    let has = |k: &str| truthy(at(a, k));
    let run = |action: &str| run(ctx, action, a);
    let got = match name {
        "spools_list" => {
            let note = has("refresh").then(|| sync(ctx, None)).transpose();
            note.and_then(|note| {
                let mut all = run("list")?;
                if let Some(n) = note {
                    all["refresh"] = n;
                }
                Ok(all)
            })
        }
        "filament_advice" => advice(c, a),
        "filament_catalog" => sold(ctx, a),
        "filament_find_code" => run("find"),
        "spools_places" => run("place-names"),
        "spools_get" => run("get"),
        "spools_save" => run(if has("spool") {
            "update"
        } else if has("slot") {
            "adopt"
        } else {
            "add"
        }),
        "spools_place" => run(if has("slot") { "place" } else { "take-out" }),
        "spools_log" => {
            let mut d = a.clone();
            d.shift_remove("event");
            let action = match word(a, "event", "").as_str() {
                "weighed" => "weigh",
                "used" => "use",
                "archived" => "archive",
                "restored" => "restore",
                _ => "dried",
            };
            self::run(ctx, action, &d)
        }
        "spools_print_done" => done(c, a),
        "spools_answer" => run("print-used"),
        "spools_count" => run("count"),
        "spools_claim" => run("claim"),
        "spools_tag" => run("tag"),
        _ => return None,
    };
    Some(got.map(Into::into))
}
