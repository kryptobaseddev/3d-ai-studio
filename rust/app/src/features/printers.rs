//! Saved printers: how they are doing now, the camera, and everyday controls.

use super::word;
use crate::{
    App, Desk, Heads, Reply, Request, Said,
    agents::{Call, Out, picture},
    each, file_name, need, some,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use studio3d_chat::shop;
use studio3d_printers::{camera, link::Link, report};
use studio3d_spools::{
    Fail, Res, no,
    py::{Obj, at, float, int, or_text, text, truthy},
};

/// Server-sent events: the printer's summary, each time it changes.
fn live(desk: &Desk, name: &str) -> Res<Reply> {
    let all = desk.app.printers();
    let link = all.link(name)?;
    let (name, mut seen, mut over) = (name.to_string(), -1, false);
    let next = move || {
        if over {
            return None; // the page comes back, which opens the connection again
        }
        seen = link.wait_change(seen, Duration::from_secs(25)) as i64;
        let mut said = Obj::from_iter([("name".into(), json!(name))]);
        said.extend(all.summary(&name).ok()?.as_object().cloned().unwrap_or_default());
        over = !link.online();
        Some(format!("data: {}\n\n", Value::from(said)).into_bytes())
    };
    Ok(Reply::Stream(Box::new(next), Heads::of("text/event-stream")))
}

/// A moving picture for an <img>. The first one is taken before the answer, so a camera that won't start is an error.
fn video(desk: &Desk, name: &str) -> Res<Reply> {
    let all = desk.app.printers();
    let mut film = camera::open(&*all.link(name)?, &all.model(name)?).map_err(Fail::Printer)?;
    let mut first = Some(film.picture().map_err(Fail::Printer)?);
    let next = move || {
        let img = first.take().or_else(|| film.picture().ok())?;
        let mut part = format!(
            "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
            img.len()
        )
        .into_bytes();
        part.extend(img);
        part.extend(b"\r\n");
        Some(part)
    };
    Ok(Reply::Stream(
        Box::new(next),
        Heads::of("multipart/x-mixed-replace; boundary=frame"),
    ))
}

pub fn remove(desk: &Desk, name: &str) -> Res {
    let r = desk.ask("printer.remove_printer", json!({"name": name}))?;
    super::told(desk, "notices.removed", json!({"printer": name}));
    Ok(r)
}

/// The printer must accept the access code first, or nothing changes.
fn save(desk: &Desk, d: &Value) -> Res {
    let name = text(need(d, "name")?).trim().to_string();
    let all = desk.ask("printer.list_printers", json!({}))?;
    if each(&all).any(|p| p["name"] == name.as_str()) {
        return no(format!("you already have a printer called {name}. Pick another name"));
    }
    let mut a = json!({"name": name});
    for k in ["model", "host", "serial", "access_code"] {
        a[k] = need(d, k)?.clone();
    }
    let r = desk.ask("printer.save_printer", a)?;
    if let Err(e) = desk.ask("printer.read", json!({"name": name, "what": "status"})) {
        remove(desk, &name)?;
        return Err(e);
    }
    Ok(r)
}

/// What the printer says, for whoever looks into a problem. Serial, codes, network, tags and names are left out.
pub fn safe_report(desk: &Desk, name: &str) -> Res<(String, String)> {
    let all = desk.app.printers();
    let (p, model) = (all.get(name)?, all.model(name)?);
    let hidden = ["serial", "access_code", "host"].map(|k| or_text(&p[k]));
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    Ok((model, report::safe(&all.link(name)?.raw(), &hidden)))
}

fn snapshot(desk: &Desk, name: &str, file: &str) -> Res<PathBuf> {
    let job = desk.out.join("camera");
    fs::create_dir_all(&job)?;
    let to = job.join(file);
    desk.ask("printer.read", json!({"name": name, "what": "camera", "save_path": to}))?;
    Ok(to)
}

fn read(desk: &Desk, d: &Value) -> Res {
    let (what, name) = (need(d, "what")?, text(need(d, "name")?));
    if what == "camera" {
        snapshot(desk, &name, "camera.jpg")?;
        return Ok(json!({"image": "/files/camera/camera.jpg"}));
    }
    desk.ask("printer.read", json!({"name": name, "what": what}))
}

/// A person asks Claude to look at the plate. This sends one picture to Anthropic, so it is only ever a button.
fn plate(desk: &Desk, name: &str) -> Res {
    let all = desk.app.printers();
    let mut film = camera::open(&*all.link(name)?, &all.model(name)?).map_err(Fail::Printer)?;
    let img = film.picture().map_err(Fail::Printer)?;
    desk.ask("chat.look", json!({"jpeg": STANDARD.encode(img)}))
}

fn slot(desk: &Desk, d: &Value, printer: &str) -> Res {
    let whole = |k: &str| {
        let n = need(d, k)?;
        int(n).ok_or_else(|| Fail::Value(format!("{k} must be a whole number")))
    };
    desk.ask(
        "printer.set_filament",
        json!({"name": need(d, printer)?, "unit": whole("unit")?, "slot": whole("slot")?, "material": need(d, "material")?, "color": need(d, "color")?}),
    )
}

/// Everything found on the network, or the one printer at an address. Never needs the access code.
fn discover(desk: &Desk, host: Option<&str>, hint: Option<&str>) -> Res {
    let known = desk.ask("printer.saved_serials", json!({}))?;
    let found = match host {
        Some(h) => json!([desk.ask("discover.at", json!({"host": h}))?]),
        None => desk.ask("discover.find", json!({"hints": hint.into_iter().collect::<Vec<_>>()}))?,
    };
    let one = |p: &Value| {
        let mut p = p.clone();
        p["saved"] = each(&known).any(|s| *s == p["serial"]).into();
        p
    };
    Ok(json!({"printers": each(&found).map(one).collect::<Vec<_>>()}))
}

/// Prints that were being sent when the app stopped. The page links to a print only when it is this person's.
/// A print or a video from the printer's own storage, handed on as it comes.
fn file(desk: &Desk, name: &str, path: &str) -> Res<Reply> {
    let link = desk.app.printers().link(name)?;
    let (name, size, next) = studio3d_printers::files::open(link.printer(), &json!(path))?;
    let kind = if name.to_lowercase().ends_with(".mp4") {
        "video/mp4"
    } else {
        "application/octet-stream"
    };
    let mut h = Heads::of(kind).save(name);
    h.size = Some(size);
    Ok(Reply::Stream(next, h))
}

fn cut_off(desk: &Desk) -> Res {
    let mut all = desk.ask("printer.cut_off", json!({}))?;
    for x in all.as_array_mut().into_iter().flatten() {
        let mine = some(x, "job").is_some_and(|j| desk.out.join(file_name(j)).join("plan.json").is_file());
        if !mine {
            x["job"] = Value::Null;
        }
    }
    Ok(json!({"prints": all}))
}

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private {
        return None;
    }
    let desk = &r.desk;
    let name = || r.q("name");
    match asked {
        "GET /api/printer/live" => return Some(live(desk, name())),
        "GET /api/printer/camera.mjpg" => return Some(video(desk, name())),
        "GET /api/printer/file" => return Some(file(desk, name(), r.q("path"))),
        "GET /api/printer/report" => {
            return Some(safe_report(desk, name()).map(|(model, said)| {
                Reply::Bytes(
                    said.into_bytes(),
                    Heads::of("application/json").save(format!("{model}-report.json")),
                )
            }));
        }
        _ => {}
    }
    let sent = |go: &dyn Fn(&Value) -> Res| r.json().and_then(|d| go(&d));
    let done = match asked {
        // the materials are those that Bambu's "Generic" entries for a slot exist for
        "GET /api/printers" => desk
            .ask("printer.list_printers", json!({}))
            .map(|all| json!({"printers": all, "materials": ["PETG", "PLA"]})),
        "GET /api/printers/now" => desk.app.printers().now().map(|all| json!({"printers": all})),
        "POST /api/printer/remove" => sent(&|d| remove(desk, &text(need(d, "name")?))),
        "POST /api/printer/save" => sent(&|d| save(desk, d)),
        // a person lets this app start prints on a printer. Every print still needs their yes
        "POST /api/printer/allow" => sent(&|d| {
            desk.ask(
                "printer.allow",
                json!({"name": need(d, "name")?, "on": d["on"] == true}),
            )
        }),
        "POST /api/printer/read" => sent(&|d| read(desk, d)),
        "POST /api/printer/plate" => sent(&|d| plate(desk, &text(need(d, "name")?))),
        "POST /api/printer/stop" => sent(&|d| {
            let action = need(d, "action")?;
            if action != "pause" && action != "cancel" {
                return no("choose pause or cancel");
            }
            desk.ask(
                "printer.control",
                json!({"name": need(d, "name")?, "action": action, "value": null}),
            )
        }),
        "GET /api/printer/files" => desk.ask("printer.files", json!({"name": r.q("name")})),
        "POST /api/printer/files/delete" => sent(&|d| {
            desk.ask(
                "printer.delete_files",
                json!({"name": need(d, "name")?, "paths": d["paths"]}),
            )
        }),
        "GET /api/printer/models" => desk.ask("printer.models", json!({"name": r.q("name")})),
        "POST /api/printer/control" => sent(&|d| {
            desk.ask(
                "printer.control",
                json!({"name": need(d, "name")?, "action": need(d, "action")?, "value": d["value"]}),
            )
        }),
        // heating, fans and moving. A person's button only: never a private route, never a tool
        "POST /api/printer/hands-on" => sent(&|d| {
            desk.ask(
                "printer.hands_on",
                json!({"name": need(d, "name")?, "action": need(d, "action")?, "value": d["value"]}),
            )
        }),
        "POST /api/printer/filament" => sent(&|d| slot(desk, d, "name")),
        "POST /api/printer/discover" => sent(&|d| {
            // how the person's browser reaches us, useful in Docker
            let via = r.head("x-forwarded-host");
            let via = via.rsplit_once(':').map_or(via, |(host, _)| host);
            discover(desk, some(d, "host"), Some(via))
        }),
        "GET /api/printer/cut-off" => cut_off(desk),
        "POST /api/printer/cut-off" => sent(&|d| {
            desk.ask("printer.seen_cut_off", json!({"name": need(d, "printer")?}))?;
            Ok(json!({"seen": true}))
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}

/// Finishes what a restart cut off, and follows every printer from now on.
pub fn start(app: &Arc<App>) {
    for name in ["printer.recover", "notices.begin"] {
        if let Err(e) = app.ask(name, json!({})) {
            eprintln!("{name}: {}", e.words());
        }
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let me = json!({"name": crate::hex(16), "away": super::notices::AWAY});
        loop {
            // it waits up to a second for something to say
            match app.ask("track._watch", me.clone()) {
                Ok(lines) => super::spools::write_down(&lines),
                Err(e) => {
                    eprintln!("following the printers: {}", e.words());
                    crate::rest(15.0);
                }
            }
        }
    });
}

// ---- for agents

fn news(s: &Value) -> Value {
    let codes: Vec<&Value> = each(&s["problems"]).map(|p| &p["code"]).collect();
    json!([s["state"], s["job"], s["layer"], codes])
}

fn status(desk: &Desk, name: &str, wait: f64) -> Res {
    let all = desk.app.printers();
    let link: Arc<Link> = all.link(name)?;
    let (first, end) = (
        news(&link.summary()),
        Instant::now() + Duration::from_secs_f64(wait.clamp(0.0, 40.0)),
    );
    let mut version = link.version();
    while news(&link.summary()) == first && link.online() {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        version = link.wait_change(version as i64, left);
    }
    let mut out = Obj::from_iter([
        ("printer".into(), json!(name)),
        ("model".into(), json!(all.model(name)?)),
    ]);
    out.extend(all.summary(name)?.as_object().cloned().unwrap_or_default());
    out.shift_remove("rtsp");
    let models = desk.ask("printer.models", json!({"name": name}))?;
    if truthy(&models["objects"]) {
        out.insert("models".into(), models["objects"].clone());
    }
    Ok(out.into())
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let desk = &c.desk;
    let printer = word(a, "printer", "");
    let done = match name {
        "printers_list" => desk.work().and_then(|w| shop::my_printers(&w)).map(|mut r| {
            if !truthy(&r["printers"]) {
                r["add_one_at"] = c.page("/printers").into();
            }
            r
        }),
        "printer_status" => status(desk, &printer, float(at(a, "wait_s")).unwrap_or(0.0)),
        "printer_camera" => {
            return Some(snapshot(desk, &printer, "agent.jpg").and_then(|p| Ok(Out::Blocks(vec![picture(&p)?]))));
        }
        "printer_files" => desk.ask("printer.files", json!({"name": printer})).map(|mut r| {
            r["page"] = c.page("/printers").into();
            r
        }),
        "printer_control" => desk.ask(
            "printer.control",
            json!({"name": printer, "action": at(a, "action"), "value": at(a, "value")}),
        ),
        "printer_set_slot" => slot(desk, &a.clone().into(), "printer"),
        "printers_find" => discover(desk, at(a, "address").as_str().filter(|s| !s.is_empty()), None).map(|mut r| {
            r["add_one_at"] = c.page("/printers").into();
            r
        }),
        _ => return None,
    };
    Some(done.map(Into::into))
}
