//! The spool inventory: one SQLite file, safe to share between the page, the command line and the tools for agents.
//!
//! How much is left is `base - max(slicer total, printer total)`, counted since the last weighing. A Bambu-tagged spool can
//! be measured by both the slicer's estimate and the printer's own countdown; taking the larger avoids charging the same
//! print twice.

use crate::{
    Ctx, Fail, Res, ams,
    catalog::{self, FINISHES, code_key, distance, given, stem, vkey},
    no,
    py::{self, Obj, at, blank, float, or_text, round, short, text, truthy},
    tags,
};
use rusqlite::{Connection, params_from_iter, types};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

const LOW_G: f64 = 150.0;
/// typical Bambu spool; other brands differ, so people can change it
const EMPTY_SPOOL_G: f64 = 250.0;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS spools(
  id INTEGER PRIMARY KEY AUTOINCREMENT, key TEXT UNIQUE NOT NULL, material TEXT NOT NULL,
  color TEXT NOT NULL, brand TEXT, name TEXT, bambu_id TEXT, uuid TEXT UNIQUE,
  more_colors TEXT, clear INTEGER NOT NULL DEFAULT 0, net_g REAL NOT NULL, empty_g REAL, base_g REAL NOT NULL,
  used_jobs REAL NOT NULL DEFAULT 0, used_printer REAL NOT NULL DEFAULT 0, printer_low REAL,
  location TEXT, notes TEXT, dried_at REAL, weighed_at REAL, created REAL NOT NULL, archived INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS events(
  id INTEGER PRIMARY KEY AUTOINCREMENT, spool_id INTEGER NOT NULL REFERENCES spools(id), at REAL NOT NULL,
  kind TEXT NOT NULL, grams REAL, job TEXT, note TEXT);
CREATE UNIQUE INDEX IF NOT EXISTS one_charge_per_job ON events(spool_id, job) WHERE job IS NOT NULL;
CREATE TABLE IF NOT EXISTS slots(
  printer TEXT NOT NULL, slot TEXT NOT NULL, spool_id INTEGER UNIQUE NOT NULL REFERENCES spools(id),
  signature TEXT NOT NULL, sure INTEGER NOT NULL DEFAULT 1, PRIMARY KEY(printer, slot));
CREATE TABLE IF NOT EXISTS printers(name TEXT PRIMARY KEY, seen REAL NOT NULL, slots TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS prints(
  id INTEGER PRIMARY KEY AUTOINCREMENT, printer TEXT NOT NULL, title TEXT NOT NULL, state TEXT NOT NULL,
  usage TEXT, slots TEXT NOT NULL, pct REAL NOT NULL DEFAULT 0, at REAL NOT NULL);
CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS codes(code TEXT PRIMARY KEY, what TEXT NOT NULL, at REAL NOT NULL);
";

// ---- the file

/// One open transaction.
pub struct Db {
    c: Connection,
}

/// Do something in one transaction: all of it happens, or none.
pub fn with<T>(ctx: &Ctx, f: impl FnOnce(&Db) -> Res<T>) -> Res<T> {
    let db = Db {
        c: Connection::open(&ctx.db)?,
    };
    db.c.busy_timeout(Duration::from_secs(10))?;
    db.c.execute_batch("PRAGMA foreign_keys=ON;")?;
    db.c.execute_batch(SCHEMA)?;
    db.c.execute_batch("BEGIN IMMEDIATE")?;
    match upgrade(ctx, &db).and_then(|()| f(&db)) {
        Ok(v) => {
            db.c.execute_batch("COMMIT")?;
            Ok(v)
        }
        // closing without a commit rolls back
        Err(e) => Err(e),
    }
}

impl Db {
    pub fn rows(&self, sql: &str, values: &[Value]) -> Res<Vec<Obj>> {
        let mut q = self.c.prepare(sql)?;
        let names: Vec<String> = q.column_names().map(String::from).collect();
        let mut rows = q.query(params_from_iter(sql_values(values)?))?;
        let mut out = vec![];
        while let Some(r) = rows.next()? {
            let mut o = Obj::new();
            for (i, name) in names.iter().enumerate() {
                o.insert(
                    name.clone(),
                    match r.get_ref(i)? {
                        types::ValueRef::Integer(n) => json!(n),
                        types::ValueRef::Real(f) => json!(f),
                        types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                        types::ValueRef::Null | types::ValueRef::Blob(_) => Value::Null,
                    },
                );
            }
            out.push(o);
        }
        Ok(out)
    }

    pub fn row(&self, sql: &str, values: &[Value]) -> Res<Option<Obj>> {
        Ok(self.rows(sql, values)?.into_iter().next())
    }

    pub fn run(&self, sql: &str, values: &[Value]) -> Res<()> {
        self.c.execute(sql, params_from_iter(sql_values(values)?))?;
        Ok(())
    }

    /// The number of the row just added.
    pub fn new_id(&self) -> i64 {
        self.c.last_insert_rowid()
    }
}

fn sql_values(v: &[Value]) -> Res<Vec<types::Value>> {
    v.iter().map(sql_value).collect()
}

fn sql_value(v: &Value) -> Res<types::Value> {
    Ok(match v {
        Value::Null => types::Value::Null,
        Value::Bool(b) => types::Value::Integer((*b).into()),
        Value::Number(n) => n.as_i64().map_or_else(
            || types::Value::Real(n.as_f64().unwrap_or_default()),
            types::Value::Integer,
        ),
        Value::String(s) => types::Value::Text(s.clone()),
        _ => return no("a list is not a name"),
    })
}

/// Files made before the catalog: "see-through" and "mixed colors" were switches, and a tagged spool's line sat in its name.
fn upgrade(ctx: &Ctx, c: &Db) -> Res<()> {
    if c.rows("PRAGMA table_info(spools)", &[])?
        .iter()
        .any(|r| r["name"] == "line")
    {
        return Ok(());
    }
    for col in ["line TEXT", "finish TEXT NOT NULL DEFAULT 'standard'", "label TEXT"] {
        c.run(&format!("ALTER TABLE spools ADD COLUMN {col}"), &[])?;
    }
    c.run(
        "UPDATE spools SET finish=CASE WHEN more_colors IS NOT NULL THEN 'split' WHEN clear=1 THEN 'clear' ELSE 'standard' END",
        &[],
    )?;
    let old = c.rows("SELECT * FROM spools WHERE name IS NOT NULL", &[])?;
    if old.is_empty() {
        return Ok(());
    }
    let cat = catalog::open(ctx)?;
    for r in old {
        let Some(l) = cat.line(&r["brand"], &r["name"]) else {
            continue;
        };
        let hit = cat.nearest(&r["brand"], &json!(l.line), &r["color"]);
        let finish = hit.as_ref().map_or(&l.finish, |h| &h["finish"]);
        c.run(
            "UPDATE spools SET line=?, name=?, finish=CASE finish WHEN 'standard' THEN ? ELSE finish END WHERE id=?",
            &[
                json!(l.line),
                hit.as_ref().map_or(Value::Null, |h| h["name"].clone()),
                finish.clone(),
                r["id"].clone(),
            ],
        )?;
    }
    Ok(())
}

pub fn now() -> Value {
    let t = std::time::UNIX_EPOCH.elapsed().unwrap_or_default();
    json!(t.as_secs_f64())
}

pub fn parse(v: &Value) -> Value {
    v.as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

// ---- checking what people type

fn words(v: &Value, what: &str, limit: usize) -> Res<Option<String>> {
    let s = if v.is_null() {
        String::new()
    } else {
        text(v).trim().to_string()
    };
    if s.chars().count() > limit {
        return no(format!("{what} is too long"));
    }
    Ok(Some(s).filter(|s| !s.is_empty()))
}

fn need<T>(what: &str) -> Res<T> {
    no(format!("say what {what} it is"))
}

pub fn grams(v: &Value, what: &str, zero_ok: bool) -> Res<f64> {
    let Some(g) = float(v) else {
        return no(format!("{what} must be a number of grams"));
    };
    if !(0.0..=20000.0).contains(&g) || (g == 0.0 && !zero_ok) {
        return no(format!("{what} must be between {} and 20000 grams", u8::from(!zero_ok)));
    }
    Ok(g)
}

fn color(v: &Value) -> Res<String> {
    let s = or_text(v).trim().trim_start_matches('#').to_uppercase();
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return no("colour must look like #1A2B3C");
    }
    Ok(format!("#{s}"))
}

/// Extra colors of a two-tone or rainbow spool, as "#112233,#445566".
fn more_colors(v: &Value) -> Res<Value> {
    let v: Vec<Value> = match v {
        Value::String(s) => s.split(',').map(|x| json!(x)).collect(),
        Value::Array(a) => a.clone(),
        v if !truthy(v) => vec![],
        _ => return no("colour must look like #1A2B3C"),
    };
    let v = v
        .iter()
        .filter(|x| !text(x).trim().is_empty())
        .map(color)
        .collect::<Res<Vec<_>>>()?;
    if v.len() > 5 {
        return no("at most 6 colours on one spool");
    }
    Ok(if v.is_empty() { Value::Null } else { json!(v.join(",")) })
}

fn finish(v: &Value) -> Res<Value> {
    let s = if truthy(v) {
        text(v).trim().to_lowercase()
    } else {
        "standard".into()
    };
    if !FINISHES.contains(&s.as_str()) {
        return no(format!("finish must be one of {}", FINISHES.join(", ")));
    }
    Ok(json!(s))
}

fn span(v: &Value, what: &str, lo: f64, hi: f64) -> Res<Value> {
    if blank(v) || v.as_array().is_some_and(Vec::is_empty) {
        return Ok(Value::Null);
    }
    let n: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(float).collect());
    let Some([a, b]) = n.as_deref() else {
        return no(format!("{what} needs a low and a high number"));
    };
    let (a, b) = (a.min(*b), a.max(*b));
    if !(lo <= a && a <= b && b <= hi) {
        return no(format!("{what} should be between {} and {}", short(lo), short(hi)));
    }
    Ok(json!([tidy(a), tidy(b)]))
}

/// 230.0 is kept as 230.
fn tidy(x: f64) -> Value {
    if x.fract() == 0.0 { json!(x as i64) } else { json!(x) }
}

/// What the box or spool says about printing, which beats the catalog:
/// {nozzle: [{speed: [50, 100] or null, c: [230, 240]}], bed_c: [60, 70], dry: {temp_c, hours}}. Any part can be missing.
fn label(v: &Value) -> Res<Value> {
    const SHAPE: &str = "label must be like {nozzle: [{speed: [50, 100], c: [230, 240]}], bed_c: [60, 70], dry: {temp_c: 65, hours: 8}}";
    let v = match v {
        Value::String(s) if s.trim().is_empty() => Value::Null,
        Value::String(s) => serde_json::from_str(s).map_err(|_| Fail::Value(SHAPE.into()))?,
        v => v.clone(),
    };
    if !truthy(&v) {
        return Ok(Value::Null);
    }
    let Some(v) = v.as_object() else { return no(SHAPE) };
    let (nozzle, dry) = (at(v, "nozzle"), at(v, "dry"));
    if (truthy(nozzle) && !nozzle.is_array()) || (truthy(dry) && !dry.is_object()) {
        return no(SHAPE);
    }
    let mut out = Obj::new();
    let mut rows = vec![];
    let steps = nozzle
        .as_array()
        .into_iter()
        .flatten()
        .take(6)
        .filter_map(Value::as_object);
    for n in steps.filter(|n| truthy(at(n, "c"))) {
        rows.push(json!({"speed": span(at(n, "speed"), "print speed", 1.0, 2000.0)?,
                         "c": span(at(n, "c"), "nozzle temperature", 100.0, 450.0)?}));
    }
    if !rows.is_empty() {
        out.insert("nozzle".into(), json!(rows));
    }
    let bed = span(at(v, "bed_c"), "bed temperature", 0.0, 150.0)?;
    if !bed.is_null() {
        out.insert("bed_c".into(), bed);
    }
    if let Some(d) = dry.as_object().filter(|d| truthy(at(d, "temp_c"))) {
        let one = |k: &str, what: &str, lo, hi| span(&json!([at(d, k), at(d, k)]), what, lo, hi).map(|v| v[0].clone());
        let hours = if truthy(at(d, "hours")) {
            one("hours", "drying hours", 0.5, 72.0)?
        } else {
            Value::Null
        };
        out.insert(
            "dry".into(),
            json!({"temp_c": one("temp_c", "drying temperature", 30.0, 150.0)?, "hours": hours}),
        );
    }
    Ok(if out.is_empty() {
        Value::Null
    } else {
        json!(Value::from(out).to_string())
    })
}

const FIELDS: [&str; 13] = [
    "bambu_id",
    "brand",
    "color",
    "empty_g",
    "finish",
    "label",
    "line",
    "location",
    "material",
    "more_colors",
    "name",
    "net_g",
    "notes",
];

/// A field as it is kept.
fn field(k: &str, v: &Value) -> Res<Value> {
    let words = |what, limit| words(v, what, limit).map(|s| json!(s));
    match k {
        "material" => match words("material", 24)?.as_str() {
            Some(s) => Ok(json!(s.to_uppercase())),
            None => need("material"),
        },
        "color" => color(v).map(|s| json!(s)),
        "more_colors" => more_colors(v),
        "finish" => finish(v),
        "label" => label(v),
        "brand" | "name" | "location" => words(k, 80),
        "line" => words("type", 80),
        "notes" => words("notes", 500),
        "bambu_id" => words("filament id", 24),
        "net_g" => grams(v, "full weight", false).map(|g| json!(g)),
        "empty_g" if blank(v) => Ok(Value::Null),
        _ => grams(v, "empty spool weight", true).map(|g| json!(g)),
    }
}

/// PA6-CF and PA-CF, or TPU and TPU-AMS, are one material to us. PETG and PETG-CF are not.
fn same_kind(a: &Value, b: &Value) -> bool {
    let f = |m: &Value| {
        let m = or_text(m).to_uppercase();
        let first = m.split(['-', ' ']).next().unwrap_or("");
        let base = first
            .strip_suffix('+')
            .unwrap_or_else(|| first.trim_end_matches(|c: char| c.is_ascii_digit()));
        (base.to_string(), ["CF", "GF"].into_iter().find(|x| m.ends_with(x)))
    };
    truthy(a) && f(a) == f(b)
}

// ---- reading

fn n(r: &Obj, k: &str) -> f64 {
    at(r, k).as_f64().unwrap_or(0.0)
}

fn left(r: &Obj) -> f64 {
    round(n(r, "base_g") - n(r, "used_jobs").max(n(r, "used_printer")), 1).max(0.0)
}

fn colors_list(r: &Obj) -> Value {
    match at(r, "more_colors").as_str() {
        Some(s) if !s.is_empty() => json!(s.split(',').collect::<Vec<_>>()),
        _ => json!([]),
    }
}

fn spool(cat: &catalog::Catalog, r: &Obj, place: Option<Value>) -> Obj {
    let mut d = Obj::new();
    for k in [
        "id",
        "key",
        "material",
        "color",
        "finish",
        "brand",
        "line",
        "name",
        "bambu_id",
        "net_g",
        "location",
        "notes",
        "dried_at",
        "weighed_at",
    ] {
        d.insert(k.into(), at(r, k).clone());
    }
    let (left, guessed, label) = (left(r), at(r, "empty_g").is_null(), parse(at(r, "label")));
    let mut print = cat
        .advice(at(r, "brand"), at(r, "line"), at(r, "material"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    print.extend(label.as_object().cloned().unwrap_or_default());
    let more = json!({
        "empty_g": if guessed { json!(EMPTY_SPOOL_G as i64) } else { r["empty_g"].clone() }, "empty_guessed": guessed,
        "more_colors": colors_list(r), "label": label, "left_g": left, "low": left < LOW_G, "bambu_tag": truthy(at(r, "uuid")),
        "archived": truthy(at(r, "archived")), "in_printer": place, "print": print,
    });
    d.extend(more.as_object().cloned().unwrap_or_default());
    d
}

/// A spool by number, or by the key in its tag or label.
pub fn row(c: &Db, spool: &Value) -> Res<Obj> {
    let s = if spool.is_null() {
        String::new()
    } else {
        text(spool).trim().to_string()
    };
    let number = !s.is_empty() && s.len() < 12 && s.bytes().all(|b| b.is_ascii_digit());
    let r = if number {
        c.row(
            "SELECT * FROM spools WHERE id=?",
            &[json!(s.parse::<i64>().unwrap_or(0))],
        )?
    } else {
        c.row("SELECT * FROM spools WHERE key=?", &[json!(s)])?
    };
    r.map_or_else(
        || {
            no(format!(
                "there is no spool {}",
                if s.is_empty() { "(none given)" } else { &s }
            ))
        },
        Ok,
    )
}

fn place_of(slot: &Obj) -> Value {
    json!({"printer": slot["printer"], "slot": slot["slot"], "sure": slot["sure"]})
}

pub fn get(ctx: &Ctx, spool_ref: &Value) -> Res {
    let cat = catalog::open(ctx)?;
    with(ctx, |c| {
        let r = row(c, spool_ref)?;
        let id = [r["id"].clone()];
        let place = c.row("SELECT printer, slot, sure FROM slots WHERE spool_id=?", &id)?;
        let events = "SELECT at, kind, grams, job, note FROM events WHERE spool_id=? ORDER BY id DESC LIMIT 20";
        let mut s = spool(&cat, &r, place.as_ref().map(place_of));
        s.insert("history".into(), json!(c.rows(events, &id)?));
        Ok(s.into())
    })
}

pub fn overview(ctx: &Ctx, material: &Value, need_g: &Value, archived: bool) -> Res {
    let cat = catalog::open(ctx)?;
    let (every, printers) = with(ctx, |c| {
        let held = c.rows("SELECT * FROM slots", &[])?;
        let by_spool: HashMap<_, _> = held.iter().map(|h| (h["spool_id"].as_i64(), h)).collect();
        let every: Vec<Obj> = c
            .rows("SELECT * FROM spools ORDER BY material, id", &[])?
            .iter()
            .map(|r| spool(&cat, r, by_spool.get(&r["id"].as_i64()).map(|h| place_of(h))))
            .collect();
        let mut printers = vec![];
        for p in c.rows("SELECT * FROM printers ORDER BY name", &[])? {
            let mut view = parse(&p["slots"]);
            for s in view
                .as_array_mut()
                .into_iter()
                .flatten()
                .filter_map(Value::as_object_mut)
            {
                let h = held
                    .iter()
                    .find(|h| h["printer"] == p["name"] && h["slot"] == s["slot"]);
                let known = h.filter(|h| truthy(&h["sure"])).map(|h| h["spool_id"].clone());
                let maybe = if truthy(&s["present"]) && known.is_none() {
                    likely(&every, s, h)
                } else {
                    vec![]
                };
                s.insert("spool".into(), json!(known));
                s.insert("maybe".into(), json!(maybe));
            }
            printers.push(json!({"name": p["name"], "seen": p["seen"], "slots": view}));
        }
        Ok((every, printers))
    })?;
    let mut spools: Vec<Obj> = every.into_iter().filter(|s| s["archived"] == archived).collect();
    if truthy(material) {
        let m = text(material).trim().to_uppercase();
        spools.retain(|s| s["material"] == m);
    }
    if !need_g.is_null() {
        let need = grams(need_g, "amount needed", true)?;
        spools.retain(|s| n(s, "left_g") >= need);
    }
    let low: Vec<_> = spools
        .iter()
        .filter(|s| s["low"] == true)
        .map(|s| s["id"].clone())
        .collect();
    Ok(json!({"spools": spools, "printers": printers, "places": places(ctx)?, "low": low}))
}

/// Up to three spools that could be the one in a slot, the last known one first and then the nearest color.
fn likely(every: &[Obj], s: &Obj, h: Option<&Obj>) -> Vec<Value> {
    let mut free: Vec<(bool, f64, &Value)> = every
        .iter()
        .filter(|x| {
            x["archived"] == false
                && x["bambu_tag"] == false
                && same_kind(&x["material"], &s["material"])
                && !truthy(&x["in_printer"]["sure"])
        })
        .map(|x| {
            let far = s["color"]
                .as_str()
                .map_or(0.0, |c| distance(x["color"].as_str().unwrap_or(""), c));
            (h.is_none_or(|h| h["spool_id"] != x["id"]), far, &x["id"])
        })
        .collect();
    free.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    free.into_iter().take(3).map(|x| x.2.clone()).collect()
}

// ---- changing

fn log(c: &Db, id: &Value, kind: &str, grams: Option<f64>, job: Option<&str>, note: Option<&str>) -> Res<()> {
    c.run(
        "INSERT INTO events(spool_id, at, kind, grams, job, note) VALUES(?,?,?,?,?,?)",
        &[id.clone(), now(), json!(kind), json!(grams), json!(job), json!(note)],
    )
}

/// Fill the gaps in what was said from the code on the box, or from the catalog by brand, type and color name.
fn known(ctx: &Ctx, d: &Obj) -> Res<Obj> {
    let d: Obj = d
        .iter()
        .filter(|(_, v)| !blank(v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let cat = catalog::open(ctx)?;
    let mut hits: Vec<Obj> = vec![];
    if truthy(at(&d, "code")) {
        let look = find(ctx, &d["code"])?;
        if look["sure"] == true {
            // "probably" is for a person to confirm
            hits = look["found"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|h| h.as_object().cloned())
                .collect();
        }
    }
    let said = |h: &Obj| {
        ["brand", "line", "name"]
            .iter()
            .all(|k| !truthy(at(&d, k)) || vkey(&d[*k]) == vkey(at(h, k)))
    };
    let one = hits.len() == 1 || truthy(at(&d, "name"));
    let mut hit = hits
        .into_iter()
        .find(|h| one && said(h))
        .or_else(|| cat.named(at(&d, "brand"), at(&d, "line"), at(&d, "name")))
        .or_else(|| {
            let l = cat.line(at(&d, "brand"), at(&d, "line"))?;
            Some(Obj::from_iter([
                ("material".into(), l.material.clone()),
                ("finish".into(), l.finish.clone()),
            ]))
        })
        .unwrap_or_default();
    if d.contains_key("color") {
        // their color, so not the catalog's second one
        hit.shift_remove("more_colors");
    }
    hit.extend(d);
    Ok(hit)
}

struct Tag {
    uuid: Value,
    left: Value,
}

fn insert(ctx: &Ctx, c: &Db, d: &Obj, left_g: &Value, tag: Option<Tag>) -> Res<i64> {
    let mut f = Obj::new();
    for k in [
        "material",
        "color",
        "more_colors",
        "finish",
        "label",
        "brand",
        "line",
        "name",
        "location",
        "notes",
        "bambu_id",
    ] {
        let v = if k == "finish" && truthy(at(d, "more_colors")) && !truthy(at(d, "finish")) {
            json!("split")
        } else {
            at(d, k).clone()
        };
        f.insert(k.into(), field(k, &v)?);
    }
    let net = if given(d, "net_g") {
        field("net_g", &d["net_g"])?
    } else {
        json!(1000.0)
    };
    let mut empty = field("empty_g", at(d, "empty_g"))?;
    if let (true, Some(brand)) = (empty.is_null(), f["brand"].as_str()) {
        empty = usual_empty(ctx, c, brand, &f["line"])?;
    }
    f.insert("empty_g".into(), empty);
    f.insert(
        "base_g".into(),
        if left_g.is_null() {
            net.clone()
        } else {
            json!(grams(left_g, "amount left", true)?)
        },
    );
    f.insert("net_g".into(), net);
    let tag = tag.unwrap_or(Tag {
        uuid: Value::Null,
        left: Value::Null,
    });
    f.insert("uuid".into(), tag.uuid);
    f.insert("printer_low".into(), tag.left);
    f.insert("key".into(), json!(new_key()?));
    f.insert("created".into(), now());
    let names: Vec<&str> = f.keys().map(String::as_str).collect();
    let marks = vec!["?"; names.len()].join(",");
    let values: Vec<Value> = f.values().cloned().collect();
    c.run(
        &format!("INSERT INTO spools({}) VALUES({marks})", names.join(",")),
        &values,
    )?;
    let id = c.new_id();
    log(c, &json!(id), "added", f["base_g"].as_f64(), None, None)?;
    Ok(id)
}

/// What an empty spool weighed last time for this brand and type, then in the catalog, then for the brand.
fn usual_empty(ctx: &Ctx, c: &Db, brand: &str, line: &Value) -> Res<Value> {
    let seen = "SELECT empty_g FROM spools WHERE brand=? COLLATE NOCASE AND empty_g IS NOT NULL";
    let last = " ORDER BY id DESC LIMIT 1";
    if !line.is_null()
        && let Some(r) = c.row(&format!("{seen} AND line IS ?{last}"), &[json!(brand), line.clone()])?
    {
        return Ok(r["empty_g"].clone());
    }
    let cat = catalog::open(ctx)?;
    if let Some(l) = cat.line(&json!(brand), line).filter(|l| truthy(&l.empty_g)) {
        return Ok(l.empty_g.clone());
    }
    if let Some(r) = c.row(&format!("{seen}{last}"), &[json!(brand)])? {
        return Ok(r["empty_g"].clone());
    }
    Ok(if brand.to_lowercase().starts_with("bambu") {
        json!(EMPTY_SPOOL_G)
    } else {
        Value::Null
    })
}

/// What a tag or label carries: hard to guess, and never only digits, so it can't be taken for a spool number.
fn new_key() -> Res<String> {
    let mut b = [0u8; 5];
    getrandom::fill(&mut b).map_err(|e| Fail::Broken(e.to_string()))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect::<String>() + "k")
}

/// Add one spool, or `count` identical ones. Each gets its own number, so each can be tracked.
pub fn add(ctx: &Ctx, d: &Obj) -> Res {
    let count = if truthy(at(d, "count")) {
        py::int(&d["count"]).unwrap_or(0)
    } else {
        1
    };
    if !(1..=50).contains(&count) {
        return no("add between 1 and 50 spools at a time");
    }
    let d = known(ctx, d)?;
    let ids = with(ctx, |c| {
        let ids = (0..count)
            .map(|_| insert(ctx, c, &d, at(&d, "left_g"), None))
            .collect::<Res<Vec<_>>>()?;
        learn(ctx, c, at(&d, "code"), ids[0])?;
        Ok(ids)
    })?;
    let mut s = get(ctx, &json!(ids[0]))?;
    s["added"] = json!(ids);
    Ok(s)
}

// ---- places to keep spools

/// The person's own list first, then any place a spool already names.
pub fn places(ctx: &Ctx) -> Res<Vec<String>> {
    with(ctx, |c| {
        let r = c.row("SELECT v FROM meta WHERE k='places'", &[])?;
        let mut out: Vec<String> = r
            .map(|r| parse(&r["v"]))
            .and_then(|v| Some(v.as_array()?.iter().map(text).collect()))
            .unwrap_or_default();
        for u in c.rows(
            "SELECT DISTINCT location FROM spools WHERE location IS NOT NULL ORDER BY location",
            &[],
        )? {
            let u = text(&u["location"]);
            if !out.contains(&u) {
                out.push(u);
            }
        }
        Ok(out)
    })
}

/// Add a place (new), rename one (name and new) or remove one (name). Spools follow a rename, and lose a removed place.
pub fn set_place(ctx: &Ctx, name: &Value, new: &Value) -> Res {
    let (name, new) = (words(name, "place", 80)?, words(new, "place", 40)?);
    if name.is_none() && new.is_none() {
        return need("place");
    }
    let mut now = places(ctx)?;
    let spot = match &name {
        Some(name) => match now.iter().position(|p| p == name) {
            Some(i) => Some(i),
            None => return no(format!("there is no place called {}", py::repr(&json!(name)))),
        },
        None => None,
    };
    if let Some(new) = &new
        && now
            .iter()
            .any(|p| Some(p) != name.as_ref() && p.to_lowercase() == new.to_lowercase())
    {
        return no(format!("you already have a place called {}", py::repr(&json!(new))));
    }
    match (spot, &new) {
        (Some(i), Some(new)) => now[i] = new.clone(),
        (Some(i), None) => drop(now.remove(i)),
        (None, new) => now.extend(new.clone()),
    }
    if now.len() > 100 {
        return no("that is more than 100 places");
    }
    with(ctx, |c| {
        c.run(
            "INSERT OR REPLACE INTO meta VALUES('places',?)",
            &[json!(json!(now).to_string())],
        )?;
        if name.is_some() {
            c.run(
                "UPDATE spools SET location=? WHERE location=?",
                &[json!(new), json!(name)],
            )?;
        }
        Ok(())
    })?;
    Ok(json!({"places": now}))
}

// ---- codes on the box

/// Which filament a barcode, product number or tag number stands for. `found` is empty when nobody has said yet.
pub fn find(ctx: &Ctx, code: &Value) -> Res {
    let Some(code) = words(code, "code", 300)? else {
        return need("code");
    };
    if let Some(key) = tags::key_in(&code) {
        // one of our own labels
        let r = with(ctx, |c| c.row("SELECT id FROM spools WHERE key=?", &[json!(key)]))?;
        return Ok(json!({"code": code, "found": [], "spool": r.map(|r| r["id"].clone()), "sure": true}));
    }
    let cat = catalog::open(ctx)?;
    let start = stem(&code);
    let (mine, mut kin) = with(ctx, |c| {
        let r = c.row("SELECT what FROM codes WHERE code=?", &[json!(code_key(&code))])?;
        let mut kin = vec![];
        if let (Some(s), None) = (&start, &r) {
            for x in c.rows(
                "SELECT code, what FROM codes WHERE code LIKE ? ORDER BY at DESC",
                &[json!(format!("{s}%Z"))],
            )? {
                if stem(&text(&x["code"])).as_ref() == Some(s) {
                    kin.extend(parse(&x["what"]).as_object().cloned());
                }
            }
        }
        Ok((r.map(|r| parse(&r["what"])), kin))
    })?;
    let found = mine.map_or_else(
        || cat.by_code(ctx, &code).into_iter().map(Value::from).collect(),
        |m| vec![m],
    );
    if !found.is_empty() {
        return Ok(json!({"code": code, "found": found, "spool": null, "sure": true}));
    }
    kin.extend(start.iter().flat_map(|s| cat.by_stem(s)));
    // the same filament twice: the place of the first, the details of the last
    let mut out: Vec<([String; 3], Obj)> = vec![];
    for h in kin {
        let k = ["brand", "line", "name"].map(|k| vkey(at(&h, k)));
        match out.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 = h,
            None => out.push((k, h)),
        }
    }
    let found: Vec<Obj> = out.into_iter().map(|x| x.1).collect();
    Ok(json!({"code": code, "found": found, "spool": null, "sure": false}))
}

/// A web address is printed on every box of a brand, so it says nothing about one filament.
fn learnable(code: &str) -> bool {
    (4..=40).contains(&code_key(code).len()) && !code.contains("://")
}

fn learn(ctx: &Ctx, c: &Db, code: &Value, spool_id: i64) -> Res<()> {
    let code = or_text(code);
    if !learnable(&code) {
        return Ok(());
    }
    let k = json!(code_key(&code));
    let r = row(c, &json!(spool_id))?;
    let same = |h: &Obj| {
        ["brand", "line", "name", "material"]
            .iter()
            .all(|k| vkey(at(h, k)) == vkey(at(&r, k)))
    };
    if catalog::open(ctx)?.by_code(ctx, &code).iter().any(same) {
        return c.run("DELETE FROM codes WHERE code=?", &[k]);
    }
    let mut what = Obj::new();
    for f in [
        "brand", "line", "material", "name", "color", "finish", "net_g", "empty_g", "bambu_id",
    ] {
        what.insert(f.into(), r[f].clone());
    }
    what.insert("more_colors".into(), colors_list(&r));
    what.insert("label".into(), parse(&r["label"]));
    c.run(
        "INSERT OR REPLACE INTO codes VALUES(?,?,?)",
        &[k, json!(Value::from(what).to_string()), now()],
    )
}

pub fn update(ctx: &Ctx, spool_ref: &Value, d: &Obj) -> Res {
    let (mut set, mut values) = (vec![], vec![]);
    for (k, v) in d.iter().filter(|(k, _)| FIELDS.contains(&k.as_str())) {
        set.push(format!("{k}=?"));
        values.push(field(k, v)?);
    }
    if set.is_empty() {
        let names = FIELDS.map(|f| format!("'{f}'")).join(", ");
        return no(format!("nothing to change; you can change [{names}]"));
    }
    let id = with(ctx, |c| {
        let id = row(c, spool_ref)?["id"].clone();
        values.push(id.clone());
        c.run(&format!("UPDATE spools SET {} WHERE id=?", set.join(",")), &values)?;
        Ok(id)
    })?;
    get(ctx, &id)
}

/// Change one spool, then give it back as it is now.
fn change(ctx: &Ctx, spool_ref: &Value, f: impl FnOnce(&Db, &Obj) -> Res<()>) -> Res {
    let id = with(ctx, |c| {
        let r = row(c, spool_ref)?;
        f(c, &r)?;
        Ok(r["id"].clone())
    })?;
    get(ctx, &id)
}

pub fn archive(ctx: &Ctx, spool_ref: &Value, archived: bool) -> Res {
    change(ctx, spool_ref, |c, r| {
        c.run("DELETE FROM slots WHERE spool_id=?", &[r["id"].clone()])?;
        c.run(
            "UPDATE spools SET archived=? WHERE id=?",
            &[json!(archived), r["id"].clone()],
        )?;
        log(
            c,
            &r["id"],
            if archived { "archived" } else { "restored" },
            None,
            None,
            None,
        )
    })
}

/// Set what is left, from a kitchen scale (spool included) or as a known amount.
pub fn weigh(ctx: &Ctx, spool_ref: &Value, scale_g: &Value, left_g: &Value) -> Res {
    if scale_g.is_null() == left_g.is_null() {
        return no("give either the weight on the scale or the grams left");
    }
    change(ctx, spool_ref, |c, r| {
        let left = if scale_g.is_null() {
            grams(left_g, "amount left", true)?
        } else {
            let empty = r["empty_g"].as_f64().unwrap_or(EMPTY_SPOOL_G);
            let left = grams(scale_g, "scale weight", true)? - empty;
            if left < 0.0 {
                return no(format!(
                    "that is less than the empty spool ({} g); check the empty spool weight",
                    short(empty)
                ));
            }
            left
        };
        c.run(
            "UPDATE spools SET base_g=?, used_jobs=0, used_printer=0, weighed_at=? WHERE id=?",
            &[json!(left), now(), r["id"].clone()],
        )?;
        log(c, &r["id"], "weighed", Some(left), None, None)
    })
}

pub fn dried(ctx: &Ctx, spool_ref: &Value) -> Res {
    change(ctx, spool_ref, |c, r| {
        c.run("UPDATE spools SET dried_at=? WHERE id=?", &[now(), r["id"].clone()])?;
        log(c, &r["id"], "dried", None, None, None)
    })
}

/// False when this job was already counted.
pub fn charge(c: &Db, id: &Value, grams: f64, job: Option<&str>, note: Option<&str>) -> Res<bool> {
    if job.is_some()
        && c.row(
            "SELECT 1 FROM events WHERE spool_id=? AND job=?",
            &[id.clone(), json!(job)],
        )?
        .is_some()
    {
        return Ok(false);
    }
    log(c, id, "used", Some(grams), job, note)?;
    c.run(
        "UPDATE spools SET used_jobs=used_jobs+? WHERE id=?",
        &[json!(grams), id.clone()],
    )?;
    Ok(true)
}

pub fn use_(ctx: &Ctx, spool_ref: &Value, amount: &Value, job: &Value, note: &Value) -> Res {
    let g = grams(amount, "amount used", false)?;
    let mut counted = false;
    let mut s = change(ctx, spool_ref, |c, r| {
        let (job, note) = (words(job, "job", 200)?, words(note, "note", 200)?);
        counted = charge(c, &r["id"], g, job.as_deref(), note.as_deref())?;
        Ok(())
    })?;
    s["counted"] = json!(counted);
    Ok(s)
}

/// Charge a finished print. usage: [{"slot": "32:0", "grams": 12.3}]; done: share printed, 0-1.
///
/// Safe to call again for the same job. Slots with no confirmed spool are listed, not guessed.
pub fn use_slots(ctx: &Ctx, printer: &Value, job: &Value, usage: &Value, done: &Value) -> Res {
    let Some(job) = words(job, "job", 200)? else {
        return need("job");
    };
    let Some(done) = float(done).filter(|d| (0.0..=1.0).contains(d)) else {
        return no("done must be between 0 and 1");
    };
    let mut totals: Vec<(&Value, f64)> = vec![];
    for u in usage.as_array().into_iter().flatten() {
        let (slot, g) = (&u["slot"], grams(&u["grams"], "amount used", true)? * done);
        match totals.iter_mut().find(|t| t.0 == slot) {
            Some(t) => t.1 += g,
            None => totals.push((slot, g)),
        }
    }
    let (mut counted, mut unknown) = (vec![], vec![]);
    with(ctx, |c| {
        for (slot, g) in totals {
            let sure = "SELECT spool_id FROM slots WHERE printer=? AND slot=? AND sure=1";
            let Some(r) = c.row(sure, &[printer.clone(), slot.clone()])? else {
                unknown.push(json!({"slot": slot, "grams": round(g, 1)}));
                continue;
            };
            let job = format!("{}/{job}", text(printer));
            if g > 0.0 && charge(c, &r["spool_id"], round(g, 2), Some(&job), None)? {
                counted.push(json!({"spool": r["spool_id"], "grams": round(g, 1)}));
            }
        }
        Ok(())
    })?;
    Ok(json!({"counted": counted, "no_spool_known": unknown}))
}

// ---- slots

/// {slot: spool number} for the slots a person or a Bambu tag has confirmed.
pub fn in_slots(ctx: &Ctx, printer: &Value) -> Res {
    let r = with(ctx, |c| {
        c.rows(
            "SELECT slot, spool_id FROM slots WHERE printer=? AND sure=1",
            std::slice::from_ref(printer),
        )
    })?;
    Ok(Obj::from_iter(r.iter().map(|r| (text(&r["slot"]), r["spool_id"].clone()))).into())
}

fn slot(c: &Db, printer: &Value, slot: &Value) -> Res<Obj> {
    let name = py::repr(printer);
    let Some(p) = c.row("SELECT slots FROM printers WHERE name=?", std::slice::from_ref(printer))? else {
        return no(format!("no slots known for {name} yet; refresh that printer first"));
    };
    let view = parse(&p["slots"]);
    let hit = view
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["slot"] == *slot || s["label"] == *slot);
    let slot = py::repr(slot);
    hit.and_then(Value::as_object)
        .cloned()
        .map_or_else(|| no(format!("{} has no slot {slot}", text(printer))), Ok)
}

fn put(c: &Db, printer: &Value, s: &Obj, id: &Value) -> Res<()> {
    let (printer, slot) = (printer.clone(), s["slot"].clone());
    c.run(
        "DELETE FROM slots WHERE spool_id=? OR (printer=? AND slot=?)",
        &[id.clone(), printer.clone(), slot.clone()],
    )?;
    c.run(
        "INSERT INTO slots VALUES(?,?,?,?,1)",
        &[printer, slot, id.clone(), json!(ams::signature(s))],
    )
}

/// Say which spool is in a slot. This is a note for us; it changes nothing on the printer.
pub fn place(ctx: &Ctx, spool_ref: &Value, printer: &Value, slot_name: &Value) -> Res {
    with(ctx, |c| {
        let (r, s) = (row(c, spool_ref)?, slot(c, printer, slot_name)?);
        let label = text(&s["label"]);
        if truthy(&r["archived"]) {
            return no("that spool is archived; restore it first");
        }
        if truthy(&s["uuid"]) && s["uuid"] != r["uuid"] {
            return no(format!(
                "the printer read a Bambu tag in {label}, so it already knows which spool that is"
            ));
        }
        if truthy(&r["uuid"]) && truthy(&s["present"]) && s["uuid"] != r["uuid"] {
            return no(format!(
                "spool {} has a Bambu tag, and the printer does not see that tag in {label}",
                r["id"]
            ));
        }
        put(c, printer, &s, &r["id"])?;
        log(
            c,
            &r["id"],
            "placed",
            None,
            None,
            Some(&format!("{}, {label}", text(printer))),
        )?;
        let mut out = json!({"spool": r["id"], "printer": printer, "slot": s["slot"], "label": label});
        if truthy(&s["material"]) && !same_kind(&s["material"], &r["material"]) {
            out["warning"] = json!(format!(
                "the printer thinks {label} holds {}, but this spool is {}. \
                 Change the slot on the printer or in Bambu Studio, or it will print at the wrong temperature.",
                text(&s["material"]),
                text(&r["material"])
            ));
        } else if !truthy(&s["present"]) {
            out["warning"] = json!(format!(
                "the printer last saw {label} empty; refresh once the spool is in"
            ));
        }
        Ok(out)
    })
}

pub fn take_out(ctx: &Ctx, spool_ref: &Value, location: &Value) -> Res {
    change(ctx, spool_ref, |c, r| {
        c.run("DELETE FROM slots WHERE spool_id=?", &[r["id"].clone()])?;
        let to = words(location, "location", 80)?;
        if !location.is_null() {
            c.run("UPDATE spools SET location=? WHERE id=?", &[json!(to), r["id"].clone()])?;
        }
        log(c, &r["id"], "taken out", None, None, to.as_deref())
    })
}

/// Add the spool sitting in a slot, starting from what the printer already knows about it.
pub fn adopt(ctx: &Ctx, printer: &Value, slot_name: &Value, d: &Obj) -> Res {
    let d = known(ctx, d)?;
    let id = with(ctx, |c| {
        let s = slot(c, printer, slot_name)?;
        let label = text(&s["label"]);
        if !truthy(&s["present"]) {
            return no(format!("{label} is empty"));
        }
        let sure = "SELECT 1 FROM slots WHERE printer=? AND slot=? AND sure=1";
        if c.row(sure, &[printer.clone(), s["slot"].clone()])?.is_some() {
            return no(format!("{label} already has a spool"));
        }
        let mut seen = Obj::new();
        for k in ["material", "color", "more_colors", "bambu_id"] {
            if truthy(&s[k]) && !(k == "more_colors" && truthy(at(&d, "color"))) {
                seen.insert(k.into(), s[k].clone());
            }
        }
        if truthy(&s["name"]) && !truthy(at(&d, "line")) && !truthy(at(&d, "brand")) {
            seen.insert("line".into(), s["name"].clone());
        }
        seen.extend(d);
        let id = insert(ctx, c, &seen, at(&seen, "left_g"), None)?;
        put(c, printer, &s, &json!(id))?;
        learn(ctx, c, at(&seen, "code"), id)?;
        Ok(id)
    })?;
    get(ctx, &json!(id))
}

/// Take in a printer's report: recognise Bambu tags, count them down, notice swaps.
pub fn sync(ctx: &Ctx, printer: &Value, report: &Obj) -> Res {
    let view = ams::slots(report)?;
    let cat = catalog::open(ctx)?;
    let (mut new, mut check) = (vec![], vec![]);
    with(ctx, |c| {
        c.run(
            "INSERT OR REPLACE INTO printers VALUES(?,?,?)",
            &[printer.clone(), now(), json!(json!(view).to_string())],
        )?;
        let held = c.rows("SELECT * FROM slots WHERE printer=?", std::slice::from_ref(printer))?;
        for h in &held {
            if !view.iter().any(|s| s["present"] == true && s["slot"] == h["slot"]) {
                c.run(
                    "DELETE FROM slots WHERE printer=? AND slot=?",
                    &[printer.clone(), h["slot"].clone()],
                )?;
            }
        }
        for s in view.iter().filter(|s| s["present"] == true) {
            let h = held.iter().find(|h| h["slot"] == s["slot"]);
            if truthy(&s["uuid"]) {
                let id = match c.row("SELECT * FROM spools WHERE uuid=?", &[s["uuid"].clone()])? {
                    Some(r) => {
                        if truthy(&r["archived"]) {
                            c.run("UPDATE spools SET archived=0 WHERE id=?", &[r["id"].clone()])?;
                        }
                        countdown(c, &r, s["left_g"].as_f64())?;
                        r["id"].clone()
                    }
                    None => {
                        let id = json!(tagged(ctx, c, &cat, s)?);
                        new.push(id.clone());
                        id
                    }
                };
                put(c, printer, s, &id)?;
                continue;
            }
            match h.filter(|h| truthy(&h["sure"])) {
                Some(h) if h["signature"] == ams::signature(s) => continue,
                Some(_) => c.run(
                    "UPDATE slots SET sure=0 WHERE printer=? AND slot=?",
                    &[printer.clone(), s["slot"].clone()],
                )?,
                None => {}
            }
            check.push(s["label"].clone());
        }
        Ok(())
    })?;
    Ok(json!({"printer": printer, "new_spools": new, "which_spool_is_in": check}))
}

/// Add a Bambu spool from its own tag.
fn tagged(ctx: &Ctx, c: &Db, cat: &catalog::Catalog, s: &Obj) -> Res<i64> {
    let bambu = json!("Bambu Lab");
    // 0 on first sight usually means "not measured", so assume a full spool
    let left = if truthy(&s["left_g"]) {
        s["left_g"].clone()
    } else {
        Value::Null
    };
    let hit = cat.nearest(&bambu, &s["name"], &s["color"]);
    let finish = hit.as_ref().map(|h| h["finish"].clone());
    let finish = finish.or_else(|| cat.line(&bambu, &s["name"]).map(|l| l.finish.clone()));
    let or = |v: &Value, other: &str| if truthy(v) { v.clone() } else { json!(other) };
    let d = json!({
        "material": or(&s["material"], "UNKNOWN"), "color": or(&s["color"], "#808080"), "brand": bambu, "line": s["name"],
        "name": hit.as_ref().map(|h| &h["name"]), "finish": finish, "more_colors": s["more_colors"],
        "bambu_id": s["bambu_id"], "net_g": s["net_g"],
    });
    let tag = Tag {
        uuid: s["uuid"].clone(),
        left: left.clone(),
    };
    insert(ctx, c, d.as_object().unwrap_or(&Obj::new()), &left, Some(tag))
}

/// The printer's estimate wobbles, so only a new low counts as use.
fn countdown(c: &Db, r: &Obj, now_g: Option<f64>) -> Res<()> {
    let Some(now_g) = now_g else { return Ok(()) };
    let Some(low) = r["printer_low"].as_f64() else {
        if now_g > 0.0 {
            c.run(
                "UPDATE spools SET printer_low=? WHERE id=?",
                &[json!(now_g), r["id"].clone()],
            )?;
        }
        return Ok(());
    };
    // a sudden 0 is "not measured"
    if now_g >= low || (now_g == 0.0 && low > 0.1 * n(r, "net_g")) {
        return Ok(());
    }
    c.run(
        "UPDATE spools SET used_printer=used_printer+?, printer_low=? WHERE id=?",
        &[json!(low - now_g), json!(now_g), r["id"].clone()],
    )
}

// ---- small settings

pub fn meta(ctx: &Ctx, k: &Value, v: &Value) -> Res {
    with(ctx, |c| {
        if !v.is_null() {
            c.run("INSERT OR REPLACE INTO meta VALUES(?,?)", &[k.clone(), v.clone()])?;
        }
        Ok(c.row("SELECT v FROM meta WHERE k=?", std::slice::from_ref(k))?
            .map_or(Value::Null, |r| r["v"].clone()))
    })
}
