//! What a printer reports, made safe to hand to someone looking for a problem.
//!
//! Text stays only where we know what it is. Everything else that could name a person, a network, a file or one machine is
//! left out, also in parts of a report we have never seen.

use serde_json::Value;

const OUT: &str = "(left out)";
#[rustfmt::skip]
const TEXT: [&str; 77] = [
    "ams_exist_bits", "ams_rfid_status", "ams_status", "aux", "bed_temp", "bed_temp_type", "big_fan1_speed", "big_fan2_speed", "cfg", "chamber_temper",
    "cols", "command", "cooling_fan_speed", "diameter", "dry_time", "fail_reason", "flag3", "fun", "fun2", "gcode_file_prepare_percent", "gcode_state",
    "heatbreak_fan_speed", "home_flag", "humidity", "humidity_raw", "hw_switch_state", "id", "info", "ipcam_dev", "ipcam_record", "k", "lifecycle",
    "mc_percent", "mc_print_stage", "mc_print_sub_stage", "mc_remaining_time", "mode", "mode_bits", "modeCur", "n", "node", "nozzle_diameter",
    "nozzle_temp_max", "nozzle_temp_min", "nozzle_type", "print_type", "remain", "resolution", "result", "sdcard", "snow", "spd_lvl", "spd_mag", "spre",
    "star", "stat", "state", "stg", "stg_cur", "temp", "timelapse", "tray_color", "tray_diameter", "tray_exist_bits", "tray_id_name", "tray_info_idx",
    "tray_is_bbl_bits", "tray_now", "tray_pre", "tray_read_done_bits", "tray_reading_bits", "tray_sub_brands", "tray_tar", "tray_temp", "tray_type",
    "type", "wifi_signal",
];
/// Numbers that only say which slot or part.
const PARTS: [&str; 6] = ["ams_id", "slot_id", "tray_id", "zone_id", "extruder_id", "nozzle_id"];

fn number_tells(key: &str) -> bool {
    let k = key.to_lowercase();
    let id = k.ends_with("_id") && !PARTS.contains(&k.as_str());
    id || ["ip", "mask", "sn", "mac", "uid", "uuid", "gateway", "dns"].contains(&k.as_str())
}

fn clean(key: &str, v: &mut Value) {
    match v {
        Value::Object(_) | Value::Array(_) if key == "net" => *v = OUT.into(),
        Value::Object(o) => o.iter_mut().for_each(|(k, v)| clean(k, v)),
        Value::Array(a) => a.iter_mut().for_each(|v| clean(key, v)),
        Value::String(s) if key == "rtsp_url" && s != "disable" => *v = "(on)".into(),
        Value::String(s) if key != "rtsp_url" && !s.is_empty() && !TEXT.contains(&key) => *v = OUT.into(),
        Value::Number(_) if number_tells(key) => *v = OUT.into(),
        _ => {}
    }
}

/// `secrets`, such as the serial number, are taken out wherever they still are.
pub fn safe(raw: &Value, secrets: &[&str]) -> String {
    let mut v = raw.clone();
    clean("", &mut v);
    let text = serde_json::to_string_pretty(&v).unwrap_or_default();
    secrets
        .iter()
        .filter(|s| s.len() > 3)
        .fold(text, |t, s| t.replace(s, OUT))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nothing_personal_is_left() {
        let raw = json!({"gcode_state": "RUNNING", "subtask_name": "Birthday gift", "gcode_file": "/data/gift.3mf", "sn": 1234567, "task_id": "998877",
            "subtask_id": 998877, "print_error": 5, "net": {"info": [{"ip": 33663168, "mask": 16777215}], "ssid": "Home"}, "new_thing": {"who": "Ann"},
            "ipcam": {"rtsp_url": "rtsps://192.168.1.9:322/x", "tutk_server": "s"}, "upgrade_state": {"sn": "32XSERIAL"}, "wifi_signal": "-50dBm",
            "ams": {"ams": [{"id": "0", "info": "32XSERIAL", "tray": [{"id": "1", "tray_type": "PETG", "tag_uid": "A1B2C3", "tray_uuid": "D4", "ams_id": 0}]}]}});
        let said = safe(&raw, &["32XSERIAL", "12345678"]);
        for gone in [
            "Birthday",
            "gift",
            "1234567",
            "998877",
            "33663168",
            "Home",
            "Ann",
            "192.168",
            "\"s\"",
            "32XSERIAL",
            "A1B2C3",
            "D4",
        ] {
            assert!(!said.contains(gone), "{gone} in {said}");
        }
        for kept in [
            "RUNNING",
            "PETG",
            "-50dBm",
            "\"print_error\": 5",
            "(on)",
            "\"ams_id\": 0",
        ] {
            assert!(said.contains(kept), "{kept} not in {said}");
        }
    }
}
