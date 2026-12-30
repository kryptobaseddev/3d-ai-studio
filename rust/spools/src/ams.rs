//! Turn a Bambu printer's report into a list of slots.
//!
//! Facts used here, from public notes on the printer's messages (OpenBambuAPI, and the H3C and A1 sample reports in the
//! MIT-licensed ha-bambulab project):
//! - a slot with no Bambu tag reports an all-zero tray_uuid, and its `remain` means nothing;
//! - both tags on one Bambu spool share a tray_uuid but have different tag_uid values;
//! - the H3C's nine-slot AMS 3H is unit 32, and a spool that bypasses slot k is virtual slot 255-k;
//! - bit 0 of a tray's `state` means a spool is there.

use crate::{
    Fail, Res,
    py::{Obj, at, float, int, or_text, round, text, truthy},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const RACK_SLOTS: i64 = 9;

fn num(v: &Value) -> Option<f64> {
    float(v).filter(|f| (0.0..1e5).contains(f))
}

/// RRGGBBAA -> #RRGGBB. Fully transparent is how the printer says "not set".
fn color(v: &Value) -> Option<String> {
    let v = or_text(v).trim_start_matches('#').to_uppercase();
    let ok = matches!(v.len(), 6 | 8) && v.bytes().all(|b| b.is_ascii_hexdigit()) && !v[6..].eq("00");
    ok.then(|| format!("#{}", &v[..6]))
}

fn some_text(v: &Value) -> Option<String> {
    Some(or_text(v).trim().to_string()).filter(|s| !s.is_empty())
}

fn dicts<'a>(o: &'a Obj, k: &str) -> Vec<&'a Obj> {
    at(o, k)
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect()
}

fn tray(t: &Obj) -> Obj {
    let uuid = Some(or_text(at(t, "tray_uuid")).to_uppercase()).filter(|u| !u.trim_matches('0').is_empty());
    let material = some_text(at(t, "tray_type"));
    let present = int(at(t, "state")).map_or(material.is_some(), |s| s & 1 == 1);
    let more: Vec<String> = at(t, "cols")
        .as_array()
        .into_iter()
        .flatten()
        .skip(1)
        .take(5)
        .filter_map(color)
        .collect();
    let (mut left, mut net) = (None, None);
    if uuid.is_some() {
        net = num(at(t, "tray_weight")).filter(|n| *n != 0.0);
        let pct = num(at(t, "remain")).filter(|p| *p <= 100.0);
        left = num(at(t, "remain_g")).or_else(|| Some(round(pct? * net? / 100.0, 1)));
    }
    let id = Some(or_text(at(t, "tray_info_idx"))).filter(|s| !s.is_empty());
    let v = json!({"present": present, "material": material, "color": color(at(t, "tray_color")), "bambu_id": id,
                   "name": some_text(at(t, "tray_sub_brands")), "uuid": uuid, "more_colors": more, "left_g": left, "net_g": net});
    v.as_object().cloned().unwrap_or_default()
}

/// Every slot, filled or empty. Fails if the report says nothing about an AMS or spool.
pub fn slots(report: &Obj) -> Res<Vec<Obj>> {
    let empty = Obj::new();
    let ams = at(report, "ams").as_object().unwrap_or(&empty);
    let mut units: Vec<(i64, &Obj)> = dicts(ams, "ams")
        .into_iter()
        .filter_map(|u| Some((int(at(u, "id"))?, u)))
        .collect();
    let mut vir = dicts(report, "vir_slot");
    if vir.is_empty() {
        vir.extend(at(report, "vt_tray").as_object());
    }
    if units.is_empty() && vir.is_empty() {
        return Err(Fail::Runtime(
            "the printer has not said anything about its filament yet; try again in a moment".into(),
        ));
    }
    let bits = Some(at(ams, "tray_exist_bits"))
        .filter(|v| !v.is_null())
        .and_then(|v| i64::from_str_radix(text(v).trim().trim_start_matches("0x"), 16).ok());

    let (mut out, mut rack) = (vec![], None);
    units.sort_by_key(|u| u.0);
    for (uid, u) in &units {
        let uid = *uid;
        let trays: BTreeMap<Option<i64>, &Obj> = dicts(u, "tray").into_iter().map(|t| (int(at(t, "id")), t)).collect();
        let zones = dicts(u, "zone_info");
        let is_rack = !zones.is_empty() && trays.keys().any(|k| k.unwrap_or(0) > 3);
        let count = if is_rack {
            RACK_SLOTS
        } else if uid >= 128 {
            1
        } else {
            4
        };
        let prefix = match uid {
            _ if units.len() == 1 => "Slot ".into(),
            0..26 => format!("AMS {} slot ", char::from(b'A' + uid as u8)),
            _ => format!("AMS {uid} slot "),
        };
        for i in 0..count {
            let t = trays.get(&Some(i)).copied().unwrap_or(&empty);
            let mut s = tray(t);
            if let Some(bits) = bits {
                if count == 4 && (0..8).contains(&uid) {
                    s["present"] = json!((bits >> (uid * 4 + i)) & 1 == 1);
                } else if is_rack && !t.contains_key("state") {
                    s["present"] = json!((bits >> (28 + i)) & 1 == 1);
                }
            }
            let members = |z: &Obj| at(z, "zone_slots").as_array().cloned().unwrap_or_default();
            let zone = zones
                .iter()
                .find(|z| members(z).iter().any(|x| int(x) == Some(i)))
                .unwrap_or(u);
            s.insert("slot".into(), json!(format!("{uid}:{i}")));
            s.insert("label".into(), json!(format!("{prefix}{}", i + 1)));
            s.insert("humidity".into(), json!(int(at(zone, "humidity_raw"))));
            // on the AMS 3H only the two-slot zone has a heater
            s.insert("can_dry".into(), json!(is_rack.then(|| members(zone).len() == 2)));
            out.push(s);
        }
        if is_rack {
            rack = Some(uid);
        }
    }

    for v in &vir {
        let mut t = tray(v);
        // an external holder has no sensor: the printer only knows what someone told it
        let Some(vid) = int(at(v, "id")).filter(|_| truthy(at(&t, "material"))) else {
            continue;
        };
        t["present"] = json!(true);
        let k = 255 - vid;
        if let Some(rack) = rack {
            let slot = format!("{rack}:{k}");
            if let Some(bay) = out.iter_mut().find(|s| s["slot"] == slot && s["present"] == false) {
                bay.extend(t);
                continue;
            }
        }
        let many = vir.len() > 1;
        t.insert("slot".into(), json!(format!("ext:{}", if many { vid } else { 254 })));
        t.insert(
            "label".into(),
            json!(if many {
                format!("Spool holder {}", k + 1)
            } else {
                "Spool holder".into()
            }),
        );
        t.insert("humidity".into(), Value::Null);
        t.insert("can_dry".into(), Value::Null);
        out.push(t);
    }
    for s in out.iter_mut().filter(|s| s["present"] == false) {
        // an emptied slot can keep the last spool's details
        for k in ["material", "color", "bambu_id", "name", "uuid", "left_g", "net_g"] {
            s[k] = Value::Null;
        }
        s["more_colors"] = json!([]);
    }
    Ok(out)
}

/// What we can see of the spool in a slot. If this changes, it may be another spool.
pub fn signature(slot: &Obj) -> String {
    ["uuid", "bambu_id", "material", "color"]
        .map(|k| or_text(at(slot, k)))
        .join("|")
}
