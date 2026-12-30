//! Encrypted connections to a printer, each checked against the printer we know.
//!
//! Printers use their own certificates, which no computer trusts by default. We remember the certificate seen first,
//! check that it names the printer's serial number, and from then on refuse anything else. `Door::open` checks before
//! it hands the connection out, so the access code never reaches a stranger.

use openssl::{
    sha::sha256,
    ssl::{Ssl, SslContext, SslMethod, SslSessionRef, SslStream, SslVerifyMode, SslVersion},
};
use std::{
    collections::BTreeMap,
    io,
    net::{TcpStream, ToSocketAddrs},
    sync::Mutex,
    time::Duration,
};

pub type Wire = SslStream<TcpStream>;
/// Called with the remembered certificates after a new one is added.
pub type Save = Box<dyn Fn(&BTreeMap<String, String>) + Send + Sync>;

pub fn cant_reach(host: &str, why: impl std::fmt::Display) -> String {
    format!("could not reach the printer at {host}. Is it on, and on this network? ({why})")
}

/// Remembers one certificate for each port.
pub struct Identity {
    serial: String,
    pins: Mutex<BTreeMap<String, String>>,
    save: Option<Save>,
}

impl Identity {
    pub fn new(serial: &str, pins: BTreeMap<String, String>, save: Option<Save>) -> Self {
        Self {
            serial: serial.into(),
            pins: Mutex::new(pins),
            save,
        }
    }

    fn check(&self, port: u16, der: &[u8]) -> Result<(), String> {
        let got: String = sha256(der).iter().map(|b| format!("{b:02x}")).collect();
        let now = {
            let mut pins = self.pins.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(known) = pins.get(&port.to_string()).filter(|k| !k.is_empty()) {
                return if *known == got {
                    Ok(())
                } else {
                    Err(
                        "the device at this address is not the printer you saved. If you reset or replaced the \
                         printer, save it again"
                            .into(),
                    )
                };
            }
            let name = self.serial.as_bytes();
            if name.is_empty() || !der.windows(name.len()).any(|w| w == name) {
                return Err("the device at this address does not match that serial number".into());
            }
            pins.insert(port.to_string(), got);
            pins.clone()
        };
        if let Some(save) = &self.save {
            save(&now);
        }
        Ok(())
    }
}

/// Connects, without any check of who answers. `reach` is how long to wait for an answer, `hello` for the introduction.
pub fn plain(host: &str, port: u16, reach: Duration) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no such address");
    for a in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&a, reach) {
            Ok(s) => {
                s.set_nodelay(true).ok();
                return Ok(s);
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub fn waits(s: &TcpStream, t: Duration) -> io::Result<()> {
    s.set_read_timeout(Some(t))?;
    s.set_write_timeout(Some(t))
}

/// The certificate check is ours (`Identity`), so OpenSSL's own is off.
pub fn context(newest: Option<SslVersion>) -> Result<SslContext, openssl::error::ErrorStack> {
    let mut c = SslContext::builder(SslMethod::tls_client())?;
    c.set_verify(SslVerifyMode::NONE);
    c.set_min_proto_version(Some(SslVersion::TLS1_2))?;
    c.set_max_proto_version(newest)?;
    Ok(c.build())
}

/// A way to open checked connections to one port of one printer.
pub struct Door<'a> {
    pub host: &'a str,
    pub ident: &'a Identity,
    /// which remembered certificate must match
    pub pin: u16,
    ctx: SslContext,
}

impl<'a> Door<'a> {
    pub fn new(host: &'a str, ident: &'a Identity, pin: u16, newest: Option<SslVersion>) -> Result<Self, String> {
        let ctx = context(newest).map_err(|e| e.to_string())?;
        Ok(Self { host, ident, pin, ctx })
    }

    pub fn open(&self, port: u16, wait: Duration) -> Result<Wire, String> {
        let raw = plain(self.host, port, wait.min(Duration::from_secs(10))).map_err(|e| cant_reach(self.host, e))?;
        self.wrap(raw, wait, None)
    }

    /// `again` picks up an earlier session of this same door, which file sending needs.
    #[allow(unsafe_code)]
    pub fn wrap(&self, raw: TcpStream, wait: Duration, again: Option<&SslSessionRef>) -> Result<Wire, String> {
        waits(&raw, wait).map_err(|e| cant_reach(self.host, e))?;
        let mut ssl = Ssl::new(&self.ctx).map_err(|e| e.to_string())?;
        if let Some(s) = again {
            // SAFETY: the session must come from the same context; the one caller (ftp.rs) uses one door for both
            unsafe { ssl.set_session(s) }.map_err(|e| e.to_string())?;
        }
        let mut s = SslStream::new(ssl, raw).map_err(|e| e.to_string())?;
        s.connect().map_err(|e| cant_reach(self.host, e))?;
        let der = s
            .ssl()
            .peer_certificate()
            .and_then(|c| c.to_der().ok())
            .unwrap_or_default();
        self.ident.check(self.pin, &der)?;
        Ok(s)
    }
}

/// Did this only take too long?
pub fn late(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}
