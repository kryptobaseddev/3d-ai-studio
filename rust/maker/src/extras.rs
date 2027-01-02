//! The person's own Blender and Meshy's own tools: the connection to Meshy's MCP, what may be used, and what costs something.

use crate::{blender, keys, mcp::Client};
use serde_json::{Value, json};
use std::{
    env,
    sync::{Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{Ctx, Fail, Res, no};

/// Opening one costs seconds, so it stays open between calls, and is closed after this long without one.
const QUIET: Duration = Duration::from_secs(300);
const OPENING: Duration = Duration::from_secs(90);
const CALL: Duration = Duration::from_secs(180);

struct Open {
    client: Client,
    /// a changed key or address needs a new one
    made_for: [Option<String>; 2],
    used: Instant,
}

/// Meshy. Whoever talks holds the lock.
static LINK: Mutex<Option<Open>> = Mutex::new(None);

fn hold() -> MutexGuard<'static, Option<Open>> {
    LINK.lock().unwrap_or_else(|e| e.into_inner())
}

/// For when the app stops. A call that is still going is left alone: what we started ends with us.
pub fn close() {
    for _ in 0..50 {
        if let Ok(mut l) = LINK.try_lock() {
            l.take();
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn watch() {
    thread::spawn(move || {
        loop {
            let Some(left) = hold().as_ref().map(|o| QUIET.saturating_sub(o.used.elapsed())) else {
                return;
            };
            if left.is_zero() {
                hold().take_if(|o| o.used.elapsed() >= QUIET);
                return;
            }
            thread::sleep(left);
        }
    });
}

fn open(ctx: &Ctx) -> Result<Open, String> {
    let key = keys::get(ctx, "meshy").map_err(|_| "the key can't be read")?;
    let url = env::var("STUDIO3D_MESHY_MCP_URL").unwrap_or_else(|_| "https://mcp.meshy.ai/mcp".into());
    Ok(Open {
        client: Client::web(&url, key.as_deref().unwrap_or_default(), OPENING)?,
        made_for: depends_on(ctx),
        used: Instant::now(),
    })
}

fn depends_on(ctx: &Ctx) -> [Option<String>; 2] {
    [
        keys::get(ctx, "meshy").ok().flatten(),
        env::var("STUDIO3D_MESHY_MCP_URL").ok(),
    ]
}

/// The list of Meshy's tools, or what one of them says. `again`: calling it a second time is harmless.
fn talk(ctx: &Ctx, tool: Option<(&str, &Value)>, again: bool) -> Res {
    let mut link = hold();
    link.take_if(|o| o.made_for != depends_on(ctx));
    let mut fresh = false;
    loop {
        if link.is_none() {
            fresh = true;
            *link = Some(open(ctx).map_err(Fail::Runtime)?);
            watch();
        }
        let Some(o) = link.as_mut() else { continue };
        o.used = Instant::now();
        let got = match tool {
            None => Ok(json!({"tools": o.client.tools})),
            Some((name, args)) => {
                let args = with_id(&o.client.tools, name, args);
                o.client.call(name, &args, CALL)
            }
        };
        o.used = Instant::now();
        match got {
            Ok(v) => return Ok(v),
            Err(why) => {
                link.take();
                if fresh || !again {
                    return Err(Fail::Runtime(why));
                }
            } // it had gone stale while nobody was using it
        }
    }
}

/// Meshy never charges twice for the same request_id.
fn with_id(tools: &[Value], name: &str, args: &Value) -> Value {
    let mut args = args.clone();
    let takes = tools
        .iter()
        .find(|t| t["name"] == name)
        .is_some_and(|t| t["inputSchema"]["properties"]["request_id"].is_object());
    if takes && args.get("request_id").is_none() {
        args["request_id"] = uuid::Uuid::new_v4().to_string().into();
    }
    args
}

/// What can be used, and what each use costs in credits. The rest of these services' tools stays out of reach: their cloud render and
/// generation tools cost money. From docs.meshy.ai/en/api/pricing.
const COST: [(&str, &str); 14] = [
    ("text_to_3d_preview", "about 20"),
    ("text_to_3d_refine", "about 10"),
    ("image_to_3d", "20 to 35"),
    ("multi_image_to_3d", "20 to 35"),
    ("text_to_image", "3 to 9"),
    ("image_to_image", "3 to 12"),
    ("image_to_relief", "20"),
    ("texture_model", "10 to 15"),
    ("remesh_model", "5"),
    ("resize_model", "1"),
    ("check_rigging", "1"),
    ("rig_model", "5"),
    ("animate_model", "3 or more"),
    ("text_to_motion", "3 to 10"),
];

pub fn free(service: &str, tool: &str) -> bool {
    match service {
        "meshy" => [
            "get_balance",
            "get_account",
            "get_task",
            "list_tasks",
            "list_animations",
            "download_model",
        ]
        .contains(&tool),
        _ => ["execute_blender_code", "look", "get_scene_info", "get_addon_status"].contains(&tool),
    }
}

/// In Meshy credits. None: it isn't one of the paid ones.
pub fn cost(service: &str, tool: &str) -> Option<&'static str> {
    COST.iter()
        .find(|(t, _)| service == "meshy" && *t == tool)
        .map(|(_, c)| *c)
}

/// The most it usually takes.
pub fn most(cost: &str) -> f64 {
    cost.split(' ')
        .filter_map(|w| w.parse::<f64>().ok())
        .fold(0.0, f64::max)
}

pub fn allowed(service: &str, tool: &str) -> bool {
    free(service, tool) || cost(service, tool).is_some()
}

fn reach(ctx: &Ctx, service: &str, tool: Option<(&str, &Value)>, again: bool) -> Res {
    if !["meshy", "blender"].contains(&service) {
        return no("choose meshy or blender");
    }
    let s = keys::status(ctx)?[service].take();
    let name = keys::title(service);
    if s["connected"] != true {
        let needs = s["needs"].as_str().unwrap_or_default();
        return Err(Fail::Runtime(format!(
            "{name} isn't connected. It needs {needs}. The person turns it on in settings."
        )));
    }
    let got = match (service, tool) {
        ("blender", None) => Ok(json!({"tools": blender::tools()})),
        ("blender", Some((name, given))) => blender::call(ctx, name, given, true),
        _ => talk(ctx, tool, again),
    };
    got.map_err(|e| {
        if !matches!(e, Fail::Runtime(_)) {
            return e; // what was asked for was wrong, and says so itself
        }
        let mut why = e.words().to_string();
        if let Ok(Some(key)) = keys::get(ctx, "meshy") {
            why = why.replace(&key, "[key]");
        }
        Fail::Runtime(format!("{name} didn't answer: {why}").chars().take(600).collect())
    })
}

pub fn list_tools(ctx: &Ctx, service: &str) -> Res {
    let mut all = reach(ctx, service, None, true)?["tools"].take();
    let all = all.as_array_mut().map(std::mem::take).unwrap_or_default();
    let one = |mut t: Value| {
        let name = t["name"].as_str()?.to_string();
        let costs = cost(service, &name).map(|c| format!("{c} Meshy credits"));
        let about: String = t["description"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(700)
            .collect();
        allowed(service, &name)
            .then(|| json!({"name": name, "about": about, "inputs": t["inputSchema"].take(), "costs": costs}))
    };
    Ok(all.into_iter().filter_map(one).collect())
}

/// Uses one. Gives back what Claude is shown.
pub fn call(ctx: &Ctx, service: &str, tool: &str, args: &Value) -> Res {
    if !allowed(service, tool) {
        return no(format!("{tool} isn't available here"));
    }
    let r = reach(
        ctx,
        service,
        Some((tool, args)),
        service == "meshy" && free(service, tool),
    )?;
    let mut out = vec![];
    for b in r["content"].as_array().into_iter().flatten() {
        if b["type"] == "text" {
            let text: String = b["text"].as_str().unwrap_or_default().chars().take(20_000).collect();
            out.push(json!({"type": "text", "text": text}));
        } else if b["type"] == "image" {
            out.push(
                json!({"type": "image", "source": {"type": "base64", "media_type": b["mimeType"], "data": b["data"]}}),
            );
        }
    }
    if r["isError"] == true {
        let said: Vec<&str> = out.iter().filter_map(|b| b["text"].as_str()).collect();
        let said: String = said.join(" ").chars().take(1500).collect();
        return Err(Fail::Runtime(if said.is_empty() {
            format!("{tool} failed")
        } else {
            said
        }));
    }
    if out.is_empty() {
        out.push(json!({"type": "text", "text": "done"}));
    }
    Ok(out.into())
}
