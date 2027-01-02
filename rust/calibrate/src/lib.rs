//! Optimizing a printer, or one filament on it. A run is a list of steps. Each is something to do by hand, or a test print with a question
//! about how it came out. The answer becomes a print setting, and the next test is printed with it. This is only the reasoning:
//! which step is next, what its test looks like and what an answer means. Printing and keeping is for app/src/features/calibrate.rs.
//! docs/CALIBRATE.md

pub mod plates;

use plates::{Draw, FLOOR, Test, Thing};
use serde_json::{Value, json};
use std::path::PathBuf;
use studio3d_spools::{
    Ctx, Fail, Res,
    machines::{Flow, Machine, machine},
    no,
    py::{Obj, float, or_text, round, short, text},
};

/// How often one step may be printed before it is left at the best so far.
const ROUNDS: i64 = 3;
/// Pulling back further than this can clog this kind of nozzle.
const MOST_PULL: f64 = 1.2;

fn table(ctx: &Ctx) -> Res {
    let p = ctx.data.join("data/calibrate.json");
    let raw = std::fs::read(&p).map_err(|e| Fail::NoFile(format!("{}: {e}", p.display())))?;
    serde_json::from_slice(&raw).map_err(|e| Fail::Broken(format!("calibrate.json: {e}")))
}

fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

fn known(model: &Value) -> Res<&'static Machine> {
    machine(&or_text(model))
        .filter(|m| m.slices)
        .map_or_else(|| no("this printer can't be optimized from here yet"), Ok)
}

/// A new run. `of`: {printer, model, filament: null or {name, material, color, slot}}. `only`: just this step, as for one problem.
pub fn begin(ctx: &Ctx, id: &str, of: &Value, only: Option<&str>, at: f64) -> Res {
    let m = known(&of["model"])?;
    let kind = if of["filament"].is_null() {
        "printer"
    } else {
        "filament"
    };
    if kind == "filament" && or_text(&of["filament"]["name"]).is_empty() {
        return no("say which filament this is first, with its brand. What is measured is kept for that filament");
    }
    let t = table(ctx)?;
    let all: Vec<String> = list(&t["runs"][kind])
        .map(text)
        .filter(|s| s != "dynamics" || m.flow == Flow::Tower)
        .collect();
    let chosen: Vec<String> = match only {
        None => all,
        Some("flow") => all.into_iter().filter(|s| s == "flow" || s == "fine").collect(),
        Some(one) => all.into_iter().filter(|s| s == one).collect(),
    };
    if chosen.is_empty() {
        return no(format!("there is no step {}", only.unwrap_or_default()));
    }
    let steps: Vec<Value> = chosen
        .iter()
        .map(|s| json!({"id": s, "state": "todo", "round": 1}))
        .collect();
    let run = json!({"id": id, "kind": kind, "printer": of["printer"], "model": m.key, "filament": of["filament"], "made": at, "at": 0, "steps": steps});
    // better now than after the first print
    setup(ctx, &run)?;
    Ok(run)
}

/// What the settings are asked about: this printer with this filament. A printer is tested in the filament the person picks.
fn setup(ctx: &Ctx, run: &Value) -> Res {
    let f = filament(run);
    let s = json!({"printer": run["model"], "material": f["material"], "goal": "everyday", "brand": f["name"]});
    let asked = json!({"printer_key": s["printer"], "material": s["material"], "goal": s["goal"], "brand": s["brand"], "changes": null});
    studio3d_settings::call(ctx, "settings.build", asked.as_object().unwrap_or(&Obj::new()))?;
    Ok(s)
}

/// The filament a test is printed in.
pub fn filament(run: &Value) -> Value {
    for f in [&run["filament"], &run["with"]] {
        if f.is_object() {
            return f.clone();
        }
    }
    json!({"material": "PLA", "name": "", "color": "#FFFFFF", "slot": null})
}

/// Where a setting is now, and how far it may go.
struct Now(Vec<Value>);

impl Now {
    fn of(ctx: &Ctx, run: &Value) -> Res<Self> {
        let s = setup(ctx, run)?;
        let mut all = vec![];
        for kind in ["process", "filament"] {
            let asked = json!({"s": s, "changes": null, "every": true, "kind": kind});
            let got = studio3d_settings::call(ctx, "options.listing", asked.as_object().unwrap_or(&Obj::new()))?;
            all.extend(list(&got).cloned());
        }
        Ok(Self(all))
    }

    fn row(&self, key: &str) -> Res<&Value> {
        self.0
            .iter()
            .find(|r| r["key"] == key)
            .ok_or_else(|| Fail::Value(format!("{} can't be changed here", key.replace('_', " "))))
    }

    fn n(&self, key: &str) -> Res<f64> {
        let v = text(&self.row(key)?["value"]);
        v.trim_end_matches('%')
            .parse()
            .map_err(|_| Fail::Value(format!("{} has no number here", key.replace('_', " "))))
    }

    /// As near to this as it may be.
    fn within(&self, key: &str, n: f64) -> Res<f64> {
        let r = self.row(key)?;
        Ok(n.clamp(
            float(&r["min"]).unwrap_or(f64::MIN),
            float(&r["max"]).unwrap_or(f64::MAX),
        ))
    }
}

/// Numbers from one end to the other, both of them in.
fn spread(from: f64, to: f64, by: f64) -> Vec<f64> {
    let n = ((to - from) / by).abs().round() as usize;
    (0..=n)
        .map(|i| round(from + (to - from).signum() * by * i as f64, 4))
        .collect()
}

/// What one line is, cut across: flat on top and below, round at its sides.
fn area(high: f64, wide: f64) -> f64 {
    high * (wide - high * (1.0 - std::f64::consts::FRAC_PI_4))
}

fn signed(n: f64) -> String {
    if n > 0.0 { format!("+{}", short(n)) } else { short(n) }
}

/// The step a run is at. None: it is over.
pub fn step(run: &Value) -> Option<&Value> {
    run["steps"].get(run["at"].as_u64()? as usize)
}

fn options(values: &[f64], label: impl Fn(f64) -> String) -> Value {
    values.iter().map(|v| json!({"value": v, "label": label(*v)})).collect()
}

/// The test print of the step a run is at, and what its answer will be about: {options, from}. None: nothing is printed in this step.
pub fn test(ctx: &Ctx, run: &Value) -> Res<Option<(Test, Value)>> {
    let Some(step) = step(run) else {
        return no("this is finished");
    };
    let now = Now::of(ctx, run)?;
    let bed = studio3d_settings::bed(ctx, &run["model"])?;
    let fonts: PathBuf = ctx.data.join("tools/data/fonts");
    let draw = Draw {
        fonts: &fonts,
        bed: [bed[0], bed[1]],
    };
    // no supports, no brim: they hide what the test shows
    let plain = || json!({"process": {"enable_support": 0, "brim_type": "no_brim"}, "filament": {}});
    let name = |f: f64| short(f);
    let flat = |things: Vec<Thing>, changes: Value| Test {
        things,
        changes,
        by_height: json!([]),
    };
    Ok(Some(match step["id"].as_str().unwrap_or_default() {
        "layer" => (flat(draw.patches(run["kind"] == "filament"), plain()), json!({})),
        "size" => (flat(vec![draw.block()], plain()), json!({})),
        "reach" => {
            let angles = [50.0, 40.0, 35.0, 30.0, 25.0, 20.0, 15.0];
            let spans: Vec<f64> = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 80.0]
                .into_iter()
                .filter(|s| *s < bed[0] - 120.0 || *s <= 60.0)
                .collect();
            let about = json!({"slopes": options(&angles, |a| format!("{a}°")), "bridges": options(&spans, |s| format!("{s} mm"))});
            (flat(draw.slopes_and_bridges(&angles, &spans)?, plain()), about)
        }
        "speed" => {
            // a line can't go faster than this filament melts
            let (high, wide) = (now.n("layer_height")?, now.n("outer_wall_line_width")?);
            let most = now
                .within("outer_wall_speed", 300.0)?
                .min(now.n("filament_max_volumetric_speed")? / area(high, wide));
            let values: Vec<f64> = [50.0, 80.0, 110.0, 140.0, 170.0, 200.0, 250.0, 300.0]
                .into_iter()
                .filter(|v| *v <= most)
                .collect();
            let each: Vec<_> = values.iter().map(|v| (name(*v), json!({"outer_wall_speed": v, "wall_loops": 2, "sparse_infill_density": "0%", "top_shell_layers": 0, "bottom_shell_layers": 1}))).collect();
            let mut changes = plain();
            // small frames would be slowed down to cool
            changes["filament"]["slow_down_layer_time"] = json!(2);
            (
                flat(draw.frames(&each, [70.0, 24.0, 14.0])?, changes),
                json!({"options": options(&values, |v| format!("{v} mm/s"))}),
            )
        }
        "heat" => {
            let usual = now.n("nozzle_temperature")?;
            let (hi, lo) = (
                now.within("nozzle_temperature", usual + 15.0)?,
                now.within("nozzle_temperature", usual - 15.0)?,
            );
            let (hi, lo) = ((hi / 5.0).floor() * 5.0, (lo / 5.0).ceil() * 5.0);
            if hi <= lo {
                return no("this filament has only one temperature. Skip this step");
            }
            let values = spread(hi, lo, 5.0);
            let labels: Vec<String> = values.iter().map(|v| name(*v)).collect();
            let mut changes = plain();
            changes["filament"] = json!({"nozzle_temperature": hi, "nozzle_temperature_initial_layer": hi});
            // the slicer sets the first heat; each floor after it starts with its own
            let steps: Value = values
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, v)| json!({"from": 1.0 + FLOOR * i as f64, "heat": *v as i64}))
                .collect();
            let test = Test {
                things: vec![draw.tower(&labels, "Temperature tower")?],
                changes,
                by_height: steps,
            };
            (test, json!({"options": options(&values, |v| format!("{v} °C"))}))
        }
        "dynamics" => {
            let values = spread(0.0, 0.06, 0.01);
            let labels: Vec<String> = values.iter().map(|v| name(*v)).collect();
            let steps: Value = values
                .iter()
                .enumerate()
                .map(|(i, v)| json!({"from": if i == 0 { 0.0 } else { 1.0 + FLOOR * i as f64 }, "advance": v}))
                .collect();
            let test = Test {
                things: vec![draw.tower(&labels, "Corner tower")?],
                changes: plain(),
                by_height: steps,
            };
            (test, json!({"options": options(&values, name)}))
        }
        which @ ("flow" | "fine") => {
            let from = now.n("filament_flow_ratio")?;
            let values = if which == "flow" {
                spread(-15.0, 15.0, 5.0)
            } else {
                spread(-4.0, 4.0, 1.0)
            };
            let values: Vec<f64> = values
                .into_iter()
                .filter(|v| {
                    now.within("filament_flow_ratio", from * (1.0 + v / 100.0))
                        .is_ok_and(|n| (n - from * (1.0 + v / 100.0)).abs() < 1e-9)
                })
                .collect();
            let each: Vec<_> = values
                .iter()
                .map(|v| {
                    (
                        if *v == 0.0 { "0".into() } else { signed(*v) },
                        json!({"print_flow_ratio": round(1.0 + v / 100.0, 3)}),
                    )
                })
                .collect();
            (
                flat(draw.tiles(&each, 30.0, 1.6)?, plain()),
                json!({"options": options(&values, |v| format!("{}%", signed(v))), "from": from}),
            )
        }
        "melt" => {
            let usual = now.n("filament_max_volumetric_speed")?;
            let most = now.within("filament_max_volumetric_speed", 999.0)?;
            let values: Vec<f64> = spread(0.75, 1.5, 0.15)
                .iter()
                .map(|k| round((usual * k).min(most), 1))
                .collect();
            let mut values = values;
            values.dedup();
            // a thick, wide line needs less speed for the same amount of plastic
            let (high, wide) = (0.24, 0.6);
            let each: Vec<_> = values
                .iter()
                .map(|v| {
                    let speed = (v / area(high, wide)).round();
                    (name(*v), json!({"layer_height": high, "outer_wall_line_width": wide, "inner_wall_line_width": wide, "outer_wall_speed": speed,
                        "inner_wall_speed": speed, "wall_loops": 2, "sparse_infill_density": "0%", "top_shell_layers": 0, "bottom_shell_layers": 1}))
                })
                .collect();
            let mut changes = plain();
            changes["filament"] = json!({"filament_max_volumetric_speed": most, "slow_down_layer_time": 2});
            (
                flat(draw.frames(&each, [60.0, 20.0, 12.0])?, changes),
                json!({"options": options(&values, |v| format!("{v} mm³/s"))}),
            )
        }
        "strings" => (flat(vec![draw.posts()], plain()), json!({})),
        _ => return Ok(None),
    }))
}

/// What an answer does. `set` goes to what was measured, `again` prints the step once more with it.
#[derive(Debug, Default, PartialEq)]
pub struct Means {
    pub set: Value,
    pub facts: Value,
    pub say: String,
    pub again: bool,
    /// back to an earlier step
    pub back: Option<&'static str>,
}

fn number(v: &Value, what: &str) -> Res<f64> {
    float(v)
        .filter(|n| n.is_finite())
        .ok_or_else(|| Fail::Value(format!("{what} is a number, in mm")))
}

/// One of the numbers that were on the test.
fn picked(step: &Value, which: &str, v: &Value) -> Res<f64> {
    let n = float(v);
    let there = list(&step["about"][which]).filter_map(|o| float(&o["value"]));
    there
        .into_iter()
        .find(|o| n.is_some_and(|n| (n - o).abs() < 1e-6))
        .ok_or_else(|| Fail::Value("choose one of those on the test print".into()))
}

/// What the person saw, as settings. `v` is {pick} or {choice} or the numbers they measured.
pub fn judge(ctx: &Ctx, run: &Value, v: &Value) -> Res<Means> {
    let Some(step) = step(run) else {
        return no("this is finished");
    };
    let (id, round_n) = (or_text(&step["id"]), step["round"].as_i64().unwrap_or(1));
    let last = round_n >= ROUNDS;
    let choice = or_text(&v["choice"]);
    let means = |set: Value, say: &str| Means {
        set,
        say: say.into(),
        ..Means::default()
    };
    if ["setup", "own", "dry"].contains(&id.as_str()) {
        return Ok(means(json!({}), ""));
    }
    let now = Now::of(ctx, run)?;
    let none = choice == "none" && !["strings"].contains(&id.as_str());
    let damp = "Dry the filament, then print this again. Damp filament strings at every temperature.";
    Ok(match id.as_str() {
        "layer" => first_layer(run, &now, &choice, last)?,
        "size" => size(&now, v)?,
        "reach" => {
            let (slope, bridge) = (
                picked(step, "slopes", &v["slope"])?,
                picked(step, "bridges", &v["bridge"])?,
            );
            Means {
                facts: json!({"bridge_mm": bridge, "slope": slope}),
                ..means(
                    json!({"process": {"support_threshold_angle": slope}}),
                    &format!(
                        "Only slopes flatter than {slope}° get supports now. Bridges up to {bridge} mm need none."
                    ),
                )
            }
        }
        "speed" if none => means(
            json!({"process": {"outer_wall_speed": 50}}),
            "The outer wall goes at 50 mm/s now. Ripples at that speed mean something is loose: check the belts, and that the printer stands firmly.",
        ),
        "speed" => {
            let n = picked(step, "options", &v["pick"])?;
            let fastest = list(&step["about"]["options"])
                .filter_map(|o| float(&o["value"]))
                .fold(0.0, f64::max);
            if (n - fastest).abs() < 1e-6 && now.n("outer_wall_speed")? >= n {
                means(json!({}), "Even the fastest is smooth, so the speed stays as it is.")
            } else {
                means(
                    json!({"process": {"outer_wall_speed": n}}),
                    &format!("The outer wall goes at {n} mm/s now."),
                )
            }
        }
        "heat" if none && !last => Means {
            again: true,
            ..means(json!({}), damp)
        },
        "heat" if none => means(
            json!({}),
            "The temperature stays as it was. Dry this spool for longer, then start again.",
        ),
        "heat" => {
            let c = picked(step, "options", &v["pick"])?;
            let first = now.within("nozzle_temperature_initial_layer", c + 5.0)?;
            means(
                json!({"filament": {"nozzle_temperature": c, "nozzle_temperature_initial_layer": first}}),
                &format!("The nozzle prints at {c} °C now, and the first layer at {first} °C."),
            )
        }
        "dynamics" => {
            let k = picked(step, "options", &v["pick"])?;
            means(
                json!({"filament": {"enable_pressure_advance": 1, "pressure_advance": k}}),
                &format!("Flow dynamics is {k} now."),
            )
        }
        "flow" | "fine" => {
            let n = picked(step, "options", &v["pick"])?;
            let from = float(&step["about"]["from"]).unwrap_or(1.0);
            let new = round(now.within("filament_flow_ratio", from * (1.0 + n / 100.0))?, 3);
            let ends: Vec<f64> = list(&step["about"]["options"])
                .filter_map(|o| float(&o["value"]))
                .collect();
            let edge = ends.first() == Some(&n) || ends.last() == Some(&n);
            let set = json!({"filament": {"filament_flow_ratio": new}});
            if edge && !last {
                Means {
                    again: true,
                    ..means(
                        set,
                        &format!(
                            "That was the last tile, so the best may lie further on. Flow is {new} now. Print it once more from there."
                        ),
                    )
                }
            } else {
                means(set, &format!("Flow is {new} now."))
            }
        }
        "melt" if none && !last => {
            let low = round(
                now.within(
                    "filament_max_volumetric_speed",
                    now.n("filament_max_volumetric_speed")? * 0.7,
                )?,
                1,
            );
            Means {
                again: true,
                ..means(
                    json!({"filament": {"filament_max_volumetric_speed": low}}),
                    "All of them were too fast. Print it again, slower. If that is uneven too, the nozzle may be partly blocked.",
                )
            }
        }
        "melt" if none => means(
            json!({}),
            "This is very slow for a nozzle that is clean. See Fix a problem, Too little plastic.",
        ),
        "melt" => {
            let n = picked(step, "options", &v["pick"])?;
            let safe = round(now.within("filament_max_volumetric_speed", n * 0.95)?, 1);
            means(
                json!({"filament": {"filament_max_volumetric_speed": safe}}),
                &format!("It never goes past {safe} mm³/s now, a little under what you chose."),
            )
        }
        "strings" => strings(&now, &choice, round_n)?,
        _ => return no("this step has no answer"),
    })
}

fn first_layer(run: &Value, now: &Now, choice: &str, last: bool) -> Res<Means> {
    let ratio = |by: f64| -> Res<Value> {
        let n = round(
            now.within("initial_layer_flow_ratio", now.n("initial_layer_flow_ratio")? + by)?,
            2,
        );
        Ok(json!({"process": {"initial_layer_flow_ratio": n}}))
    };
    let (set, say, back) = match choice {
        "good" => {
            return Ok(Means {
                set: json!({}),
                say: "The first layer is right.".into(),
                ..Means::default()
            });
        }
        "gaps" => (ratio(0.04)?, "The first layer gets a little more plastic.", None),
        "ridges" => (ratio(-0.04)?, "The first layer gets a little less plastic.", None),
        "loose" if run["kind"] == "filament" => {
            let c = now.within(
                "textured_plate_temp_initial_layer",
                now.n("textured_plate_temp_initial_layer")? + 5.0,
            )?;
            (
                json!({"filament": {"textured_plate_temp_initial_layer": c}}),
                "The plate is 5 °C warmer for the first layer. Wash it with dish soap and warm water before you print again.",
                None,
            )
        }
        "loose" => {
            let v = (now.n("initial_layer_speed")? * 0.7).round();
            (
                json!({"process": {"initial_layer_speed": now.within("initial_layer_speed", v)?}}),
                "The first layer goes slower. Wash the plate with dish soap and warm water before you print again.",
                None,
            )
        }
        "uneven" => {
            let has = list(&run["steps"]).any(|s| s["id"] == "own");
            (
                json!({}),
                "Wipe the plate and what it lies on, so nothing is under it. Then let the printer measure the plate again. If one place stays bad, the plate may be bent.",
                has.then_some("own"),
            )
        }
        _ => return no("choose what it looks like"),
    };
    let say = if last {
        format!(
            "{say} That was the third try, so go on. Start this step again after the plate is washed and the printer has measured itself."
        )
    } else {
        say.into()
    };
    Ok(Means {
        set,
        say,
        again: !last && back.is_none(),
        back: back.filter(|_| !last),
        ..Means::default()
    })
}

/// From what was measured to the slicer's corrections. Each adds to what it is already.
fn size(now: &Now, v: &Value) -> Res<Means> {
    let (outside, hole, bottom) = (
        number(&v["outside"], "the width")?,
        number(&v["hole"], "the hole")?,
        number(&v["bottom"], "the bottom width")?,
    );
    for (n, want) in [(outside, 40.0), (hole, 12.0), (bottom, 40.0)] {
        if (n - want).abs() > 1.0 {
            return no(format!(
                "{} mm is far from {} mm. Measure again, in millimeters",
                short(n),
                short(want)
            ));
        }
    }
    let plus = |key: &str, by: f64| -> Res<f64> { Ok(round(now.within(key, now.n(key)? + by)?, 2)) };
    let set = json!({"process": {
        "xy_contour_compensation": plus("xy_contour_compensation", (40.0 - outside) / 2.0)?,
        "xy_hole_compensation": plus("xy_hole_compensation", (12.0 - hole) / 2.0)?,
        "elefant_foot_compensation": plus("elefant_foot_compensation", (bottom - outside) / 2.0)?,
    }});
    Ok(Means { set, say: "Parts, holes and the bottom edge are corrected now. For two parts that slide into each other, still leave 0.2 to 0.3 mm of room.".into(), ..Means::default() })
}

fn strings(now: &Now, choice: &str, round_n: i64) -> Res<Means> {
    if choice == "none" {
        return Ok(Means {
            set: json!({}),
            say: "No strings. Nothing more to change.".into(),
            ..Means::default()
        });
    }
    if choice != "few" && choice != "many" {
        return no("choose what it looks like");
    }
    let pull = now.n("filament_retraction_length").unwrap_or(0.8);
    let heat = now.n("nozzle_temperature")?;
    let more = round(pull + if choice == "many" { 0.4 } else { 0.2 }, 2).min(MOST_PULL);
    let cooler = now.within("nozzle_temperature", heat - 5.0)?;
    let again = round_n < ROUNDS;
    let (set, say) = if round_n == 1 && more > pull {
        (
            json!({"filament": {"filament_retraction_length": now.within("filament_retraction_length", more)?}}),
            format!("It pulls back {} mm now.", short(more)),
        )
    } else if cooler < heat {
        (
            json!({"filament": {"nozzle_temperature": cooler}}),
            format!("The nozzle is at {} °C now.", short(cooler)),
        )
    } else {
        return Ok(Means {
            set: json!({}),
            say: "The settings can't do more. Dry this spool for longer, then print this step again.".into(),
            ..Means::default()
        });
    };
    let say = if again {
        say
    } else {
        format!(
            "{say} A few hairs can be wiped off. If it still strings a lot, the filament is damp: dry it, then start this step again."
        )
    };
    Ok(Means {
        set,
        say,
        again,
        ..Means::default()
    })
}

/// The run after an answer.
pub fn after(run: &mut Value, means: &Means, answer: &Value) {
    let at = run["at"].as_u64().unwrap_or(0) as usize;
    let s = &mut run["steps"][at];
    let mut said = list(&s["answers"]).cloned().collect::<Vec<_>>();
    said.push(json!({"answer": answer, "set": means.set, "say": means.say, "job": s["job"]}));
    s["answers"] = said.into();
    s["say"] = means.say.clone().into();
    for k in ["job", "about", "started", "seen"] {
        s[k] = Value::Null;
    }
    if means.again {
        s["state"] = "todo".into();
        s["round"] = json!(s["round"].as_i64().unwrap_or(1) + 1);
    } else if let Some(back) = means.back {
        s["state"] = "todo".into();
        s["round"] = json!(s["round"].as_i64().unwrap_or(1) + 1);
        let i = list(&run["steps"]).position(|x| x["id"] == back);
        if let Some(i) = i {
            run["steps"][i]["state"] = "todo".into();
            run["at"] = json!(i);
        }
    } else {
        s["state"] = "done".into();
        on(run);
    }
}

/// To the next step that isn't done.
fn on(run: &mut Value) {
    let n = list(&run["steps"])
        .position(|s| s["state"] == "todo" || s["state"] == "made")
        .unwrap_or(list(&run["steps"]).count());
    run["at"] = json!(n);
}

pub fn skip(run: &mut Value) -> Res<()> {
    if step(run).is_none() {
        return no("this is finished");
    }
    let at = run["at"].as_u64().unwrap_or(0) as usize;
    run["steps"][at]["state"] = "skipped".into();
    on(run);
    Ok(())
}

/// Opens one step again, whatever came of it.
pub fn redo(run: &mut Value, id: &str) -> Res<()> {
    let Some(i) = list(&run["steps"]).position(|s| s["id"] == id) else {
        return no("there is no such step");
    };
    run["steps"][i] = json!({"id": id, "state": "todo", "round": 1, "answers": run["steps"][i]["answers"]});
    run["at"] = json!(i);
    Ok(())
}

/// A run with its words, for a page or an agent.
pub fn shown(ctx: &Ctx, run: &Value) -> Res {
    let (t, mut out) = (table(ctx)?, run.clone());
    for s in out["steps"].as_array_mut().into_iter().flatten() {
        for (k, v) in t["steps"][or_text(&s["id"])].as_object().into_iter().flatten() {
            s[k] = v.clone();
        }
        if let Some(a) = s["about"].as_object().cloned() {
            for k in ["options", "slopes", "bridges"] {
                if let Some(v) = a.get(k) {
                    s[k] = v.clone();
                }
            }
        }
    }
    out["over"] = step(run).is_none().into();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(steps: &[&str]) -> Value {
        json!({"kind": "filament", "at": 0, "steps": steps.iter().map(|s| json!({"id": s, "state": "todo", "round": 1})).collect::<Vec<_>>()})
    }

    fn now(rows: &[(&str, f64, f64, f64)]) -> Now {
        Now(rows
            .iter()
            .map(|(k, v, lo, hi)| json!({"key": k, "value": v, "min": lo, "max": hi}))
            .collect())
    }

    #[test]
    fn measured_sizes_become_the_slicers_corrections() {
        let n = now(&[
            ("xy_contour_compensation", 0.0, -0.5, 0.5),
            ("xy_hole_compensation", 0.05, -0.5, 0.5),
            ("elefant_foot_compensation", 0.15, 0.0, 0.5),
        ]);
        let m = size(&n, &json!({"outside": "40.1", "hole": 11.8, "bottom": 40.3})).unwrap();
        assert_eq!(
            m.set["process"],
            json!({"xy_contour_compensation": -0.05, "xy_hole_compensation": 0.15, "elefant_foot_compensation": 0.25})
        );
        assert!(size(&n, &json!({"outside": 4.0, "hole": 12, "bottom": 40})).is_err());
        assert!(size(&n, &json!({"outside": 40, "bottom": 40})).is_err());
    }

    #[test]
    fn strings_change_one_thing_at_a_time_and_stop() {
        let n = now(&[
            ("filament_retraction_length", 0.8, 0.0, 2.0),
            ("nozzle_temperature", 245.0, 240.0, 260.0),
        ]);
        let one = strings(&n, "few", 1).unwrap();
        assert_eq!(
            (one.set, one.again),
            (json!({"filament": {"filament_retraction_length": 1.0}}), true)
        );
        let two = strings(&n, "many", 2).unwrap();
        assert_eq!(
            (two.set, two.again),
            (json!({"filament": {"nozzle_temperature": 240.0}}), true)
        );
        assert!(!strings(&n, "many", 3).unwrap().again);
        let coolest = now(&[
            ("filament_retraction_length", 1.2, 0.0, 2.0),
            ("nozzle_temperature", 240.0, 240.0, 260.0),
        ]);
        assert_eq!(strings(&coolest, "many", 1).unwrap().set, json!({}));
    }

    #[test]
    fn a_run_goes_on_repeats_goes_back_and_ends() {
        let mut r = run(&["own", "layer", "size"]);
        r["kind"] = "printer".into();
        let go = |r: &mut Value, m: Means| after(r, &m, &json!({}));
        go(&mut r, Means::default());
        assert_eq!(r["at"], 1);
        go(
            &mut r,
            Means {
                again: true,
                ..Means::default()
            },
        );
        assert_eq!((&r["at"], &r["steps"][1]["round"]), (&json!(1), &json!(2)));
        go(
            &mut r,
            Means {
                back: Some("own"),
                ..Means::default()
            },
        );
        assert_eq!(r["at"], 0);
        go(&mut r, Means::default());
        assert_eq!(
            (&r["at"], &r["steps"][1]["round"]),
            (&json!(1), &json!(3)),
            "the round is kept"
        );
        skip(&mut r).unwrap();
        go(&mut r, Means::default());
        assert!(step(&r).is_none() && skip(&mut r).is_err());
        redo(&mut r, "layer").unwrap();
        assert_eq!((&r["at"], &r["steps"][1]["state"]), (&json!(1), &json!("todo")));
    }

    #[test]
    fn steps_between_two_numbers() {
        assert_eq!(spread(-4.0, 4.0, 1.0).len(), 9);
        assert_eq!(spread(250.0, 235.0, 5.0), [250.0, 245.0, 240.0, 235.0]);
        assert_eq!(signed(5.0) + &signed(-5.0), "+5-5");
    }
}
