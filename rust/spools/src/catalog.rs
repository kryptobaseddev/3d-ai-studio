//! What SUNLU, ELEGOO and Bambu Lab sell: lines, named colors, spool weights, the codes on the box, and each maker's
//! printing advice. The data files are the ones in harness/studio3d, read again when they change.

use crate::{
    Ctx, Fail, Res,
    py::{Obj, at, blank, or_text, text, truthy},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::SystemTime,
};

pub const FINISHES: [&str; 11] = [
    "standard", "matte", "silk", "metallic", "sparkle", "marble", "wood", "glow", "clear", "split", "gradient",
];
const FILES: [&str; 4] = ["sunlu.json", "elegoo.json", "bambu-lab.json", "fixes.json"];

pub fn key(s: &str) -> String {
    let s = s.to_lowercase().replace("grey", "gray");
    s.chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '+')
        .collect()
}

pub fn vkey(v: &Value) -> String {
    key(&or_text(v))
}

/// How a code is compared: a 12-digit UPC is the same as the 13-digit EAN with a 0 in front.
pub fn code_key(s: &str) -> String {
    let s: String = s
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        .collect();
    if s.bytes().all(|b| b.is_ascii_digit()) {
        s.trim_start_matches('0').into()
    } else {
        s
    }
}

/// SUNLU spools carry a number like 02860311Z. It looks like four digits for the product and then the batch, so the
/// first four can suggest a filament. Nobody has confirmed that, so what it finds is always shown as "probably".
pub fn stem(code: &str) -> Option<String> {
    let k = code_key(code);
    let n = k.strip_suffix('Z')?;
    ((8..=10).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())).then(|| n[..4].into())
}

pub fn distance(a: &str, b: &str) -> f64 {
    let rgb = |s: &str| {
        [1, 3, 5].map(|i| {
            s.get(i..i + 2)
                .and_then(|x| u8::from_str_radix(x, 16).ok())
                .unwrap_or(0)
        })
    };
    let (a, b) = (rgb(a), rgb(b));
    (0..3)
        .map(|i| (f64::from(a[i]) - f64::from(b[i])).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// Things in the order they were first named, found by key.
struct Listed<T>(Vec<(String, T)>);

impl<T> Default for Listed<T> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<T> Listed<T> {
    fn get(&self, k: &str) -> Option<&T> {
        self.0.iter().find(|x| x.0 == k).map(|x| &x.1)
    }
    fn or_add(&mut self, k: String, new: impl FnOnce() -> T) -> &mut T {
        let i = self.0.iter().position(|x| x.0 == k).unwrap_or_else(|| {
            self.0.push((k, new()));
            self.0.len() - 1
        });
        &mut self.0[i].1
    }
    fn each(&self) -> impl Iterator<Item = &T> {
        self.0.iter().map(|x| &x.1)
    }
}

struct Brand {
    brand: String,
    lines: Listed<Line>,
}

pub struct Line {
    pub line: String,
    pub material: Value,
    pub finish: Value,
    pub empty_g: Value,
    colors: Listed<Obj>,
}

pub struct Catalog {
    brands: Listed<Brand>,
    codes: HashMap<String, Vec<Obj>>,
    advice: Vec<Advice>,
}

struct Advice {
    brand: String,
    material: String,
    line: String,
    row: Value,
}

type Stamps = Vec<(PathBuf, Option<SystemTime>)>;
static LAST: Mutex<Option<(Stamps, Arc<Catalog>)>> = Mutex::new(None);

/// The catalog as it is on disk now.
pub fn open(ctx: &Ctx) -> Res<Arc<Catalog>> {
    let mut files: Vec<PathBuf> = FILES.iter().map(|f| ctx.data.join("spools/catalog").join(f)).collect();
    files.push(ctx.config.join("filament-catalog.json"));
    files.push(ctx.data.join("data/filament_lines.json"));
    let stamps: Stamps = files
        .into_iter()
        .map(|p| {
            let at = fs::metadata(&p).and_then(|m| m.modified()).ok();
            (p, at)
        })
        .collect();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((s, c)) = &*last
        && *s == stamps
    {
        return Ok(c.clone());
    }
    let c = Arc::new(Catalog::load(&stamps)?);
    *last = Some((stamps, c.clone()));
    Ok(c)
}

fn list<'a>(o: &'a Obj, k: &str) -> impl Iterator<Item = &'a Obj> {
    at(o, k).as_array().into_iter().flatten().filter_map(Value::as_object)
}

fn read(p: &PathBuf) -> Res<Value> {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let raw =
        fs::read(p).map_err(|e| Fail::Value(format!("the filament catalog file {name} could not be read: {e}")))?;
    serde_json::from_slice(&raw)
        .map_err(|e| Fail::Value(format!("the filament catalog file {name} is not valid JSON: {e}")))
}

impl Catalog {
    fn load(files: &Stamps) -> Res<Self> {
        let mut brands: Listed<Brand> = Listed::default();
        let (advice, makers) = files.split_last().expect("the list above is never empty");
        for (path, _) in makers.iter().filter(|f| f.1.is_some()) {
            let d = read(path)?;
            for b in d
                .as_array()
                .map_or(std::slice::from_ref(&d), |a| a)
                .iter()
                .filter_map(Value::as_object)
            {
                let name = or_text(at(b, "brand"));
                let brand = brands.or_add(key(&name), || Brand {
                    brand: name,
                    lines: Listed::default(),
                });
                for x in list(b, "lines") {
                    brand.add(x);
                }
            }
        }
        let mut advice_rows = vec![];
        if advice.1.is_some() {
            for row in read(&advice.0)?.as_array().into_iter().flatten() {
                let Some(o) = row.as_object() else { continue };
                advice_rows.push(Advice {
                    brand: words(&or_text(at(o, "brand"))),
                    material: or_text(at(o, "material")),
                    line: words(&or_text(at(o, "line"))),
                    row: row.clone(),
                });
            }
        }
        let mut c = Self {
            brands,
            codes: HashMap::new(),
            advice: advice_rows,
        };
        c.codes = c.by_every_code();
        Ok(c)
    }

    fn by_every_code(&self) -> HashMap<String, Vec<Obj>> {
        let mut out: HashMap<String, Vec<Obj>> = HashMap::new();
        for (b, l, c) in self.colors() {
            for (code, grams) in at(c, "codes").as_object().into_iter().flatten() {
                out.entry(code_key(code))
                    .or_default()
                    .push(entry(b, l, c, grams.clone()));
            }
        }
        out
    }

    fn colors(&self) -> impl Iterator<Item = (&Brand, &Line, &Obj)> {
        self.brands.each().flat_map(|b| {
            b.lines
                .each()
                .flat_map(move |l| l.colors.each().map(move |c| (b, l, c)))
        })
    }

    pub fn line(&self, brand: &Value, name: &Value) -> Option<&Line> {
        self.brands.get(&vkey(brand))?.lines.get(&vkey(name))
    }

    /// A color by the maker's own names.
    pub fn named(&self, brand: &Value, line: &Value, color: &Value) -> Option<Obj> {
        let b = self.brands.get(&vkey(brand))?;
        let l = b.lines.get(&vkey(line))?;
        Some(entry(b, l, l.colors.get(&vkey(color))?, json!(1000)))
    }

    /// The named color a printer means by a hex value. Only a near-exact one: it must not be a guess.
    pub fn nearest(&self, brand: &Value, line: &Value, color: &Value) -> Option<Obj> {
        let color = color.as_str().filter(|c| !c.is_empty())?;
        let b = self.brands.get(&vkey(brand))?;
        let l = b.lines.get(&vkey(line))?;
        let far = |c: &Obj| distance(first_hex(c), color);
        let c = l.colors.each().min_by(|x, y| {
            far(x)
                .total_cmp(&far(y))
                .then(truthy(at(x, "old")).cmp(&truthy(at(y, "old"))))
        })?;
        (far(c) <= 12.0).then(|| entry(b, l, c, json!(1000)))
    }

    /// Filaments that carry this code. More than one when the maker reused it.
    pub fn by_code(&self, ctx: &Ctx, code: &str) -> Vec<Obj> {
        let k = code_key(code);
        if k.len() < 4 {
            return vec![];
        }
        match self.codes.get(&k) {
            Some(hits) => hits.clone(),
            None => self.studio(ctx, &k).into_iter().collect(),
        }
    }

    pub fn by_stem(&self, s: &str) -> Vec<Obj> {
        self.colors()
            .filter(|(_, _, c)| at(c, "stems").as_array().is_some_and(|a| a.iter().any(|x| x == s)))
            .map(|(b, l, c)| entry(b, l, c, json!(1000)))
            .collect()
    }

    /// Bambu's five-digit color codes, read from Bambu Studio where it is installed.
    fn studio(&self, ctx: &Ctx, k: &str) -> Option<Obj> {
        if k.len() != 5 || !k.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let raw = fs::read(ctx.bambu.as_ref()?.join("filament/filaments_color_codes.json")).ok()?;
        let d: Value = serde_json::from_slice(&raw).ok()?;
        let rows = d.as_object().map_or(&d, |o| at(o, "data")).as_array()?;
        let x = rows
            .iter()
            .filter_map(Value::as_object)
            .find(|x| at(x, "fila_color_code") == k && truthy(at(x, "fila_color")))?;
        let typ = or_text(at(x, "fila_type"));
        let colors: Vec<String> = at(x, "fila_color")
            .as_array()?
            .iter()
            .map(|c| {
                format!(
                    "#{}",
                    text(c)
                        .trim_start_matches('#')
                        .chars()
                        .take(6)
                        .collect::<String>()
                        .to_uppercase()
                )
            })
            .collect();
        let l = self.line(&json!("Bambu Lab"), &json!(typ));
        let v = json!({
            "brand": "Bambu Lab", "line": typ,
            "material": l.map_or_else(|| json!(typ.split_whitespace().next().unwrap_or("")), |l| l.material.clone()),
            "name": at(x, "fila_color_name").get("en"), "color": colors[0], "more_colors": colors[1..colors.len().min(6)],
            "finish": l.map_or_else(|| json!("standard"), |l| l.finish.clone()),
            "net_g": 1000, "empty_g": 250, "bambu_id": x.get("fila_id"),
        });
        v.as_object().cloned()
    }

    /// The maker's temperatures and drying for a line.
    pub fn advice(&self, brand: &Value, line: &Value, material: &Value) -> Option<&Value> {
        self.advice_for(&format!("{} {}", or_text(brand), or_text(line)), &or_text(material))
    }

    /// The same for a filament named in words, brand first. A brand alone means its plain PLA, PETG and so on.
    pub fn advice_for(&self, name: &str, material: &str) -> Option<&Value> {
        let want = words(name);
        let (brand, rest) = want.split_once(' ').unwrap_or((&want, ""));
        let set = |s: &str| {
            s.split(' ')
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect::<BTreeSet<_>>()
        };
        let (rest, plain) = (set(rest), words(material));
        let mine = || {
            self.advice
                .iter()
                .filter(|x| x.material == material.to_uppercase() && x.brand == brand)
        };
        mine()
            .find(|x| set(&x.line) == rest)
            .or_else(|| mine().find(|x| x.line == plain && rest.is_subset(&set(&plain))))
            .map(|x| &x.row)
    }

    /// The whole catalog for the form.
    pub fn public(&self) -> Value {
        let line = |b: &Brand, l: &Line| {
            let colors: Vec<Value> = l
                .colors
                .each()
                .map(|c| {
                    json!({"name": at(c, "name"), "hex": at(c, "hex"), "finish": c.get("finish").unwrap_or(&l.finish),
                           "old": truthy(at(c, "old"))})
                })
                .collect();
            json!({"line": l.line, "material": l.material, "finish": l.finish, "empty_g": l.empty_g,
                   "print": self.advice(&json!(b.brand), &json!(l.line), &l.material), "colors": colors})
        };
        let brands: Vec<Value> = self
            .brands
            .each()
            .map(|b| json!({"brand": b.brand, "lines": b.lines.each().map(|l| line(b, l)).collect::<Vec<_>>()}))
            .collect();
        json!({"finishes": FINISHES, "brands": brands})
    }
}

impl Brand {
    fn add(&mut self, x: &Obj) {
        let name = or_text(at(x, "line"));
        let l = self.lines.or_add(key(&name), || Line {
            line: String::new(),
            material: json!(name.split([' ', '+']).next().unwrap_or("").to_uppercase()),
            finish: json!("standard"),
            empty_g: Value::Null,
            colors: Listed::default(),
        });
        l.line = name;
        for (k, to) in [
            ("material", &mut l.material),
            ("finish", &mut l.finish),
            ("empty_g", &mut l.empty_g),
        ] {
            if let Some(v) = x.get(k) {
                *to = v.clone();
            }
        }
        for c in list(x, "colors") {
            let k = vkey(at(c, "name"));
            if truthy(at(c, "drop")) {
                l.colors.0.retain(|x| x.0 != k);
                continue;
            }
            let mine = l.colors.or_add(k, || {
                Obj::from_iter([("hex".into(), json!(["#808080"])), ("codes".into(), json!({}))])
            });
            let mut codes = at(mine, "codes").as_object().cloned().unwrap_or_default();
            codes.extend(at(c, "codes").as_object().cloned().unwrap_or_default());
            mine.extend(c.clone());
            mine.insert("codes".into(), codes.into());
        }
    }
}

fn first_hex(c: &Obj) -> &str {
    at(c, "hex").get(0).and_then(Value::as_str).unwrap_or("#808080")
}

fn entry(b: &Brand, l: &Line, c: &Obj, grams: Value) -> Obj {
    let more = at(c, "hex")
        .as_array()
        .map_or(&[][..], |h| h.get(1..).unwrap_or_default());
    let v = json!({"brand": b.brand, "line": l.line, "material": l.material, "name": at(c, "name"), "color": first_hex(c),
                   "more_colors": more, "finish": c.get("finish").unwrap_or(&l.finish), "net_g": grams, "empty_g": l.empty_g});
    v.as_object().cloned().unwrap_or_default()
}

/// A filament's name as plain words: letters, numbers and +, with "plus" read as + and "Bambu Lab" as Bambu.
pub fn words(s: &str) -> String {
    let s = s.to_lowercase().replace("bambu lab", "bambu");
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut plain = String::new();
    for run in s.split_inclusive(|c| !is_word(c)) {
        let w = run.trim_end_matches(|c| !is_word(c));
        plain.push_str(if w == "plus" { "+" } else { w });
        plain.push_str(&run[w.len()..]);
    }
    let c: Vec<char> = plain.chars().collect();
    let run = |from: usize, ok: fn(&char) -> bool| from + c[from..].iter().take_while(|x| ok(x)).count();
    let (mut out, mut i): (Vec<String>, usize) = (vec![], 0);
    while i < c.len() {
        let end = if c[i].is_ascii_lowercase() {
            run(i, char::is_ascii_lowercase)
        } else if c[i].is_ascii_digit() {
            let whole = run(i, char::is_ascii_digit);
            let part = if c.get(whole) == Some(&'.') {
                run(whole + 1, char::is_ascii_digit)
            } else {
                whole
            };
            if part > whole + 1 { part } else { whole }
        } else {
            i + usize::from(c[i] == '+')
        };
        if end > i {
            out.push(c[i..end].iter().collect());
        }
        i = end.max(i + 1);
    }
    out.join(" ")
}

/// A field that was given, else nothing: for filling gaps.
pub fn given(o: &Obj, k: &str) -> bool {
    !blank(at(o, k))
}
