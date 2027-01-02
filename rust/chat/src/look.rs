//! Claude looks at one camera picture before a print. A second pair of eyes: it never starts or stops anything.

use crate::data;
use serde_json::{Value, json};
use studio3d_maker::{costs, keys, web};
use studio3d_spools::{
    Ctx, Res, no,
    py::{or_text, truthy},
};

pub fn plate(ctx: &Ctx, jpeg: &str) -> Res {
    let Some(key) = keys::get(ctx, "claude")? else {
        return no("add a Claude key in Settings first");
    };
    let model = keys::model(&key)["id"].take();
    let body = json!({"model": model, "max_tokens": 4000, "messages": [{"role": "user", "content": [
        {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": jpeg}},
        {"type": "text", "text": data::chat(ctx)?["look"]}]}]});
    let base = std::env::var("ANTHROPIC_BASE_URL").unwrap_or_else(|_| "https://api.anthropic.com".into());
    let head = [("x-api-key", &*key), ("anthropic-version", "2023-06-01")];
    let Ok((code, got)) = web::ask("POST", &(base + "/v1/messages"), &head, Some(&body), 60) else {
        return no("can't reach Claude. Look for yourself this time");
    };
    match code {
        200 => {}
        401 => return no("Claude didn't accept the key in Settings"),
        429 => return no("Claude is busy or out of credit. Look for yourself this time"),
        _ => return no(format!("Claude couldn't look right now ({code})")),
    }
    let got: Value = serde_json::from_slice(&got).unwrap_or_default(); // then it counts as unsure
    let u = &got["usage"];
    let used = json!({"model": model, "in": u["input_tokens"], "write": u["cache_creation_input_tokens"], "cached": u["cache_read_input_tokens"],
                      "out": u["output_tokens"]});
    costs::note_claude(ctx, &json!({"what": "camera", "used": [used]}));
    let all = got["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text");
    Ok(read(&all.map(|b| or_text(&b["text"])).collect::<String>()))
}

/// Anything but a clear answer counts as unsure.
pub fn read(said: &str) -> Value {
    let d: Value = said
        .find('{')
        .zip(said.rfind('}'))
        .and_then(|(a, b)| serde_json::from_str(said.get(a..=b)?).ok())
        .unwrap_or_default();
    let one_of = |k: &str, known: [&'static str; 2]| known.into_iter().find(|w| d[k] == *w).unwrap_or("unsure");
    let (on, empty) = (one_of("plate", ["on", "missing"]), one_of("empty", ["yes", "no"]));
    let why = if truthy(&d["why"]) {
        or_text(&d["why"])
    } else {
        String::new()
    };
    let why: String = why
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect();
    let text = match (on, empty) {
        ("missing", _) => "The build plate looks missing.",
        (_, "no") => "There is something on the plate.",
        ("on", "yes") => "The plate looks on and empty.",
        _ => "It can't tell from this picture.",
    };
    json!({"ok": on == "on" && empty == "yes", "stop": on == "missing" || empty == "no", "text": format!("{text} {why}").trim()})
}
