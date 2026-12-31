//! The MCP server: everything outside agents can do here. Twin of app/agents.py.
//!
//! What the tools are called, say and take is in app/tools.json, which scripts/print_tables.py writes; what they do is in `features`.
//! The app serves them at /mcp to agents with a key; `studio3d mcp` serves the same list to an agent on this computer. The 2026-07-28
//! protocol and the older ones with a handshake both work.

use crate::{
    App, Desk, Heads, Reply,
    auth::{Auth, Saw, plain},
    features, file_name, gone, hex, hold, json_file, kind_of, now, plain_file, some, token,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{BufRead, Write},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{
    Ctx, Fail, Res, journal, no,
    py::{Obj, or_text, repr, truthy},
};

const NEW: &str = "2026-07-28";
const OLD: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const META: &str = "io.modelcontextprotocol/";
/// The longest message.
pub const MOST: usize = 24 << 20;
/// Most agents give up on a call after 60 seconds, so long work is handed over before that. In milliseconds; only tests change it.
pub static HOLD: AtomicU64 = AtomicU64::new(45_000);
const LIFE: f64 = 3600.0;

pub struct Tool {
    pub name: String,
    about: String,
    inputs: Value,
    required: Vec<String>,
    /// "read" changes nothing, "change" can be undone or done again, "careful" can't
    kind: String,
    /// a right the agent's owner must have
    needs: String,
}

/// MCP content.
pub type Blocks = Vec<Value>;

/// What a tool gives back.
pub enum Out {
    Data(Value),
    Blocks(Blocks),
}

impl From<Value> for Out {
    fn from(v: Value) -> Self {
        Self::Data(v)
    }
}

pub fn words(v: &Value) -> Value {
    let text = v.as_str().map_or_else(|| v.to_string(), String::from);
    json!({"type": "text", "text": text})
}

pub fn picture(path: &Path) -> Res {
    let kind = kind_of(&file_name(path));
    let kind = if kind.starts_with("image/") { kind } else { "image/png" };
    Ok(json!({"type": "image", "data": STANDARD.encode(fs::read(path)?), "mimeType": kind}))
}

/// A message that breaks the protocol.
struct Rejected {
    code: i64,
    why: String,
    status: u16,
    data: Value,
}

fn reject<T>(code: i64, why: impl Into<String>, status: u16) -> Result<T, Rejected> {
    Err(Rejected {
        code,
        why: why.into(),
        status,
        data: Value::Null,
    })
}

fn refusal(id: &Value, e: &Rejected) -> Value {
    let mut out = json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.code, "message": e.why}});
    if !e.data.is_null() {
        out["error"]["data"] = e.data.clone();
    }
    out
}

// ---- one call, as its tool sees it

#[derive(Clone)]
pub struct Call {
    pub desk: Desk,
    /// the agent's name, for the person to recognize
    pub who: String,
    /// its entry in the file of keys, or null for an agent on this computer
    pub key: Value,
    /// the app's own address, for links
    pub base: String,
    /// an agent on this computer, over stdio
    pub local: bool,
    /// it asked for the whole list of tools at once
    every: bool,
}

impl Call {
    fn id(&self) -> &str {
        self.key["id"].as_str().unwrap_or_default()
    }

    /// Has a person let this agent do this without asking each time?
    pub fn may(&self, what: &str) -> bool {
        // whoever may have agents may let them prepare a report
        let right = if what == "reports" { "agents" } else { what };
        !self.id().is_empty() && self.desk.may(right) && self.desk.app.agents.auth.may(&self.desk.home, self.id(), what)
    }

    /// Leaves a note the person sees beside this agent in Settings.
    pub fn did(&self, what: impl Into<String>) {
        if !self.id().is_empty() {
            let did = Saw {
                did: Some(what.into()),
                ..Saw::default()
            };
            self.desk.app.agents.auth.saw(self.id(), &did);
        }
    }

    /// The path of a file the agent names: one in the app, or on this computer if that is where the agent runs.
    pub fn file(&self, name: &str) -> Res<PathBuf> {
        if self.local {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let full = match (name.strip_prefix("~/"), home) {
                (Some(rest), Some(home)) => home.join(rest),
                _ => std::path::absolute(if name.is_empty() { "." } else { name })?,
            };
            if full.is_file() {
                return Ok(full);
            }
        } else if name.contains('/') {
            return no("give the name of a file in the app, not a path. Send the file with file_send first");
        }
        self.desk.upload_path(name).or_else(|_| {
            gone(format!(
                "there is no file called {} in the app. Send it with file_send first",
                repr(&name.into())
            ))
        })
    }

    /// Where the agent can get a file from.
    pub fn link(&self, path: &Path, name: &str) -> String {
        if self.local {
            return path.display().to_string();
        }
        let t = self.desk.app.agents.offer(path, name);
        format!("{}/mcp/files/{t}", self.base)
    }

    /// Links to those of these files that are there.
    pub fn links(&self, all: &[(&str, PathBuf, String)]) -> Value {
        let there = all.iter().filter(|(_, p, _)| p.is_file());
        let one = |(k, p, n): &(&str, PathBuf, String)| ((*k).to_string(), Value::from(self.link(p, n)));
        Value::Object(there.map(one).collect())
    }

    /// An address the agent can send a file to, once.
    pub fn expect(&self, name: &str, take: impl Fn(&str, &[u8]) -> Res + Send + Sync + 'static) -> String {
        let t = self.desk.app.agents.ticket(Ticket {
            name: name.into(),
            what: What::Take(Arc::new(take)),
            until: now() + LIFE,
        });
        format!("{}/mcp/files/{t}", self.base)
    }

    /// A screen of the app, to send the person to.
    pub fn page(&self, path: &str) -> String {
        if self.base.is_empty() {
            format!("the app, at {path}")
        } else {
            format!("{}{path}", self.base)
        }
    }
}

// ---- addresses that each open one file, or take one, for a while

type Take = Arc<dyn Fn(&str, &[u8]) -> Res + Send + Sync>;

#[derive(Clone)]
enum What {
    Give(PathBuf),
    Take(Take),
}

#[derive(Clone)]
struct Ticket {
    name: String,
    what: What,
    until: f64,
}

/// Work that went on after its call was answered.
struct Work {
    done: Mutex<Option<Result<Blocks, String>>>,
    ring: Condvar,
    /// whose it is
    key: String,
    until: f64,
}

pub struct Agents {
    pub auth: Auth,
    tools: Vec<Arc<Tool>>,
    guide: String,
    daily: Vec<String>,
    /// how the app is called
    brand: String,
    version: String,
    tickets: Mutex<HashMap<String, Ticket>>,
    work: Mutex<HashMap<String, Arc<Work>>>,
}

pub fn brand(ctx: &Ctx) -> String {
    let d = json_file(&ctx.data.join("app/brand.json")).unwrap_or_default();
    or_text(&d["name"])
}

impl Agents {
    pub fn new(ctx: &Ctx) -> Res<Self> {
        let Some(d) = json_file(&ctx.data.join("app/tools.json")) else {
            return crate::runtime("the list of tools for agents is missing");
        };
        let strings = |v: &Value| crate::each(v).map(or_text).collect::<Vec<_>>();
        let tool = |t: &Value| {
            Arc::new(Tool {
                name: or_text(&t["name"]),
                about: or_text(&t["description"]),
                inputs: t["inputs"].clone(),
                required: strings(&t["required"]),
                kind: or_text(&t["kind"]),
                needs: or_text(&t["needs"]),
            })
        };
        let brand = brand(ctx);
        Ok(Self {
            auth: Auth::new(ctx),
            tools: crate::each(&d["tools"]).map(tool).collect(),
            guide: or_text(&d["guide"]).replace("{app}", &brand),
            daily: strings(&d["daily"]),
            version: or_text(&d["version"]),
            brand,
            tickets: Mutex::default(),
            work: Mutex::default(),
        })
    }

    fn tool(&self, name: &str) -> Option<&Arc<Tool>> {
        self.tools.iter().find(|t| t.name == name)
    }

    pub fn count(&self, every: bool) -> usize {
        self.listing(every).len()
    }

    fn listing(&self, every: bool) -> Vec<Value> {
        let show = |t: &Arc<Tool>| {
            let mut schema = json!({"type": "object", "properties": t.inputs, "additionalProperties": false});
            if !t.required.is_empty() {
                schema["required"] = json!(t.required);
            }
            json!({"name": t.name, "description": t.about, "inputSchema": schema,
                   "annotations": {"readOnlyHint": t.kind == "read", "destructiveHint": t.kind == "careful"}})
        };
        if every {
            return self.tools.iter().map(show).collect();
        }
        self.daily.iter().filter_map(|n| self.tool(n)).map(show).collect()
    }

    fn find(&self, words: &str) -> Value {
        static WORD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new("[a-z0-9_]+").ok());
        let words = words.to_lowercase();
        let asked: Vec<&str> = WORD
            .iter()
            .flat_map(|w| w.find_iter(&words))
            .map(|m| m.as_str())
            .filter(|w| w.len() > 1)
            .collect();
        let rest: Vec<_> = self
            .tools
            .iter()
            .filter(|t| t.name != "find_tools" && t.name != "use_tool")
            .collect();
        if asked.is_empty() {
            let first = |s: &str| {
                let end = [". ", ": ", "? "].iter().filter_map(|e| s.find(e)).min();
                s[..end.map_or(s.len(), |i| i + 1)].to_string()
            };
            let all: Obj = rest.iter().map(|t| (t.name.clone(), first(&t.about).into())).collect();
            return json!({"tools": all});
        }
        let mut best: Vec<_> = rest
            .iter()
            .filter(|t| asked.contains(&t.name.as_str()))
            .copied()
            .collect();
        if best.is_empty() {
            let score = |t: &Tool| {
                let keys: Vec<&str> = t
                    .inputs
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| k.as_str())
                    .collect();
                let (name, about) = (
                    t.name.to_lowercase(),
                    format!("{} {}", t.about, keys.join(" ")).to_lowercase(),
                );
                let one = |w: &&str| {
                    let w = w.trim_end_matches('s');
                    3 * usize::from(name.contains(w)) + usize::from(about.contains(w))
                };
                asked.iter().map(one).sum::<usize>()
            };
            let mut all: Vec<_> = rest.iter().map(|t| (score(t), *t)).filter(|(s, _)| *s > 0).collect();
            all.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
            best = all.into_iter().take(6).map(|(_, t)| t).collect();
        }
        if best.is_empty() {
            return json!({"tools": [], "next": "Nothing matches. Call this without words to see every tool."});
        }
        let show = |t: &Arc<Tool>| {
            let mut out = json!({"name": t.name, "description": t.about, "inputs": t.inputs, "required": t.required});
            if t.kind == "careful" {
                out["careful"] = "can't be undone".into();
            }
            out
        };
        json!({"tools": best.into_iter().map(show).collect::<Vec<_>>()})
    }

    // ---- files

    fn ticket(&self, t: Ticket) -> String {
        let (name, mut all) = (token(24), hold(&self.tickets));
        all.retain(|_, t| t.until > now());
        all.insert(name.clone(), t);
        name
    }

    fn offer(&self, path: &Path, name: &str) -> String {
        self.ticket(Ticket {
            name: name.into(),
            what: What::Give(path.into()),
            until: now() + LIFE,
        })
    }

    fn open(&self, ticket: &str, give: bool) -> Res<Ticket> {
        let t = hold(&self.tickets).get(ticket).cloned();
        t.filter(|t| t.until >= now() && matches!(t.what, What::Give(_)) == give)
            .ok_or_else(|| Fail::NoFile("this address has expired; ask the tool for a new one".into()))
    }

    /// Whether a file may be sent here.
    pub fn takes(&self, ticket: &str) -> bool {
        self.open(ticket, false).is_ok()
    }

    pub fn fetch(&self, ticket: &str) -> Res<Reply> {
        let t = self.open(ticket, true)?;
        let What::Give(path) = t.what else {
            return gone("this address has expired");
        };
        Ok(Reply::File(path, Heads::of(kind_of(&t.name)).save(plain_file(&t.name))))
    }

    pub fn receive(&self, ticket: &str, body: &[u8]) -> Res {
        let t = self.open(ticket, false)?;
        let What::Take(take) = t.what else {
            return gone("this address has expired");
        };
        let out = take(&t.name, body)?;
        hold(&self.tickets).remove(ticket); // used once; a refused file may be sent again
        Ok(out)
    }

    // ---- running a tool

    fn call(&self, name: &str, inputs: &Value, call: &Call) -> Result<Result<Blocks, String>, Rejected> {
        let (mut name, mut inputs) = (name, inputs.clone());
        let inner = inputs["name"].as_str().map(String::from);
        let only = |o: &Obj| o.keys().all(|k| k == "name" || k == "inputs");
        if name == "use_tool"
            && let Some(inner) = inner.as_deref().filter(|n| *n != "use_tool")
            && inputs.as_object().is_some_and(only)
        {
            name = inner;
            let given = inputs["inputs"].take();
            inputs = if truthy(&given) { given } else { json!({}) };
            if !inputs.is_object() {
                return Ok(Err("inputs must be an object".into()));
            }
            if self.tool(name).is_none() {
                return Ok(Err(format!(
                    "no tool called {name}; find_tools without words names them all"
                )));
            }
        }
        let Some(t) = self.tool(name).cloned() else {
            return reject(-32602, format!("no tool called {name}"), 400);
        };
        let fine = check(&t, &inputs).and_then(|()| {
            if t.needs.is_empty() {
                Ok(())
            } else {
                call.desk.need(&t.needs)
            }
        });
        if let Err(e) = fine {
            return Ok(Err(explain(&e)));
        }
        match name {
            "use_tool" => return Ok(Err("use_tool can't run itself".into())),
            "work_wait" => return Ok(self.wait(call, &or_text(&inputs["id"]))),
            "find_tools" => return Ok(Ok(vec![words(&self.find(&or_text(&inputs["words"])))])),
            _ => {}
        }
        let work = Arc::new(Work {
            done: Mutex::default(),
            ring: Condvar::new(),
            key: call.id().into(),
            until: now() + LIFE,
        });
        let (mine, call, name) = (work.clone(), call.clone(), name.to_string());
        thread::spawn(move || {
            let go = || {
                call.desk.enter()?;
                let none = Obj::new();
                features::tool(&call, &name, inputs.as_object().unwrap_or(&none))
                    .unwrap_or_else(|| no(format!("{name} is not in this version")))
            };
            let done = match catch_unwind(AssertUnwindSafe(go)) {
                Ok(Ok(Out::Blocks(b))) => Ok(b),
                Ok(Ok(Out::Data(v))) => Ok(vec![words(&v)]),
                Ok(Err(e)) => Err(explain(&e)),
                Err(_) => Err(explain(&Fail::Broken("the tool stopped".into()))),
            };
            *hold(&mine.done) = Some(done);
            mine.ring.notify_all();
        });
        if let Some(done) = work.result() {
            return Ok(done);
        }
        let id = hex(6);
        let mut all = hold(&self.work);
        all.retain(|_, w| w.until > now());
        all.insert(id.clone(), work);
        Ok(Ok(vec![still(&id)]))
    }

    /// Whether an agent's work is going on, which an update should wait for.
    pub fn unfinished(&self) -> bool {
        hold(&self.work).values().any(|w| hold(&w.done).is_none())
    }

    fn wait(&self, call: &Call, id: &str) -> Result<Blocks, String> {
        let w = hold(&self.work).get(id).cloned();
        let Some(w) = w.filter(|w| w.key == call.id()) else {
            return Err("there is no such work, or it finished over an hour ago".into());
        };
        w.result().unwrap_or_else(|| Ok(vec![still(id)]))
    }

    // ---- one message in, one out

    /// How the server introduces itself. The same name is in the sign-in's description (web/src/routes/[.]well-known.$.ts).
    fn me(&self, base: &str) -> Value {
        let title = format!("{} MCP", self.brand);
        let mut out = json!({"name": title.to_lowercase().replace(' ', "-"), "title": title, "version": self.version});
        if !base.is_empty() {
            out["websiteUrl"] = base.into();
            out["icons"] =
                json!([{"src": format!("{base}/icon-192.png"), "mimeType": "image/png", "sizes": ["192x192"]}]);
        }
        out
    }

    /// The reply to one JSON-RPC message, or None when there is none to send.
    fn answer(&self, msg: &Value, call: &Call) -> Result<Option<Value>, Rejected> {
        let method = msg["method"].as_str();
        let (true, "2.0", Some(method)) = (msg.is_object(), msg["jsonrpc"].as_str().unwrap_or(""), method) else {
            return reject(-32600, "send one JSON-RPC 2.0 message", 400);
        };
        let Some(id) = msg.get("id") else {
            return Ok(None);
        };
        let none = json!({});
        let params = Some(&msg["params"]).filter(|p| truthy(p)).unwrap_or(&none);
        if !params.is_object() {
            return reject(-32602, "params must be an object", 400);
        }
        let meta = &params["_meta"];
        let version = &meta[format!("{META}protocolVersion")];
        let modern = !version.is_null();
        if modern {
            if version != NEW {
                let mut all = vec![NEW];
                all.extend(OLD);
                return Err(Rejected {
                    code: -32022,
                    why: "that protocol version is not spoken here".into(),
                    status: 400,
                    data: json!({"supported": all, "requested": version}),
                });
            }
            if !meta[format!("{META}clientCapabilities")].is_object() {
                return reject(-32602, "clientCapabilities is missing from _meta", 400);
            }
        }
        let mut result = self.result(method, params, call, modern)?;
        if modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({format!("{META}serverInfo"): self.me(&call.base)});
            if method != "tools/call" {
                result["ttlMs"] = 60_000.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(Some(json!({"jsonrpc": "2.0", "id": id, "result": result})))
    }

    fn result(&self, method: &str, params: &Value, call: &Call, modern: bool) -> Result<Value, Rejected> {
        let about = |mut d: Value| {
            d["capabilities"] = json!({"tools": {}, "resources": {}});
            d["instructions"] = self.guide.clone().into();
            d
        };
        let ctx = call.desk.ctx();
        Ok(match method {
            "server/discover" => {
                let mut all = vec![NEW];
                all.extend(OLD);
                about(json!({"supportedVersions": all}))
            }
            "initialize" if !modern => {
                let asked = params["protocolVersion"].as_str().filter(|v| OLD.contains(v));
                about(json!({"protocolVersion": asked.unwrap_or(OLD[0]), "serverInfo": self.me(&call.base)}))
            }
            "ping" if !modern => json!({}),
            "tools/list" => json!({"tools": self.listing(call.every)}),
            "tools/call" => {
                let none = json!({});
                let inputs = Some(&params["arguments"]).filter(|a| truthy(a)).unwrap_or(&none);
                if !inputs.is_object() {
                    return reject(-32602, "arguments must be an object", 400);
                }
                match self.call(params["name"].as_str().unwrap_or("None"), inputs, call)? {
                    Ok(b) => json!({"content": b, "isError": false}),
                    // the agent reads this and can try again
                    Err(why) => json!({"content": [words(&why.into())], "isError": true}),
                }
            }
            "resources/list" => json!({"resources": features::knowledge::resources(ctx)}),
            "resources/templates/list" => json!({"resourceTemplates": []}),
            "resources/read" => match features::knowledge::read_resource(ctx, &or_text(&params["uri"])) {
                Ok(text) => {
                    json!({"contents": [{"uri": params["uri"], "mimeType": "text/markdown", "text": text}]})
                }
                Err(e) => return reject(-32602, e.words(), 200),
            },
            _ => return reject(-32601, format!("method not found: {method}"), 404),
        })
    }

    // ---- the two ways in

    /// One POST. The caller has checked the key and whose it is.
    pub fn http(&self, call: &Call, body: &[u8], heads: &HashMap<String, String>) -> (u16, Option<Value>) {
        let head = |k: &str| heads.get(k).map(String::as_str);
        let spoken = head("mcp-protocol-version").unwrap_or_default();
        let old = spoken.is_empty() || OLD.contains(&spoken);
        let mut id = Value::Null;
        let mut go = || {
            let Ok(msg) = serde_json::from_slice::<Value>(body) else {
                return reject(-32700, "that is not JSON", 400);
            };
            id = msg["id"].clone();
            if !old && !id.is_null() {
                let p = &msg["params"];
                let inside = p["_meta"][format!("{META}protocolVersion")].as_str();
                if inside.is_none() {
                    return reject(-32602, "protocolVersion is missing from _meta", 400);
                }
                let method = msg["method"].as_str();
                let named = match method {
                    Some("tools/call") => p["name"].as_str(),
                    Some("resources/read") => p["uri"].as_str(),
                    _ => None,
                };
                for (h, want) in [
                    ("MCP-Protocol-Version", inside),
                    ("Mcp-Method", method),
                    ("Mcp-Name", named),
                ] {
                    if want.is_some() && header(head(&h.to_lowercase())).as_deref() != want {
                        return reject(-32020, format!("the {h} header doesn't match the message"), 400);
                    }
                }
            }
            let reply = self.answer(&msg, call)?;
            let (app, version) = client(&msg);
            let ok = !reply.as_ref().is_some_and(|r| r["result"]["isError"] == true);
            let tool = self.used(&msg);
            let what = Saw {
                app,
                version,
                tool,
                ok,
                did: None,
            };
            self.auth.saw(call.id(), &what);
            Ok(reply)
        };
        match go() {
            Ok(None) => (202, None),
            Ok(reply) => (200, reply),
            Err(e) => {
                let status = if old && !id.is_null() { 200 } else { e.status };
                (status, Some(refusal(&id, &e)))
            }
        }
    }

    /// The tool this message asked for, if there is one by that name.
    fn used(&self, msg: &Value) -> Option<String> {
        if msg["method"] != "tools/call" {
            return None;
        }
        let p = &msg["params"];
        let name = if p["name"] == "use_tool" {
            p["arguments"]["name"].as_str()?
        } else {
            p["name"].as_str()?
        };
        self.tool(name).map(|t| t.name.clone())
    }
}

/// Messages one per line, answered as they finish. Nothing else may be written to the output.
pub fn stdio(app: &Arc<App>, every: bool) -> Res<()> {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let call = Call {
        desk: app.own_desk()?,
        who: "this computer".into(),
        key: Value::Null,
        base: String::new(),
        local: true,
        every,
    };
    let mut running = vec![];
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let (app, call, out) = (app.clone(), call.clone(), out.clone());
        running.retain(|t: &thread::JoinHandle<()>| !t.is_finished());
        running.push(thread::spawn(move || {
            let msg = serde_json::from_str::<Value>(&line);
            let id = msg.as_ref().map(|m| m["id"].clone()).unwrap_or_default();
            let go = || match &msg {
                Ok(msg) => app.agents.answer(msg, &call),
                Err(_) => reject(-32700, "that is not JSON", 400),
            };
            let reply = match catch_unwind(AssertUnwindSafe(go)) {
                Ok(Ok(None)) => return,
                Ok(Ok(Some(r))) => r,
                Ok(Err(e)) => refusal(&id, &e),
                Err(_) => {
                    journal::line("agents.failed", &json!({"error": "runtime"}));
                    let wrong = Rejected {
                        code: -32603,
                        why: "something went wrong".into(),
                        status: 500,
                        data: Value::Null,
                    };
                    refusal(&id, &wrong)
                }
            };
            let mut out = hold(&out);
            writeln!(out, "{reply}").and_then(|()| out.flush()).ok(); // whoever asked is gone
        }));
    }
    for t in running {
        t.join().ok();
    }
    Ok(())
}

/// A call from outside, with its owner's desk.
pub fn outside(desk: Desk, key: Value, base: &str, every: bool) -> Call {
    Call {
        desk,
        who: or_text(&key["name"]),
        key,
        base: base.into(),
        local: false,
        every,
    }
}

impl Work {
    fn result(&self) -> Option<Result<Blocks, String>> {
        let end = Instant::now() + Duration::from_millis(HOLD.load(Ordering::Relaxed));
        let mut done = hold(&self.done);
        while done.is_none() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            done = self
                .ring
                .wait_timeout(done, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        done.clone()
    }
}

fn still(id: &str) -> Value {
    words(&json!({"working": id, "next": "This is still going. Call work_wait with this id."}))
}

/// What the agent's program calls itself, and its version.
fn client(msg: &Value) -> (Option<String>, Option<String>) {
    let p = &msg["params"];
    let mut c = &p["clientInfo"];
    if !truthy(c) {
        c = &p["_meta"][format!("{META}clientInfo")];
    }
    let name = some(c, "title").or(some(c, "name")).unwrap_or_default();
    let name = plain(name.split(" (via ").next().unwrap_or_default());
    let full = |s: String| Some(s).filter(|s| !s.is_empty());
    (full(name), full(plain(c["version"].as_str().unwrap_or_default())))
}

/// Header values that aren't plain text arrive as =?base64?...?=.
fn header(v: Option<&str>) -> Option<String> {
    let v = v?;
    match v.strip_prefix("=?base64?").and_then(|v| v.strip_suffix("?=")) {
        Some(b) => String::from_utf8(STANDARD.decode(b).ok()?).ok(),
        None => Some(v.into()),
    }
}

fn explain(e: &Fail) -> String {
    match e {
        Fail::Missing(what) => format!("missing '{}'", what.trim_matches('\'')),
        Fail::Broken(why) => {
            eprintln!("an agent's tool failed: {why}");
            journal::line("agents.failed", &json!({"error": "broken"}));
            format!("Something went wrong ({})", tail(why, 500))
        }
        e => tail(e.words(), 3000).into(),
    }
}

fn tail(s: &str, most: usize) -> &str {
    let from = s.char_indices().rev().nth(most - 1).map_or(0, |(i, _)| i);
    &s[from..]
}

fn check(t: &Tool, inputs: &Value) -> Res<()> {
    let none = Obj::new();
    let (known, given) = (
        t.inputs.as_object().unwrap_or(&none),
        inputs.as_object().unwrap_or(&none),
    );
    let sorted = |keys: BTreeSet<&str>| keys.into_iter().collect::<Vec<_>>().join(", ");
    let extra: BTreeSet<&str> = given
        .keys()
        .map(String::as_str)
        .filter(|k| !known.contains_key(*k))
        .collect();
    if !extra.is_empty() {
        let takes = sorted(known.keys().map(String::as_str).collect());
        let takes = if takes.is_empty() { "none".into() } else { takes };
        return no(format!(
            "{} has no input called {}; it takes {takes}",
            t.name,
            sorted(extra)
        ));
    }
    let missing: Vec<&str> = t
        .required
        .iter()
        .map(String::as_str)
        .filter(|k| !given.contains_key(*k))
        .collect();
    if !missing.is_empty() {
        return no(format!("{} needs {}", t.name, missing.join(", ")));
    }
    studio3d_chat::fits::fits(inputs, &json!({"type": "object", "properties": t.inputs}))
}
