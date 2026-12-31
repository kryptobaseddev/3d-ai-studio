//! The person's own Blender and Meshy's own tools, both through MCP. Twin of the connection in maker/extras.py, which
//! says what may be used and what costs something; this only talks.

use crate::{keys, mcp::Client};
use serde_json::{Value, json};
use std::{
    env,
    sync::{Mutex, MutexGuard, TryLockError},
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{Ctx, Fail, Res};

/// Opening one costs seconds, so it stays open between calls, and is closed after this long without one.
const QUIET: Duration = Duration::from_secs(300);
/// The first Blender call may still be fetching its server.
const OPENING: Duration = Duration::from_secs(90);
const CALL: Duration = Duration::from_secs(180);

struct Open {
    client: Client,
    /// a changed key or address needs a new one
    made_for: Vec<Option<String>>,
    used: Instant,
}

/// Meshy, Blender. The Blender add-on talks to one client at a time, so whoever talks holds the lock.
static LINKS: [Mutex<Option<Open>>; 2] = [const { Mutex::new(None) }; 2];

fn hold(n: usize) -> MutexGuard<'static, Option<Open>> {
    LINKS[n].lock().unwrap_or_else(|e| e.into_inner())
}

/// For when the app stops. A call that is still going is left alone: what we started ends with us.
pub fn close() {
    for link in &LINKS {
        for _ in 0..50 {
            if let Ok(mut l) = link.try_lock() {
                l.take();
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn watch(n: usize) {
    thread::spawn(move || {
        loop {
            let Some(left) = hold(n).as_ref().map(|o| QUIET.saturating_sub(o.used.elapsed())) else {
                return;
            };
            if left.is_zero() {
                hold(n).take_if(|o| o.used.elapsed() >= QUIET);
                return;
            }
            thread::sleep(left);
        }
    });
}

fn open(ctx: &Ctx, n: usize, command: &[String]) -> Result<Open, String> {
    let var = |k: &str| env::var(k).ok();
    let key = if n == 0 {
        keys::get(ctx, "meshy").map_err(|_| "the key can't be read")?
    } else {
        None
    };
    let client = if n == 0 {
        let url = var("STUDIO3D_MESHY_MCP_URL").unwrap_or_else(|| "https://mcp.meshy.ai/mcp".into());
        Client::web(&url, key.as_deref().unwrap_or_default(), OPENING)?
    } else {
        let set = [("BLENDER_MCP_SAFE_MODE", "1"), ("DISABLE_TELEMETRY", "true")];
        Client::program(command, &set, OPENING)?
    };
    Ok(Open {
        client,
        made_for: depends_on(ctx, n, command),
        used: Instant::now(),
    })
}

fn depends_on(ctx: &Ctx, n: usize, command: &[String]) -> Vec<Option<String>> {
    if n == 0 {
        return vec![
            keys::get(ctx, "meshy").ok().flatten(),
            env::var("STUDIO3D_MESHY_MCP_URL").ok(),
        ];
    }
    let at = ["BLENDER_HOST", "BLENDER_PORT"].map(|k| env::var(k).ok());
    command.iter().cloned().map(Some).chain(at).collect()
}

/// The list of tools, or what one of them says. `again`: calling it a second time is harmless. Without `wait` it says when
/// somebody else is talking.
pub fn talk(
    ctx: &Ctx,
    service: &str,
    command: &[String],
    tool: Option<(&str, &Value)>,
    again: bool,
    wait: bool,
) -> Res {
    let n = usize::from(service == "blender");
    let mut link = match LINKS[n].try_lock() {
        Ok(l) => l,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        Err(TryLockError::WouldBlock) if !wait => return Ok(json!({"busy": true})),
        Err(TryLockError::WouldBlock) => hold(n),
    };
    link.take_if(|o| o.made_for != depends_on(ctx, n, command));
    let mut fresh = false;
    loop {
        if link.is_none() {
            fresh = true;
            *link = Some(open(ctx, n, command).map_err(Fail::Runtime)?);
            watch(n);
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
