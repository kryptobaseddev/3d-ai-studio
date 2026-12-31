//! Turns raw printer reports into one plain dictionary. No network here.

use crate::words::explain;
use serde_json::{Map, Value, json};
use studio3d_spools::py;

pub const SPEEDS: [&str; 4] = ["silent", "standard", "sport", "ludicrous"];

fn unit_name(kind: i64) -> &'static str {
    match kind {
        2 | 5 => "AMS lite",
        3 => "AMS 2 Pro",
        4 => "AMS HT",
        6 => "AMS 3H",
        _ => "AMS",
    }
}

fn state_text(raw: &str) -> &'static str {
    match raw {
        "IDLE" => "Ready",
        "PREPARE" | "SLICING" => "Getting ready",
        "RUNNING" => "Printing",
        "PAUSE" => "Paused",
        "FINISH" => "Finished",
        "FAILED" => "Stopped or failed",
        _ => "Unknown",
    }
}

/// A state in words, when it is one we know.
pub fn word(raw: &str) -> Option<&'static str> {
    Some(state_text(raw)).filter(|w| *w != "Unknown")
}

/// Some printers send only what changed. Lists of things with ids merge by id; other lists replace.
pub fn merge(old: &mut Value, new: Value) {
    match (old, new) {
        (Value::Object(o), Value::Object(n)) => {
            for (k, v) in n {
                match o.get_mut(&k) {
                    Some(was) => merge(was, v),
                    None => {
                        o.insert(k, v);
                    }
                }
            }
        }
        (Value::Array(o), Value::Array(n))
            if !n.is_empty() && n.iter().chain(o.iter()).all(|x| x.get("id").is_some()) =>
        {
            let mut by: Map<String, Value> = o.drain(..).map(|x| (py::text(&x["id"]), x)).collect();
            for x in n {
                let was = by.entry(py::text(&x["id"])).or_insert_with(|| json!({}));
                // an emptied slot is sent as little more than its id
                let emptied = was.get("tray_type").is_some()
                    && x.as_object()
                        .is_some_and(|x| x.keys().all(|k| k == "id" || k == "state"));
                if emptied {
                    *was = x;
                } else {
                    merge(was, x);
                }
            }
            *o = by.into_iter().map(|(_, v)| v).collect();
        }
        (o, n) => *o = n,
    }
}

pub fn hex(v: &Value) -> Option<i128> {
    let s = py::text(v);
    let s = s.trim().to_lowercase();
    i128::from_str_radix(s.strip_prefix("0x").unwrap_or(&s), 16).ok()
}

pub fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// A value, or null for an empty one.
fn or_none(v: &Value) -> Value {
    if py::truthy(v) { v.clone() } else { Value::Null }
}

/// Newer printers pack 'now' and 'target' into one number.
fn pair(packed: &Value) -> Value {
    py::int(packed).map_or(Value::Null, |v| json!([v & 0xFFFF, (v >> 16) & 0xFFFF]))
}

fn temps(p: &Value) -> Value {
    let dev = &p["device"];
    let ext = &dev["extruder"];
    let plain = |now: &str, want: &str| json!([py::float(&p[now]), py::float(&p[want])]);
    let now = (py::int(&ext["state"]).unwrap_or(0) >> 4) & 0xF;
    let mut out = Map::new();
    let cur = list(&ext["info"]).iter().rev().find(|i| i["id"].as_i64() == Some(now));
    out.insert(
        "nozzle".into(),
        cur.map_or_else(|| plain("nozzle_temper", "nozzle_target_temper"), |c| pair(&c["temp"])),
    );
    let bed = &dev["bed"]["info"]["temp"];
    out.insert(
        "bed".into(),
        if bed.is_null() {
            plain("bed_temper", "bed_target_temper")
        } else {
            pair(bed)
        },
    );
    let ctc = &dev["ctc"]["info"]["temp"];
    if !ctc.is_null() {
        out.insert("chamber".into(), pair(ctc));
    } else if let Some(t) = p.get("chamber_temper") {
        out.insert("chamber".into(), json!([py::float(t), null]));
    }
    out.retain(|_, v| !v[0].is_null());
    out.into()
}

fn bit(kind: i64, unit: i64, slot: i64) -> i64 {
    slot + match kind {
        4 => 16 + unit - 128,
        5 => 24,
        6 => 28,
        7 => 37,
        _ => unit * 4,
    }
}

/// (unit, slot) feeding the nozzle now.
fn active(p: &Value) -> Option<(i64, i64)> {
    let ext = &p["device"]["extruder"];
    let cur = (py::int(&ext["state"]).unwrap_or(0) >> 4) & 0xF;
    let snow = list(&ext["info"])
        .iter()
        .filter(|i| i["id"].as_i64() == Some(cur))
        .find_map(|i| py::int(&i["snow"]));
    if let Some(v) = snow {
        return (v & 0xFF != 0xFF).then_some(((v >> 8) & 0xFF, v & 0xFF));
    }
    let now = py::int(&p["ams"]["tray_now"]).unwrap_or(255);
    match (now, list(&p["ams"]["ams"])) {
        (255, _) => None,
        // the AMS 3H reports its slot bare
        (_, [one]) if hex(&one["info"]).unwrap_or(0) & 0xF == 6 => Some((py::int(&one["id"]).unwrap_or(0), now)),
        (254, _) => Some((254, 0)),
        (128.., _) => Some((now, 0)),
        _ => Some((now.div_euclid(4), now.rem_euclid(4))),
    }
}

pub fn filaments(p: &Value) -> (Vec<Value>, Vec<Value>) {
    let ams = list(&p["ams"]["ams"]);
    let (exist, active) = (hex(&p["ams"]["tray_exist_bits"]), active(p));
    let (mut slots, mut units) = (vec![], vec![]);
    for (n, u) in ams.iter().enumerate() {
        let uid = py::int(&u["id"]).unwrap_or(0);
        let kind = u.get("info").and_then(hex).map_or(1, |i| (i & 0xF) as i64);
        let name = unit_name(kind);
        let zones = match list(&u["zone_info"]) {
            [] => std::slice::from_ref(u),
            z => z,
        };
        let zones: Vec<Value> = zones
            .iter()
            .map(|z| {
                let mut s: Vec<i64> = list(&z["zone_slots"]).iter().filter_map(py::int).map(|s| s + 1).collect();
                s.sort_unstable();
                json!({"zone": z["zone_id"], "slots": (!s.is_empty()).then_some(s), "humidity_percent": py::int(&z["humidity_raw"]),
                       "temp": py::float(&z["temp"]), "drying_minutes_left": py::int(&z["dry_time"]).unwrap_or(0)})
            })
            .collect();
        units.push(json!({"unit": uid, "name": name, "kind": kind, "zones": zones}));
        for t in list(&u["tray"]) {
            let slot = py::int(&t["id"]).unwrap_or(0);
            let there = match exist {
                Some(e) => u32::try_from(bit(kind, uid, slot)).is_ok_and(|b| e.checked_shr(b).unwrap_or(0) & 1 == 1),
                None => py::truthy(&t["tray_type"]),
            };
            let label = match ams.len() {
                ..=1 => format!("Slot {}", slot + 1),
                _ => format!("{name} {} slot {}", n + 1, slot + 1),
            };
            let mut f = json!({"unit": uid, "slot": slot, "kind": kind, "label": label, "loaded": there, "active": active == Some((uid, slot))});
            if there {
                spool(&mut f, t);
            }
            slots.push(f);
        }
    }
    let ext = match &p["vt_tray"] {
        t if py::truthy(t) => t,
        _ => &p["vir_slot"][0],
    };
    if py::truthy(&ext["tray_type"]) {
        let on = active.is_some_and(|a| a.0 == 254 || a.0 == 255);
        let mut f = json!({"unit": 254, "slot": 0, "kind": 0, "label": "Spool holder", "loaded": true, "active": on});
        spool(&mut f, ext);
        slots.push(f);
    }
    (slots, units)
}

/// Spool tag ids stay out: this goes to the page and to agents. `spools` reads them from the raw report.
fn spool(f: &mut Value, t: &Value) {
    // only tagged Bambu spools report what is left
    let tagged = py::truthy(&t["tag_uid"]) && py::text(&t["tag_uid"]).chars().any(|c| c != '0');
    let left = py::int(&t["remain"]).unwrap_or(-1);
    let full = py::int(&t["tray_weight"]).unwrap_or(0); // a real H3C says -1 for "no idea"
    let color = t["tray_color"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(|c| format!("#{}", c.chars().take(6).collect::<String>().to_lowercase()));
    f["material"] = or_none(&t["tray_type"]);
    f["name"] = or_none(&t["tray_sub_brands"]);
    f["color"] = json!(color);
    f["remaining_percent"] = json!((tagged && left >= 0).then_some(left));
    f["filament_id"] = or_none(&t["tray_info_idx"]);
    f["spool_grams"] = json!((full > 0).then_some(full));
}

/// How the print command names one filament slot: (flat number, unit and slot).
pub fn print_slot(f: &Value) -> (i64, Value) {
    let [unit, slot, kind] = ["unit", "slot", "kind"].map(|k| py::int(&f[k]).unwrap_or(0));
    if unit == 254 {
        return (-1, json!({"ams_id": 255, "slot_id": 0}));
    }
    (
        if kind == 4 { unit } else { bit(kind, unit, slot) },
        json!({"ams_id": unit, "slot_id": slot}),
    )
}

/// False means the printer only obeys Bambu's own apps. None means it has not said.
pub fn developer_mode(p: &Value) -> Option<bool> {
    let fun = Some(&p["fun"]).filter(|f| py::truthy(f)).and_then(hex)?;
    Some(fun & 0x2000_0000 == 0)
}

/// Where a file we send goes: ok (a USB drive or memory card), built-in, missing or unusable. None means it has not said.
pub fn storage(p: &Value) -> Option<&'static str> {
    let card = &p["sdcard"];
    let own = py::truthy(&p["fun2"]) && hex(&p["fun2"]).unwrap_or(0) & 1 == 1; // can print from its own storage
    if card != &json!(true) && own {
        return Some("built-in");
    }
    if card == &json!(false) {
        return Some("missing");
    }
    if py::int(&p["home_flag"]).is_some_and(|f| (f >> 8) & 3 > 1) {
        return Some("unusable"); // there, but broken or read-only
    }
    py::truthy(card).then_some("ok")
}

/// Rack position (0-8) to nozzle size, on printers with a rack.
fn hotends(p: &Value) -> Value {
    let mut out = Map::new();
    for n in list(&p["device"]["nozzle"]["info"]) {
        let (i, d) = (
            py::int(&n["id"]).unwrap_or(-1),
            py::float(&n["diameter"]).unwrap_or(0.0),
        );
        if i >= 16 && d != 0.0 {
            out.insert((i - 16).to_string(), json!(d));
        }
    }
    out.into()
}

pub fn problems(p: &Value, serial: Option<&str>) -> Vec<Value> {
    let mut out = vec![];
    let e = py::int(&p["print_error"]).unwrap_or(0);
    // what stopped the print goes first
    if e != 0 {
        let code = format!("{:04X}-{:04X}", e >> 16, e & 0xFFFF);
        out.push((
            code,
            "print error",
            "Read the message on the printer's screen.".to_string(),
        ));
    }
    for h in list(&p["hms"]) {
        let (Some(a), Some(c)) = (py::int(&h["attr"]), py::int(&h["code"])) else {
            continue;
        };
        let code = format!("{:04X}_{:04X}_{:04X}_{:04X}", a >> 16, a & 0xFFFF, c >> 16, c & 0xFFFF);
        let level = match c >> 16 {
            1 => "fatal",
            2 => "serious",
            3 => "common",
            4 => "info",
            _ => "unknown",
        };
        let help = format!("https://wiki.bambulab.com/en/x1/troubleshooting/hmscode/{code}");
        out.push((code, level, help));
    }
    out.into_iter()
        .map(|(code, level, help)| {
            let help = explain(&code, serial).unwrap_or(help);
            json!({"code": code, "level": level, "help": help})
        })
        .collect()
}

/// The one shape the page and agents see.
pub fn summary(p: &Value, serial: Option<&str>) -> Value {
    let raw = py::or_text(&p["gcode_state"]).to_uppercase();
    let busy = ["PREPARE", "SLICING", "RUNNING", "PAUSE"].contains(&raw.as_str());
    let going = busy && raw != "PREPARE"; // while heating, the numbers jump or are still the last job's
    let (slots, units) = filaments(p);
    let (layer, total) = (py::int(&p["layer_num"]), py::int(&p["total_layer_num"]));
    let past = matches!((layer, total), (Some(l), Some(t)) if l != 0 && t != 0 && l > t);
    let light = list(&p["lights_report"]).iter().find(|x| x["node"] == "chamber_light");
    let named = [&p["subtask_name"], &p["gcode_file"]]
        .into_iter()
        .find(|v| py::truthy(v));
    let speed = py::int(&p["spd_lvl"]).and_then(|n| SPEEDS.get(usize::try_from(n).ok()?.checked_sub(1)?));
    let mut s = json!({
        "state": if raw.is_empty() { "UNKNOWN" } else { &raw }, "state_text": state_text(&raw), "busy": busy,
        "job": named.filter(|_| !raw.is_empty() && raw != "IDLE"),
        "progress_percent": py::int(&p["mc_percent"]).filter(|_| going),
        "minutes_left": py::int(&p["mc_remaining_time"]).filter(|_| busy),
        "layer": layer.filter(|_| going && !past),
        "layers": total.filter(|_| busy),
        "temps": temps(p), "speed": speed, "light": light.map(|x| &x["mode"]),
        "nozzle_mm": py::float(&p["nozzle_diameter"]), "wifi": p["wifi_signal"],
        "developer_mode": developer_mode(p), "hotends": hotends(p),
        "plate_check": p["xcam"]["buildplate_marker_detector"],
        "storage": storage(p),
        "rtsp": Some(or_none(&p["ipcam"]["rtsp_url"])).filter(|u| u != "disable"),
        "filaments": slots, "filament_units": units, "problems": problems(p, serial)});
    s["text"] = describe(&s).into();
    s
}

fn describe(s: &Value) -> String {
    let mut lines = vec![py::or_text(&s["state_text"])];
    if py::truthy(&s["job"]) {
        lines[0] += &format!(": {}", py::text(&s["job"]));
    }
    if let (Some(true), Some(done)) = (s["busy"].as_bool(), s["progress_percent"].as_i64()) {
        let mut line = format!("{done}% done");
        if let Some(left) = s["minutes_left"].as_i64().filter(|l| *l != 0) {
            line += &format!(", about {}h {}m left", left.div_euclid(60), left.rem_euclid(60));
        }
        if let (Some(at), Some(of)) = (s["layer"].as_i64(), s["layers"].as_i64().filter(|n| *n != 0)) {
            line += &format!(", layer {at} of {of}");
        }
        lines.push(line);
    }
    for (k, v) in s["temps"].as_object().into_iter().flatten() {
        let (now, want) = (v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0));
        let to = if want == 0.0 {
            String::new()
        } else {
            format!(" (heading to {want:.0}°C)")
        };
        lines.push(format!("{}{} {now:.0}°C{to}", k[..1].to_uppercase(), &k[1..]));
    }
    for x in list(&s["problems"]) {
        let [code, level, help] = ["code", "level", "help"].map(|k| py::text(&x[k]));
        lines.push(format!("Problem {code} ({level}): {help}"));
    }
    lines.join("\n")
}

pub fn describe_filaments(s: &Value) -> String {
    let mut out = vec![];
    for f in list(&s["filaments"]) {
        let mut line = format!("{}: ", py::text(&f["label"]));
        if py::truthy(&f["loaded"]) {
            let named = [&f["name"], &f["material"]].into_iter().find(|v| py::truthy(v));
            line += &named.map_or_else(|| "unknown filament".into(), py::text);
            if py::truthy(&f["color"]) {
                line += &format!(" {}", py::text(&f["color"]));
            }
            if !f["remaining_percent"].is_null() {
                line += &format!(", {}% left", py::text(&f["remaining_percent"]));
            }
        } else {
            line += "empty";
        }
        if py::truthy(&f["active"]) {
            line += if py::truthy(&s["busy"]) {
                " (in use)"
            } else {
                " (last used)"
            };
        }
        out.push(line);
    }
    for u in list(&s["filament_units"]) {
        for z in list(&u["zones"]) {
            let place = match list(&z["slots"]) {
                [] => py::text(&u["name"]),
                l => format!("slots {}", l.iter().map(py::text).collect::<Vec<_>>().join(", ")),
            };
            if !z["humidity_percent"].is_null() {
                out.push(format!("Humidity in {place}: {}%", py::text(&z["humidity_percent"])));
            }
            if py::truthy(&z["drying_minutes_left"]) {
                out.push(format!(
                    "Drying {place}: {} minutes left",
                    py::text(&z["drying_minutes_left"])
                ));
            }
        }
    }
    if out.is_empty() {
        "No filament reported.".into()
    } else {
        out.join("\n")
    }
}
