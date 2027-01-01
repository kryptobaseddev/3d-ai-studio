//! The agents' keys, and what each may do. Twin of app/auth.py.
//!
//! People sign in at the web server. An agent outside the app has a key that opens /mcp only. Starting prints, spending Meshy credits
//! and preparing a report need the person's yes each time, unless they turned on that switch for that agent. Only a key's hash is stored.

use crate::{MAIN, hex, hold, now, some, token};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};
use studio3d_spools::{
    Ctx, Fail, Res, keep, no,
    py::{Obj, or_text, truthy},
};
use subtle::ConstantTimeEq;
use unicode_general_category::{GeneralCategory as G, get_general_category};

/// Off until a person turns them on.
const MAY: [&str; 3] = ["prints", "credits", "reports"];
/// Seconds between writes of what agents did: a busy one calls many times a minute.
const WRITE: f64 = 60.0;
/// Days of calls that are counted.
const COUNTED: i64 = 30;

static ONE: Mutex<()> = Mutex::new(());

/// What agents did since it was last written down.
#[derive(Default)]
struct News {
    of: HashMap<String, Obj>,
    wrote: HashMap<String, f64>,
}

pub struct Auth {
    path: PathBuf,
    news: Mutex<News>,
}

fn hash(s: &str) -> String {
    studio3d_chat::work::hex(&Sha256::digest(s))
}

fn list(d: &mut Value) -> &mut Vec<Value> {
    if !d["agents"].is_array() {
        d["agents"] = json!([]);
    }
    // there used to be one key for everyone
    let old = d.as_object_mut().and_then(|o| o.shift_remove("agent"));
    let all = d["agents"].as_array_mut().unwrap_or_else(|| unreachable!());
    if let Some(old) = old.filter(truthy) {
        all.push(json!({"id": hex(6), "name": "Agent", "hash": old["hash"], "made": old["made"]}));
    }
    all
}

fn home_of(a: &Value) -> &str {
    some(a, "home").unwrap_or(MAIN)
}

fn removed() -> Fail {
    Fail::Value("that agent was already removed".into())
}

fn one<'a>(all: &'a mut [Value], id: &str, home: Option<&str>) -> Res<&'a mut Value> {
    let is = |a: &&mut Value| a["id"] == id && home.is_none_or(|h| h == home_of(a));
    all.iter_mut().find(is).ok_or_else(removed)
}

/// A name none of this person's other agents has: a second "Claude Code" becomes "Claude Code 2".
fn own_name(all: &[Value], name: &str, home: &str, but: Option<&str>) -> String {
    let name = Some(plain(name)).filter(|n| !n.is_empty()).unwrap_or("Agent".into());
    let taken: HashSet<String> = all
        .iter()
        .filter(|a| home_of(a) == home && a["id"].as_str() != but)
        .map(|a| or_text(&a["name"]).to_lowercase())
        .collect();
    let short: String = name.chars().take(36).collect();
    std::iter::once(name)
        .chain((2..).map(|n| format!("{short} {n}")))
        .find(|n| !taken.contains(&n.to_lowercase()))
        .unwrap_or_default()
}

pub fn plain(name: &str) -> String {
    let shown = |c: &char| {
        let hidden = [
            G::Control,
            G::Format,
            G::Surrogate,
            G::PrivateUse,
            G::Unassigned,
            G::LineSeparator,
            G::ParagraphSeparator,
            G::SpaceSeparator,
        ];
        *c == ' ' || !hidden.contains(&get_general_category(*c))
    };
    let shown: String = name.chars().filter(shown).collect();
    shown.trim().chars().take(40).collect()
}

fn day(back: i64) -> String {
    let then = chrono::Local::now() - chrono::TimeDelta::days(back);
    then.format("%Y-%m-%d").to_string()
}

impl Auth {
    pub fn new(ctx: &Ctx) -> Self {
        Self {
            path: ctx.config.join("app-auth.json"),
            news: Mutex::default(),
        }
    }

    fn read(&self) -> Res {
        match fs::read(&self.path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| Fail::Broken(format!("the agents' keys: {e}"))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({"agents": []})),
            Err(e) => Err(e.into()),
        }
    }

    /// Changes the file. The lock beside it also keeps out another program of ours.
    fn edit<T>(&self, how: impl FnOnce(&mut Vec<Value>) -> Res<T>) -> Res<T> {
        let _one: MutexGuard<()> = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut beside = self.path.as_os_str().to_owned();
        beside.push(".lock");
        let gate = File::create(beside)?;
        gate.lock()?;
        let mut d = self.read()?;
        let out = how(list(&mut d))?;
        keep::write(&self.path, d.to_string(), keep::PRIVATE)?;
        Ok(out)
    }

    fn all(&self) -> Res<Vec<Value>> {
        let mut d = self.read()?;
        Ok(std::mem::take(list(&mut d)))
    }

    /// The key is returned once and never stored.
    pub fn new_agent(&self, name: &str, home: &str) -> Res {
        let (key, id) = (format!("agent_{}", token(32)), hex(6));
        self.edit(|all| {
            let name = own_name(all, name, home, None);
            all.push(json!({"id": id, "name": name, "home": home, "hash": hash(&key), "made": now()}));
            Ok(())
        })?;
        Ok(json!({"id": id, "key": key}))
    }

    /// An agent that signed in and was allowed by this person. It has no key; `client` is the web address it goes by. One that
    /// connects again keeps its switches.
    pub fn connected(&self, client: &Value, name: &str, home: &str) -> Res {
        self.edit(|all| {
            if let Some(a) = all.iter().find(|a| a["client"] == *client && home_of(a) == home) {
                return Ok(json!({"id": a["id"]}));
            }
            let (id, name) = (hex(6), own_name(all, name, home, None));
            all.push(json!({"id": id, "name": name, "home": home, "client": client, "hash": "", "made": now()}));
            Ok(json!({"id": id}))
        })
    }

    /// This person's agent that signed in, by its web address or its id.
    pub fn of(&self, home: &str, client: &Value, id: &str) -> Res<Option<Value>> {
        let hit = |a: &Value| {
            truthy(&a["client"]) && home_of(a) == home && (a["client"] == *client || !id.is_empty() && a["id"] == id)
        };
        Ok(self.all()?.into_iter().find(hit).map(|mut a| {
            a["home"] = home.into();
            a
        }))
    }

    pub fn rename(&self, id: &str, name: &str, home: &str) -> Res<()> {
        if plain(name).is_empty() {
            return no("give it a name");
        }
        self.edit(|all| {
            let name = own_name(all, name, home, Some(id));
            one(all, id, Some(home))?["name"] = name.into();
            Ok(())
        })
    }

    pub fn remove(&self, id: &str, home: &str) -> Res<()> {
        self.edit(|all| {
            one(all, id, Some(home))?;
            all.retain(|a| a["id"] != id);
            Ok(())
        })
    }

    /// Every key of a person who is gone.
    pub fn forget(&self, home: &str) -> Res<()> {
        self.edit(|all| {
            all.retain(|a| home_of(a) != home);
            Ok(())
        })
    }

    /// Called only when a signed-in person flips a switch in Settings. No tool and no private route may reach this.
    pub fn allow(&self, id: &str, what: &str, on: bool, home: &str) -> Res<()> {
        if !MAY.contains(&what) {
            return no(format!("choose one of {}", MAY.join(", ")));
        }
        self.edit(|all| {
            one(all, id, Some(home))?[what] = on.into();
            Ok(())
        })
    }

    /// One person's agents, for their own page. Never includes a key's hash.
    pub fn agents(&self, home: &str) -> Res<Vec<Value>> {
        let news = hold(&self.news);
        let mine = self.all()?.into_iter().filter(|a| home_of(a) == home);
        Ok(mine
            .map(|mut a| {
                let id = or_text(&a["id"]);
                with_news(&mut a, news.of.get(&id));
                let site = a["client"].as_str().and_then(|c| url::Url::parse(c).ok());
                let days = a["days"].as_object();
                let month: i64 = days.into_iter().flatten().filter_map(|(_, v)| v.as_i64()).sum();
                let mut out = json!({"id": a["id"], "name": a["name"], "site": site.as_ref().and_then(url::Url::host_str), "client": a["client"]});
                for k in ["made", "seen", "app", "version", "did", "used", "last"] {
                    out[k] = a[k].clone();
                }
                out["today"] = a["days"][day(0)].as_i64().unwrap_or(0).into();
                out["month"] = month.into();
                for k in MAY {
                    out[k] = (a[k] == true).into();
                }
                out
            })
            .collect())
    }

    /// Has a person switched this on for this agent? Looked up afresh, so switching it off works at once.
    pub fn may(&self, home: &str, id: &str, what: &str) -> bool {
        let on = |a: &Value| a["id"] == id && home_of(a) == home && a[what] == true;
        self.all().is_ok_and(|all| all.iter().any(on))
    }

    /// Whose key this is.
    pub fn agent(&self, header: &str) -> Res<Option<Value>> {
        let Some(key) = header.strip_prefix("Bearer ") else {
            return Ok(None);
        };
        let h = hash(key.trim());
        let same = |a: &Value| some(a, "hash").is_some_and(|k| bool::from(k.as_bytes().ct_eq(h.as_bytes())));
        Ok(self.all()?.into_iter().find(same).map(|mut a| {
            a["home"] = home_of(&a).to_string().into();
            a
        }))
    }

    fn write(&self, news: &mut News, id: &str) -> Res<()> {
        self.edit(|all| {
            if let Ok(a) = one(all, id, None) {
                with_news(a, news.of.get(id));
            }
            Ok(())
        })?;
        news.of.remove(id);
        news.wrote.insert(id.into(), now());
        Ok(())
    }

    /// Before the app ends.
    pub fn write_all(&self) {
        let mut news = hold(&self.news);
        for id in news.of.keys().cloned().collect::<Vec<_>>() {
            self.write(&mut news, &id).ok(); // only when it was last seen is lost
        }
    }

    /// An agent called. An agent's program also calls without using anything, just to see what there is.
    pub fn saw(&self, id: &str, what: &Saw) {
        let at = now();
        let mut news = hold(&self.news);
        let n = news.of.entry(id.into()).or_default();
        n.insert("seen".into(), at.into());
        for (k, v) in [("app", &what.app), ("version", &what.version)] {
            if let Some(v) = v {
                n.insert(k.into(), v.clone().into());
            }
        }
        if let Some(did) = &what.did {
            n.insert("did".into(), json!({"what": did, "at": at}));
        }
        if let Some(tool) = &what.tool {
            n.insert("used".into(), at.into());
            n.insert("last".into(), json!({"tool": tool, "ok": what.ok}));
            let calls = n.entry("calls").or_insert_with(|| json!({}));
            calls[day(0)] = (calls[day(0)].as_i64().unwrap_or(0) + 1).into();
        }
        let due = at - news.wrote.get(id).copied().unwrap_or(0.0) >= WRITE;
        if (what.did.is_some() || due)
            && let Err(e) = self.write(&mut news, id)
        {
            eprintln!("what an agent did was not written down: {}", e.words());
        }
    }
}

#[derive(Default)]
pub struct Saw {
    /// what its program calls itself
    pub app: Option<String>,
    pub version: Option<String>,
    pub tool: Option<String>,
    pub ok: bool,
    /// the last thing it did on the person's behalf
    pub did: Option<String>,
}

/// An agent's entry with what isn't written yet.
fn with_news(a: &mut Value, n: Option<&Obj>) {
    let oldest = day(COUNTED - 1);
    let mut days: Obj = a["days"].as_object().cloned().unwrap_or_default();
    days.retain(|k, _| *k >= oldest);
    for (k, v) in n.into_iter().flatten() {
        if k != "calls" {
            a[k] = v.clone();
            continue;
        }
        for (d, c) in v.as_object().into_iter().flatten() {
            let had = days.get(d).and_then(Value::as_i64).unwrap_or(0);
            days.insert(d.clone(), (had + c.as_i64().unwrap_or(0)).into());
        }
    }
    a["days"] = days.into();
}
