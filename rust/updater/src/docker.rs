//! Asking Docker, over its own socket file. HTTP/1.0, so an answer ends where the connection ends.

use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    time::Duration,
};

pub type Res<T> = Result<T, String>;

#[derive(Clone)]
pub struct Docker {
    socket: PathBuf,
    api: String,
}

impl Docker {
    pub fn new(socket: PathBuf) -> Res<Self> {
        let mut d = Self {
            socket,
            api: String::new(),
        };
        let v = d.get("/version")?;
        d.api = format!(
            "/v{}",
            v["ApiVersion"].as_str().ok_or("Docker did not say its version")?
        );
        Ok(d)
    }

    /// The status and what follows it. `quiet` is how long Docker may stay silent.
    fn send(&self, method: &str, path: &str, body: Option<&Value>, quiet: u64) -> Res<(u16, BufReader<UnixStream>)> {
        let lost = |e: std::io::Error| format!("Docker can't be reached: {e}");
        let mut s = UnixStream::connect(&self.socket).map_err(lost)?;
        s.set_read_timeout(Some(Duration::from_secs(quiet))).map_err(lost)?;
        let body = body.map(Value::to_string).unwrap_or_default();
        let kind = if body.is_empty() {
            ""
        } else {
            "Content-Type: application/json\r\n"
        };
        write!(
            s,
            "{method} {}{path} HTTP/1.0\r\nHost: docker\r\n{kind}Content-Length: {}\r\n\r\n{body}",
            self.api,
            body.len()
        )
        .map_err(lost)?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).map_err(lost)?;
        let status = line
            .split(' ')
            .nth(1)
            .and_then(|x| x.parse().ok())
            .ok_or("Docker gave no answer")?;
        while r.read_line(&mut line).map_err(lost)? > 2 {
            line.clear();
        }
        Ok((status, r))
    }

    pub fn ask(&self, method: &str, path: &str, body: Option<&Value>) -> Res<Value> {
        let (status, mut r) = self.send(method, path, body, 120)?;
        let mut text = Vec::new();
        r.read_to_end(&mut text).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_slice(&text).unwrap_or(Value::Null);
        match status {
            // 304: it already was started or stopped
            200..=299 | 304 => Ok(v),
            _ => Err(v["message"]
                .as_str()
                .map_or(format!("Docker answered {status}"), str::to_owned)),
        }
    }

    pub fn get(&self, path: &str) -> Res<Value> {
        self.ask("GET", path, None)
    }

    pub fn post(&self, path: &str) -> Res<Value> {
        self.ask("POST", path, None)
    }

    /// Fetch one exact image, telling how far it is, from 0 to 100.
    pub fn pull(&self, repo: &str, digest: &str, mut far: impl FnMut(u64)) -> Res<()> {
        let path = format!("/images/create?fromImage={repo}&tag={digest}");
        let (status, r) = self.send("POST", &path, None, 300)?;
        let mut layers = std::collections::HashMap::new();
        for line in r.lines() {
            let line = line.map_err(|e| format!("the download stopped: {e}"))?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(why) = v["error"].as_str().or(v["message"].as_str()) {
                return Err(why.to_owned());
            }
            if let (Some(id), "Downloading", Some(now), Some(all)) = (
                v["id"].as_str(),
                v["status"].as_str().unwrap_or(""),
                v["progressDetail"]["current"].as_u64(),
                v["progressDetail"]["total"].as_u64(),
            ) {
                layers.insert(id.to_owned(), (now, all));
            } else if let (Some(id), "Download complete") = (v["id"].as_str(), v["status"].as_str().unwrap_or(""))
                && let Some(l) = layers.get_mut(id)
            {
                l.0 = l.1;
            }
            let (now, all) = layers.values().fold((0, 0), |a, l| (a.0 + l.0, a.1 + l.1));
            if let Some(p) = (now * 100).checked_div(all) {
                far(p);
            }
        }
        if status < 300 {
            Ok(())
        } else {
            Err(format!("Docker answered {status}"))
        }
    }

    /// The last things a container said, for whoever has to find out why it failed.
    pub fn logs(&self, id: &str) -> Vec<u8> {
        let mut raw = Vec::new();
        if let Ok((_, mut r)) = self.send(
            "GET",
            &format!("/containers/{id}/logs?stdout=1&stderr=1&tail=200"),
            None,
            20,
        ) {
            let _ = r.read_to_end(&mut raw);
        }
        // each piece has eight bytes in front: which stream, and its length
        let (mut out, mut at) = (Vec::new(), &raw[..]);
        while let Some((head, rest)) = at.split_first_chunk::<8>() {
            let n = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
            let n = n.min(rest.len());
            out.extend_from_slice(&rest[..n]);
            at = &rest[n..];
        }
        out
    }
}
