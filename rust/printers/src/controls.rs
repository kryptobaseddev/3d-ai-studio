//! Everyday controls, and the ones for a person who stands at the printer.

use crate::{
    keep::{COOLING, MODELS},
    link::Link,
    saved::{Printers, hold, refuse},
    state,
    tickets::{not_held, now},
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, atomic::Ordering::Relaxed},
    thread,
    time::Duration,
};
use studio3d_spools::{
    Fail, Res,
    machines::machine,
    no,
    py::{self, Obj, at, or_text, text, truthy},
};

const USUAL: Duration = Duration::from_secs(10);
const LONG: Duration = Duration::from_secs(30);
const HEAT_MINUTES: u64 = 15;
const HEAT_FOR: Duration = Duration::from_secs(HEAT_MINUTES * 60);
/// how often heat is switched off again when the printer is out of reach, and after how long
const TRIES: u32 = 30;
const AGAIN: Duration = Duration::from_secs(60);
const NOZZLE_MAX: i64 = 300;

fn send(l: &Link, kind: &str, command: &str, body: Value, wait: Duration) -> Res<()> {
    let body = body.as_object().cloned().unwrap_or_default();
    l.command(kind, command, &body, wait).map(drop).map_err(Fail::Printer)
}

fn lower(v: &Value) -> String {
    text(v).to_lowercase()
}

/// Heating, moving and raw G-code are left out on purpose: they can hurt someone or damage the machine, and nobody is
/// standing in front of it.
pub fn control(me: &Printers, name: &str, l: &Link, action: &str, value: &Value) -> Res {
    let s = l.summary();
    let plain = |c: &str| send(l, "print", c, json!({"param": ""}), USUAL);
    match action {
        "pause" => {
            if s["state"] != "RUNNING" {
                return refuse(format!("nothing to pause; the printer is: {}", lower(&s["state_text"])));
            }
            plain("pause")?;
        }
        "resume" => {
            if s["state"] != "PAUSE" {
                return refuse(format!(
                    "nothing to resume; the printer is: {}",
                    lower(&s["state_text"])
                ));
            }
            if truthy(&s["problems"]) {
                return refuse("the printer reports a problem; look at it and resume from its own screen");
            }
            plain("resume")?;
        }
        "cancel" => {
            if !truthy(&s["busy"]) {
                return refuse("nothing is printing");
            }
            plain("stop")?;
        }
        "speed" => {
            let Some(n) = state::SPEEDS.iter().position(|x| value == x) else {
                return no(format!("speed is one of {}", text(&json!(state::SPEEDS))));
            };
            if s["state"] != "RUNNING" {
                return refuse("speed can only be changed during a print");
            }
            send(l, "print", "print_speed", json!({"param": (n + 1).to_string()}), USUAL)?;
        }
        "light" => {
            if value != "on" && value != "off" {
                return no("light is on or off");
            }
            let how = json!({"led_node": "chamber_light", "led_mode": value, "led_on_time": 500, "led_off_time": 500,
                             "loop_times": 0, "interval_time": 0});
            send(l, "system", "ledctrl", how, USUAL)?;
        }
        "dry" => dry(l, &s, value)?,
        "skip" => skip(me, name, l, value)?,
        _ => return no("choose pause, resume, cancel, skip, speed, light or dry"),
    }
    Ok(json!({"done": action, "value": value, "text": "The printer confirmed it."}))
}

/// The models of the print that is going on, when it was sent from here: {objects: [{id, name, box, skipped}], can, why}.
pub fn models(me: &Printers, name: &str, l: &Link) -> Value {
    let (s, raw) = (l.summary(), l.raw());
    let sent = me.notes(MODELS).shift_remove(name).unwrap_or_default();
    let off = state::list(&raw["s_obj"]);
    let mut all = state::list(&sent["objects"]).to_vec();
    for o in &mut all {
        o["skipped"] = json!(off.contains(&o["id"]));
    }
    let busy = ["RUNNING", "PAUSE"].iter().any(|x| s["state"] == *x);
    if !busy || s["job"] != sent["title"] || all.is_empty() {
        return json!({"objects": [], "can": false, "why": "This print has one model, or wasn't started here."});
    }
    // newer printers say what they know; one that says nothing is asked
    let m = Machine::of(l);
    let able = m.fun == 0 || m.knows(49);
    // the printer refuses it while the first layer goes down
    let can = able && s["layer"].as_i64().unwrap_or(0) > 1;
    let why = match (able, can) {
        (false, _) => "This printer's firmware can't leave out a model.".into(),
        (_, false) => "You can leave one out once the first layer is done.".into(),
        _ => Value::Null,
    };
    let bed = me
        .model(name)
        .and_then(|m| studio3d_settings::bed(&me.ctx, &json!(m)))
        .unwrap_or_default();
    json!({"objects": all, "bed": bed, "can": can, "why": why})
}

/// Leaves models out of a print that is going on, for good. `value` is their numbers.
fn skip(me: &Printers, name: &str, l: &Link, value: &Value) -> Res<()> {
    let now = models(me, name, l);
    if now["can"] != true {
        return refuse(or_text(&now["why"]));
    }
    let want: Vec<i64> = match value {
        Value::Array(a) => a.iter().filter_map(py::int).collect(),
        v => text(v).split(',').filter_map(|x| x.trim().parse().ok()).collect(),
    };
    let left: Vec<i64> = state::list(&now["objects"])
        .iter()
        .filter(|o| o["skipped"] == false)
        .filter_map(|o| py::int(&o["id"]))
        .collect();
    if want.is_empty() || want.iter().any(|i| !left.contains(i)) {
        return no("skip takes the numbers of models that are still printing");
    }
    if left.iter().all(|i| want.contains(i)) {
        return refuse("that leaves nothing to print; stop the print instead");
    }
    send(l, "print", "skip_objects", json!({"obj_list": want}), USUAL)
}

/// PETG drying in the AMS 3H's two-slot bay: 65 C for 12 hours. That heat softens PLA.
fn dry(l: &Link, s: &Value, value: &Value) -> Res<()> {
    if value != "PETG" && value != "stop" {
        return no("dry takes PETG, or stop");
    }
    let unit = state::list(&s["filament_units"]).iter().find(|u| u["kind"] == 6);
    let bay = unit.and_then(|u| {
        state::list(&u["zones"])
            .iter()
            .find(|z| state::list(&z["slots"]).len() == 2)
    });
    let (Some(unit), Some(bay)) = (unit, bay) else {
        return refuse("this printer has no drying bay we know how to use");
    };
    let on = value == "PETG";
    if on {
        let slots = state::list(&bay["slots"]);
        let in_bay = |f: &&Value| {
            f["unit"] == unit["unit"]
                && slots.contains(&json!(py::int(&f["slot"]).unwrap_or(0) + 1))
                && truthy(&f["loaded"])
        };
        let held: Vec<&Value> = state::list(&s["filaments"]).iter().filter(in_bay).collect();
        if held.is_empty() {
            return refuse(format!("put the PETG in slot {} or {} first", slots[0], slots[1]));
        }
        if let Some(f) = held.iter().find(|f| or_text(&f["material"]).to_uppercase() != "PETG") {
            let what = if truthy(&f["material"]) {
                text(&f["material"])
            } else {
                "an unknown filament".into()
            };
            return refuse(format!(
                "{} holds {what}, which this heat could ruin. Take it out first",
                text(&f["label"])
            ));
        }
    }
    let pick = |n: i64| if on { n } else { 0 };
    let mut how = json!({"ams_id": unit["unit"], "mode": pick(1), "filament": if on { "PETG" } else { "" }, "temp": pick(65),
                         "duration": pick(12), "cooling_temp": pick(75), "humidity": 0, "rotate_tray": false, "close_power_conflict": false});
    if on {
        how["zone_id"] = json!(py::int(&bay["zone"]).unwrap_or(0));
    }
    send(l, "print", "ams_filament_drying", how, USUAL)
}

/// What this printer can do, from its raw report.
struct Machine {
    /// which newer commands it knows
    fun: i128,
    extruder: Value,
    airduct: bool,
}

impl Machine {
    fn of(l: &Link) -> Self {
        let raw = l.raw();
        let fun = Some(&raw["fun"])
            .filter(|f| truthy(f))
            .and_then(state::hex)
            .unwrap_or(0);
        Self {
            fun,
            extruder: raw["device"]["extruder"].clone(),
            airduct: truthy(&raw["device"]["airduct"]),
        }
    }

    fn knows(&self, bit: u32) -> bool {
        self.fun >> bit & 1 == 1
    }

    fn heat(&self, l: &Link, part: &str, temp: i64) -> Res<()> {
        if part == "bed" {
            if self.knows(39) {
                return send(l, "print", "set_bed_temp", json!({"temp": temp}), USUAL);
            }
            return gcode(l, &format!("M140 S{temp}"), USUAL);
        }
        if truthy(&self.extruder) {
            let which = py::int(&self.extruder["state"]).unwrap_or(0) >> 4 & 0xF;
            return send(
                l,
                "print",
                "set_nozzle_temp",
                json!({"extruder_index": which, "target_temp": temp}),
                USUAL,
            );
        }
        gcode(l, &format!("M104 S{temp}"), USUAL)
    }
}

/// Only lines written in this file. Never pass on one from a person or an agent.
fn gcode(l: &Link, line: &str, wait: Duration) -> Res<()> {
    send(l, "print", "gcode_line", json!({"param": format!("{line}\n")}), wait)
}

/// Heating, fans and moving, for a person at the page. Only while nothing prints, within the machine's limits, and heat
/// goes off again by itself. Never give this to an agent without the person's say.
pub fn hands_on(me: &Arc<Printers>, name: &str, action: &str, value: &Value) -> Res {
    not_held(&hold(&me.table))?;
    let l = me.link(name)?;
    let (s, model) = (l.summary(), me.model(name)?);
    if truthy(&s["busy"]) {
        return refuse("wait until the print is over");
    }
    if truthy(&s["problems"]) && !["nozzle", "bed", "fan"].contains(&action) {
        return refuse("the printer reports a problem; look at it first");
    }
    let m = Machine::of(&l);
    let kind = machine(&model);
    let moves = kind.is_some_and(|m| m.bed_moves);
    let mut said = "The printer confirmed it.".to_string();
    let slots = state::list(&s["filaments"]);
    let change = |f: &Value, target: Value, slot: Value| {
        let how = json!({"curr_temp": 210, "tar_temp": 210, "ams_id": f["unit"], "target": target, "slot_id": slot});
        send(&l, "print", "ams_change_filament", how, LONG)
    };
    match action {
        "nozzle" | "bed" => {
            let most = match action {
                "nozzle" => NOZZLE_MAX,
                _ => kind.map_or(80, |m| m.bed_max),
            };
            let Some(v) = value.as_f64().filter(|v| (0.0..=most as f64).contains(v)) else {
                return no(format!("{action} takes 0 (off) to {most} °C"));
            };
            m.heat(&l, action, v as i64)?;
            if v == 0.0 {
                cooled(me, name, action, None)?;
            } else {
                said = format!(
                    "Heating to {} °C. It goes off by itself after {HEAT_MINUTES} minutes if nothing is printing.",
                    v as i64
                );
                cool_later(me, name, action, HEAT_FOR, TRIES)?;
            }
        }
        "fan" => {
            let n = match value["fan"].as_str() {
                Some("part") => 1,
                Some("side") => 2,
                Some("chamber") => 3,
                _ => 0,
            };
            let Some(percent) = value["percent"].as_f64().filter(|p| n > 0 && (0.0..=100.0).contains(p)) else {
                return no("fan takes one of ['chamber', 'part', 'side'] and a percent");
            };
            if n != 1 && moves {
                return no("this printer has only the part fan");
            }
            if m.airduct {
                let speed = (percent / 10.0).round_ties_even() as i64 * 10;
                send(&l, "print", "set_fan", json!({"fan_index": n, "speed": speed}), USUAL)?;
            } else {
                gcode(
                    &l,
                    &format!("M106 P{n} S{}", (percent * 2.55).round_ties_even() as i64),
                    USUAL,
                )?;
            }
        }
        "home" if m.knows(32) => send(&l, "print", "back_to_center", json!({}), LONG * 2)?,
        "home" => gcode(&l, "G28", LONG * 2)?,
        "move" => {
            let axis = value["axis"].as_str().filter(|a| ["X", "Y", "Z"].contains(a));
            let mm = value["mm"].as_f64().filter(|m| [1.0, 10.0].contains(&m.abs()));
            let (Some(axis), Some(mm)) = (axis, mm) else {
                return no("move takes axis X, Y or Z, and 1 or 10 mm either way");
            };
            // on an A1 the bed or the arm moves instead
            let way = if moves && axis != "X" { -mm } else { mm };
            if m.knows(38) {
                let how =
                    json!({"axis": axis, "dir": if way > 0.0 { 1 } else { -1 }, "mode": i64::from(way.abs() >= 10.0)});
                send(&l, "print", "xyz_ctrl", how, USUAL)?;
            } else {
                let speed = if axis == "Z" { 900 } else { 3000 };
                let line = format!(
                    "M211 S\nM211 X1 Y1 Z1\nM1002 push_ref_mode\nG91\nG1 {axis}{way:.1} F{speed}\nM1002 pop_ref_mode\nM211 R"
                );
                gcode(&l, &line, USUAL)?;
            }
        }
        "load" => {
            let f = slots
                .iter()
                .find(|f| &json!([f["unit"], f["slot"]]) == value && truthy(&f["loaded"]));
            let Some(f) = f.filter(|f| f["unit"] != 254) else {
                return refuse("that slot is empty");
            };
            let (unit, slot) = (py::int(&f["unit"]).unwrap_or(0), py::int(&f["slot"]).unwrap_or(0));
            change(f, json!(if unit < 16 { unit * 4 + slot } else { unit }), json!(slot))?;
            said = format!("Loading {}. This takes a minute or two.", lower(&f["label"]));
        }
        "unload" => {
            let Some(f) = slots.iter().find(|f| truthy(&f["active"])).filter(|f| f["unit"] != 254) else {
                return refuse("no filament from the AMS is in the nozzle");
            };
            change(f, json!(255), json!(255))?;
            said = "Taking the filament out of the nozzle. This takes a minute or two.".into();
        }
        "calibrate" => {
            let parts = kind.map_or(&[][..], |m| m.measures);
            let option = parts.iter().fold(0, |all, p| all | p.bit());
            send(&l, "print", "calibration", json!({"option": option}), LONG)?;
            let words: Vec<&str> = parts.iter().map(|p| p.words()).collect();
            said = format!("Measuring {}. Keep the plate on and empty.", words.join(", "));
        }
        _ => return no("choose nozzle, bed, fan, home, move, load, unload or calibrate"),
    }
    Ok(json!({"done": action, "text": said}))
}

/// Switches heat off after a while, also when the app restarts in between.
fn cool_later(me: &Arc<Printers>, name: &str, part: &str, wait: Duration, tries: u32) -> Res<()> {
    let (key, mine) = ((name.to_string(), part.to_string()), me.turn.fetch_add(1, Relaxed));
    hold(&me.table).cooling.insert(key.clone(), mine);
    let owner = me.clone();
    thread::spawn(move || {
        thread::sleep(wait);
        let me = owner;
        let still = || hold(&me.table).cooling.get(&key) == Some(&mine);
        if !still() {
            return; // heated again, or switched off
        }
        let off = me.link(&key.0).and_then(|l| match truthy(&l.summary()["busy"]) {
            true => Ok(()),
            false => Machine::of(&l).heat(&l, &key.1, 0),
        });
        let done = match off {
            Ok(()) | Err(Fail::Value(_)) => cooled(&me, &key.0, &key.1, Some(mine)), // or no longer a saved printer
            Err(_) if tries < 2 => cooled(&me, &key.0, &key.1, Some(mine)),
            // out of reach just now, or switched off
            Err(_) if still() => cool_later(&me, &key.0, &key.1, AGAIN, tries - 1),
            Err(_) => Ok(()),
        };
        if let Err(e) = done {
            eprintln!("{COOLING} could not be written: {e:?}");
        }
    });
    let at = now() + wait.as_secs_f64();
    let ours = || hold(&me.table).cooling.get(&(name.into(), part.into())) == Some(&mine);
    me.note(COOLING, name, ours, |old| {
        let mut parts = old.and_then(|o| o.as_object().cloned()).unwrap_or_default();
        parts.insert(part.into(), json!(at));
        Some(parts.into())
    })
}

/// Heat is off, so nothing is left to do. With `mine`, only when nobody heated again since.
fn cooled(me: &Printers, name: &str, part: &str, mine: Option<u64>) -> Res<()> {
    let forget = || {
        let (mut t, key) = (hold(&me.table), (name.to_string(), part.to_string()));
        let ours = mine.is_none() || t.cooling.get(&key) == mine.as_ref();
        if ours {
            t.cooling.remove(&key);
        }
        ours
    };
    me.note(COOLING, name, forget, |old| {
        let mut parts = old?.as_object().cloned()?;
        parts.shift_remove(part);
        (!parts.is_empty()).then(|| parts.into())
    })
}

/// After a restart: heat that was on gets its time back.
pub fn recover(me: &Arc<Printers>) {
    for (name, parts) in me.notes(COOLING) {
        for (part, at) in parts.as_object().into_iter().flatten() {
            let Some(at) = at.as_f64().filter(|_| ["nozzle", "bed"].contains(&part.as_str())) else {
                continue;
            };
            let wait = Duration::from_secs_f64((at - now()).clamp(1.0, HEAT_FOR.as_secs_f64()));
            if let Err(e) = cool_later(me, &name, part, wait, TRIES) {
                eprintln!("{COOLING} could not be written: {e:?}");
            }
        }
    }
}

/// Tells the printer what is loaded in a slot.
pub fn set_filament(me: &Arc<Printers>, name: &str, a: &Obj) -> Res {
    let m = text(at(a, "material")).to_uppercase();
    // Bambu's "Generic" entries
    let (idx, lo, hi) = match m.as_str() {
        "PLA" => ("GFL99", 190, 240),
        "PETG" => ("GFG99", 220, 270),
        _ => return no("material is one of ['PETG', 'PLA']"),
    };
    let color = text(at(a, "color"));
    let hex = color.strip_prefix('#').unwrap_or(&color);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return no("color looks like #1a2b3c");
    }
    let l = me.link(name)?;
    let s = l.summary();
    let (unit, slot) = (at(a, "unit"), at(a, "slot"));
    let here = |f: &&Value| &f["unit"] == unit && &f["slot"] == slot && truthy(&f["loaded"]);
    let Some(f) = state::list(&s["filaments"]).iter().find(here) else {
        return refuse("that slot is empty");
    };
    if ![1, 2, 3, 6].contains(&f["kind"].as_i64().unwrap_or(0)) {
        return refuse("set this slot on the printer's screen; changing it from here is not proven for this unit");
    }
    if truthy(&s["busy"]) {
        return refuse("wait until the print is over");
    }
    let how = json!({"ams_id": unit, "tray_id": slot, "slot_id": slot, "tray_info_idx": idx, "tray_color": format!("{}FF", hex.to_uppercase()),
                     "nozzle_temp_min": lo, "nozzle_temp_max": hi, "tray_type": m});
    send(&l, "print", "ams_filament_setting", how, USUAL)?;
    let label = text(&f["label"]);
    Ok(json!({"set": label, "text": format!("{label} is now {m}.")}))
}
