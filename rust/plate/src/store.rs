//! Keeping plates, their shapes and their paint, and what can be read from them.

use crate::{
    broken,
    paint::{self, Mesh, Thing},
    place::{self, Ends, Place, Turn, V},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use studio3d_designs::Me;
use studio3d_prints::json_file;
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, round},
};
use uuid::Uuid;

/// mm between objects when the app places them
pub const GAP: f64 = 5.0;
/// objects on one plate
pub const MOST: usize = 200;
pub const MOST_COLORS: usize = 16;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Color {
    pub color: String,
    pub material: String,
    pub filament: Option<String>,
    pub slot: Option<[i64; 2]>,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub shape: String,
    pub color: usize,
    #[serde(default)]
    pub paint: Option<String>,
    /// where supports go (1) and where they never do (2), as paint
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports: Option<String>,
    /// the same for the seam, the line where each layer starts
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam: Option<String>,
}

/// What can be painted on a part beside its colors.
pub const MARKS: [&str; 2] = ["supports", "seam"];

impl Part {
    pub fn marks(&self) -> [&Option<String>; 2] {
        [&self.supports, &self.seam]
    }

    pub fn mark(&mut self, k: usize) -> &mut Option<String> {
        [&mut self.supports, &mut self.seam][k.min(1)]
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Object {
    pub id: String,
    pub name: String,
    pub at: [f64; 2],
    pub turn: [f64; 4],
    pub size: [f64; 3],
    pub parts: Vec<Part>,
    /// the file it came back in from the screen that puts words on it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// print settings of its own, by Bambu's names
    #[serde(default, skip_serializing_if = "Obj::is_empty")]
    pub settings: Obj,
    /// layers that follow its shape: smooth, quick or both
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<String>,
}

impl Object {
    pub fn turned(&self) -> Turn {
        place::of(self.turn)
    }

    pub fn mirrored(&self) -> bool {
        self.size.iter().product::<f64>() < 0.0
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Printer {
    pub model: String,
    pub name: Option<String>,
    /// as the list of printers has it, so 330 stays 330
    pub bed: [serde_json::Number; 3],
}

impl Printer {
    pub fn room(&self) -> V {
        [0, 1, 2].map(|k| self.bed[k].as_f64().unwrap_or(0.0))
    }

    pub fn flat(&self) -> [f64; 2] {
        let [w, d, _] = self.room();
        [w, d]
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Plate {
    pub id: String,
    pub name: String,
    pub printer: Printer,
    pub colors: Vec<Color>,
    pub objects: Vec<Object>,
    #[serde(default)]
    pub job: Option<String>,
    /// what it was started with
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub rev: i64,
    #[serde(default)]
    pub changed: f64,
    /// the plates that belong together share this: the id of the first
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// its number among them
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<i64>,
}

/// One person's folder.
pub struct Desk<'a> {
    pub ctx: &'a Ctx,
    pub me: Me,
    pub out: PathBuf,
}

/// Only one change at a time.
pub fn hold() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn new_id() -> String {
    Uuid::new_v4().simple().to_string()[..8].into()
}

fn small(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn known(id: &str) -> bool {
    (1..=81).contains(&id.len()) && !id.starts_with('-') && small(&id.replace('-', ""))
}

/// The time a file was written, in seconds.
pub fn made(path: &Path) -> Option<f64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_secs_f64())
}

impl Desk<'_> {
    fn root(&self) -> PathBuf {
        self.out.join("_plates")
    }

    pub fn folder(&self, id: &str) -> Res<PathBuf> {
        if known(id) {
            Ok(self.root().join(id))
        } else {
            no("unknown plate")
        }
    }

    /// A shape (`mesh`) or paint (`paint`) file. Names come from browsers, so only plain ones pass.
    pub fn file_of(&self, key: &str, end: &str) -> Res<PathBuf> {
        if !(6..=40).contains(&key.len()) || !small(key) {
            return no("unknown shape");
        }
        Ok(self.root().join("_shapes").join(format!("{key}.{end}")))
    }

    pub fn load(&self, id: &str) -> Res<Plate> {
        let body = fs::read(self.folder(id)?.join("plate.json")).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Fail::NoFile("that plate is gone".into()),
            _ => broken(e),
        })?;
        serde_json::from_slice(&body).map_err(|e| Fail::Value(format!("that plate can't be read ({e})")))
    }

    pub fn save(&self, mut p: Plate) -> Res<Plate> {
        p.rev += 1;
        p.changed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(broken)?
            .as_secs_f64();
        let d = self.folder(&p.id)?;
        fs::create_dir_all(&d).map_err(broken)?;
        let body = serde_json::to_vec(&p).map_err(broken)?;
        keep::write(&d.join("plate.json"), body, keep::USUAL).map_err(broken)?;
        Ok(p)
    }

    /// Writes it under a name made from what is in it, unless it is there.
    fn keep(&self, sum: impl AsRef<[u8]>, end: &str, body: &[u8]) -> Res<String> {
        let sum = Sha256::digest(sum);
        let key: String = sum[..12].iter().map(|b| format!("{b:02x}")).collect();
        let path = self.file_of(&key, end)?;
        if !path.exists() {
            fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(broken)?;
            let new = path.with_extension(format!("{end}.{}", new_id()));
            fs::write(&new, body).map_err(broken)?;
            fs::rename(&new, &path).map_err(broken)?;
        }
        Ok(key)
    }

    pub fn keep_shape(&self, m: &Mesh) -> Res<String> {
        let b = m.bytes();
        self.keep(&b[8..], "mesh", &b)
    }

    pub fn keep_paint(&self, text: &str) -> Res<Option<String>> {
        if text.is_empty() {
            return Ok(None);
        }
        if !text
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F' | b'*' | b','))
        {
            return no("that isn't paint");
        }
        self.keep(text, "paint", text.as_bytes()).map(Some)
    }

    pub fn paint(&self, q: &Part) -> Res<String> {
        self.paint_in(&q.paint)
    }

    pub fn paint_in(&self, key: &Option<String>) -> Res<String> {
        match key.as_deref().filter(|k| !k.is_empty()) {
            Some(k) => fs::read_to_string(self.file_of(k, "paint")?).map_err(broken),
            None => Ok(String::new()),
        }
    }

    /// The last few shapes stay open.
    pub fn mesh(&self, q: &Part) -> Res<Arc<Mesh>> {
        static LAST: Mutex<Vec<(PathBuf, Arc<Mesh>)>> = Mutex::new(vec![]);
        let last = || LAST.lock().unwrap_or_else(|e| e.into_inner());
        let path = self.file_of(&q.shape, "mesh")?;
        {
            let mut all = last();
            if let Some(i) = all.iter().position(|(p, _)| *p == path) {
                let hit = all.remove(i);
                let m = hit.1.clone();
                all.push(hit);
                return Ok(m);
            }
        }
        let body = fs::read(&path).map_err(broken)?;
        let m = Mesh::from_bytes(&body).ok_or_else(|| broken("a shape is damaged"))?;
        let m = Arc::new(m);
        let mut all = last();
        all.push((path, m.clone()));
        if all.len() > 24 {
            all.remove(0);
        }
        Ok(m)
    }

    /// The plates that belong to this one, itself too: [id, number], in order.
    pub fn pages(&self, p: &Plate) -> Vec<(String, i64)> {
        let Some(project) = &p.project else {
            return vec![(p.id.clone(), 1)];
        };
        let names = fs::read_dir(self.root()).into_iter().flatten().flatten();
        let ids = names
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| !n.starts_with('_'));
        let of = |id: String| self.load(&id).ok().filter(|o| o.project.as_ref() == Some(project));
        let mut all: Vec<_> = ids.filter_map(of).map(|o| (o.id, o.page.unwrap_or(1))).collect();
        all.sort_by_key(|a| a.1);
        all
    }

    fn row(&self, id: &str) -> Res {
        let p = self.load(id)?;
        let mut row = json!({"id": id, "name": p.name, "printer": p.printer.model, "objects": p.objects.len(), "changed": p.changed,
                  "job": p.job});
        if let Some(project) = &p.project {
            (row["project"], row["number"]) = (project.clone().into(), p.page.into());
        }
        Ok(row)
    }

    pub fn every(&self) -> Vec<Value> {
        let names = fs::read_dir(self.root()).into_iter().flatten().flatten();
        let ids = names.filter_map(|e| e.file_name().into_string().ok());
        // one that can't be read is left out
        let mut all: Vec<Value> = ids.filter_map(|id| self.row(&id).ok()).collect();
        let when = |v: &Value| v["changed"].as_f64().unwrap_or(0.0);
        all.sort_by(|a, b| when(b).total_cmp(&when(a)));
        all
    }

    /// All corners, sized and turned, before it is set down.
    fn ends(&self, o: &Object) -> Res<Ends> {
        let turn = o.turned();
        let mut out = place::ends([]);
        for q in &o.parts {
            let m = self.mesh(q)?;
            for p in m.points() {
                let p = place::times(&turn, &[0, 1, 2].map(|k| p[k] * o.size[k]));
                out = place::over(out, (p, p));
            }
        }
        Ok(out)
    }

    /// Where its corners go: standing on the plate.
    pub fn matrix(&self, o: &Object) -> Res<Place> {
        let low = self.ends(o)?.0[2];
        let (t, to) = (o.turned(), [o.at[0], o.at[1], -low]);
        Ok([0, 1, 2].map(|r| [t[r][0] * o.size[0], t[r][1] * o.size[1], t[r][2] * o.size[2], to[r]]))
    }

    pub fn around(&self, o: &Object) -> Res<Ends> {
        let (lo, hi) = self.ends(o)?;
        let to = [o.at[0], o.at[1], -lo[2]];
        Ok(([0, 1, 2].map(|k| lo[k] + to[k]), [0, 1, 2].map(|k| hi[k] + to[k])))
    }

    /// For arranging: the ones in `free` are described around their own middle, so equal ones are drawn once.
    pub fn things(&self, all: &[Object], free: &HashSet<String>) -> Res<Vec<Thing>> {
        let one = |o: &Object| {
            let loose = free.contains(&o.id);
            let mut place = self.matrix(o)?;
            if loose {
                (place[0][3], place[1][3]) = (0.0, 0.0);
            }
            let parts = o.parts.iter().map(|q| Ok((q.shape.clone(), self.mesh(q)?)));
            Ok(Thing {
                parts: parts.collect::<Res<_>>()?,
                place,
                fixed: !loose,
            })
        };
        all.iter().map(one).collect()
    }

    pub fn clashes(&self, p: &Plate) -> Res<Vec<(usize, usize)>> {
        if p.objects.is_empty() {
            return Ok(vec![]);
        }
        Ok(paint::clashes(
            p.printer.flat(),
            &self.things(&p.objects, &HashSet::new())?,
        ))
    }

    pub fn problems(&self, p: &Plate) -> Res<Vec<String>> {
        let name = |i: usize| &p.objects[i].name;
        let one = |(a, b): (usize, usize)| {
            if a == b {
                format!("{} hangs over the edge of the plate.", name(a))
            } else {
                format!("{} and {} are in each other's way.", name(a), name(b))
            }
        };
        let mut said: Vec<String> = self.clashes(p)?.into_iter().map(one).collect();
        let high = p.printer.room()[2];
        for o in &p.objects {
            let top = self.around(o)?.1[2];
            if top > high {
                said.push(format!(
                    "{} is {top:.0} mm high, and the printer can do {high:.0}.",
                    o.name
                ));
            }
        }
        Ok(said)
    }

    /// The plate for an agent: sizes and problems worked out.
    pub fn read(&self, id: &str) -> Res {
        let p = self.load(id)?;
        let tidy = |v: &V| v.map(|x| round(x, 1) + 0.0);
        let mut objects = vec![];
        for o in &p.objects {
            let (lo, hi) = self.around(o)?;
            let parts = o.parts.iter().map(|q| {
                let mut p = json!({"name": q.name, "color": q.color, "painted": q.paint.as_ref().is_some_and(|k| !k.is_empty())});
                for (name, key) in MARKS.iter().zip(q.marks()) {
                    if key.is_some() {
                        p[name] = "painted".into();
                    }
                }
                p
            });
            let mut one = json!({"id": o.id, "name": o.name, "middle": o.at.map(|x| round(x, 1)),
                "size_mm": tidy(&[0, 1, 2].map(|k| hi[k] - lo[k])), "from_mm": tidy(&lo), "to_mm": tidy(&hi),
                "parts": parts.collect::<Vec<_>>()});
            if !o.settings.is_empty() {
                one["settings"] = o.settings.clone().into();
            }
            if let Some(how) = &o.layers {
                one["layers"] = how.clone().into();
            }
            objects.push(one);
        }
        let color = |(i, c): (usize, &Color)| json!({"number": i + 1, "color": c.color, "material": c.material, "filament": c.filament, "slot": c.slot, "label": c.label});
        Ok(
            json!({"id": id, "name": p.name, "printer": p.printer, "colors": p.colors.iter().enumerate().map(color).collect::<Vec<_>>(),
                  "objects": objects, "problems": self.problems(&p)?, "job": p.job, "rev": p.rev}),
        )
    }

    /// The plate for the page. A print that was deleted is no longer its print.
    pub fn shown(&self, id: &str) -> Res<Plate> {
        let mut p = self.load(id)?;
        p.job = p.job.filter(|j| !j.is_empty() && self.out.join(j).is_dir());
        Ok(p)
    }

    pub fn delete(&self, id: &str) -> Res<()> {
        let _one = hold();
        self.load(id)?;
        fs::remove_dir_all(self.folder(id)?).map_err(broken)
    }

    pub fn plan(&self, job: &str) -> Option<studio3d_spools::py::Obj> {
        json_file(&self.out.join(job).join("plan.json"))
    }
}
