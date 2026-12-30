//! A live connection to one printer: what it reports, and commands to it (MQTT, the few parts of it printers use).
//!
//! A command is sent once. If the connection breaks before the printer answers, it is not sent again: the person is told
//! to look at the printer, because sending a second "start printing" would be worse.

use crate::{
    state,
    tls::{Door, Identity, Wire, late},
};
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant, SystemTime},
};
use studio3d_spools::py;

pub const USER: &str = "bblp";
pub const MQTT: u16 = 8883;
pub const FTPS: u16 = 990;
pub const CAM: u16 = 6000;
pub const RTSP: u16 = 322;
const NEEDS_DEV: &str = "the printer only accepts this in Developer Mode. Use Bambu Studio or Bambu Handy instead";
const DROPPED: &str = "the connection to the printer dropped; try again";
const KEEP_ALIVE: Duration = Duration::from_secs(30);
const BIGGEST: usize = 16 << 20;

pub struct Printer {
    pub host: String,
    pub serial: String,
    pub code: String,
    pub ident: Identity,
    /// other port numbers, for tests
    pub ports: HashMap<u16, u16>,
}

impl Printer {
    pub fn port(&self, usual: u16) -> u16 {
        self.ports.get(&usual).copied().unwrap_or(usual)
    }

    pub fn door(&self, usual: u16, newest: Option<openssl::ssl::SslVersion>) -> Result<Door<'_>, String> {
        Door::new(&self.host, &self.ident, usual, newest)
    }

    pub fn wire(&self, usual: u16, wait: Duration) -> Result<Wire, String> {
        self.door(usual, None)?.open(self.port(usual), wait)
    }
}

struct Known {
    raw: Value,
    seen: SystemTime,
    /// goes up with every report, for live screens
    version: u64,
    /// commands waiting for the printer's answer
    asked: HashMap<String, Option<Value>>,
    seq: u64,
    refused: Option<String>,
    online: bool,
    closed: bool,
    wire: Option<Arc<Mutex<Wire>>>,
    tcp: Option<TcpStream>,
}

struct Shared {
    printer: Printer,
    known: Mutex<Known>,
    news: Condvar,
}

pub struct Link(Arc<Shared>);

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn random() -> u32 {
    let mut b = [0; 4];
    openssl::rand::rand_bytes(&mut b).ok();
    u32::from_be_bytes(b)
}

impl Link {
    /// Connects and waits until the printer has told its state.
    pub fn open(printer: Printer, timeout: Duration) -> Result<Self, String> {
        let me = Self(Arc::new(Shared {
            printer,
            known: Mutex::new(Known {
                raw: json!({}),
                seen: SystemTime::UNIX_EPOCH,
                version: 0,
                asked: HashMap::new(),
                seq: 20_000 + u64::from(random()) % 1_000_000,
                refused: None,
                online: false,
                closed: false,
                wire: None,
                tcp: None,
            }),
            news: Condvar::new(),
        }));
        let first = me.0.printer.wire(MQTT, Duration::from_secs(10))?;
        let shared = me.0.clone();
        thread::Builder::new()
            .name("printer".into())
            .spawn(move || shared.stay(first))
            .map_err(|e| e.to_string())?;
        let k = hold(&me.0.known);
        let (k, _) =
            me.0.news
                .wait_timeout_while(k, timeout, |k| k.refused.is_none() && k.raw["gcode_state"].is_null())
                .unwrap_or_else(|e| e.into_inner());
        if let Some(why) = &k.refused {
            return Err(why.clone());
        }
        if k.raw.get("gcode_state").is_none() {
            return Err("the printer connected but sent no status. Check the serial number".into());
        }
        drop(k);
        Ok(me)
    }

    pub fn printer(&self) -> &Printer {
        &self.0.printer
    }

    pub fn online(&self) -> bool {
        hold(&self.0.known).online
    }

    pub fn version(&self) -> u64 {
        hold(&self.0.known).version
    }

    pub fn raw(&self) -> Value {
        hold(&self.0.known).raw.clone()
    }

    pub fn summary(&self) -> Value {
        let (raw, online, seen) = {
            let k = hold(&self.0.known);
            (k.raw.clone(), k.online, k.seen)
        };
        let mut s = state::summary(&raw, Some(&self.0.printer.serial));
        s["online"] = online.into();
        s["seconds_old"] = (seen.elapsed().unwrap_or_default().as_secs_f64().round() as u64).into();
        s
    }

    /// Waits for a report newer than `version`, or until the time is up.
    pub fn wait_change(&self, version: i64, timeout: Duration) -> u64 {
        let k = hold(&self.0.known);
        let same = |k: &mut Known| i64::try_from(k.version) == Ok(version);
        let (k, _) = self
            .0
            .news
            .wait_timeout_while(k, timeout, same)
            .unwrap_or_else(|e| e.into_inner());
        k.version
    }

    /// Sends and waits for the printer's own answer, so 'done' means the printer said so.
    pub fn command(
        &self,
        kind: &str,
        command: &str,
        body: &Map<String, Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        {
            let k = hold(&self.0.known);
            if !k.online {
                return Err("the printer is not connected right now".into());
            }
            if state::developer_mode(&k.raw) == Some(false) {
                return Err(NEEDS_DEV.into());
            }
        }
        let seq = self.0.send(kind, command, body, true)?;
        let k = hold(&self.0.known);
        let (mut k, _) = self
            .0
            .news
            .wait_timeout_while(k, timeout, |k| matches!(k.asked.get(&seq), Some(None)))
            .unwrap_or_else(|e| e.into_inner());
        let Some(r) = k.asked.remove(&seq).flatten() else {
            return Err(format!(
                "the printer did not confirm '{command}'. Look at the printer before trying again"
            ));
        };
        if r.get("result").is_none_or(|v| py::text(v).to_lowercase() == "success") {
            return Ok(r);
        }
        let why = py::text(
            [&r["reason"], &r["result"]]
                .into_iter()
                .find(|v| py::truthy(v))
                .unwrap_or(&r["result"]),
        );
        Err(if why.to_lowercase().contains("verify") {
            NEEDS_DEV.into()
        } else {
            format!("the printer refused: {}", why.chars().take(200).collect::<String>())
        })
    }

    pub fn close(&self) {
        self.0.close();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl Shared {
    fn close(&self) {
        let (wire, tcp) = {
            let mut k = hold(&self.known);
            (k.closed, k.online) = (true, false);
            (k.wire.take(), k.tcp.take())
        };
        self.news.notify_all();
        if let Some(w) = wire.as_ref().and_then(|w| w.try_lock().ok()).as_mut() {
            w.write_all(&[0xE0, 0]).ok(); // a polite goodbye
        }
        if let Some(t) = tcp {
            t.shutdown(Shutdown::Both).ok();
        }
    }

    /// Keeps the connection up until it is closed, trying again a little later each time.
    fn stay(&self, first: Wire) {
        let (mut wire, mut wait) = (Some(first), 1);
        loop {
            if let Some(w) = wire.take() {
                if self.follow(w).is_some() {
                    wait = 1;
                }
                let mut k = hold(&self.known);
                k.online = false;
                (k.wire, k.tcp) = (None, None);
            }
            let k = hold(&self.known);
            if k.closed || k.refused.is_some() {
                return;
            }
            let (k, _) = self
                .news
                .wait_timeout_while(k, Duration::from_secs(wait), |k| !k.closed)
                .unwrap_or_else(|e| e.into_inner());
            if k.closed {
                return;
            }
            drop(k);
            wait = (wait * 2).min(120);
            wire = self.printer.wire(MQTT, Duration::from_secs(10)).ok();
        }
    }

    /// Reads one connection until it ends. Some if the printer let us in.
    fn follow(&self, wire: Wire) -> Option<()> {
        let tcp = wire.get_ref().try_clone().ok()?;
        let wire = Arc::new(Mutex::new(wire));
        {
            let mut k = hold(&self.known);
            if k.closed {
                return None;
            }
            (k.wire, k.tcp) = (Some(wire.clone()), tcp.try_clone().ok());
        }
        hold(&wire).write_all(&hello(&self.printer.code)).ok()?;
        let (mut buf, mut heard, mut pinged, mut inside) = (vec![], Instant::now(), Instant::now(), None);
        loop {
            // Waiting happens on the bare connection, so that nobody who wants to send is held up.
            tcp.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
            match tcp.peek(&mut [0]) {
                Ok(0) => return inside,
                Ok(_) => {
                    tcp.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
                    let (mut w, mut part) = (hold(&wire), [0; 16 * 1024]);
                    loop {
                        match w.read(&mut part) {
                            Ok(0) => return inside,
                            Ok(n) => buf.extend_from_slice(&part[..n]),
                            Err(e) if late(&e) => break,
                            Err(_) => return inside,
                        }
                        heard = Instant::now();
                        if w.ssl().pending() == 0 {
                            break;
                        }
                    }
                }
                Err(e) if late(&e) || e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return inside,
            }
            while let Some((kind, body)) = match packet(&mut buf) {
                Ok(p) => p,
                Err(()) => return inside,
            } {
                match kind >> 4 {
                    2 if body.get(1) == Some(&0) => {
                        inside = Some(());
                        hold(&self.known).online = true;
                        let topic = text(&format!("device/{}/report", self.printer.serial));
                        let ask = frame(0x82, &[&[0, 1], topic.as_slice(), &[0]].concat());
                        hold(&wire).write_all(&ask).ok()?;
                        let all = json!({"version": 1, "push_target": 1});
                        self.send("pushing", "pushall", all.as_object()?, false).ok()?;
                    }
                    2 => {
                        hold(&self.known).refused =
                            Some("the printer refused the access code. Read the current one from its screen".into());
                        self.news.notify_all();
                        return None;
                    }
                    3 => {
                        if let Some(ack) = self.heard(kind, &body) {
                            hold(&wire).write_all(&frame(0x40, &ack)).ok()?;
                        }
                    }
                    _ => {}
                }
            }
            if heard.elapsed() > KEEP_ALIVE * 2 {
                return inside; // it went quiet, even though we asked
            }
            if heard.elapsed().min(pinged.elapsed()) > KEEP_ALIVE / 2 || pinged.elapsed() > KEEP_ALIVE * 2 / 3 {
                pinged = Instant::now();
                hold(&wire).write_all(&[0xC0, 0]).ok()?;
            }
        }
    }

    /// Takes in one message. Gives back its number when the printer wants to know it arrived.
    fn heard(&self, kind: u8, body: &[u8]) -> Option<[u8; 2]> {
        let topic = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
        let rest = body.get(2 + topic..)?;
        let (ack, said) = if kind & 6 != 0 {
            (Some([*rest.first()?, *rest.get(1)?]), &rest[2..])
        } else {
            (None, rest)
        };
        let Ok(Value::Object(doc)) = serde_json::from_slice(said) else {
            return ack;
        };
        let mut k = hold(&self.known);
        for (kind, body) in doc {
            if !body.is_object() {
                continue;
            }
            if kind == "print" && body.get("command").is_none_or(|c| c == "push_status") {
                state::merge(&mut k.raw, body);
                k.seen = SystemTime::now();
                k.version += 1;
            } else if body.get("result").or(body.get("reason")).is_some()
                && let Some(slot) = k.asked.get_mut(&py::text(&body["sequence_id"]))
            {
                *slot = Some(body);
            }
        }
        drop(k);
        self.news.notify_all();
        ack
    }

    /// `sure` asks the printer to confirm that the message arrived, and remembers that we wait for its answer.
    fn send(&self, kind: &str, command: &str, body: &Map<String, Value>, sure: bool) -> Result<String, String> {
        let (seq, wire) = {
            let mut k = hold(&self.known);
            k.seq += 1;
            let seq = k.seq.to_string();
            if sure {
                k.asked.insert(seq.clone(), None);
            }
            (seq, k.wire.clone())
        };
        let mut said = Map::from_iter([("sequence_id".into(), json!(seq)), ("command".into(), json!(command))]);
        said.extend(body.clone());
        let mut out = text(&format!("device/{}/request", self.printer.serial));
        if sure {
            let n = (seq.parse::<u64>().unwrap_or(0) % 65_000) as u16 + 2;
            out.extend(n.to_be_bytes());
        }
        out.extend(py::ascii_json(&json!({kind: said})).bytes());
        let sent = wire.is_some_and(|w| hold(&w).write_all(&frame(if sure { 0x32 } else { 0x30 }, &out)).is_ok());
        if sent {
            return Ok(seq);
        }
        let mut k = hold(&self.known);
        k.asked.remove(&seq);
        if let Some(t) = &k.tcp {
            t.shutdown(Shutdown::Both).ok(); // half a message may have gone out; start over
        }
        Err(DROPPED.into())
    }
}

fn text(s: &str) -> Vec<u8> {
    [&(s.len() as u16).to_be_bytes(), s.as_bytes()].concat()
}

fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let (mut out, mut n) = (vec![kind], body.len());
    loop {
        let more = if n > 127 { 128 } else { 0 };
        out.push((n & 127) as u8 | more);
        n >>= 7;
        if n == 0 {
            break;
        }
    }
    out.extend(body);
    out
}

fn hello(code: &str) -> Vec<u8> {
    let id = format!("studio-{:08x}", random());
    let alive = (KEEP_ALIVE.as_secs() as u16).to_be_bytes();
    let body = [
        text("MQTT"),
        vec![4, 0xC2],
        alive.to_vec(),
        text(&id),
        text(USER),
        text(code),
    ];
    frame(0x10, &body.concat())
}

/// Takes the next whole message off the front, if it is all there.
fn packet(buf: &mut Vec<u8>) -> Result<Option<(u8, Vec<u8>)>, ()> {
    let mut size = 0;
    for i in 0..4 {
        let Some(b) = buf.get(1 + i) else {
            return Ok(None);
        };
        size |= usize::from(b & 127) << (7 * i);
        if b & 128 == 0 {
            if size > BIGGEST {
                return Err(());
            }
            let start = 2 + i;
            if buf.len() < start + size {
                return Ok(None);
            }
            let (kind, body) = (buf[0], buf[start..start + size].to_vec());
            buf.drain(..start + size);
            return Ok(Some((kind, body)));
        }
    }
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_being_cut_anywhere() {
        for n in [0, 1, 127, 128, 16_383, 16_384, 300_000] {
            let body = vec![7; n];
            let whole = frame(0x30, &body);
            let mut buf = vec![];
            for part in whole.chunks(1 + n / 3) {
                assert_eq!(packet(&mut buf), Ok(None));
                buf.extend(part);
            }
            buf.push(9);
            assert_eq!(packet(&mut buf), Ok(Some((0x30, body))));
            assert_eq!(buf, [9]);
        }
        assert!(packet(&mut vec![0x30, 255, 255, 255, 255, 1]).is_err());
    }
}
