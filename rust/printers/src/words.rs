//! What a printer's problem codes mean, in Bambu's own words. Read from the Bambu Studio on this computer, which has a
//! list for each printer model, named after the start of its serial number. Without it, only the code is shown.

use regex::Regex;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};
use studio3d_spools::py;

type Words = Arc<HashMap<String, String>>;

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Words>>> = LazyLock::new(Mutex::default);
/// That code is on the printer's own screen.
static QR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*(For details, )?(please )?scan the QR code[^.]*\.").expect("a fixed pattern"));

fn folder() -> Option<PathBuf> {
    let base = std::env::var("STUDIO3D_BBL_PROFILES")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/Applications/BambuStudio.app/Contents/Resources/profiles/BBL".into());
    let d = Path::new(&base).parent()?.parent()?.join("hms");
    d.is_dir().then_some(d)
}

fn read(file: &Path) -> Option<HashMap<String, String>> {
    let doc: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let mut out = HashMap::new();
    for part in ["device_hms", "device_error"] {
        for x in doc["data"][part]["en"].as_array().into_iter().flatten() {
            if let Some(said) = x["intro"].as_str().filter(|s| !s.is_empty()) {
                out.insert(py::text(&x["ecode"]).to_uppercase(), said.to_string());
            }
        }
    }
    Some(out)
}

pub fn explain(code: &str, serial: Option<&str>) -> Option<String> {
    let model = serial?.get(..3)?;
    if !model.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase()) {
        return None;
    }
    let file = folder()?.join(format!("hms_en_{model}.json"));
    let all = {
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        known
            .entry(file.clone())
            .or_insert_with(|| Arc::new(read(&file).unwrap_or_default()))
            .clone()
    };
    let key: String = code.to_uppercase().chars().filter(char::is_ascii_hexdigit).collect();
    let said = QR.replace_all(all.get(&key)?, "");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    (!said.is_empty()).then_some(said)
}
