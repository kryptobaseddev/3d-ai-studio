//! Slicing one model to see whether it slices, how long it takes and how much it weighs. With Bambu Studio this goes the way the app
//! gets a print ready, and so it does with the OrcaSlicer the app set up. Another OrcaSlicer, PrusaSlicer, SuperSlicer and CuraEngine work
//! too, with the settings the person names for them.

use crate::place::{program, studio, words};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use studio3d_designs::Draft;
use studio3d_maker::orca as engine;
use studio3d_ready::{orca, program::run, slice, solid::Solid};
use studio3d_spools::{Ctx, Res, no, py::Obj};
use studio3d_tools::files::{Item, stl};

/// Its name, its programs, where a Mac has it and what flatpak calls it.
const OTHERS: [(&str, &[&str], &str, &str); 5] = [
    (
        "orcaslicer",
        &["orca-slicer", "OrcaSlicer", "orcaslicer"],
        "OrcaSlicer",
        "io.github.softfever.OrcaSlicer",
    ),
    (
        "bambustudio",
        &["bambu-studio", "BambuStudio", "bambustudio"],
        "BambuStudio",
        "com.bambulab.BambuStudio",
    ),
    (
        "prusaslicer",
        &["prusa-slicer", "PrusaSlicer", "prusaslicer"],
        "PrusaSlicer",
        "com.prusa3d.PrusaSlicer",
    ),
    ("superslicer", &["superslicer", "SuperSlicer"], "SuperSlicer", ""),
    ("curaengine", &["CuraEngine", "curaengine"], "", ""),
];

pub struct Slicer {
    pub kind: &'static str,
    pub name: String,
    start: Vec<String>,
    /// from flatpak, which must be told what it may read
    boxed: bool,
}

fn in_flatpak(id: &str) -> bool {
    !id.is_empty()
        && program(&["flatpak"]).is_some()
        && Command::new("flatpak")
            .args(["info", id])
            .output()
            .is_ok_and(|o| o.status.success())
}

/// One that is not Bambu Studio in its usual place. STUDIO3D_SLICER names a program or a flatpak.
pub fn other() -> Option<Slicer> {
    let plain = |kind, exe: String| Slicer {
        kind,
        name: exe.clone(),
        start: vec![exe],
        boxed: false,
    };
    let boxed = |kind, id: &str| Slicer {
        kind,
        name: id.into(),
        start: ["flatpak", "run", id].map(String::from).into(),
        boxed: true,
    };
    if let Some(named) = env::var("STUDIO3D_SLICER").ok().filter(|v| !v.is_empty()) {
        let low = named.to_lowercase().replace(['-', '_', ' '], "");
        let kind = OTHERS
            .iter()
            .map(|o| o.0)
            .find(|k| low.contains(&k[..5]))
            .unwrap_or("orcaslicer");
        if Path::new(&named).exists() {
            return Some(plain(kind, named));
        }
        if let Some(p) = program(&[&named]) {
            return Some(plain(kind, p.display().to_string()));
        }
        if in_flatpak(&named) {
            return Some(boxed(kind, &named));
        }
    }
    let installed = OTHERS.iter().find_map(|(kind, names, app, _)| {
        let app = PathBuf::from(format!("/Applications/{app}.app/Contents/MacOS/{app}"));
        let at = program(names).or_else(|| app.is_file().then_some(app))?;
        Some(plain(*kind, at.display().to_string()))
    });
    installed.or_else(|| {
        let (kind, .., id) = OTHERS.iter().find(|o| in_flatpak(o.3))?;
        Some(boxed(kind, id))
    })
}

/// The settings files for Orca or Bambu Studio: named by the person, or the ones a flatpak brings.
pub fn settings_of(s: &Slicer) -> Value {
    let app = if s.kind == "bambustudio" {
        "BambuStudio"
    } else {
        "OrcaSlicer"
    };
    let usual = |rest: &str| s.boxed.then(|| format!("/app/share/{app}/profiles/BBL/{rest}.json"));
    let pick = |k: &str, rest: &str| env::var(k).ok().filter(|v| !v.is_empty()).or_else(|| usual(rest));
    json!({"machine": pick("STUDIO3D_SLICER_MACHINE", "machine/Bambu Lab A1 0.4 nozzle"),
           "process": pick("STUDIO3D_SLICER_PROCESS", "process/0.20mm Standard @BBL A1"),
           "filament": pick("STUDIO3D_SLICER_FILAMENT", "filament/Bambu PLA Basic @BBL A1")})
}

fn save(s: &Solid, to: &Path) -> Res<()> {
    let item = Item {
        points: &s.points,
        faces: &s.faces,
        name: "model".into(),
        color: String::new(),
        piece: String::new(),
    };
    Ok(fs::write(to, stl(&[&item]))?)
}

pub struct Ask<'a> {
    pub material: &'a str,
    pub printer: &'a str,
    pub seconds: f64,
    /// bambustudio or orcaslicer; None is whichever is there
    pub with: Option<&'a str>,
}

/// `{sliced, slicer, print_time, filament_g, gcode_lines}`, with `error` when it didn't work. None when there is no slicer.
pub fn slice(ctx: &Ctx, s: &Solid, l: &Ask) -> Res<Option<Value>> {
    let named = env::var_os("STUDIO3D_SLICER").is_some_and(|v| !v.is_empty());
    let dir = Draft::new()?;
    let (with, _) = orca::choose(ctx, &json!(l.with), &Value::Null, &json!(l.printer))?;
    if with == slice::Kind::Orca || ((!named || l.with.is_some()) && studio(ctx).is_some()) {
        return as_the_app(ctx, s, l, with, &dir).map(Some);
    }
    let Some(slicer) = other() else {
        return Ok(None);
    };
    save(s, &dir.join("model.stl"))?;
    with_other(&slicer, l.material, l.seconds, &dir).map(Some)
}

fn as_the_app(ctx: &Ctx, s: &Solid, l: &Ask, with: slice::Kind, dir: &Draft) -> Res {
    let key = json!(l.printer);
    let asked = json!({"printer_key": key, "material": l.material, "goal": "everyday"});
    let preset = studio3d_settings::call(ctx, "settings.build", asked.as_object().unwrap_or(&Obj::new()))?;
    save(s, &dir.join("print.stl"))?;
    let job = slice::Job {
        ctx,
        dir: &dir.0,
        printer: &key,
        seconds: l.seconds,
        with,
    };
    let mut got = slice::one(&job, &dir.join("print.stl"), &preset)?;
    got["version"] = got["slicer"].take();
    got["slicer"] = with.key().into();
    got["printer"] = studio3d_settings::tag(ctx, &key)?.into();
    if got["sliced"] == true {
        got["gcode_lines"] = slice::gcode(&dir.join("print.gcode.3mf")).lines().count().into();
    } else {
        got["error"] = got["reason"].take();
    }
    if let Some(o) = got.as_object_mut() {
        o.retain(|k, v| k != "reason" && k != "exit" && !v.is_null());
    }
    Ok(got)
}

fn with_other(s: &Slicer, material: &str, seconds: f64, dir: &Draft) -> Res {
    let need = |k: &str| match env::var(k) {
        Ok(v) if !v.is_empty() => Ok(v),
        _ => no(format!("{} needs its settings: name the file in {k}", s.kind)),
    };
    let model = dir.join("model.stl");
    let orca = matches!(s.kind, "orcaslicer" | "bambustudio");
    let to = dir.join(if orca { "out.gcode.3mf" } else { "out.gcode" });
    let mut start = s.start.clone();
    if s.boxed {
        start.insert(2, format!("--filesystem={}", dir.0.display()));
    }
    let mut c = Command::new(&start[0]);
    c.args(&start[1..])
        .env("QT_QPA_PLATFORM", "offscreen")
        .current_dir(&dir.0);
    if orca {
        let at = settings_of(s);
        if at["machine"].is_null() || at["process"].is_null() || at["filament"].is_null() {
            return no(format!(
                "{} needs its settings: name the files in STUDIO3D_SLICER_MACHINE, STUDIO3D_SLICER_PROCESS and STUDIO3D_SLICER_FILAMENT",
                s.kind
            ));
        }
        let both = format!("{};{}", words(&at["machine"]), words(&at["process"]));
        c.args(["--load-settings", &both, "--load-filaments", words(&at["filament"])]);
        // no --outputdir: they put it in front of the other path a second time
        c.args(["--arrange", "1", "--orient", "0", "--slice", "0", "--export-3mf"])
            .arg(&to)
            .arg(&model);
    } else if s.kind == "curaengine" {
        c.args(["slice", "-v", "-j", &need("STUDIO3D_CURA_DEF")?, "-l"])
            .arg(&model)
            .arg("-o")
            .arg(&to);
    } else {
        c.arg("-g");
        if let Ok(own) = need("STUDIO3D_SLICER_CONFIG") {
            c.args(["--load", &own]);
        }
        c.arg("--output").arg(&to).arg(&model);
    }
    let (_, last) = run(&mut c, seconds);
    let text = if orca {
        slice::gcode(&to)
    } else {
        fs::read(&to)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    };
    let mut out = json!({"sliced": !text.is_empty(), "slicer": s.kind});
    if text.is_empty() {
        out["error"] = if last.is_empty() {
            "it made no print file".into()
        } else {
            last.into()
        };
        return Ok(out);
    }
    out["gcode_lines"] = text.lines().count().into();
    if let Some(o) = out.as_object_mut() {
        o.extend(slice::said(&text, material));
    }
    Ok(out)
}

/// How to put one on this computer, and with `go` doing it. Only for a person who asked: it downloads a program.
pub fn install(ctx: &Ctx, name: &str, go: bool) -> Res {
    let low = name.to_lowercase().replace(['-', '_', ' '], "");
    let Some((kind, _, app, id)) = OTHERS.iter().find(|o| o.0 == low && !o.3.is_empty()) else {
        return no("--name is one of orcaslicer, bambustudio, prusaslicer");
    };
    let own = engine::status(ctx)?;
    if *kind == "orcaslicer" && (own["ready"] == true || own["possible"] == true) {
        let now = if go { engine::set_up(ctx, true)? } else { own };
        let mut out = json!({"slicer": kind, "program": app, "steps": ["the app downloads it from its makers' release page, unpacks it and tries it out"],
                             "executed": go, "ok": !go || now["ready"] == true, "state": now});
        if !go {
            out["hint"] = "add --yes to have it done".into();
        }
        return Ok(out);
    }
    let cask = if *kind == "bambustudio" { "bambu-studio" } else { kind };
    let (tool, args, note) = if cfg!(target_os = "macos") {
        (
            "brew",
            vec!["install", "--cask", cask],
            "This uses Homebrew (https://brew.sh).",
        )
    } else {
        (
            "flatpak",
            vec!["install", "-y", "--user", "flathub", *id],
            "This uses flatpak with Flathub (https://flathub.org/setup). OrcaSlicer also has an AppImage on its release page; name the file in STUDIO3D_SLICER.",
        )
    };
    let step = format!("{tool} {}", args.join(" "));
    let mut out = json!({"slicer": kind, "program": app, "steps": [step], "notes": note, "executed": false});
    if !go {
        out["hint"] = "add --yes to have it done".into();
        return Ok(out);
    }
    let Some(exe) = program(&[tool]) else {
        return no(format!("{tool} is not on this computer. {note}"));
    };
    let (exit, last) = run(Command::new(exe).args(&args), 1800.0);
    out["executed"] = true.into();
    out["ok"] = (exit == 0).into();
    out["said"] = last.into();
    out["now_detected"] = other().is_some().into();
    Ok(out)
}
