//! The person's own Blender, with its window: whether it is there, putting the add-on in, and whether it answers. Twin of those parts
//! of keys.py and extras.py.

use crate::{
    engines::{clean, find, uv},
    extras, keys,
};
use serde_json::{Value, json};
use std::{
    env, fs,
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    time::Duration,
};
use studio3d_ready::program;
use studio3d_spools::{Ctx, Res, py::text};

const MCP: &str = "mcp-for-blender@2.7.1";

/// Runs in MCP for Blender's own environment: its installer finds Blender, puts the add-on in and switches it on. Only the add-on:
/// `setup` would also write itself into the settings of every AI app on the computer.
const ADD_ON: &str = r#"
import json
from blender_mcp import setup_cli as s
if s.blender_is_running():
    r = {"open": True}
else:
    o = s.setup_addon(False)
    r = {"open": False, "installed": o.installed, "enabled": o.enabled, "lines": o.lines}
print("RESULT " + json.dumps(r))
"#;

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

/// What starts the connection to it.
pub fn command(ctx: &Ctx) -> Option<Vec<String>> {
    if let Some(raw) = env::var("STUDIO3D_BLENDER_MCP").ok().filter(|r| !r.is_empty()) {
        return serde_json::from_str(&raw).ok();
    }
    if find("mcp-for-blender").is_some() {
        return Some(vec!["mcp-for-blender".into()]);
    }
    let tool = uv(ctx)?.to_string_lossy().into_owned();
    Some(vec![tool, "tool".into(), "run".into(), MCP.into()])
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

/// Puts the add-on into it: {ok, text}.
pub fn add_on(ctx: &Ctx) -> Value {
    if app().is_none() {
        return said(false, "Blender isn't installed on the computer running this app");
    }
    let Some(tool) = uv(ctx) else {
        return said(
            false,
            "The installer that comes with the app is missing. Update the app and try again",
        );
    };
    let mut c = clean(tool);
    c.args(["tool", "run", "--from", &MCP.replace('@', "=="), "python", "-c", ADD_ON]);
    let got = match program::ask(c.env("DISABLE_TELEMETRY", "true"), None, 300.0) {
        Ok(None) => return said(false, "Setting up the add-on took too long. Try again"),
        Ok(Some(r)) => String::from_utf8_lossy(&r.out)
            .lines()
            .find_map(|x| serde_json::from_str::<Value>(x.strip_prefix("RESULT ")?).ok()),
        Err(_) => None,
    };
    let Some(got) = got else {
        return said(
            false,
            "The add-on couldn't be set up. Check the internet connection and try again",
        );
    };
    if got["open"] == true {
        return said(
            false,
            "Blender is open. Quit it, then switch this on again, so the add-on can go in",
        );
    }
    if got["enabled"] != true {
        let lines: Vec<String> = got["lines"].as_array().into_iter().flatten().map(text).collect();
        if lines.iter().any(|x| x.contains("hasn't been opened")) {
            return said(false, "Open Blender once, quit it, then switch this on again");
        }
        let last = lines.last().map_or("The add-on couldn't be set up", String::as_str);
        return said(false, last.chars().take(300).collect::<String>());
    }
    said(true, "The add-on is in. Open Blender and it connects by itself")
}

/// Is it open, with the add-on listening? Changes nothing in it.
pub fn test(ctx: &Ctx) -> Value {
    let (host, here) = (host(), here());
    let port = env::var("BLENDER_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(9876u16);
    let at = (host.as_str(), port).to_socket_addrs().into_iter().flatten();
    if !at
        .into_iter()
        .any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(3)).is_ok())
    {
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
    let none = json!({});
    let command = command(ctx).unwrap_or_default();
    let Ok(r) = extras::talk(ctx, "blender", &command, Some(("get_addon_status", &none)), true, false) else {
        return said(
            false,
            "Something is listening, but the Blender add-on didn't answer. Restart Blender",
        );
    };
    if r["busy"] == true {
        return said(true, "Connected, working now");
    }
    let words: String = r["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["text"].as_str())
        .collect();
    match serde_json::Deserializer::from_str(&words).into_iter::<Value>().next() {
        Some(Ok(info)) => {
            let v = match &info["blender_version"] {
                Value::Array(v) => v.iter().map(text).collect::<Vec<_>>().join("."),
                Value::Null => String::new(),
                v => text(v),
            };
            said(
                true,
                if v.is_empty() {
                    "Connected".into()
                } else {
                    format!("Connected, Blender {v}")
                },
            )
        }
        _ => said(
            false,
            "Something is listening, but the Blender add-on didn't answer. Restart Blender",
        ),
    }
}

/// Work in it too, or not. Switching it on puts the add-on in by itself. The answer is the status, with `said`.
pub fn switch(ctx: &Ctx, mut on: bool) -> Res {
    let mut words = None;
    if on && here() && env::var("STUDIO3D_BLENDER_MCP").map_or(true, |v| v.is_empty()) {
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
