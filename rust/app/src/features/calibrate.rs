//! Optimizing a printer or a filament step by step, fixing problems, and looking after a printer. What the steps are and what an answer
//! means is in rust/calibrate. Here is the rest: whose run it is, its test prints, and following them on the printer. A test is an ordinary
//! print, so a person presses Print for it as for any other. docs/CALIBRATE.md

use super::word;
use crate::{
    Desk, Request, Said,
    agents::{Call, Out},
    each, gone, hex, json_file, need, some,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::UNIX_EPOCH,
};
use studio3d_calibrate::{self as steps, plates};
use studio3d_settings::bed;
use studio3d_spools::{
    Ctx, Res, keep,
    known::known,
    machines::{Flow, machine},
    no,
    py::{Obj, at, float, int, or_text, text, truthy},
};

/// A printer still says how its last print ended for a moment after it took a new one. No test is done sooner than this.
const SOONEST: f64 = 180.0;
/// What people tell about a fix is kept this often.
const TOLD: usize = 500;
const DAY: f64 = 86400.0;

static ONE: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> f64 {
    UNIX_EPOCH.elapsed().unwrap_or_default().as_secs_f64()
}

fn write(path: &Path, v: &Value) -> Res<()> {
    fs::create_dir_all(path.parent().unwrap_or(path))?;
    Ok(keep::write(path, v.to_string(), keep::USUAL)?)
}

// ---- a person's runs

fn place(desk: &Desk, id: &str) -> Res<PathBuf> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return gone("that isn't here any more");
    }
    Ok(desk.out.join("_optimize").join(format!("{id}.json")))
}

fn load(desk: &Desk, id: &str) -> Res {
    json_file(&place(desk, id)?).map_or_else(|| gone("that isn't here any more"), Ok)
}

fn save(desk: &Desk, run: &Value) -> Res<()> {
    write(&place(desk, &or_text(&run["id"]))?, run)
}

fn runs(desk: &Desk) -> Vec<Value> {
    let all = fs::read_dir(desk.out.join("_optimize")).into_iter().flatten().flatten();
    let mut all: Vec<Value> = all.filter_map(|e| json_file(&e.path())).collect();
    all.sort_by(|a, b| {
        float(&b["made"])
            .unwrap_or(0.0)
            .total_cmp(&float(&a["made"]).unwrap_or(0.0))
    });
    all
}

fn index(run: &Value) -> usize {
    run["at"].as_u64().unwrap_or(0) as usize
}

/// What lies in a slot of a printer, as far as anyone told.
fn in_slot(desk: &Desk, printer: &str, slot: &Value) -> Res {
    let s = desk.app.printers().summary(printer)?;
    let at = |k: usize| int(&slot[k]);
    let Some(f) =
        each(&s["filaments"]).find(|f| int(&f["unit"]) == at(0) && int(&f["slot"]) == at(1) && f["loaded"] == true)
    else {
        return no("nothing is loaded there");
    };
    let name = or_text(&f["filament"]);
    // "Generic PLA" is what a printer says when nobody knows
    let name = if name.starts_with("Generic") {
        String::new()
    } else {
        name
    };
    Ok(
        json!({"name": name, "material": or_text(&f["material"]).to_uppercase(), "color": f["color"], "label": f["label"], "slot": slot}),
    )
}

fn filament(desk: &Desk, printer: &str, d: &Value) -> Res {
    if d["slot"].is_array() {
        return in_slot(desk, printer, &d["slot"]);
    }
    if d.is_object() {
        let material = text(need(d, "material")?).to_uppercase();
        return Ok(json!({"name": or_text(&d["name"]), "material": material, "color": d["color"], "slot": null}));
    }
    Ok(Value::Null)
}

/// d: {printer, filament: {slot} or {name, material, color} for optimizing that, with: the same for what a printer is tested in, only: one step}
fn begin(desk: &Desk, d: &Value) -> Res {
    let printer = text(need(d, "printer")?);
    let model = desk.app.printers().model(&printer)?;
    let fil = filament(desk, &printer, &d["filament"])?;
    let of = json!({"printer": printer, "model": model, "filament": fil});
    let _one = turn();
    let mut run = steps::begin(desk.ctx(), &hex(6), &of, some(d, "only"), now())?;
    run["with"] = filament(desk, &printer, &d["with"])?;
    save(desk, &run)?;
    view(desk, run)
}

/// Brings a run up to date with its printer.
fn follow(desk: &Desk, run: &mut Value) -> Res<()> {
    let i = index(run);
    let s = run["steps"][i].clone();
    if s["state"] == "made" && desk.plan(&or_text(&s["job"])).is_err() {
        run["steps"][i]["state"] = "todo".into(); // the person deleted it
        return save(desk, run);
    }
    if s["state"] != "printing" {
        return Ok(());
    }
    let all = desk.app.printers().now()?;
    let Some(p) = each(&all).find(|p| p["name"] == run["printer"]) else {
        return Ok(());
    };
    let (ours, old) = (
        p["job"] == s["title"],
        now() - float(&s["started"]).unwrap_or(0.0) > SOONEST,
    );
    let over = match p["state"].as_str().unwrap_or_default() {
        "FINISH" if ours && old => "look",
        "FAILED" if ours && old => "failed",
        _ => {
            run["steps"][i]["now"] = if ours {
                p.clone()
            } else {
                json!({"online": p["online"], "state_text": p["state_text"], "busy": false})
            };
            return Ok(());
        }
    };
    run["steps"][i]["state"] = over.into();
    save(desk, run)
}

/// A run as people and agents see it.
fn view(desk: &Desk, mut run: Value) -> Res {
    let ctx = desk.ctx();
    let mut out = {
        follow(desk, &mut run)?;
        steps::shown(ctx, &run)?
    };
    let m = machine(&or_text(&run["model"]));
    out["model_name"] = json!(m.map(|m| m.name));
    out["starts"] = m.is_some_and(|m| m.place.is_some()).into();
    let i = index(&run);
    let Some(id) = run["steps"][i]["id"].as_str() else {
        return Ok(out);
    };
    if id == "setup" {
        let care = known(ctx, "care")?;
        out["steps"][i]["todo"] = each(&care)
            .filter(|c| {
                c["when"] == "new"
                    && c["id"] != "first-measure"
                    && c["id"] != "first-print"
                    && is_for(c, &or_text(&run["model"]))
            })
            .cloned()
            .collect();
    } else if id == "own" {
        out["steps"][i]["measures"] = m.map_or(json!([]), |m| m.measures.iter().map(|x| x.words()).collect());
    } else if id == "dry" {
        let f = steps::filament(&run);
        let ask = json!({"printer_key": run["model"], "material": f["material"], "goal": "everyday", "brand": f["name"], "changes": null});
        out["steps"][i]["dry"] = desk.ask("settings.build", ask)?["dry"].take();
    }
    let job = or_text(&run["steps"][i]["job"]);
    if let (false, Ok(plan)) = (job.is_empty(), desk.plan(&job)) {
        out["steps"][i]["slice"] = plan["slice"].clone();
    }
    Ok(out)
}

fn looked(desk: &Desk, id: &str) -> Res {
    let _one = turn();
    view(desk, load(desk, id)?)
}

/// Gets the test of the step it is at ready to print. Asked twice, it gives the same one.
fn make(desk: &Desk, id: &str) -> Res {
    let ctx = desk.ctx();
    let mut run = load(desk, id)?;
    follow(desk, &mut run)?;
    let i = index(&run);
    let Some(step) = steps::step(&run) else {
        return no("this is finished");
    };
    if step["state"] == "made" || step["state"] == "printing" {
        return view(desk, run);
    }
    let Some((test, about)) = steps::test(ctx, &run)? else {
        return no("nothing is printed in this step");
    };
    let count = int(&run["prints"]).unwrap_or(0) + 1;
    let words = steps::shown(ctx, &run)?;
    let f = steps::filament(&run);
    let whose = if run["kind"] == "printer" || !truthy(&f["name"]) {
        &run["printer"]
    } else {
        &f["name"]
    };
    let whose = or_text(whose);
    let title = format!(
        "{} test {count}, {}",
        or_text(&words["steps"][i]["name"]),
        whose.split(", spool ").next().unwrap_or_default()
    );
    let size = bed(ctx, &run["model"])?;
    fs::create_dir_all(&desk.uploads)?;
    let file = desk.uploads.join(format!("test-{id}-{count}.3mf"));
    plates::write(&test.things, [size[0], size[1]], &file)?;
    let each_one: Vec<Value> = test
        .things
        .iter()
        .map(|t| json!({"supports": false, "process": t.process}))
        .collect();
    let color = if truthy(&f["color"]) {
        f["color"].clone()
    } else {
        json!("#FFFFFF")
    };
    let made = {
        let _turn = desk.turn();
        desk.prepare_plate(
            json!({"path": file, "printer": run["model"], "goal": "everyday", "name": title, "objects": each_one,
            "filaments": [{"color": color, "material": f["material"], "filament": some(&f, "name"), "slot": f["slot"]}],
            "changes": test.changes, "by_height": test.by_height, "skip": ["*"]}),
        )?
    };
    if made["slice"]["sliced"] != true {
        return no(some(&made["slice"], "reason")
            .unwrap_or("the test could not be sliced")
            .to_string());
    }
    let _one = turn();
    let mut run = load(desk, id)?;
    if index(&run) != i {
        return no("you went on to another step meanwhile");
    }
    run["prints"] = json!(count);
    let s = &mut run["steps"][i];
    for (k, v) in [
        ("state", json!("made")),
        ("job", made["job"].clone()),
        ("title", json!(title)),
        ("about", about),
    ] {
        s[k] = v;
    }
    save(desk, &run)?;
    view(desk, run)
}

/// A print was started. If it is a test, its run waits for it from now on.
pub fn started(desk: &Desk, job: &str) {
    let _one = turn();
    for mut run in runs(desk) {
        let i = index(&run);
        if run["steps"][i]["job"] == job {
            run["steps"][i]["state"] = "printing".into();
            run["steps"][i]["started"] = json!(now());
            if let Err(e) = save(desk, &run) {
                eprintln!("optimize: {}", e.words());
            }
        }
    }
}

fn hide(desk: &Desk, job: &Value) {
    let ask = json!({"jobs": [job], "on": true});
    // a test that is over only fills the list; one that was deleted is fine too
    studio3d_prints::hide(&desk.prints(), ask.as_object().unwrap_or(&Obj::new())).ok();
}

/// d: {id, step, answer}. `step` guards against an answer that was sent twice.
fn answer(desk: &Desk, d: &Value) -> Res {
    let ctx = desk.ctx();
    let _one = turn();
    let mut run = load(desk, &text(need(d, "id")?))?;
    let (said, i) = (&d["answer"], index(&run));
    if run["steps"][i]["id"] != *need(d, "step")? {
        return no("that step was answered already");
    }
    let prints = !["setup", "own", "dry"].contains(&run["steps"][i]["id"].as_str().unwrap_or_default());
    if prints && run["steps"][i]["about"].is_null() {
        return no("print the test first");
    }
    let means = steps::judge(ctx, &run, said)?;
    let f = steps::filament(&run);
    let own = run["kind"] == "filament";
    if ["process", "filament"].iter().any(|k| truthy(&means.set[*k])) || truthy(&means.facts) {
        desk.ask(
            "measured.keep",
            json!({"printer": run["model"], "material": f["material"], "filament": if own { f["name"].clone() } else { Value::Null },
                   "set": means.set, "facts": means.facts}),
        )?;
        studio3d_spools::journal::line(
            "optimize.measured",
            &json!({"step": run["steps"][i]["id"], "model": run["model"], "whose": run["kind"]}),
        );
    }
    let job = run["steps"][i]["job"].clone();
    if run["steps"][i]["id"] == "own" {
        noted(ctx, &or_text(&run["printer"]), "first-measure")?;
    }
    steps::after(&mut run, &means, said);
    run["said"] = means.say.into();
    save(desk, &run)?;
    if truthy(&job) {
        hide(desk, &job);
    }
    view(desk, run)
}

fn change(desk: &Desk, d: &Value, how: impl FnOnce(&mut Value) -> Res<()>) -> Res {
    let _one = turn();
    let mut run = load(desk, &text(need(d, "id")?))?;
    how(&mut run)?;
    run["said"] = Value::Null;
    save(desk, &run)?;
    view(desk, run)
}

/// The person looked, or printed the file in another way.
fn printed(run: &mut Value) -> Res<()> {
    let i = index(run);
    if run["steps"][i]["about"].is_null() {
        return no("print the test first");
    }
    run["steps"][i]["state"] = "look".into();
    Ok(())
}

/// The same test once more, as after a print that failed.
fn retry(run: &mut Value) -> Res<()> {
    let i = index(run);
    if steps::step(run).is_none() {
        return no("this is finished");
    }
    run["steps"][i]["state"] = "todo".into();
    Ok(())
}

fn all(desk: &Desk) -> Res {
    let t = known(desk.ctx(), "printers")?;
    let brief = |mut r: Value| {
        let n = each(&r["steps"]).count();
        let done = each(&r["steps"])
            .filter(|s| s["state"] == "done" || s["state"] == "skipped")
            .count();
        let over = steps::step(&r).is_none();
        r["progress"] = json!({"done": done, "of": n, "over": over});
        if let Some(r) = r.as_object_mut() {
            r.shift_remove("steps");
        }
        r
    };
    let machines: Vec<Value> = each(&t)
        .filter_map(|p| machine(p["id"].as_str()?))
        .map(|m| json!({"key": m.key, "name": m.name, "bed": studio3d_settings::bed(desk.ctx(), &json!(m.key)).unwrap_or_default(), "bed_max": m.bed_max, "nozzle_max": m.nozzle_max, "open": m.open, "starts": m.place.is_some(), "slices": m.slices,
                        "flow_tower": m.flow == Flow::Tower}))
        .collect();
    Ok(
        json!({"runs": runs(desk).into_iter().take(50).map(brief).collect::<Vec<_>>(), "measured": desk.ask("measured.all", json!({}))?, "machines": machines}),
    )
}

// ---- problems, and what helped

fn told_file(ctx: &Ctx) -> PathBuf {
    ctx.config.join("fixes.json")
}

/// The steps for a problem, likeliest first, and how often each helped here.
fn problems(desk: &Desk, id: &str, model: &str) -> Res {
    let ctx = desk.ctx();
    let log = json_file(&told_file(ctx)).unwrap_or_else(|| json!([]));
    let mut out = vec![];
    for p in each(&known(ctx, "problems")?).filter(|p| id.is_empty() || p["id"] == id) {
        let mut p = p.clone();
        let fits: Vec<Value> = each(&p["steps"])
            .filter(|s| model.is_empty() || is_for(s, model))
            .map(|s| {
                let mut s = s.clone();
                let told = |yes: bool| {
                    each(&log)
                        .filter(|l| l["problem"] == p["id"] && l["step"] == s["do"] && l["helped"] == yes)
                        .count()
                };
                let (yes, no) = (told(true), told(false));
                s["helped"] = json!({"yes": yes, "no": no});
                s
            })
            .collect();
        p["steps"] = fits.into();
        out.push(p);
    }
    if out.is_empty() {
        return no("there is no such problem in the list");
    }
    let log = log.as_array().map_or(&[][..], |l| l);
    Ok(json!({"problems": out, "log": log.iter().rev().take(20).collect::<Vec<_>>()}))
}

/// d: {problem, step: its `do`, helped, printer, filament}
fn tell(desk: &Desk, d: &Value) -> Res {
    let ctx = desk.ctx();
    let (problem, step) = (text(need(d, "problem")?), text(need(d, "step")?));
    let all = known(ctx, "problems")?;
    let Some(p) = each(&all).find(|p| p["id"] == problem) else {
        return no("there is no such problem in the list");
    };
    if !each(&p["steps"]).any(|s| s["do"] == step) {
        return no("that isn't one of its steps");
    }
    let short = |k: &str| some(d, k).map(|s| s.chars().take(120).collect::<String>());
    let _one = turn();
    let mut log: Vec<Value> = json_file(&told_file(ctx))
        .as_ref()
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    log.push(json!({"at": now(), "problem": problem, "step": step, "helped": truthy(need(d, "helped")?), "printer": short("printer"), "filament": short("filament")}));
    let extra = log.len().saturating_sub(TOLD);
    log.drain(..extra);
    write(&told_file(ctx), &log.into())?;
    Ok(json!({"noted": true}))
}

// ---- looking after a printer

fn is_for(x: &Value, model: &str) -> bool {
    !x["printers"].is_array() || each(&x["printers"]).any(|p| p == model)
}

fn care_file(ctx: &Ctx) -> PathBuf {
    ctx.config.join("care.json")
}

fn noted(ctx: &Ctx, printer: &str, id: &str) -> Res<()> {
    let mut all = json_file(&care_file(ctx))
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    all[printer][id] = json!(now());
    write(&care_file(ctx), &all)
}

/// What to do for each printer, and when it is due. Nothing is late before it was done once: nobody knows when that was.
fn care(desk: &Desk, only: &str) -> Res {
    let ctx = desk.ctx();
    let (tasks, done) = (known(ctx, "care")?, json_file(&care_file(ctx)).unwrap_or_default());
    let saved = desk.ask("printer.list_printers", json!({}))?;
    let of = |p: &Value| {
        let (name, model) = (or_text(&p["name"]), or_text(&p["model"]));
        let all: Vec<Value> = each(&tasks)
            .filter(|t| is_for(t, &model))
            .map(|t| {
                let mut t = t.clone();
                let last = float(&done[&name][or_text(&t["id"])]);
                let left = last
                    .zip(float(&t["days"]))
                    .map(|(l, d)| ((l + d * DAY - now()) / DAY).ceil());
                t["last"] = json!(last);
                t["days_left"] = json!(left);
                t
            })
            .collect();
        let due = all
            .iter()
            .filter(|t| float(&t["days_left"]).is_some_and(|d| d <= 0.0))
            .count();
        json!({"printer": name, "model": model, "due": due, "tasks": all})
    };
    Ok(json!({"printers": each(&saved).filter(|p| only.is_empty() || p["name"] == only).map(of).collect::<Vec<_>>()}))
}

/// d: {printer, task}
fn cared(desk: &Desk, d: &Value) -> Res {
    let (printer, id) = (text(need(d, "printer")?), text(need(d, "task")?));
    desk.app.printers().model(&printer)?;
    if !each(&known(desk.ctx(), "care")?).any(|t| t["id"] == id) {
        return no("there is no such task");
    }
    let _one = turn();
    noted(desk.ctx(), &printer, &id)?;
    care(desk, &printer)
}

// ---- the two ways in

pub fn route(r: &Request, asked: &str, private: bool) -> Said {
    if private {
        return None;
    }
    let desk = &r.desk;
    let sent = |go: &dyn Fn(&Value) -> Res| r.json().and_then(|d| go(&d));
    let done = match asked {
        "GET /api/optimize" => all(desk),
        "GET /api/optimize/run" => looked(desk, r.q("id")),
        "POST /api/optimize/begin" => sent(&|d| begin(desk, d)),
        "POST /api/optimize/print" => sent(&|d| make(desk, &text(need(d, "id")?))),
        "POST /api/optimize/answer" => sent(&|d| answer(desk, d)),
        "POST /api/optimize/printed" => sent(&|d| change(desk, d, printed)),
        "POST /api/optimize/retry" => sent(&|d| change(desk, d, retry)),
        "POST /api/optimize/skip" => sent(&|d| change(desk, d, steps::skip)),
        "POST /api/optimize/redo" => sent(&|d| change(desk, d, |run| steps::redo(run, &text(need(d, "step")?)))),
        "POST /api/optimize/delete" => sent(&|d| {
            let _one = turn();
            fs::remove_file(place(desk, &text(need(d, "id")?))?)?;
            Ok(json!({"deleted": true}))
        }),
        "POST /api/optimize/measured/undo" => sent(&|d| desk.ask("measured.undo", json!({"key": need(d, "key")?}))),
        "POST /api/optimize/measured/forget" => sent(&|d| desk.ask("measured.forget", json!({"key": need(d, "key")?}))),
        "GET /api/problems" => problems(desk, r.q("id"), r.q("model")),
        "POST /api/problems/tell" => sent(&|d| tell(desk, d)),
        "GET /api/care" => care(desk, r.q("printer")),
        "POST /api/care/done" => sent(&|d| cared(desk, d)),
        _ => return None,
    };
    Some(done.map(Into::into))
}

/// A run for an agent: only the step it is at, and what to do about it.
fn for_agent(c: &Call, run: &Value) -> Value {
    let i = index(run);
    let s = &run["steps"][i];
    let page = c.page(&format!("/optimize/{}", or_text(&run["id"])));
    let next = match (s["id"].as_str(), s["state"].as_str()) {
        (None, _) => "It is done. Later prints use what was measured by themselves.".to_string(),
        (Some("own"), _) => format!("Only the person can start this, at {page}. Answer with {{}} when the printer has finished."),
        (Some("setup" | "dry"), _) => "Go through it with the person. Answer with {} when they say it is done.".into(),
        (_, Some("made")) => "Ask for it with print_request, like any print.".into(),
        (_, Some("printing")) => "It prints. Look again later, or pass printed when the person says it is done.".into(),
        (_, Some("look")) => "Show the person what to look at, and answer with what they say they see. Never guess it from a picture without telling them.".into(),
        (_, Some("failed")) => "The print failed. Find out why first (problem_fix), then retry.".into(),
        _ => "Get the test ready with `do`: print.".into(),
    };
    json!({"run": run["id"], "kind": run["kind"], "printer": run["printer"], "filament": run["filament"]["name"], "said": run["said"], "step": s,
           "steps": each(&run["steps"]).map(|s| json!([s["id"], s["state"]])).collect::<Vec<_>>(), "next": next, "page": page})
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let desk = &c.desk;
    let given = || Value::from(a.clone());
    let slot = || {
        let (u, s) = (at(a, "unit"), at(a, "slot"));
        if u.is_null() || s.is_null() {
            Value::Null
        } else {
            json!({"slot": [u, s]})
        }
    };
    let done = match name {
        "optimize_list" => all(desk),
        "optimize_start" => {
            let mut d = given();
            let what = if slot().is_null() {
                at(a, "filament").clone()
            } else {
                slot()
            };
            let printer = word(a, "what", "filament") == "printer";
            if !printer && what.is_null() {
                return Some(no("say which filament: its unit and slot, or its name and material"));
            }
            d["filament"] = if printer { Value::Null } else { what.clone() };
            d["with"] = if printer { what } else { Value::Null };
            begin(desk, &d).map(|r| {
                c.did(format!("Started to optimize {}", or_text(&d["printer"])));
                for_agent(c, &r)
            })
        }
        "optimize_step" => {
            let id = word(a, "run", "");
            let mut d = json!({"id": id, "step": at(a, "step"), "answer": at(a, "answer")});
            if d["answer"].is_null() {
                d["answer"] = json!({});
            }
            match word(a, "do", "look").as_str() {
                "look" => looked(desk, &id),
                "print" => make(desk, &id),
                "answer" => answer(desk, &d),
                "printed" => change(desk, &d, printed),
                "retry" => change(desk, &d, retry),
                "skip" => change(desk, &d, steps::skip),
                "redo" => change(desk, &d, |run| steps::redo(run, &or_text(at(a, "step")))),
                _ => no("do is look, print, answer, printed, retry, skip or redo"),
            }
            .map(|r| for_agent(c, &r))
        }
        "optimize_undo" => {
            let how = if truthy(at(a, "all")) {
                "measured.forget"
            } else {
                "measured.undo"
            };
            desk.ask(how, json!({"key": at(a, "key")}))
        }
        "problem_fix" => {
            if truthy(at(a, "tried")) {
                tell(
                    desk,
                    &json!({"problem": at(a, "problem"), "step": at(a, "tried"), "helped": truthy(at(a, "helped")),
                                   "printer": at(a, "printer"), "filament": at(a, "filament")}),
                )
            } else {
                let printer = word(a, "printer", "");
                let model = if printer.is_empty() {
                    Ok(String::new())
                } else {
                    desk.app.printers().model(&printer)
                };
                model
                    .and_then(|m| problems(desk, &word(a, "problem", ""), &m))
                    .map(|mut r| {
                        if at(a, "problem").is_null() {
                            // only the names first
                            r = each(&r["problems"])
                                .map(|p| json!({"problem": p["id"], "name": p["name"], "looks": p["looks"]}))
                                .collect();
                        }
                        r
                    })
            }
        }
        "printer_care" if truthy(at(a, "done")) => desk
            .need("prints")
            .and_then(|()| cared(desk, &json!({"printer": at(a, "printer"), "task": at(a, "done")}))),
        "printer_care" => care(desk, &word(a, "printer", "")),
        _ => return None,
    };
    Some(done.map(Into::into))
}
