//! Video from printers that send RTSP (the H family): our own small client over the checked connection.
//!
//! ffmpeg only turns the video into pictures. It never sees the access code or talks to the printer, because it can't
//! check the printer's certificate, and some versions follow the printer's own address around our check.

use crate::tls::Wire;
use openssl::{base64, hash::MessageDigest};
use regex::Regex;
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    process::{Child, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{Sender, channel},
    },
    thread,
    time::Duration,
};

const MOST: usize = 10 * 1024 * 1024;
const START: [u8; 4] = [0, 0, 0, 1];
const ODD: &str = "the camera sent something unexpected";

/// One H.264 stream, carried inside the RTSP connection itself.
pub struct Rtsp {
    wire: Wire,
    buf: Vec<u8>,
    user: String,
    code: String,
    seq: u32,
    count: u32,
    ask: Option<(String, HashMap<String, String>)>,
    /// what a decoder must know before the first picture
    params: Vec<Vec<u8>>,
    channel: u8,
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("a fixed pattern")
}

fn stopped(e: impl std::fmt::Display) -> String {
    format!("the camera stopped answering ({e})")
}

fn md5(s: &str) -> String {
    openssl::hash::hash(MessageDigest::md5(), s.as_bytes())
        .map(|d| d.iter().map(|b| format!("{b:02x}")).collect())
        .unwrap_or_default()
}

struct Answer {
    status: u16,
    head: HashMap<String, String>,
    body: Vec<u8>,
}

impl Rtsp {
    pub fn open(
        host: &str,
        port: u16,
        user: &str,
        code: &str,
        connect: impl Fn() -> Result<Wire, String>,
    ) -> Result<Self, String> {
        let base = format!("rtsps://{host}:{port}");
        let mut path = "/streaming/live/1".to_string();
        let mut last = 0;
        for _ in 0..3 {
            let mut me = Self {
                wire: connect()?,
                buf: vec![],
                user: user.into(),
                code: code.into(),
                seq: 0,
                count: 0,
                ask: None,
                params: vec![],
                channel: 0,
            };
            let url = format!("{base}{path}");
            let a = me.request("DESCRIBE", &url, "Accept: application/sdp\r\n")?;
            last = a.status;
            if matches!(last, 301 | 302 | 303 | 307 | 308) {
                // only the path is taken over: the connection stays with the printer whose certificate we checked
                let to = a.head.get("location").map_or("", String::as_str);
                path = format!("/{}", re(r"^\w+://[^/]*/?").replace(to, "").trim_start_matches('/'));
                continue;
            }
            if last != 200 {
                break;
            }
            me.play(&base, &url, &String::from_utf8_lossy(&a.body))?;
            return Ok(me);
        }
        Err(format!("the camera answered with error {last}"))
    }

    fn play(&mut self, base: &str, url: &str, sdp: &str) -> Result<(), String> {
        let media = sdp.find("m=video").map_or("", |at| &sdp[at..]);
        let media = media.find("\nm=").map_or(media, |end| &media[..end]);
        if !media.to_uppercase().contains("H264/") {
            return Err("the camera uses a video format we don't know yet".into());
        }
        if let Some(p) = re(r"sprop-parameter-sets=([^;\s]+)").captures(media) {
            for x in p[1].split(',').filter(|x| !x.is_empty()) {
                let whole = format!("{x}{}", "=".repeat((4 - x.len() % 4) % 4));
                self.params.push(base64::decode_block(&whole).map_err(|_| ODD)?);
            }
        }
        let track = re(r"a=control:(\S+)")
            .captures(media)
            .map_or(String::new(), |c| c[1].to_string());
        let track = re(r"^\w+://[^/]*").replace(&track, "").to_string();
        let to = match track.as_str() {
            "" | "*" => url.trim_end_matches('/').to_string(),
            t if t.starts_with('/') => format!("{base}{t}"),
            t => format!("{}/{t}", url.trim_end_matches('/')),
        };
        let a = self.request("SETUP", &to, "Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n")?;
        let session = a
            .head
            .get("session")
            .and_then(|s| s.split(';').next())
            .filter(|s| !s.is_empty());
        let (200, Some(session)) = (a.status, session) else {
            return Err(format!("the camera did not start (error {})", a.status));
        };
        let transport = a.head.get("transport").map_or("", String::as_str);
        self.channel = re(r"interleaved=(\d+)")
            .captures(transport)
            .and_then(|c| c[1].parse().ok())
            .unwrap_or(0);
        let a = self.request("PLAY", url, &format!("Session: {session}\r\nRange: npt=0.000-\r\n"))?;
        if a.status != 200 {
            return Err(format!("the camera did not start (error {})", a.status));
        }
        Ok(())
    }

    fn fill(&mut self, n: usize) -> Result<(), String> {
        let mut part = [0; 65536];
        while self.buf.len() < n {
            match self.wire.read(&mut part).map_err(stopped)? {
                0 => return Err("the camera closed the connection".into()),
                got => self.buf.extend_from_slice(&part[..got]),
            }
        }
        Ok(())
    }

    fn take(&mut self, n: usize) -> Result<Vec<u8>, String> {
        self.fill(n)?;
        Ok(self.buf.drain(..n).collect())
    }

    fn auth(&mut self, method: &str, url: &str) -> String {
        let Some((kind, d)) = &self.ask else {
            return String::new();
        };
        let (user, code) = (&self.user, &self.code);
        if kind == "basic" {
            let both = base64::encode_block(format!("{user}:{code}").as_bytes());
            return format!("Authorization: Basic {both}\r\n");
        }
        let get = |k: &str| d.get(k).map_or("", String::as_str);
        let (realm, nonce) = (get("realm"), get("nonce"));
        let (ha1, ha2) = (md5(&format!("{user}:{realm}:{code}")), md5(&format!("{method}:{url}")));
        let (mut extra, mut mid) = (String::new(), nonce.to_string());
        if get("qop").contains("auth") {
            self.count += 1;
            extra = format!(r#", qop=auth, nc={:08x}, cnonce="studio3d""#, self.count);
            mid = format!("{nonce}:{:08x}:studio3d:auth", self.count);
        }
        if let Some(o) = d.get("opaque") {
            extra += &format!(r#", opaque="{o}""#);
        }
        let response = md5(&format!("{ha1}:{mid}:{ha2}"));
        format!(
            "Authorization: Digest username=\"{user}\", realm=\"{realm}\", nonce=\"{nonce}\", uri=\"{url}\", response=\"{response}\"{extra}\r\n"
        )
    }

    fn request(&mut self, method: &str, url: &str, extra: &str) -> Result<Answer, String> {
        let first = self.once(method, url, extra)?;
        if first.0.status != 401 {
            return Ok(first.0);
        }
        let asks = first.1;
        if let Some(best) = asks
            .iter()
            .find(|a| a.to_lowercase().starts_with("digest"))
            .or(asks.first())
        {
            let kind = best.split_whitespace().next().unwrap_or("").to_lowercase();
            let fields = re(r#"(\w+)=(?:"([^"]*)"|([^\s,]+))"#)
                .captures_iter(best)
                .map(|c| {
                    let v = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
                    (c[1].to_lowercase(), v.to_string())
                })
                .collect();
            self.ask = Some((kind, fields));
            let second = self.once(method, url, extra)?.0;
            if second.status != 401 {
                return Ok(second);
            }
        }
        Err("the camera refused the access code. Check it on the printer's screen".into())
    }

    /// One question and its answer, with the ways to sign in that it names.
    fn once(&mut self, method: &str, url: &str, extra: &str) -> Result<(Answer, Vec<String>), String> {
        self.seq += 1;
        let auth = self.auth(method, url);
        let ask = format!(
            "{method} {url} RTSP/1.0\r\nCSeq: {}\r\nUser-Agent: studio3d\r\n{auth}{extra}\r\n",
            self.seq
        );
        self.wire.write_all(ask.as_bytes()).map_err(stopped)?;
        loop {
            self.fill(4)?; // video may already be arriving between the answers
            if self.buf[0] != b'$' {
                break;
            }
            let n = usize::from(u16::from_be_bytes([self.buf[2], self.buf[3]]));
            self.take(4 + n)?;
        }
        let end = loop {
            if let Some(at) = self.buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
            if self.buf.len() > 65536 {
                return Err(ODD.into());
            }
            self.fill(self.buf.len() + 1)?;
        };
        let text = String::from_utf8_lossy(&self.take(end)?).trim().to_string();
        let mut lines = text.split("\r\n");
        let status = re(r"^RTSP/\d\.\d (\d{3})")
            .captures(lines.next().unwrap_or(""))
            .and_then(|c| c[1].parse().ok())
            .ok_or(ODD)?;
        let (mut head, mut asks) = (HashMap::new(), vec![]);
        for (k, v) in lines.filter_map(|l| l.split_once(':')) {
            let (k, v) = (k.trim().to_lowercase(), v.trim().to_string());
            if k == "www-authenticate" {
                asks.push(v.clone());
            }
            head.insert(k, v);
        }
        let size = head
            .get("content-length")
            .map_or(Ok(0), |n| n.parse::<usize>())
            .map_err(|_| ODD)?;
        if size > 1_000_000 {
            return Err(ODD.into());
        }
        let body = self.take(size)?;
        Ok((Answer { status, head, body }, asks))
    }

    /// Hands on raw H.264, piece by piece, until something ends it.
    fn video(&mut self, mut give: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
        for p in std::mem::take(&mut self.params) {
            give(&[&START, p.as_slice()].concat())?;
        }
        let mut part: Vec<u8> = vec![];
        loop {
            self.fill(4)?;
            if self.buf[0] != b'$' {
                // an answer to an earlier request; skip to the next packet
                let at = self.buf.iter().position(|b| *b == b'$').unwrap_or(self.buf.len());
                self.buf.drain(..at);
                continue;
            }
            let head = self.take(4)?;
            let rtp = self.take(usize::from(u16::from_be_bytes([head[2], head[3]])))?;
            if head[1] != self.channel || rtp.len() < 14 {
                continue;
            }
            let Some(data) = payload(&rtp).filter(|d| d.len() >= 2) else {
                continue;
            };
            match data[0] & 31 {
                0..24 => give(&[&START, data].concat())?,
                24 => {
                    // several small ones in one packet
                    let mut rest = &data[1..];
                    while let [hi, lo, more @ ..] = rest {
                        let n = usize::from(u16::from_be_bytes([*hi, *lo])).min(more.len());
                        give(&[&START, &more[..n]].concat())?;
                        rest = &more[n..];
                    }
                }
                28 => {
                    // one large one over several packets
                    if data[1] & 128 != 0 {
                        part = [START.as_slice(), &[data[0] & 0xE0 | data[1] & 31]].concat();
                    }
                    if !part.is_empty() {
                        part.extend_from_slice(&data[2..]);
                        if data[1] & 64 != 0 {
                            give(&std::mem::take(&mut part))?;
                        } else if part.len() > MOST {
                            return Err(ODD.into());
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// What an RTP packet carries.
fn payload(rtp: &[u8]) -> Option<&[u8]> {
    let mut at = 12 + 4 * usize::from(rtp[0] & 15);
    if rtp[0] & 16 != 0 {
        at += 4 + 4 * usize::from(u16::from_be_bytes([*rtp.get(at + 2)?, *rtp.get(at + 3)?]));
    }
    let end = if rtp[0] & 32 != 0 {
        rtp.len().checked_sub(usize::from(*rtp.last()?))?
    } else {
        rtp.len()
    };
    rtp.get(at..end)
}

/// JPEG pictures, one after another, until dropped.
pub struct Pictures {
    ffmpeg: Arc<Mutex<Child>>,
    out: ChildStdout,
    buf: Vec<u8>,
    camera: TcpStream,
    why: Arc<Mutex<Option<String>>>,
    /// dropped or used at the first picture: the camera is not late any more
    waiting: Option<Sender<()>>,
    any: bool,
}

pub fn pictures(mut stream: Rtsp, per_second: u32, wait: Duration) -> Result<Pictures, String> {
    let rate = format!("fps={per_second}");
    #[rustfmt::skip]
    let args = ["-loglevel", "error", "-probesize", "200000", "-fflags", "nobuffer", "-flags", "low_delay", "-f", "h264", "-i", "-",
                "-vf", &rate, "-q:v", "4", "-f", "image2pipe", "-c:v", "mjpeg", "-"];
    let mut ffmpeg = Command::new("ffmpeg")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "install ffmpeg to see this printer's camera")?;
    let (Some(mut to), Some(out)) = (ffmpeg.stdin.take(), ffmpeg.stdout.take()) else {
        return Err("the camera did not start".into());
    };
    let ffmpeg = Arc::new(Mutex::new(ffmpeg));
    let camera = stream.wire.get_ref().try_clone().map_err(stopped)?;
    let why = Arc::new(Mutex::new(None));
    let (told, late) = (why.clone(), ffmpeg.clone());
    thread::spawn(move || {
        let end = stream.video(|piece| to.write_all(piece).and_then(|()| to.flush()).map_err(stopped));
        if let (Err(e), Ok(mut w)) = (end, told.lock()) {
            *w = Some(e);
        }
    });
    let (waiting, started) = channel::<()>();
    thread::spawn(move || {
        // a camera that connects and then sends nothing
        if started.recv_timeout(wait) == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            && let Ok(mut f) = late.lock()
        {
            f.kill().ok();
        }
    });
    Ok(Pictures {
        ffmpeg,
        out,
        buf: vec![],
        camera,
        why,
        waiting: Some(waiting),
        any: false,
    })
}

impl Pictures {
    pub fn picture(&mut self) -> Result<Vec<u8>, String> {
        let mut part = vec![0; 65536];
        loop {
            while let Some(end) = self.buf.windows(2).position(|w| w == b"\xff\xd9") {
                let img: Vec<u8> = self.buf.drain(..end + 2).collect();
                if img.starts_with(b"\xff\xd8") {
                    (self.waiting, self.any) = (None, true);
                    return Ok(img);
                }
            }
            match self.out.read(&mut part) {
                Ok(n) if n > 0 && self.buf.len() <= MOST => self.buf.extend_from_slice(&part[..n]),
                _ => {
                    let why = self.why.lock().ok().and_then(|w| w.clone());
                    let plain = if self.any {
                        "the camera stopped"
                    } else {
                        "the camera did not send a picture in time"
                    };
                    return Err(why.unwrap_or_else(|| plain.into()));
                }
            }
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.waiting = None;
        self.camera.shutdown(Shutdown::Both).ok();
        if let Ok(mut f) = self.ffmpeg.lock() {
            f.kill().ok();
            f.wait().ok();
        }
    }
}
