//! Print settings: plain goals to Bambu Studio presets, single settings with their limits, and saved sets.

mod brands;
mod build;
mod measured;
mod options;
pub mod orca;
mod profiles;

use build::Ask;
use options::{Setup, Want};
use profiles::tables;
use serde_json::{Value, json};
use studio3d_spools::{
    Ctx, Fail, Res, must,
    py::{Obj, at, or_text, truthy},
};

/// The functions of this part by name, with their arguments by name. A name that isn't here belongs to the filament records.
pub fn call(ctx: &Ctx, name: &str, a: &Obj) -> Res {
    if !["options.", "settings.", "brands.", "measured."]
        .iter()
        .any(|p| name.starts_with(p))
    {
        return studio3d_spools::call(ctx, name, a);
    }
    let v = |k: &str| at(a, k);
    let setup = v("s").as_object().cloned().unwrap_or_default();
    let t = tables(ctx)?;
    let here = Ask {
        printer: at(&setup, "printer"),
        material: at(&setup, "material"),
        goal: at(&setup, "goal"),
        brand: at(&setup, "brand"),
    };
    match name {
        "options.check" => options::check(&Setup::new(ctx, &t, here)?, v("changes")),
        "options.listing" => {
            let kind = given_text(v("kind"));
            let want = Want {
                every: truthy(v("every")),
                search: &or_text(v("search")),
                kind: kind.as_deref(),
                each: truthy(v("each")),
            };
            options::listing(&Setup::new(ctx, &t, here)?, v("changes"), want).map(Value::from)
        }
        "options.for_one" => options::for_one(&Setup::new(ctx, &t, here)?, v("process")).map(Value::from),
        "options.layers" => options::layers(&Setup::new(ctx, &t, here)?),
        "options.saved" => options::saved(ctx).map(Value::from),
        "options.save" => {
            let ask = Ask {
                printer: v("printer"),
                material: v("material"),
                goal: v("goal"),
                brand: v("brand"),
            };
            options::save(ctx, &t, v("name"), ask, v("changes"))
        }
        "options.undo" => options::undo(ctx, v("name")),
        "options.forget" => options::forget(ctx, v("name")).map(|()| Value::Null),
        "options.recall" => options::recall(ctx, v("name")),
        "measured.all" => measured::all(ctx, &t),
        "measured.keep" => measured::keep(ctx, &t, a),
        "measured.undo" => measured::undo(ctx, v("key")),
        "measured.forget" => measured::forget(ctx, v("key")),
        "settings.build" => {
            let ask = Ask {
                printer: v("printer_key"),
                material: v("material"),
                goal: v("goal"),
                brand: v("brand"),
            };
            build::build(ctx, &t, ask, v("changes")).map(Value::from)
        }
        "settings.write_slicer_profiles" => {
            let mut ctx = ctx.clone();
            if let Some(base) = v("base").as_str() {
                ctx.bambu = Some(base.into());
            }
            build::write_slicer_profiles(&ctx, &t, v("printer_key"), v("preset"), v("out_dir"), truthy(v("orca")))
        }
        "settings.write_filaments" => {
            build::write_filaments(ctx, &t, v("presets"), v("colors"), v("out_dir"), truthy(v("orca")))
        }
        "settings.model_id" => build::model_id(ctx, &t, v("printer_key")),
        "brands.on_printer" => brands::on_printer(ctx, &t, v("name"), v("model"), v("slots")),
        "brands.in_slot" => {
            let empty = Obj::new();
            let slot = v("slot").as_object().unwrap_or(&empty);
            brands::in_slot(ctx, &or_text(v("tag")), None, slot, v("spool").as_object()).map(|n| json!(n))
        }
        _ => studio3d_spools::call(ctx, name, a),
    }
}

/// How wide, deep and tall this printer can print.
pub fn bed(ctx: &Ctx, printer: &Value) -> Res<Vec<f64>> {
    let t = tables(ctx)?;
    let bed = &t.printer(printer)?.1["bed"];
    Ok(bed.as_array().into_iter().flatten().filter_map(Value::as_f64).collect())
}

/// What it is called for short: H3C, A1.
pub fn tag(ctx: &Ctx, printer: &Value) -> Res<String> {
    Ok(or_text(&tables(ctx)?.printer(printer)?.1["tag"]))
}

/// One choice there is: its key, and what is known of it.
pub type Choice = (String, Value);

/// The printers, goals or materials there are settings for, in our order.
pub fn choices(ctx: &Ctx, which: &str) -> Res<Vec<Choice>> {
    let t = tables(ctx)?;
    let all = t.print[which].as_object().into_iter().flatten();
    Ok(all.map(|(k, v)| (k.clone(), v.clone())).collect())
}

/// Whether a setting belongs to the print, to the filament or to the fins. None: there is no such setting.
pub fn kind_of(ctx: &Ctx, key: &str) -> Res<Option<&'static str>> {
    let t = tables(ctx)?;
    Ok(["process", "filament", "fins"]
        .into_iter()
        .find(|k| t.all[*k].get(key).is_some()))
}

/// Which OrcaSlicer is used, where it comes from and for which printers.
pub fn orcaslicer(ctx: &Ctx) -> Res {
    Ok(tables(ctx)?.orca.clone())
}

/// The settings a person chose that OrcaSlicer doesn't have, by name.
pub fn not_in_orca(ctx: &Ctx, changes: &Value) -> Res<Vec<String>> {
    let t = tables(ctx)?;
    let lost = orca::lost(&t.orca, changes);
    Ok(lost.iter().map(|(kind, key)| options::name_of(&t, kind, key)).collect())
}

/// Settings for one model on a plate, in OrcaSlicer's words.
pub fn one_in_orca(ctx: &Ctx, process: Obj) -> Res<Obj> {
    Ok(orca::told(&tables(ctx)?.orca, process))
}

/// What a setting is called, and its unit.
pub fn named(ctx: &Ctx, kind: &str, key: &str) -> Res<(String, String)> {
    let t = tables(ctx)?;
    Ok((options::name_of(&t, kind, key), or_text(&t.all[kind][key]["unit"])))
}

fn given_text(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| studio3d_spools::py::text(v))
}

/// The print settings screen's calls. None: not one of ours.
pub fn web(ctx: &Ctx, path: &str, d: &Obj) -> Option<Res> {
    let done = answer(ctx, path, d)?;
    Some(done.map_err(|e| match e {
        Fail::Missing(what) => Fail::Value(format!("missing '{what}'")),
        e => e,
    }))
}

fn answer(ctx: &Ctx, path: &str, d: &Obj) -> Option<Res> {
    let or = |k: &str, usual: &str| {
        if truthy(at(d, k)) {
            at(d, k).clone()
        } else {
            json!(usual)
        }
    };
    let (printer, material, goal) = (or("printer", "h3c"), or("material", "PLA"), or("goal", "everyday"));
    let ask = Ask {
        printer: &printer,
        material: &material,
        goal: &goal,
        brand: at(d, "brand"),
    };
    let changes = at(d, "changes");
    Some(match path {
        "/api/print-settings" => tables(ctx).and_then(|t| {
            let s = Setup::new(ctx, &t, ask)?;
            let got = options::check(&s, changes)?;
            let kind = given_text(at(d, "kind"));
            let want = Want {
                every: truthy(at(d, "every")),
                search: &or_text(at(d, "search")),
                kind: kind.as_deref(),
                each: truthy(at(d, "each")),
            };
            let rows = options::listing(&s, changes, want)?;
            Ok(json!({"settings": rows, "said": got["said"], "warnings": got["warnings"]}))
        }),
        "/api/print-settings/check" if truthy(at(d, "each")) => tables(ctx).and_then(|t| {
            let own = options::for_one(&Setup::new(ctx, &t, ask)?, &changes["process"])?;
            Ok(json!({"changes": {"process": own, "filament": {}, "fins": {}}, "said": [], "warnings": []}))
        }),
        "/api/print-settings/check" => tables(ctx).and_then(|t| options::check(&Setup::new(ctx, &t, ask)?, changes)),
        "/api/print-settings/saved" => saved(ctx),
        "/api/print-settings/save" => tables(ctx).and_then(|t| {
            let name = must(d, "name")?;
            let ask = Ask {
                printer: must(d, "printer")?,
                material: must(d, "material")?,
                ..ask
            };
            options::save(ctx, &t, name, ask, changes)
        }),
        "/api/print-settings/undo" => must(d, "name").and_then(|n| options::undo(ctx, n)),
        "/api/print-settings/delete" => must(d, "name")
            .and_then(|n| options::forget(ctx, n))
            .map(|()| json!({"removed": true})),
        _ => return None,
    })
}

fn saved(ctx: &Ctx) -> Res {
    let mut all: Vec<(String, Value)> = options::saved(ctx)?.into_iter().collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let rows: Vec<Value> = all
        .into_iter()
        .map(|(name, s)| {
            let mut row = Obj::from_iter([("name".into(), json!(name))]);
            let can_undo = truthy(&s["before"]);
            row.extend(s.as_object().cloned().unwrap_or_default());
            row.shift_remove("before");
            row.insert("can_undo".into(), json!(can_undo));
            row.into()
        })
        .collect();
    Ok(json!({"saved": rows}))
}
