//! The printers a person saved, and the one live connection to each.

use crate::{
    camera, controls, files,
    link::{Link, Printer},
    state, tickets,
    tls::Identity,
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, MutexGuard, atomic::AtomicU64},
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{
    Ctx, Fail, Res, keep,
    machines::machine,
    no,
    py::{self, Obj, at, text, truthy},
};

/// One for each settings folder. The app has one; tests make more.
static ALL: LazyLock<Mutex<HashMap<PathBuf, Arc<Printers>>>> = LazyLock::new(Mutex::default);

pub struct Printers {
    pub ctx: Ctx,
    /// held while bambu.json is read and written again
    file: Mutex<()>,
    /// held while a note for after a restart is changed; taken before `table`, never after
    pub noting: Mutex<()>,
    /// never held while waiting on a printer
    pub table: Mutex<Table>,
    pub turn: AtomicU64,
}

#[derive(Default)]
pub struct Table {
    links: HashMap<String, (Key, Arc<Link>)>,
    /// so one switched-off printer never holds up another
    opening: HashMap<String, Arc<Mutex<()>>>,
    /// when `now` last tried a printer that is out of reach
    tried: HashMap<String, Instant>,
    /// heat we will switch off, by printer and part
    pub cooling: HashMap<(String, String), u64>,
    /// the app is about to be replaced: nothing new may start
    pub held: bool,
    pub sending: u32,
    pub sent: Option<Instant>,
    /// prints a restart cut off while they were sent. Nothing is ever sent again by itself
    pub left: Obj,
}

type Key = [String; 3];

pub fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn refuse<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Printer(why.into()))
}

pub fn broke(e: impl std::fmt::Display) -> Fail {
    Fail::Broken(e.to_string())
}

impl Printers {
    pub fn of(ctx: &Ctx) -> Arc<Self> {
        let new = || {
            Arc::new(Self {
                ctx: ctx.clone(),
                file: Mutex::default(),
                noting: Mutex::default(),
                table: Mutex::default(),
                turn: AtomicU64::new(1),
            })
        };
        hold(&ALL).entry(ctx.config.clone()).or_insert_with(new).clone()
    }

    pub fn call(self: &Arc<Self>, name: &str, a: &Obj) -> Option<Res> {
        let get = |k: &str| at(a, k);
        let name_ = text(get("name"));
        let job = PathBuf::from(get("job_dir").as_str().unwrap_or(""));
        Some(match name {
            "save_printer" => self.save(a),
            "remove_printer" => self.remove(&name_),
            "list_printers" => self.list(),
            "saved_serials" => self.all().map(|p| p.values().map(|p| p["serial"].clone()).collect()),
            "allow" => self.change(|ps| match ps.get_mut(&name_) {
                Some(p) => {
                    p["allow_start"] = json!(get("on") == true);
                    Ok(json!({"allow_start": get("on") == true}))
                }
                None => no(unknown(&name_, ps)),
            }),
            "now" => self.now(),
            "close_all" => {
                let links = std::mem::take(&mut hold(&self.table).links);
                links.values().for_each(|(_, l)| l.close());
                Ok(Value::Null)
            }
            "summary" => self.summary(&name_),
            "read" => self.read(&name_, &text(get("what")), get("save_path").as_str()),
            "control" => self
                .link(&name_)
                .and_then(|l| controls::control(self, &name_, &l, &text(get("action")), get("value"))),
            "files" => self.link(&name_).and_then(|l| files::list(&l)),
            "delete_files" => self.link(&name_).and_then(|l| files::delete(&l, get("paths"))),
            "models" => self.link(&name_).map(|l| controls::models(self, &name_, &l)),
            "hands_on" => controls::hands_on(self, &name_, &text(get("action")), get("value")),
            "set_filament" => controls::set_filament(self, &name_, a),
            "hold" => {
                hold(&self.table).held = truthy(get("on"));
                Ok(Value::Null)
            }
            "unfinished" => Ok(tickets::unfinished(self)),
            "recover" => {
                tickets::recover(self);
                controls::recover(self);
                Ok(Value::Null)
            }
            "cut_off" => tickets::cut_off(self),
            "seen_cut_off" => tickets::seen_cut_off(self, &name_).map(|()| Value::Null),
            "match" => tickets::matches(get("s"), get("plan"), get("slots")).map(Value::from),
            "request_start" => tickets::request(self, &name_, &job, get("slot"), get("slots")),
            "waiting" => Ok(tickets::waiting(&job)),
            "refuse" => tickets::refuse_it(&job),
            "approve" => tickets::approve(&job, &text(get("ticket_id"))),
            "start" => tickets::start(self, &job),
            _ => return None,
        })
    }

    // ---- the file

    fn path(&self) -> PathBuf {
        self.ctx.config.join("bambu.json")
    }

    fn load(&self) -> Res<Obj> {
        match fs::read(self.path()) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| broke(format!("the printer file: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Obj::from_iter([("printers".into(), json!({}))])),
            Err(e) => Err(broke(format!("the printer file: {e}"))),
        }
    }

    /// Everything saved, access codes too: never for a screen or an agent.
    pub fn all(&self) -> Res<Obj> {
        Ok(self
            .load()?
            .get("printers")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default())
    }

    /// Changes the saved printers. Nothing is written when it fails.
    fn change(&self, how: impl FnOnce(&mut Obj) -> Res) -> Res {
        let _one = hold(&self.file);
        let mut cfg = self.load()?;
        let ps = cfg.entry("printers").or_insert_with(|| json!({}));
        let out = how(ps.as_object_mut().ok_or_else(|| broke("the printer file is damaged"))?)?;
        let text = serde_json::to_string_pretty(&cfg).map_err(broke)?;
        keep::write(&self.path(), &text, keep::PRIVATE).map_err(|e| broke(format!("the printer file: {e}")))?;
        Ok(out)
    }

    pub fn get(&self, name: &str) -> Res<Value> {
        let ps = self.all()?;
        ps.get(name).cloned().ok_or_else(|| Fail::Value(unknown(name, &ps)))
    }

    pub fn model(&self, name: &str) -> Res<String> {
        Ok(text(&self.get(name)?["model"]))
    }

    fn save(&self, a: &Obj) -> Res {
        let [name, model, host, serial, code] =
            ["name", "model", "host", "serial", "access_code"].map(|k| text(at(a, k)).trim().to_string());
        if [&name, &model, &host, &serial, &code].iter().any(|v| v.is_empty()) {
            return no("fill in every printer field");
        }
        if machine(&model).is_none_or(|m| !m.slices) {
            return no("that printer isn't one this app gets prints ready for yet");
        }
        let one = json!({"model": model.to_lowercase(), "host": host, "serial": serial, "access_code": code,
                         "allow_start": truthy(at(a, "allow_start"))});
        self.change(|ps| {
            ps.insert(name, one);
            Ok(json!({"saved": at(a, "name")}))
        })
    }

    fn remove(&self, name: &str) -> Res {
        self.change(|ps| match ps.shift_remove(name) {
            Some(_) => Ok(Value::Null),
            None => no(unknown(name, ps)),
        })?;
        let old = hold(&self.table).links.remove(name);
        if let Some((_, l)) = old {
            l.close();
        }
        Ok(json!({"removed": name}))
    }

    /// Never includes the access code.
    fn list(&self) -> Res {
        let ps = self.all()?;
        Ok(ps
            .iter()
            .map(|(n, p)| {
                // not every printer we know can be told to start yet, whatever was saved
                let m = machine(&text(&p["model"]));
                let starts = m.is_some_and(|m| m.place.is_some());
                json!({"name": n, "model": p["model"], "called": m.map(|m| m.name), "starts": starts, "allow_start": starts && truthy(&p["allow_start"])})
            })
            .collect())
    }

    // ---- talking to the printer

    /// The live connection, opened once and shared while this program runs.
    pub fn link(self: &Arc<Self>, name: &str) -> Res<Arc<Link>> {
        let p = self.get(name)?;
        let key: Key = ["host", "serial", "access_code"].map(|k| text(&p[k]));
        let mine = hold(&self.table).opening.entry(name.into()).or_default().clone();
        let _mine = hold(&mine);
        let old = {
            let mut t = hold(&self.table);
            if let Some((_, l)) = t.links.get(name).filter(|(k, l)| *k == key && l.online()) {
                return Ok(l.clone());
            }
            t.links.remove(name)
        };
        if let Some((_, l)) = old {
            l.close();
        }
        let pins = p["pins"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.into())));
        let ports = p["ports"].as_object().into_iter().flatten();
        let ports = ports.filter_map(|(k, v)| Some((k.parse().ok()?, u16::try_from(v.as_u64()?).ok()?)));
        let (me, who, serial) = (Arc::downgrade(self), name.to_string(), key[1].clone());
        let save = move |pins: &std::collections::BTreeMap<String, String>| {
            let Some(me) = me.upgrade() else { return };
            let done = me.change(|ps| {
                if let Some(p) = ps.get_mut(&who).filter(|p| p["serial"] == serial.as_str()) {
                    p["pins"] = json!(pins);
                }
                Ok(Value::Null)
            });
            if let Err(e) = done {
                eprintln!("the printer's certificate was not kept: {e:?}");
            }
        };
        let printer = Printer {
            host: key[0].clone(),
            serial: key[1].clone(),
            code: key[2].clone(),
            ident: Identity::new(&key[1], pins.collect(), Some(Box::new(save))),
            ports: ports.collect(),
        };
        let new = Arc::new(Link::open(printer, Duration::from_secs(12)).map_err(Fail::Printer)?);
        hold(&self.table).links.insert(name.into(), (key, new.clone()));
        Ok(new)
    }

    /// The connection when there is one. Never waits.
    pub fn up(&self, name: &str) -> Option<Arc<Link>> {
        let t = hold(&self.table);
        t.links.get(name).map(|(_, l)| l.clone()).filter(|l| l.online())
    }

    /// Every saved printer at a glance. Never waits: one that isn't connected is tried in the background.
    pub fn now(self: &Arc<Self>) -> Res {
        let mut out = vec![];
        for name in self.all()?.keys() {
            let up = {
                let mut t = hold(&self.table);
                let up = t.links.get(name).map(|(_, l)| l.clone()).filter(|l| l.online());
                if up.is_none() && t.tried.get(name).is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
                    t.tried.insert(name.clone(), Instant::now());
                    let (me, name) = (self.clone(), name.clone());
                    thread::spawn(move || me.link(&name).map(drop)); // the printer's own page says why it failed
                }
                up
            };
            let s = up.as_ref().map(|l| l.summary()).unwrap_or_default();
            let word = |k: &str| if s[k].is_null() { json!("") } else { s[k].clone() };
            out.push(json!({"name": name, "online": up.is_some(), "busy": truthy(&s["busy"]), "state": word("state"), "state_text": word("state_text"),
                            "job": s["job"], "progress_percent": s["progress_percent"], "minutes_left": s["minutes_left"],
                            "problems": state::list(&s["problems"]).len()}));
        }
        Ok(out.into())
    }

    /// The tidy report, with the brand and line of each filament we know (`filament`).
    pub fn summary(self: &Arc<Self>, name: &str) -> Res {
        let mut s = self.link(name)?.summary();
        let model = self.model(name)?;
        if let Some(why) = tickets::no_room(&s, &model) {
            s["storage_help"] = why.into();
        }
        let ask = json!({"name": name, "model": model, "slots": s["filaments"]});
        match studio3d_settings::call(&self.ctx, "brands.on_printer", ask.as_object().unwrap_or(&Map::new())) {
            Ok(known) => s["filaments"] = known,
            Err(e) => {
                // a broken spool list must not hide the printer
                studio3d_spools::journal::note("filament.unread", name, &e);
                eprintln!("spools: {e:?}");
            }
        }
        Ok(s)
    }

    /// `text` is for people, the rest for screens and agents.
    fn read(self: &Arc<Self>, name: &str, what: &str, save_path: Option<&str>) -> Res {
        match what {
            "status" => {
                let mut out =
                    Map::from_iter([("name".into(), json!(name)), ("model".into(), json!(self.model(name)?))]);
                if let Value::Object(s) = self.summary(name)? {
                    out.extend(s);
                }
                Ok(out.into())
            }
            "filaments" => {
                let s = self.summary(name)?;
                Ok(
                    json!({"filaments": s["filaments"], "units": s["filament_units"], "text": state::describe_filaments(&s)}),
                )
            }
            "camera" => {
                let link = self.link(name)?;
                let img = camera::open(&link, &self.model(name)?)
                    .and_then(|mut c| c.picture())
                    .map_err(Fail::Printer)?;
                let path = Path::new(
                    save_path
                        .filter(|s| !s.is_empty())
                        .unwrap_or("output/easy/camera/camera.jpg"),
                );
                let path = std::path::absolute(path).map_err(broke)?;
                fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(broke)?;
                fs::write(&path, img).map_err(broke)?;
                Ok(json!({"path": path, "text": format!("Picture saved to {}", path.display())}))
            }
            _ => no("can read: camera, filaments, status"),
        }
    }
}

fn unknown(name: &str, ps: &Obj) -> String {
    let mut names: Vec<Value> = ps.keys().map(|n| json!(n)).collect();
    names.sort_by_key(text);
    let saved = if names.is_empty() {
        "none yet".into()
    } else {
        text(&names.into())
    };
    format!("no printer called {}; saved printers: {saved}", py::repr(&json!(name)))
}
