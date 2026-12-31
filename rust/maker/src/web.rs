//! Asking a service on the internet. Nothing is ever sent twice by itself: a lost answer may already have cost something.

use serde_json::Value;
use std::{io, time::Duration};
use ureq::{
    Agent, Body,
    http::{Request, Response},
    tls::{RootCerts, TlsConfig},
};

const MOST: u64 = 20 << 20;

pub enum Lost {
    /// it couldn't be reached, or fell silent
    Away(String),
    /// it answered with something that can't be read
    Garbled,
}

impl From<ureq::Error> for Lost {
    fn from(e: ureq::Error) -> Self {
        Self::Away(match e {
            ureq::Error::Timeout(_) => "no answer in time".into(),
            ureq::Error::Io(e) => e.kind().to_string(),
            _ => "connection failed".into(), // its words can hold the address
        })
    }
}

impl From<io::Error> for Lost {
    fn from(e: io::Error) -> Self {
        Self::Away(e.kind().to_string())
    }
}

fn agent(seconds: u64, hops: u32) -> Agent {
    let slow = Some(Duration::from_secs(seconds));
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder()
        .tls_config(tls)
        .user_agent("studio3d")
        .http_status_as_error(false)
        .max_redirects(hops)
        .max_redirects_will_error(false)
        .max_idle_connections(0) // a new connection each time, so none has gone stale
        .timeout_resolve(slow)
        .timeout_connect(slow)
        .timeout_send_body(slow)
        .timeout_recv_response(slow)
        .timeout_per_read(slow)
        .build()
        .into()
}

/// The status and the body. Redirects are not followed, because the key would go along.
pub fn ask(
    method: &str,
    url: &str,
    heads: &[(&str, &str)],
    body: Option<&Value>,
    seconds: u64,
) -> Result<(u16, Vec<u8>), Lost> {
    let mut r = Request::builder().method(method).uri(url);
    for (k, v) in heads {
        r = r.header(*k, *v);
    }
    let sent = body.map(Value::to_string).unwrap_or_default();
    let wrong = |_| Lost::Away("bad address".into());
    let agent = agent(seconds, 0);
    let mut answer = if body.is_some() {
        agent.run(r.header("Content-Type", "application/json").body(sent).map_err(wrong)?)?
    } else {
        agent.run(r.body(()).map_err(wrong)?)?
    };
    let status = answer.status().as_u16();
    let got = answer.body_mut().with_config().limit(MOST).read_to_vec()?;
    Ok((status, got))
}

/// The whole answer, to be read as it comes in. For services whose answer is a stream.
pub fn post(url: &str, heads: &[(&str, &str)], body: &Value, seconds: u64) -> Result<Response<Body>, Lost> {
    let mut r = Request::builder()
        .method("POST")
        .uri(url)
        .header("Content-Type", "application/json");
    for (k, v) in heads {
        r = r.header(*k, *v);
    }
    let r = r.body(body.to_string()).map_err(|_| Lost::Away("bad address".into()))?;
    Ok(agent(seconds, 0).run(r)?)
}

pub fn json(body: &[u8]) -> Result<Value, Lost> {
    serde_json::from_slice(body).map_err(|_| Lost::Garbled)
}

/// A file from a signed address: no key goes along.
pub fn open(url: &str) -> Result<Response<Body>, Lost> {
    Ok(agent(120, 10).get(url).call()?)
}
