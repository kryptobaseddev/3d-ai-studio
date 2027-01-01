//! The person's own Blender, with its window: whether it is there, putting the add-on in, and whether it answers. It talks to the
//! add-on by itself; what runs inside Blender is ours too (maker/engines/window.py and add_on.py).

use crate::{
    engines::{self, Folder, clean, find},
    keys,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::{Mutex, PoisonError, TryLockError},
    time::{Duration, Instant},
};
use studio3d_ready::program;
use studio3d_spools::{Ctx, Fail, Res, no, py::text};

/// The add-on, by another maker (MCP for Blender, GPL): fetched from where they publish it, only when the person switches this on.
const ADD_ON: &str = "https://files.pythonhosted.org/packages/41/0c/69ff125cab4ae0f4af923ae2e71c36354e3d78bde85fb07f684460720e3a/mcp_for_blender-2.7.1-py3-none-any.whl";
const ADD_ON_SHA: &str = "b2e3746c5de95d8bc240799bc0952d3522188648b345617836c3457f97ef06fe";
const ADD_ON_IN: &str = "blender_mcp/bundled/addon.py";
/// As long as a picture with real light or a hard join may take.
const CALL: Duration = Duration::from_secs(180);
const MOST: usize = 64 << 20;

/// The add-on does one thing at a time, so whoever talks holds this.
static TURN: Mutex<()> = Mutex::new(());

fn said(ok: bool, text: impl Into<String>) -> Value {
    json!({"ok": ok, "text": text.into()})
}

fn host() -> String {
    env::var("BLENDER_HOST").unwrap_or_else(|_| "localhost".into())
}

/// Is it on the computer the app runs on?
pub fn here() -> bool {
    ["localhost", "127.0.0.1", "::1"].contains(&host().as_str())
}

/// Sends one command to the add-on, and waits for its answer: JSON there, JSON back.
fn send(mut s: TcpStream, kind: &str, given: &Value, within: Duration) -> Result<Value, String> {
    let lost = |e: std::io::Error| match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => {
            "no answer in time. It may be busy, or a question is open in its window".to_string()
        }
        _ => "the connection was lost".into(),
    };
    s.set_write_timeout(Some(within)).map_err(lost)?;
    let ask = json!({"type": kind, "params": given}).to_string();
    s.write_all(ask.as_bytes()).map_err(lost)?;
    let (end, mut all, mut some) = (Instant::now() + within, vec![], vec![0; 1 << 16]);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        s.set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .map_err(lost)?;
        let n = s.read(&mut some).map_err(lost)?;
        if n == 0 {
            return Err("the connection was closed".into());
        }
        all.extend_from_slice(&some[..n]);
        // nothing marks the end but the closing bracket
        if some[..n].trim_ascii_end().ends_with(b"}")
            && let Ok(mut r) = serde_json::from_slice::<Value>(&all)
        {
            return Ok(r.take());
        }
        if all.len() > MOST {
            return Err("its answer was too long".into());
        }
    }
}

fn connect() -> Option<TcpStream> {
    let port = env::var("BLENDER_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9876u16);
    let at = (host().as_str(), port).to_socket_addrs().ok()?;
    at.into_iter()
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).ok())
}

/// Runs one of our own functions in window.py there. Ok(Err) is what it said went wrong.
fn ask(ctx: &Ctx, what: &str, given: &Value, within: Duration) -> Res<Result<String, String>> {
    let of = |n: &str| fs::read_to_string(engines::ours(ctx).join(n));
    // a JSON text in quotes is a Python text in quotes too
    let given = Value::from(given.to_string());
    let code = format!(
        "{}\n{}\n{what}(**json.loads({given}))\n",
        of("allowed.py")?,
        of("window.py")?
    );
    let there = connect().ok_or_else(|| Fail::Runtime("it is closed".into()))?;
    let r = send(there, "execute_code", &json!({"code": code}), within).map_err(Fail::Runtime)?;
    if r["status"] == "success" {
        return Ok(Ok(r["result"]["result"].as_str().unwrap_or_default().into()));
    }
    let e = r["message"].as_str().unwrap_or("no reason given");
    Ok(Err(match serde_json::from_str::<Value>(e) {
        Ok(v) if v["message"].is_string() => why(&v),
        _ => e.into(),
    }))
}

/// The line of the person's script, not the lines of ours around it.
fn why(e: &Value) -> String {
    let (kind, said) = (text(&e["exception_type"]), text(&e["message"]));
    let line = text(&e["traceback"])
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("File \"<script>\", line ")?
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u32>()
                .ok()
        })
        .next_back();
    match line {
        Some(n) => format!("line {n}: {kind}: {said}"),
        None if said.starts_with("Not run: ") => said,
        None => format!("{kind}: {said}"),
    }
}

/// What an agent can do in it.
pub fn tools() -> Value {
    let words = |s: &str| json!({"type": "string", "description": s});
    let names = json!({"type": "array", "items": {"type": "string"}, "description": "objects by name, with what hangs on them. Left out: all"});
    let tool = |name: &str, about: &str, props: Value, required: &[&str]| {
        json!({"name": name, "description": about,
        "inputSchema": {"type": "object", "properties": props, "required": required, "additionalProperties": false}})
    };
    json!([
        tool(
            "execute_blender_code",
            "Run Python in the person's open Blender (bpy, bmesh, mathutils, numpy). What it prints comes back. Work in small steps and print what you need to know. \
             Scripts may model, render, import and export (bpy.ops.wm.stl_export(filepath=…)); other files, programs, the internet, handlers and add-ons are out of reach.",
            json!({"code": words("the script")}),
            &["code"]
        ),
        tool(
            "look",
            "A picture of the scene. Nothing in the person's window changes.",
            json!({"view": {"type": "string", "enum": ["now", "camera", "front", "back", "left", "right", "top", "bottom", "three_quarter"],
                            "description": "now: what the person sees, the default. camera: through the scene's camera. The others fit the objects in"},
                   "objects": names,
                   "shading": {"type": "string", "enum": ["solid", "wireframe", "material", "rendered"], "description": "default: as it is in their window"},
                   "longest": {"type": "integer", "minimum": 200, "maximum": 2000, "description": "longest side in pixels, 900 if left out"}}),
            &[]
        ),
        tool(
            "get_scene_info",
            "What is in the scene: names, kinds, places, sizes, parents, modifiers, materials and faces, and how long one unit is in millimeters. No picture.",
            json!({"find": words("only objects with this in their name"), "names": names,
                   "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "40 if left out"},
                   "health": {"type": "boolean", "description": "also open edges, loose points and volume, which is what matters for printing"}}),
            &[]
        ),
        tool(
            "get_addon_status",
            "Which Blender is open, and which file.",
            json!({}),
            &[]
        ),
    ])
}

/// Uses one of them, answered the way MCP does. `wait`: until whoever is talking is done.
pub fn call(ctx: &Ctx, tool: &str, given: &Value, wait: bool) -> Res {
    let _turn = match TURN.try_lock() {
        Ok(t) => t,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) if !wait => return Ok(json!({"busy": true})),
        Err(TryLockError::WouldBlock) => TURN.lock().unwrap_or_else(PoisonError::into_inner),
    };
    let none = json!({});
    let given = given.as_object().map_or(&none, |_| given);
    let all = tools();
    let known = all.as_array().into_iter().flatten().find(|t| t["name"] == tool);
    let Some(takes) = known.map(|t| &t["inputSchema"]) else {
        return no(format!("{tool} isn't available here"));
    };
    for k in given.as_object().into_iter().flatten().map(|(k, _)| k) {
        if takes["properties"][k].is_null() {
            return no(format!("{tool} has no {k}"));
        }
    }
    for k in takes["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if given[k].is_null() {
            return no(format!("{tool} needs {k}"));
        }
    }
    let (what, within) = match tool {
        "execute_blender_code" => ("run", CALL),
        "look" => ("look", CALL),
        "get_scene_info" => ("scene", CALL),
        _ => ("about", if wait { CALL } else { Duration::from_secs(10) }),
    };
    Ok(match ask(ctx, what, given, within)? {
        Err(e) => json!({"isError": true, "content": [{"type": "text", "text": e}]}),
        Ok(said) if tool == "look" => {
            let r: Value = serde_json::from_str(said.trim()).unwrap_or_default();
            json!({"content": [{"type": "image", "mimeType": "image/png", "data": r["png"]}]})
        }
        Ok(said) => {
            let said = if said.trim().is_empty() {
                "done, it printed nothing".into()
            } else {
                said
            };
            json!({"content": [{"type": "text", "text": said}]})
        }
    })
}

/// Blender's own program on this computer, if the person has it.
pub fn app() -> Option<PathBuf> {
    let own = env::var_os("HOME").map(|h| PathBuf::from(h).join("Applications"));
    let mac = [Some(PathBuf::from("/Applications")), own]
        .into_iter()
        .flatten()
        .flat_map(|d| {
            let named = |p: &PathBuf| {
                let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                n.starts_with("Blender") && n.ends_with(".app")
            };
            fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(named)
                .map(|p| p.join("Contents/MacOS/Blender"))
        });
    find("blender").or_else(|| mac.into_iter().find(|p| p.exists()))
}

fn is_open() -> bool {
    let mut c = clean("pgrep");
    c.args(["-xi", "blender"]);
    matches!(program::ask(&mut c, None, 15.0), Ok(Some(r)) if r.code == 0)
}

/// Puts the add-on into it: {ok, text}.
pub fn add_on(ctx: &Ctx) -> Value {
    let Some(app) = app() else {
        return said(false, "Blender isn't installed on the computer running this app");
    };
    if is_open() {
        return said(
            false,
            "Blender is open. Quit it, then switch this on again, so the add-on can go in",
        );
    }
    let put = || -> Res<Option<Value>> {
        let tmp = Folder::new()?;
        let (wheel, file) = (tmp.0.join("wheel"), tmp.0.join("blender_mcp.py"));
        engines::fetch(ADD_ON, ADD_ON_SHA, &wheel)?;
        let bad = |_| Fail::Runtime("the add-on can't be unpacked".into());
        let mut all = zip::ZipArchive::new(fs::File::open(&wheel)?).map_err(bad)?;
        let mut part = all.by_name(ADD_ON_IN).map_err(bad)?;
        std::io::copy(&mut part, &mut fs::File::create(&file)?)?;
        let mut c = clean(app);
        c.arg("--background")
            .arg("--python")
            .arg(engines::ours(ctx).join("add_on.py"))
            .arg("--")
            .arg(&file);
        let Some(r) = program::ask(&mut c, None, 180.0)? else {
            return Ok(Some(json!({"error": "Blender took too long to start. Try again"})));
        };
        Ok(String::from_utf8_lossy(&r.out)
            .lines()
            .find_map(|x| serde_json::from_str(x.split_once("RESULT ")?.1).ok()))
    };
    match put() {
        Ok(Some(r)) if r["enabled"] == true => said(true, "The add-on is in. Open Blender and it connects by itself"),
        Ok(Some(r)) if r["new"] == true => said(false, "Open Blender once, quit it, then switch this on again"),
        Ok(r) => {
            let e = r
                .as_ref()
                .and_then(|r| r["error"].as_str())
                .unwrap_or("Blender stopped before it was in");
            said(
                false,
                format!("The add-on couldn't be set up: {e}")
                    .chars()
                    .take(300)
                    .collect::<String>(),
            )
        }
        Err(_) => said(
            false,
            "The add-on couldn't be set up. Check the internet connection and try again",
        ),
    }
}

/// Is it open, with the add-on listening? Changes nothing in it.
pub fn test(ctx: &Ctx) -> Value {
    let (host, here) = (host(), here());
    if connect().is_none() {
        if here && app().is_none() {
            return said(false, "Blender isn't installed on the computer running this app");
        }
        return said(
            false,
            if here {
                "Blender is closed. Open it and it connects by itself".into()
            } else {
                format!(
                    "Blender isn't answering on {host}. Open it there and press Connect to MCP server in the add-on"
                )
            },
        );
    }
    let info = match call(ctx, "get_addon_status", &Value::Null, false) {
        Ok(r) if r["busy"] == true => return said(true, "Connected, working now"),
        Ok(r) => r["content"][0]["text"]
            .as_str()
            .and_then(|t| serde_json::from_str::<Value>(t).ok()),
        Err(_) => None,
    };
    match info {
        Some(info) => said(true, format!("Connected, Blender {}", text(&info["blender_version"]))),
        None => said(
            false,
            "Something is listening, but the Blender add-on didn't answer. Restart Blender",
        ),
    }
}

/// Work in it too, or not. Switching it on puts the add-on in by itself. The answer is the status, with `said`.
pub fn switch(ctx: &Ctx, mut on: bool) -> Res {
    let mut words = None;
    if on && here() {
        let mut said = test(ctx);
        if said["ok"] != true {
            said = add_on(ctx);
            on = said["ok"] == true;
        }
        words = Some(said);
    }
    keys::mark(ctx, "blender", on.into())?;
    let mut out = keys::status(ctx)?;
    if let Some(said) = words {
        out["said"] = said;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, process::Command, thread};

    /// A stand-in for the add-on: reads one command, and answers in these pieces.
    fn stand_in(pieces: Vec<Vec<u8>>) -> (TcpStream, thread::JoinHandle<Value>) {
        let there = TcpListener::bind("127.0.0.1:0").unwrap();
        let here = TcpStream::connect(there.local_addr().unwrap()).unwrap();
        let heard = thread::spawn(move || {
            let (mut s, _) = there.accept().unwrap();
            let (mut all, mut some) = (vec![], [0; 4096]);
            let got = loop {
                let n = s.read(&mut some).unwrap();
                all.extend_from_slice(&some[..n]);
                if let Ok(v) = serde_json::from_slice(&all) {
                    break v;
                }
            };
            for p in pieces {
                s.write_all(&p).unwrap();
                thread::sleep(Duration::from_millis(30));
            }
            got
        });
        (here, heard)
    }

    #[test]
    fn an_answer_in_pieces_is_put_together() {
        let whole = json!({"status": "success", "result": {"result": "a } and ü 😀"}})
            .to_string()
            .into_bytes();
        for cut in [13, 46, whole.len() - 8, whole.len() - 7] {
            let (s, heard) = stand_in(vec![whole[..cut].to_vec(), whole[cut..].to_vec()]);
            let long = "x".repeat(200_000);
            let r = send(s, "execute_code", &json!({"code": long}), Duration::from_secs(5)).unwrap();
            assert_eq!(r["result"]["result"], "a } and ü 😀");
            let heard = heard.join().unwrap();
            assert_eq!(
                (heard["type"].as_str(), heard["params"]["code"].as_str()),
                (Some("execute_code"), Some(long.as_str()))
            );
        }
    }

    #[test]
    fn silence_and_hanging_up_are_told_apart() {
        let (s, _heard) = stand_in(vec![b"{\"status\":".to_vec()]);
        let e = send(s, "x", &Value::Null, Duration::from_secs(5)).unwrap_err();
        assert!(e.contains("closed"), "{e}");
        let quiet = TcpListener::bind("127.0.0.1:0").unwrap();
        let s = TcpStream::connect(quiet.local_addr().unwrap()).unwrap();
        let e = send(s, "x", &Value::Null, Duration::from_millis(200)).unwrap_err();
        assert!(e.contains("in time"), "{e}");
    }

    #[test]
    fn a_fault_names_the_line_of_the_persons_script() {
        let e = json!({"exception_type": "KeyError", "message": "'x'",
            "traceback": "File \"<string>\", line 90, in run\n  File \"<script>\", line 7, in <module>\n  File \"<script>\", line 3, in f\nKeyError"});
        assert_eq!(why(&e), "line 3: KeyError: 'x'");
    }

    /// The reader of scripts is run by Blender's Python, so it is tried with whatever Python is here.
    #[test]
    fn scripts_that_reach_too_far_are_refused() {
        let ours = concat!(env!("CARGO_MANIFEST_DIR"), "/../../harness/studio3d/maker/engines");
        let cases: Value = serde_json::from_str(include_str!("../tests/scripts.json")).unwrap();
        let code = "import json,sys,runpy\nr=runpy.run_path(sys.argv[1])['refuse']\nc=json.loads(sys.argv[2])\nfor w in ('alone','window'):\n for s in c[w]['yes']: r(s, w=='window')\n for s in c[w]['no']:\n  try: r(s, w=='window')\n  except ValueError: continue\n  sys.exit('let through '+w+': '+s)";
        let ran = Command::new("python3")
            .args(["-I", "-c", code, &format!("{ours}/allowed.py"), &cases.to_string()])
            .output();
        let Ok(ran) = ran else {
            eprintln!("skipped: no Python here to try it with");
            return;
        };
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    }
}
