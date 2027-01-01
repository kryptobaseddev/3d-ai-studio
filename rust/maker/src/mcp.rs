//! Talking to another program's MCP server on the internet.
//! Only what the chat needs: the list of tools, and calling one.

use crate::web;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    time::{Duration, Instant},
};

const HANDSHAKE: &str = "2025-11-25";
/// From this one on there is no greeting; each request says who asks instead.
const MODERN: &str = "2026-07-28";
const MOST: u64 = 64 << 20;
const ENDED: &str = "the connection was closed";
pub struct Client {
    url: String,
    key: String,
    session: Option<String>,
    next: u64,
    version: Option<String>,
    pub tools: Vec<Value>,
}

fn about_us() -> Value {
    json!({"name": "studio3d", "version": env!("CARGO_PKG_VERSION")})
}

impl Client {
    pub fn web(url: &str, key: &str, within: Duration) -> Result<Self, String> {
        let mut c = Self {
            url: url.into(),
            key: key.into(),
            session: None,
            next: 0,
            version: None,
            tools: vec![],
        };
        let end = Instant::now() + within;
        let hello = json!({"protocolVersion": HANDSHAKE, "capabilities": {}, "clientInfo": about_us()});
        match c.ask("initialize", hello, end)? {
            Ok(said) => {
                c.version = Some(said["protocolVersion"].as_str().unwrap_or(HANDSHAKE).into());
                c.send(
                    &json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
                    None,
                    end,
                )?;
            }
            Err(why) => {
                c.version = Some(MODERN.into());
                let known = c.ask("server/discover", json!({}), end)?.map_err(|_| why)?;
                if !known["supportedVersions"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|v| v == MODERN))
                {
                    return Err("it speaks a version this app doesn't know".into());
                }
            }
        }
        let mut page = json!({});
        for _ in 0..50 {
            let mut r = c.ask("tools/list", page, end)??;
            if let Value::Array(t) = r["tools"].take() {
                c.tools.extend(t);
            }
            match r["nextCursor"].as_str() {
                Some(next) => page = json!({"cursor": next}),
                None => break,
            }
        }
        Ok(c)
    }

    pub fn call(&mut self, tool: &str, args: &Value, within: Duration) -> Result<Value, String> {
        self.ask(
            "tools/call",
            json!({"name": tool, "arguments": args}),
            Instant::now() + within,
        )?
    }

    /// The outer error: no answer. The inner one: it answered that it can't.
    fn ask(&mut self, method: &str, mut params: Value, end: Instant) -> Result<Result<Value, String>, String> {
        self.next += 1;
        if self.version.as_deref() == Some(MODERN) {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": about_us(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        let id = self.next;
        let m = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let mut r = self.send(&m, Some(id), end)?.ok_or(ENDED)?;
        if let Some(why) = r.get("error") {
            return Ok(Err(why["message"].as_str().unwrap_or("it said no").into()));
        }
        Ok(Ok(r["result"].take()))
    }

    fn send(&mut self, m: &Value, id: Option<u64>, end: Instant) -> Result<Option<Value>, String> {
        let version = self.version.as_deref();
        let bearer = format!("Bearer {}", self.key);
        let mut heads = vec![
            ("Authorization", bearer.as_str()),
            ("Accept", "application/json, text/event-stream"),
        ];
        heads.extend(version.map(|v| ("MCP-Protocol-Version", v)));
        if version == Some(MODERN) {
            heads.extend(m["method"].as_str().map(|v| ("Mcp-Method", v)));
            heads.extend(m["params"]["name"].as_str().map(|v| ("Mcp-Name", v)));
        }
        let known = self.session.clone();
        heads.extend(known.as_deref().map(|s| ("Mcp-Session-Id", s)));
        let left = end.saturating_duration_since(Instant::now()).as_secs().max(1);
        let mut r = web::post(&self.url, &heads, m, left).map_err(said)?;
        let head = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).map(String::from);
        if let Some(s) = head("mcp-session-id") {
            self.session = Some(s);
        }
        let (status, kind) = (r.status(), head("content-type").unwrap_or_default().to_lowercase());
        let Some(id) = id else { return Ok(None) };
        if !kind.starts_with("text/event-stream") {
            let body = r
                .body_mut()
                .with_config()
                .limit(MOST)
                .read_to_vec()
                .map_err(|e| said(e.into()))?;
            let got = serde_json::from_slice::<Value>(&body)
                .ok()
                .filter(|v| v["error"].is_object() || answers(v, id));
            return got.map(Some).ok_or(format!("it answered with {status}"));
        }
        let mut lines = BufReader::new(r.body_mut().with_config().limit(MOST).reader());
        let (mut line, mut data) = (String::new(), String::new());
        while lines.read_line(&mut line).map_err(|e| said(e.into()))? > 0 {
            let l = line.trim_end_matches(['\r', '\n']);
            if let Some(d) = l.strip_prefix("data:") {
                data += d.strip_prefix(' ').unwrap_or(d);
                data.push('\n');
            } else if l.is_empty() {
                if let Some(got) = serde_json::from_str::<Value>(&data).ok().filter(|v| answers(v, id)) {
                    return Ok(Some(got));
                }
                data.clear();
            }
            line.clear();
            if Instant::now() > end {
                return Err("no answer in time".into());
            }
        }
        Err(ENDED.into())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Some(s) = &self.session {
            let bearer = format!("Bearer {}", self.key);
            let heads = [("Authorization", bearer.as_str()), ("Mcp-Session-Id", s)];
            web::ask("DELETE", &self.url, &heads, None, 5).ok();
        }
    }
}

fn answers(m: &Value, id: u64) -> bool {
    m["id"] == id && (m.get("result").is_some() || m.get("error").is_some())
}

fn said(e: web::Lost) -> String {
    match e {
        web::Lost::Away(why) => why,
        web::Lost::Garbled => "it answered with something that can't be read".into(),
    }
}
