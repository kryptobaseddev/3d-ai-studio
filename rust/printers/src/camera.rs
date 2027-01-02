//! JPEG pictures from a printer's camera, one after another. The A1 family sends them ready-made; the H family sends
//! video (`video.rs`).

use crate::{
    link::{CAM, Link, RTSP, USER},
    tls::{Wire, late},
    video,
};
use std::{
    io::{Read, Write},
    time::Duration,
};
use studio3d_spools::machines::machine;

const MOST: usize = 10 * 1024 * 1024;

pub enum Pictures {
    Ready(Wire),
    Video(video::Pictures),
}

/// Reads this many bytes. `quiet` is what to say when nothing comes.
pub fn exactly(w: &mut Wire, n: usize, quiet: &str) -> Result<Vec<u8>, String> {
    let (mut buf, mut at) = (vec![0; n], 0);
    while at < n {
        match w.read(&mut buf[at..]) {
            Ok(0) => return Err("the printer closed the connection. Check the access code".into()),
            Ok(got) => at += got,
            Err(e) if late(&e) => return Err(quiet.into()),
            Err(e) => return Err(format!("the printer stopped answering ({e})")),
        }
    }
    Ok(buf)
}

pub fn open(link: &Link, model: &str) -> Result<Pictures, String> {
    let p = link.printer();
    let wait = Duration::from_secs(10);
    if machine(model).is_some_and(|m| m.stills) {
        let mut w = p.wire(CAM, wait)?;
        let mut hello = Vec::with_capacity(80);
        [0x40_u32, 0x3000, 0, 0]
            .iter()
            .for_each(|x| hello.extend(x.to_le_bytes()));
        for s in [USER, &p.code] {
            let mut field = [0; 32];
            field.iter_mut().zip(s.bytes()).for_each(|(to, b)| *to = b);
            hello.extend(field);
        }
        w.write_all(&hello)
            .map_err(|e| format!("the camera stopped answering ({e})"))?;
        return Ok(Pictures::Ready(w));
    }
    if link.summary()["rtsp"].is_null() {
        return Err(
            "this printer is not sharing its camera on the local network. On its screen, open Settings, then \
                    Network, and turn on LAN Only Liveview. Bambu's own apps keep working"
                .into(),
        );
    }
    let stream = video::Rtsp::open(&p.host, RTSP, USER, &p.code, || p.wire(RTSP, wait))?;
    video::pictures(stream, 8, Duration::from_secs(20)).map(Pictures::Video)
}

impl Pictures {
    pub fn picture(&mut self) -> Result<Vec<u8>, String> {
        let w = match self {
            Self::Video(v) => return v.picture(),
            Self::Ready(w) => w,
        };
        loop {
            let quiet = "the camera stopped answering (timed out)";
            let head = exactly(w, 16, quiet)?;
            let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
            if !(1..=MOST).contains(&n) {
                return Err("the camera sent something unexpected".into());
            }
            let img = exactly(w, n, quiet)?;
            if img.starts_with(b"\xff\xd8") {
                return Ok(img);
            }
        }
    }
}
