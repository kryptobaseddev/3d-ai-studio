//! The files on a printer's USB drive or memory card: FTP, encrypted from the first byte.

use crate::{
    link::{FTPS, Printer, USER},
    tls::{Door, Wire, waits},
};
use openssl::ssl::{ShutdownResult, SslVersion};
use std::{
    fs::File,
    io::{self, Read, Write},
    net::TcpStream,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(30);
const BROKE: &str = "the connection broke while sending the file. Nothing was started. Try again";

enum Fail {
    /// for the person as it is
    Say(String),
    /// the printer's answer, or what broke
    Said(String),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        Self::Said(e.to_string())
    }
}

pub fn upload(p: &Printer, path: &str, remote: &str) -> Result<(), String> {
    match send(p, path, remote) {
        Ok(()) => Ok(()),
        Err(Fail::Say(why)) => Err(why),
        Err(Fail::Said(said)) => {
            if ["553", "452", "552"].iter().any(|c| said.starts_with(c)) {
                return Err(
                    "the printer could not save the file. Check that its USB drive or memory card is in, is not \
                            full, and is formatted as FAT32 or exFAT"
                        .into(),
                );
            }
            eprintln!("upload: {}", said.replace(&p.code, "[access code]"));
            Err(if said.starts_with("530") {
                "the printer did not accept the access code. Type it again in Printers".into()
            } else {
                BROKE.into()
            })
        }
    }
}

fn send(p: &Printer, path: &str, remote: &str) -> Result<(), Fail> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let (door, mut c) = enter(p)?;
    c.file(&door, remote, &mut file)?;
    c.ask("TYPE I", b"2")?;
    let said = c.ask(&format!("SIZE {remote}"), b"2")?;
    let got = said[3..].trim();
    if got.parse() == Ok(size) {
        return Ok(());
    }
    Err(Fail::Say(format!(
        "the printer received {got} of {size} bytes; nothing was started"
    )))
}

/// Signs in. The door is for the files that follow.
fn enter(p: &Printer) -> Result<(Door<'_>, Control), Fail> {
    // the older version, because the file must travel in the same session as the commands
    let door = p.door(FTPS, Some(SslVersion::TLS1_2)).map_err(Fail::Say)?;
    let wire = door.open(p.port(FTPS), WAIT).map_err(Fail::Say)?;
    let mut c = Control { wire, buf: vec![] };
    c.answer(b"2")?;
    let first = c.ask(&format!("USER {USER}"), b"23")?;
    if first.starts_with('3') {
        c.ask(&format!("PASS {}", p.code), b"2")?;
    }
    for x in ["PBSZ 0", "PROT P", "TYPE I"] {
        c.ask(x, b"2")?;
    }
    Ok((door, c))
}

/// What went wrong while looking at or fetching files, for a person.
fn why(p: &Printer, e: Fail) -> String {
    match e {
        Fail::Say(why) => why,
        Fail::Said(said) => {
            eprintln!("files: {}", said.replace(&p.code, "[access code]"));
            match said.get(..3) {
                Some("530") => "the printer did not accept the access code. Type it again in Printers".into(),
                Some("550") => "that file is not on the printer anymore".into(),
                _ => "the printer did not hand over its files. Try again in a minute".into(),
            }
        }
    }
}

/// A file on the printer: name, size, and when it was written as the printer says it ("Dec 30 12:00", or with the year).
pub type Found = (String, u64, String);

/// The files in these folders, a list for each. A folder that isn't there is empty.
pub fn list(p: &Printer, folders: &[&str]) -> Result<Vec<Vec<Found>>, String> {
    let go = || {
        let (door, mut c) = enter(p)?;
        let mut out = vec![];
        for f in folders {
            if c.ask(&format!("CWD {f}"), b"2").is_err() {
                out.push(vec![]);
                continue;
            }
            let mut said = vec![];
            let mut data = c.data(&door, "LIST")?;
            // an end without a goodbye is fine for a list
            let (most, mut part) = (4 << 20, [0; 1 << 14]);
            while let Ok(n @ 1..) = data.read(&mut part) {
                said.extend_from_slice(&part[..n]);
                if said.len() > most {
                    return Err(Fail::Say("there are too many files on the printer to show".into()));
                }
            }
            data.shutdown().ok();
            drop(data);
            c.answer(b"2")?;
            out.push(String::from_utf8_lossy(&said).lines().filter_map(row).collect());
        }
        Ok(out)
    };
    go().map_err(|e| why(p, e))
}

/// A line like `-rw-r--r-- 1 0 0 1234 Dec 30 12:00 a name.3mf`. Folders are left out.
fn row(line: &str) -> Option<Found> {
    let mut rest = line.trim_end();
    if !rest.starts_with('-') {
        return None;
    }
    let mut words = vec![];
    for _ in 0..8 {
        let (word, more) = rest.split_once(' ')?;
        words.push(word);
        rest = more.trim_start();
    }
    (!rest.is_empty()).then_some(())?;
    Some((rest.to_string(), words[4].parse().ok()?, words[5..].join(" ")))
}

/// Opens a file on the printer: its size, and what hands over the next piece of it until there is none.
pub fn fetch(p: &Printer, path: &str) -> Result<(u64, impl FnMut() -> Option<Vec<u8>> + Send + use<>), String> {
    let go = || {
        let (door, mut c) = enter(p)?;
        let said = c.ask(&format!("SIZE {path}"), b"2")?;
        let size = said[3..].trim().parse().map_err(|_| Fail::Said(said.clone()))?;
        let data = c.data(&door, &format!("RETR {path}"))?;
        Ok((size, c, data))
    };
    let (size, c, mut data) = go().map_err(|e| why(p, e))?;
    let mut block = vec![0; 1 << 16];
    let next = move || {
        let _with = &c; // it hangs up when the command line closes
        data.read(&mut block)
            .ok()
            .filter(|n| *n > 0)
            .map(|n| block[..n].to_vec())
    };
    Ok((size, next))
}

/// Takes files away for good.
pub fn delete(p: &Printer, paths: &[String]) -> Result<(), String> {
    let go = || {
        let (_door, mut c) = enter(p)?;
        paths
            .iter()
            .try_for_each(|f| c.ask(&format!("DELE {f}"), b"2").map(drop))
    };
    go().map_err(|e| why(p, e))
}

struct Control {
    wire: Wire,
    buf: Vec<u8>,
}

impl Control {
    fn ask(&mut self, what: &str, good: &[u8]) -> Result<String, Fail> {
        if what.contains(['\r', '\n']) {
            return Err(Fail::Said("a name can't have a line break".into()));
        }
        self.wire.write_all(format!("{what}\r\n").as_bytes())?;
        self.answer(good)
    }

    fn line(&mut self) -> Result<String, Fail> {
        loop {
            if let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=end).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_string());
            }
            let mut part = [0; 4096];
            match self.wire.read(&mut part)? {
                0 => return Err(Fail::Said("the printer hung up".into())),
                _ if self.buf.len() > 64 * 1024 => return Err(Fail::Said("the answer is too long".into())),
                n => self.buf.extend_from_slice(&part[..n]),
            }
        }
    }

    /// The printer's next answer. `good` holds the first digits that mean all is well.
    fn answer(&mut self, good: &[u8]) -> Result<String, Fail> {
        let mut said = self.line()?;
        if said.as_bytes().get(3) == Some(&b'-') {
            let code = said.get(..3).unwrap_or_default().to_string();
            loop {
                let next = self.line()?;
                if next.starts_with(&code) && next.as_bytes().get(3) != Some(&b'-') {
                    break;
                }
            }
            said.replace_range(3..4, " ");
        }
        if said.is_char_boundary(3) && said.len() >= 3 && good.contains(&said.as_bytes()[0]) {
            return Ok(said);
        }
        Err(Fail::Said(said))
    }

    /// A second connection, for what this command sends or gets.
    fn data(&mut self, door: &Door, what: &str) -> Result<Wire, Fail> {
        let said = self.ask("PASV", b"2")?;
        let nums: Vec<u16> = said[3..]
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect();
        let [.., _, _, _, _, hi @ 0..=255, lo @ 0..=255] = nums[..] else {
            return Err(Fail::Said(format!("no port in: {said}")));
        };
        // always the printer we are talking to, whatever address it names
        let mut to = self.wire.get_ref().peer_addr()?;
        to.set_port(hi << 8 | lo);
        let raw = TcpStream::connect_timeout(&to, WAIT)?;
        self.ask(what, b"1")?;
        let session = self.wire.ssl().session().map(|s| s.to_owned());
        door.wrap(raw, WAIT, session.as_deref()).map_err(Fail::Say)
    }

    fn file(&mut self, door: &Door, remote: &str, file: &mut File) -> Result<(), Fail> {
        let mut data = self.data(door, &format!("STOR {remote}"))?;
        let mut block = vec![0; 1 << 16];
        loop {
            match file.read(&mut block)? {
                0 => break,
                n => data.write_all(&block[..n])?,
            }
        }
        // say goodbye, or an H3C calls the file broken (426). Some printers never answer it
        waits(data.get_ref(), Duration::from_secs(3))?;
        if matches!(data.shutdown(), Ok(ShutdownResult::Sent)) {
            data.shutdown().ok();
        }
        drop(data);
        self.answer(b"2")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::row;

    #[test]
    fn lines_of_a_list() {
        let found = row("-rw-r--r--    1 0        0         1234567 Dec 30 12:00 my  tag (2).gcode.3mf\r");
        assert_eq!(
            found,
            Some(("my  tag (2).gcode.3mf".into(), 1_234_567, "Dec 30 12:00".into()))
        );
        assert_eq!(
            row("drwxr-xr-x    2 0        0            4096 Jan 01  1980 timelapse"),
            None
        );
        assert_eq!(row("total 12"), None);
    }
}
