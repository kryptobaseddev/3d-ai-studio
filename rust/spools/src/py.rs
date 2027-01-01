//! Reading loose JSON as the app always has (the names are from its first version, in Python), so that what was accepted before still is.

use serde_json::{Map, Value};

pub type Obj = Map<String, Value>;

/// A field, or null when it is not there.
pub fn at<'a>(o: &'a Obj, k: &str) -> &'a Value {
    o.get(k).unwrap_or(&Value::Null)
}

/// `bool(v)`
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `v in (None, "")`
pub fn blank(v: &Value) -> bool {
    v.is_null() || v.as_str() == Some("")
}

/// `str(v)`
pub fn text(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!("[{}]", a.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let pairs: Vec<String> = o.iter().map(|(k, v)| format!("{}: {}", quoted(k), repr(v))).collect();
            format!("{{{}}}", pairs.join(", "))
        }
    }
}

/// `repr(v)`
pub fn repr(v: &Value) -> String {
    v.as_str().map_or_else(|| text(v), quoted)
}

/// `str(v or "")`
pub fn or_text(v: &Value) -> String {
    if truthy(v) { text(v) } else { String::new() }
}

/// `float(v)`
pub fn float(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `int(v)`
pub fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.abs() < 9e15).map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `round(v, places)`: both round the exact value, halves to even.
pub fn round(v: f64, places: usize) -> f64 {
    format!("{v:.places$}").parse().unwrap_or(v)
}

/// `f"{v:g}"`: six figures at most, and no zeros at the end
pub fn short(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return v.to_string();
    }
    let sci = format!("{v:.5e}");
    let (digits, power) = sci.split_once('e').unwrap_or((&sci, "0"));
    let power: i32 = power.parse().unwrap_or(0);
    let trim = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => s.to_string(),
    };
    if (-4..6).contains(&power) {
        trim(&format!("{v:.*}", (5 - power) as usize))
    } else {
        format!(
            "{}e{}{:02}",
            trim(digits),
            if power < 0 { '-' } else { '+' },
            power.abs()
        )
    }
}

/// `repr(s)`
fn quoted(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// `json.dumps(v, separators=(",", ":"))`: only plain ASCII comes out.
pub fn ascii_json(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        if (' '..='~').contains(&c) {
            out.push(c);
        } else {
            let mut two = [0; 2];
            for u in c.encode_utf16(&mut two) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_they_are_written() {
        for (v, s) in [
            (230.0, "230"),
            (0.95, "0.95"),
            (0.0123456789, "0.0123457"),
            (1234567.0, "1.23457e+06"),
            (0.00001, "1e-05"),
            (-0.5, "-0.5"),
            (999999.5, "1e+06"),
        ] {
            assert_eq!(short(v), s);
        }
        assert_eq!((round(2.675, 2), round(0.25, 1)), (2.67, 0.2));
    }
}
