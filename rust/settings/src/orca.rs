//! The same settings in the words of OrcaSlicer. It grew out of Bambu Studio and knows most of them by the same name, so only the
//! differences are listed, in data/slicers.json. What it doesn't know it leaves out by itself.

use serde_json::{Value, json};
use studio3d_spools::py::{Obj, text};

/// One profile, with other names and values where OrcaSlicer has its own.
pub(crate) fn words(t: &Value, kind: &str, d: Obj) -> Obj {
    let mut out = Obj::new();
    if kind == "process" {
        // where it starts from another number than Bambu Studio, such as how much it flushes between colors
        out.extend(t["usual"].as_object().cloned().unwrap_or_default());
    }
    out.extend(told(t, d));
    out
}

/// The same settings by its names and values, and nothing else. It is all that one model on a plate needs.
pub(crate) fn told(t: &Value, d: Obj) -> Obj {
    let mut out = Obj::new();
    for (k, v) in d {
        let new = &t["values"][&k];
        let one = |v: &Value| new.get(text(v)).unwrap_or(v).clone();
        let v = match &v {
            _ if new.is_null() => v,
            Value::Array(all) => json!(all.iter().map(one).collect::<Vec<_>>()),
            v => one(v),
        };
        let name = t["names"][&k].as_str().unwrap_or(&k).to_string();
        out.insert(name, v);
    }
    out
}

/// The changed settings it doesn't have: what kind, and the name of each.
pub(crate) fn lost(t: &Value, changes: &Value) -> Vec<(String, String)> {
    let each = changes.as_object().into_iter().flatten().flat_map(|(kind, set)| {
        let keys = set.as_object().into_iter().flatten().map(|(k, _)| k);
        keys.map(move |k| (kind.clone(), k.clone()))
    });
    each.filter(|(kind, k)| {
        t["without"][kind]
            .as_array()
            .is_some_and(|w| w.iter().any(|x| x == k.as_str()))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Value {
        let raw = include_str!("../../../harness/studio3d/data/slicers.json");
        serde_json::from_str::<Value>(raw).expect("a table")["orcaslicer"].take()
    }

    #[test]
    fn its_own_words() {
        let d = json!({"top_one_wall_type": "not apply", "sparse_infill_pattern": "gyroid", "ensure_vertical_shell_thickness": "enabled",
                       "reduce_infill_retraction_mode": "Auto", "wall_loops": "3", "outer_wall_speed": ["60", "60"]});
        let d = words(&table(), "process", d.as_object().cloned().unwrap_or_default());
        let mut want = table()["usual"].clone();
        let other = json!({"only_one_wall_top": "0", "sparse_infill_pattern": "gyroid",
                          "ensure_vertical_shell_thickness": "ensure_all", "reduce_infill_retraction": "1", "wall_loops": "3",
                          "outer_wall_speed": ["60", "60"]});
        for (k, v) in other.as_object().into_iter().flatten() {
            want[k] = v.clone();
        }
        assert_eq!(want["flush_multiplier"], "1");
        assert_eq!(Value::from(d), want);
    }

    #[test]
    fn one_model_gets_only_its_own() {
        let d = json!({"top_one_wall_type": "not apply", "wall_loops": "3"});
        let d = told(&table(), d.as_object().cloned().unwrap_or_default());
        assert_eq!(Value::from(d), json!({"only_one_wall_top": "0", "wall_loops": "3"}));
    }

    #[test]
    fn a_choice_of_how_much_to_flush_stays() {
        let d = json!({"flush_multiplier": "0.5"});
        let d = words(&table(), "process", d.as_object().cloned().unwrap_or_default());
        assert_eq!(d["flush_multiplier"], "0.5");
    }

    #[test]
    fn what_it_does_not_have() {
        let set = json!({"process": {"wall_loops": "5", "vertical_shell_speed": "50%"}, "fins": {"fin_grip": "40"}});
        assert_eq!(
            lost(&table(), &set),
            [("process".to_string(), "vertical_shell_speed".to_string())]
        );
    }
}
