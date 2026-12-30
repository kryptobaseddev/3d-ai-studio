//! The storage built into newer printers (H2, H3 and P3 series), over the printer's own file service.
//!
//! It shares port 6000 with the older camera, inside the same checked connection. Each message is 16 bytes (length, kind,
//! counter, zero) and then JSON; file data follows the JSON after an empty line. Facts about the format come from
//! <https://github.com/vena/bambino/blob/main/reference/08_file_service.md>; the code is our own.
//! A file sent here is printed with the address `brtc://emmc/<name>`. The printer keeps its last few files and drops the
//! oldest itself.

use crate::{
    camera::exactly,
    link::{CAM, Printer, USER},
    tls::{Wire, waits},
};
use openssl::hash::{Hasher, MessageDigest};
use serde_json::{Value, json};
use std::{fs::File, io::Read, io::Write, time::Duration};
use studio3d_spools::py;

const LOGIN: u32 = 0x0101_013F;
const ASK: u32 = 0x0102_013F;
const LIST: i64 = 1;
const UPLOAD: i64 = 5;
const ABILITY: i64 = 7;
const MOST: usize = 4 << 20;
const ODD: &str = "the printer's storage sent something unexpected";
const BROKE: &str = "the connection broke while sending the file. Nothing was started. Try again";

/// One visit to the printer's built-in storage.
pub struct Store {
    wire: Wire,
    n: u32,
    seq: i64,
}

fn ok(r: &Value, good: &[i64]) -> Result<(), String> {
    let n = r["result"].as_i64();
    if n.is_some_and(|n| good.contains(&n)) {
        return Ok(());
    }
    Err(match n {
        Some(5) => "the printer is busy with another file".into(),
        Some(17) => "the printer's built-in storage is not available".into(),
        Some(20) => "the printer's built-in storage is full".into(),
        Some(23) => "the file arrived damaged".into(),
        _ => format!(
            "the printer's built-in storage refused the file (code {})",
            py::text(&r["result"])
        ),
    })
}

impl Store {
    pub fn open(p: &Printer) -> Result<Self, String> {
        let mut id = [0; 6];
        openssl::rand::rand_bytes(&mut id).ok();
        let pid: String = id[..4].iter().map(|b| format!("{b:02x}")).collect();
        let wire = p.wire(CAM, Duration::from_secs(30))?;
        let mut me = Self {
            wire,
            n: u32::from(u16::from_be_bytes([id[4], id[5]])),
            seq: 0,
        };
        let mut login = [0; 16];
        for (at, s) in [(0, USER), (8, p.code.as_str())] {
            login[at..at + 8].iter_mut().zip(s.bytes()).for_each(|(to, b)| *to = b);
        }
        me.send(LOGIN, &[&login])?;
        me.read()?;
        let req = json!({"t_av": 1, "mtype": 0x3001, "peer_t": 3, "pid": pid, "ver": "02.03.00.00"});
        me.put(&json!({"sequence": 0, "mtype": 0x3003, "req": req}), &[])?;
        if me.reply(0)?["result"] != 0 {
            return Err("the printer did not open its built-in storage".into());
        }
        Ok(me)
    }

    fn send(&mut self, kind: u32, parts: &[&[u8]]) -> Result<(), String> {
        self.n = self.n.wrapping_add(1);
        let size: usize = parts.iter().map(|p| p.len()).sum();
        let mut out = Vec::with_capacity(16 + size);
        for x in [size as u32, kind, self.n, 0] {
            out.extend(x.to_le_bytes());
        }
        parts.iter().for_each(|p| out.extend_from_slice(p));
        self.wire.write_all(&out).map_err(|e| {
            eprintln!("upload: {e}");
            BROKE.into()
        })
    }

    fn put(&mut self, msg: &Value, data: &[u8]) -> Result<(), String> {
        let body = py::ascii_json(msg);
        let gap: &[u8] = if data.is_empty() { b"" } else { b"\n\n" };
        self.send(ASK, &[body.as_bytes(), gap, data])
    }

    fn read(&mut self) -> Result<Vec<u8>, String> {
        let quiet = "the printer's built-in storage did not answer";
        let head = exactly(&mut self.wire, 16, quiet)?;
        let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if n > MOST {
            return Err(ODD.into());
        }
        exactly(&mut self.wire, n, quiet)
    }

    fn reply(&mut self, seq: i64) -> Result<Value, String> {
        loop {
            let b = self.read()?;
            let end = b.windows(2).position(|w| w == b"\n\n").unwrap_or(b.len());
            let d: Value = serde_json::from_slice(&b[..end]).map_err(|_| ODD)?;
            // the rest are notices
            if d["sequence"].as_i64() == Some(seq) && d.get("result").is_some() {
                return Ok(d);
            }
        }
    }

    fn ask(&mut self, what: i64, req: Value) -> Result<Value, String> {
        self.seq += 1;
        self.put(
            &json!({"mtype": 0x3001, "cmdtype": what, "sequence": self.seq, "req": req}),
            &[],
        )?;
        self.reply(self.seq)
    }

    pub fn places(&mut self) -> Result<Value, String> {
        let r = self.ask(ABILITY, json!({"peer": "studio", "api_version": 2}))?;
        Ok([&r["reply"], &r["reply"]["storage"]]
            .into_iter()
            .find(|v| v.is_array())
            .cloned()
            .unwrap_or_else(|| json!([])))
    }

    pub fn files(&mut self) -> Result<Value, String> {
        let r = self.ask(
            LIST,
            json!({"type": "model", "storage": "emmc", "api_version": 2, "notify": "DETAIL"}),
        )?;
        ok(&r, &[0])?;
        let all = r["reply"]["file_lists"].as_array().into_iter().flatten();
        Ok(all
            .map(|f| json!({"name": f["name"], "path": f["path"], "size": f["size"], "time": f["time"]}))
            .collect())
    }

    pub fn upload(&mut self, path: &str, name: &str) -> Result<(), String> {
        let lost = |e: std::io::Error| {
            eprintln!("upload: {e}");
            BROKE.to_string()
        };
        let mut file = File::open(path).map_err(lost)?;
        let total = file.metadata().map_err(lost)?.len();
        let r = self.ask(
            UPLOAD,
            json!({"type": "model", "storage": "emmc", "path": name, "total": total}),
        )?;
        ok(&r, &[1, 19])?; // go on, and replace a file of the same name
        if py::truthy(&r["reply"]["offset"]) {
            return Err("the printer kept part of an earlier file. Try again in a minute".into());
        }
        let step = py::int(&r["reply"]["chunk_size"]).unwrap_or(0).saturating_mul(1024);
        let step = usize::try_from(step)
            .ok()
            .filter(|s| (1..=MOST).contains(s))
            .ok_or(ODD)?;
        let mut md5 = Hasher::new(MessageDigest::md5()).map_err(|e| e.to_string())?;
        let (mut at, mut part, mut data) = (0, 0, Vec::with_capacity(step));
        // no answers between parts: asking for one breaks it off
        loop {
            data.clear();
            Read::by_ref(&mut file)
                .take(step as u64)
                .read_to_end(&mut data)
                .map_err(lost)?;
            if data.is_empty() {
                break;
            }
            md5.update(&data).map_err(|e| e.to_string())?;
            let mut req = json!({"frag_id": part, "offset": at, "size": data.len()});
            at += data.len() as u64;
            part += 1;
            if at >= total {
                let sum = md5.finish().map_err(|e| e.to_string())?;
                req["file_md5"] = sum.iter().map(|b| format!("{b:02x}")).collect::<String>().into();
            }
            self.put(
                &json!({"mtype": 0x3001, "cmdtype": UPLOAD, "sequence": self.seq, "req": req}),
                &data,
            )?;
        }
        waits(self.wire.get_ref(), Duration::from_secs(200)).map_err(lost)?;
        let r = self.reply(self.seq)?;
        ok(&r, &[0])
    }
}
