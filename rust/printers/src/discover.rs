//! Finds printers without typing.
//!
//! Two ways at once. Printers announce themselves every few seconds, with their name. They also show a certificate
//! holding their serial number to anyone who connects, before any password, so asking each address on the home network
//! finds them where announcements do not arrive, such as inside Docker.

use crate::{link::MQTT, tls};
use openssl::ssl::{Ssl, SslStream};
use serde_json::{Value, json};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::{BTreeSet, HashMap},
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use studio3d_spools::{Res, no, py};

fn by_serial(serial: &str) -> Option<&'static str> {
    match serial.get(..3)? {
        "32X" => Some("h3c"),
        "039" => Some("a1"),
        _ => None,
    }
}

/// The certificate's own name. The issuer's comes first, so the last one that looks like a serial wins.
fn serial(der: &[u8]) -> Option<String> {
    let mark = [6, 3, 0x55, 4, 3];
    let mut names = (0..der.len()).filter_map(|i| {
        let rest = der[i..].strip_prefix(&mark)?;
        let [12 | 19, n, name @ ..] = rest else {
            return None;
        };
        let name = &name[..usize::from(*n).min(name.len())];
        // 15 characters on the A1, 18 on the H3C
        let fits = (15..=18).contains(&name.len()) && name.iter().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase());
        fits.then(|| String::from_utf8_lossy(name).to_string())
    });
    names.next_back()
}

/// Asks one address what it is. Sends no password. None when it is not a Bambu printer.
///
/// `reach` is how long to wait for anything to answer; `timeout` how long the printer then has to introduce itself.
/// An A1 needs a second or two for that, more when busy.
pub fn identify(host: &str, port: u16, timeout: Duration, reach: Duration) -> Option<Value> {
    let raw = tls::plain(host, port, reach).ok()?;
    tls::waits(&raw, timeout).ok()?;
    let ctx = tls::context(None).ok()?;
    let ssl = Ssl::new(&ctx).ok()?;
    let mut s = SslStream::new(ssl, raw).ok()?;
    s.connect().ok()?;
    let serial = serial(&s.ssl().peer_certificate()?.to_der().ok()?)?;
    let model = by_serial(&serial);
    let name = model.map_or_else(|| "Bambu printer".into(), str::to_uppercase);
    Some(
        json!({"name": name, "serial": serial, "host": host, "model": model, "model_code": serial[..3], "network_mode": null}),
    )
}

fn at_home(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local(),
    }
}

/// Identifies the printer at an address a person typed.
pub fn at(host: &str) -> Res {
    let Ok(ip) = host.trim().parse::<IpAddr>() else {
        return no("an IP address looks like 192.168.1.50");
    };
    if !at_home(ip) {
        return no("that is not an address on your home network");
    }
    match identify(&ip.to_string(), MQTT, Duration::from_secs(6), Duration::from_secs(3)) {
        Some(p) => Ok(p),
        None => no(format!(
            "no Bambu printer answered at {ip}. Check that it is on, and that the address on its screen is the same"
        )),
    }
}

/// Every other address on the networks these are on.
fn neighbors(own: impl Iterator<Item = String>) -> BTreeSet<Ipv4Addr> {
    own.filter_map(|h| h.parse::<Ipv4Addr>().ok())
        .filter(|ip| at_home((*ip).into()) && !ip.is_loopback())
        .flat_map(|ip| {
            let [a, b, c, _] = ip.octets();
            (1..255).map(move |d| Ipv4Addr::new(a, b, c, d))
        })
        .collect()
}

fn sweep(hints: &[String]) -> Vec<Value> {
    // inside a container our own address is not on the home network
    let own = (!Path::new("/.dockerenv").exists())
        .then(|| {
            let s = UdpSocket::bind("0.0.0.0:0").ok()?;
            s.connect("192.0.2.1:9").ok()?; // picks a route; sends nothing
            Some(s.local_addr().ok()?.ip().to_string())
        })
        .flatten();
    let set = std::env::var("STUDIO3D_LAN_IP").ok();
    let hosts = neighbors(own.into_iter().chain(set).chain(hints.iter().cloned()));
    let (todo, found) = (Mutex::new(hosts.into_iter()), Mutex::new(vec![]));
    thread::scope(|s| {
        for _ in 0..64 {
            s.spawn(|| {
                loop {
                    let Some(ip) = todo.lock().ok().and_then(|mut t| t.next()) else {
                        return;
                    };
                    let one = identify(&ip.to_string(), MQTT, Duration::from_secs(6), Duration::from_secs(1));
                    if let (Some(p), Ok(mut f)) = (one, found.lock()) {
                        f.push(p);
                    }
                }
            });
        }
    });
    found.into_inner().unwrap_or_default()
}

/// Reads one announcement.
pub fn parse(data: &[u8], sender: &str) -> Option<Value> {
    let data = String::from_utf8_lossy(data);
    let h: HashMap<String, &str> = data
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim()))
        .collect();
    let get = |k: &str| h.get(k).copied();
    let kind = get("nt").or(get("st")).unwrap_or("").to_lowercase();
    let serial = get("usn").filter(|s| !s.is_empty())?;
    if !kind.contains("bambulab") {
        return None;
    }
    let code = get("devmodel.bambu.com").unwrap_or("");
    let model = match code {
        "N10" | "N10-V2" => Some("h3c"),
        "N2S" => Some("a1"),
        _ => None,
    };
    let name = get("devname.bambu.com")
        .filter(|s| !s.is_empty())
        .unwrap_or("Bambu printer");
    Some(
        json!({"name": name, "serial": serial, "host": sender, "model": model, "model_code": code,
                "network_mode": get("devconnect.bambu.com")}),
    )
}

fn ear(port: u16) -> Option<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    s.set_reuse_address(true).ok()?;
    #[cfg(unix)]
    s.set_reuse_port(true).ok(); // Bambu Studio may be listening too
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into()).ok()?;
    let s = UdpSocket::from(s);
    // when this fails, broadcasts still arrive
    s.join_multicast_v4(&Ipv4Addr::new(239, 255, 255, 250), &Ipv4Addr::UNSPECIFIED)
        .ok();
    s.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
    Some(s)
}

/// Hears announcements for a while. Nothing when another program holds the ports.
fn listen(time: Duration) -> Vec<Value> {
    let ears: Vec<UdpSocket> = [2021, 1990].into_iter().filter_map(ear).collect();
    let (mut found, end, mut data) = (vec![], Instant::now() + time, [0; 4096]);
    while !ears.is_empty() && Instant::now() < end {
        for s in &ears {
            if let Ok((n, from)) = s.recv_from(&mut data) {
                found.extend(parse(&data[..n], &from.ip().to_string()));
            }
        }
    }
    found
}

/// Both ways together. An announcement wins, because it carries the name the person chose.
fn together(swept: Vec<Value>, heard: Vec<Value>) -> Value {
    let mut by: HashMap<String, Value> = HashMap::new();
    for mut p in swept.into_iter().chain(heard) {
        let serial = py::text(&p["serial"]);
        if p["model"].is_null() {
            p["model"] = json!(by_serial(&serial));
        }
        by.insert(serial, p);
    }
    let mut all: Vec<Value> = by.into_values().collect();
    all.sort_by_key(|p| (py::text(&p["name"]), py::text(&p["serial"])));
    all.into()
}

pub fn find(hints: &[String]) -> Value {
    thread::scope(|s| {
        let swept = s.spawn(|| sweep(hints));
        let heard = listen(Duration::from_secs(6));
        together(swept.join().unwrap_or_default(), heard)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_announcement_wins_over_the_sweep() {
        let serial = "32X000000000000";
        let swept = json!({"name": "H3C", "serial": serial, "host": "192.168.7.40", "model": "h3c"});
        let heard = json!({"name": "Big One", "serial": serial, "host": "192.168.7.40", "model": null});
        let got = together(vec![swept], vec![heard]);
        assert_eq!(
            got,
            json!([{"name": "Big One", "serial": serial, "host": "192.168.7.40", "model": "h3c"}])
        );
    }

    #[test]
    fn only_home_networks_are_asked() {
        let near = neighbors(
            ["192.168.7.2", "192.168.7.9", "8.8.8.8", "127.0.0.1", "x"]
                .map(String::from)
                .into_iter(),
        );
        assert_eq!(
            (near.len(), near.contains(&Ipv4Addr::new(192, 168, 7, 40))),
            (254, true)
        );
        for bad in ["8.8.8.8", "printer; rm", "1.2.3"] {
            assert!(at(bad).is_err());
        }
    }
}
