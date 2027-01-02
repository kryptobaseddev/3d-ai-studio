//! The command line, for people and for agents on this computer. Every command prints one JSON object, so an agent can read the answer;
//! words for people go to stderr.

mod health;
mod rest;

use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use studio3d_app::local::{self, Way};
use studio3d_models::{check, look, place, profiles, slicers};
use studio3d_spools::{Ctx, Res, no, py::Obj};

#[derive(Parser)]
#[command(name = "studio3d", about = "Bambuly's command line", version)]
struct Cli {
    #[command(subcommand)]
    command: Do,
}

#[derive(Subcommand)]
enum Do {
    /// Make a design from a script: run it, check it, slice it and write its files
    GenScript(GenScript),
    /// Run a script and write the shape it makes
    RunScript {
        #[command(flatten)]
        script: Script,
        #[arg(long, default_value = "model.stl")]
        out: PathBuf,
        #[arg(long, default_value_t = 60.0)]
        timeout: f64,
    },
    /// Whether the app here is well; Docker asks
    #[command(hide = true)]
    Health {
        #[arg(long, default_value = "/tmp/health")]
        count: PathBuf,
    },
    /// Does the work in this folder; the app starts it for every script
    #[command(hide = true)]
    ScriptJob { folder: PathBuf },
    /// Check a model file for printing
    Validate {
        mesh: PathBuf,
        #[command(flatten)]
        check: Check,
        /// Slice it for real, for the time and the weight
        #[arg(long)]
        slice: bool,
        /// How many separate pieces it should have
        #[arg(long, default_value_t = 1)]
        parts: i64,
        #[arg(long)]
        no_repair: bool,
    },
    /// Slice a model file: does it print, how long, how many grams
    Slice {
        mesh: PathBuf,
        #[arg(long, default_value = "PLA")]
        material: String,
        #[arg(long)]
        printer: Option<Ours>,
        #[arg(long, default_value_t = 240.0)]
        timeout: f64,
        /// bambustudio (the usual one) or orcaslicer
        #[arg(long)]
        slicer: Option<String>,
    },
    /// Look up printing and modeling rules
    Kb {
        query: Option<String>,
        #[arg(short, default_value_t = 4)]
        k: usize,
    },
    /// Find the best side to lay a model on
    Orient {
        mesh: PathBuf,
        /// Write the turned model here
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 50.0)]
        overhang: f64,
        #[arg(long)]
        printer: Option<Ours>,
    },
    /// Which slicers there are, their settings files, and installing or removing one
    Slicer {
        action: SlicerDo,
        /// For install: orcaslicer, bambustudio or prusaslicer
        #[arg(long, default_value = "orcaslicer")]
        name: String,
        /// For install: do it, instead of only saying how
        #[arg(long)]
        yes: bool,
    },
    /// Write a model as a STEP file, for CAD programs
    Step {
        mesh: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// List the designs in a folder in its manifest.json
    Manifest {
        #[arg(long, default_value = "output")]
        out: PathBuf,
    },
    /// Earlier versions of a design, and going back to one
    History {
        design: Option<String>,
        /// The version to go back to
        #[arg(long)]
        back: Option<u64>,
        #[arg(long, default_value = "output")]
        out: PathBuf,
    },
    /// Example scripts
    Examples {
        #[arg(long)]
        show: Option<String>,
    },
    /// Is everything there that Bambuly needs?
    Doctor,
    /// Pictures of a model from several sides
    Render {
        mesh: PathBuf,
        #[arg(long)]
        out: Option<PathBuf>,
        /// front, back, left, right, top, bottom, iso
        #[arg(long, default_value = "front,right,top,iso")]
        views: String,
        #[arg(long, default_value = "#9aa7b2")]
        color: String,
        #[arg(long, default_value_t = 720)]
        size: usize,
    },
    /// Search the printers Bambuly knows
    Printers {
        #[arg(long, default_value = "")]
        search: String,
        #[arg(long)]
        full: bool,
    },
    /// Printers of your own, saved under a name
    Profile(Profile),
    /// Bring in a model file as a design
    Import {
        file: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value = "#9aa7b2")]
        color: String,
        /// Put it in the middle of the plate
        #[arg(long)]
        reorient: bool,
        #[arg(long)]
        no_repair: bool,
        #[arg(long, default_value = "output")]
        out: PathBuf,
    },
    /// What makes a subject recognizable, its proportions and a recipe
    Reference {
        subject: Option<String>,
        #[arg(long, default_value = "clean")]
        style: String,
    },
    /// Styles and their numbers
    Styles { name: Option<String> },
    #[command(flatten)]
    Part(rest::Part),
    /// The web app: serve runs it, open shows it here, password lets the first account choose a new password, reset forgets everyone
    App {
        action: AppDo,
        #[arg(long, default_value_t = 8765)]
        port: u16,
        /// 0.0.0.0 lets phones on your network reach it
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value = "output/easy")]
        out: PathBuf,
    },
    /// Any of the app's tools, the same ones agents get. Without a name it lists them
    Use(Use),
    /// The app's tools for agents, over standard input and output
    Mcp {
        /// The running app's folder (default: $STUDIO3D_APP_OUT)
        #[arg(long)]
        out: Option<PathBuf>,
        /// Every tool at once, instead of the daily ones and find_tools
        #[arg(long)]
        all_tools: bool,
    },
}

#[derive(Args)]
struct Use {
    /// The tool, such as prints_list
    tool: Option<String>,
    /// What to give it, as JSON, or - to read that from the input
    #[arg(long)]
    json: Option<String>,
    /// One thing to give it; repeat for more
    #[arg(long, value_name = "NAME=VALUE")]
    set: Vec<String>,
    /// Say what the tool does and takes, instead of using it
    #[arg(long)]
    about: bool,
    /// Without a tool: only those that fit these words
    #[arg(long)]
    find: Option<String>,
    /// Where pictures go (default: a temporary folder)
    #[arg(long)]
    pictures: Option<PathBuf>,
    /// The app's folder (default: the running app's, or $STUDIO3D_APP_OUT)
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Args)]
struct Script {
    /// A .py file, or - to read it from the input
    #[arg(long)]
    script: Option<PathBuf>,
    /// The script itself
    #[arg(long)]
    code: Option<String>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ours {
    H3c,
    A1,
    A1m,
    A2l,
    P1p,
    P1s,
    P2s,
    P3c,
    X1c,
    H2s,
}

#[derive(Clone, Copy, ValueEnum)]
enum AppDo {
    Serve,
    Open,
    Password,
    Reset,
}

#[derive(Clone, Copy, ValueEnum)]
enum SlicerDo {
    Status,
    Profiles,
    Install,
    /// Take away the OrcaSlicer the app set up
    Remove,
}

#[derive(Args)]
struct Check {
    /// fdm_0.4, fdm_0.2 or resin (default: your printer's)
    #[arg(long)]
    profile: Option<String>,
    #[arg(long, default_value = "PLA")]
    material: String,
    /// Check it for this printer (default: yours)
    #[arg(long)]
    printer: Option<Ours>,
    #[arg(long)]
    multicolor: bool,
}

#[derive(Args)]
struct GenScript {
    #[command(flatten)]
    script: Script,
    #[command(flatten)]
    check: Check,
    #[arg(long, default_value = "model")]
    name: String,
    #[arg(long, default_value = "")]
    prompt: String,
    #[arg(long, default_value = "mechanical")]
    category: String,
    #[arg(long, default_value = "clean")]
    style: String,
    #[arg(long)]
    color: Option<String>,
    /// Any of stl, 3mf, glb, step
    #[arg(long, default_value = "stl,3mf,glb")]
    formats: String,
    #[arg(long, default_value = "output")]
    out: PathBuf,
    #[arg(long, default_value_t = 60.0)]
    timeout: f64,
    /// Beside the design of that name, instead of over it
    #[arg(long)]
    variant: bool,
    /// The script's settings, as JSON: '{"hole_d": 4.5}'
    #[arg(long)]
    params: Option<String>,
    #[arg(long)]
    no_slice: bool,
}

#[derive(Args)]
struct Profile {
    action: ProfileDo,
    #[arg(long)]
    name: Option<String>,
    /// For add: words that find it, such as "bambu a1"
    #[arg(long)]
    printer: Option<String>,
    /// '#000000,#ffffff'
    #[arg(long, default_value = "")]
    colors: String,
    #[arg(long, default_value = "PLA")]
    material: String,
    #[arg(long)]
    ams: Option<bool>,
    #[arg(long)]
    no_activate: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum ProfileDo {
    List,
    Show,
    Use,
    Add,
}

impl Ours {
    fn key(self) -> &'static str {
        match self {
            Self::H3c => "h3c",
            Self::A1 => "a1",
            Self::A1m => "a1m",
            Self::A2l => "a2l",
            Self::P1p => "p1p",
            Self::P1s => "p1s",
            Self::P2s => "p2s",
            Self::P3c => "p3c",
            Self::X1c => "x1c",
            Self::H2s => "h2s",
        }
    }
}

impl Script {
    fn read(&self) -> Res<String> {
        if let Some(code) = &self.code {
            return Ok(code.clone());
        }
        if let Some(p) = self.script.as_ref().filter(|p| p.as_os_str() != "-") {
            return fs::read_to_string(p).or_else(|e| no(format!("{}: {e}", p.display())));
        }
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        Ok(s)
    }
}

impl Check {
    fn look(&self, slice: bool, repair: bool, pieces: i64) -> check::Look<'_> {
        check::Look {
            material: &self.material,
            printer: self.printer.map(Ours::key),
            profile: self.profile.as_deref(),
            multicolor: self.multicolor,
            repair,
            slice,
            pieces,
            with: None,
        }
    }
}

fn gen_script(ctx: &Ctx, g: &GenScript) -> Res {
    let script = g.script.read()?;
    let params: Obj = match &g.params {
        Some(p) => {
            serde_json::from_str(p).or_else(|e| no(format!("--params is not JSON with names and values: {e}")))?
        }
        None => Obj::new(),
    };
    let pieces = params.get("_expected_components").and_then(Value::as_i64).unwrap_or(1);
    let new = check::New {
        name: &g.name,
        prompt: if g.prompt.is_empty() { &g.name } else { &g.prompt },
        category: &g.category,
        style: &g.style,
        color: g.color.as_deref(),
        formats: &g.formats,
        out: &g.out,
        apart: g.variant,
        script: Some(&script),
        params,
    };
    check::from_script(ctx, &new, &g.check.look(!g.no_slice, true, pieces), g.timeout)
}

fn profile(ctx: &Ctx, p: &Profile) -> Res {
    let name = p.name.as_deref();
    match (p.action, name, &p.printer) {
        (ProfileDo::List, ..) => Ok(profiles::all(ctx)),
        (ProfileDo::Show, ..) => profiles::show(ctx, name),
        (ProfileDo::Use, Some(n), _) => profiles::switch(ctx, n),
        (ProfileDo::Use, None, _) => no("which one? Give --name"),
        (ProfileDo::Add, _, None) => no("which printer? Give --printer, for example \"bambu a1\""),
        (ProfileDo::Add, _, Some(printer)) => profiles::add(
            ctx,
            &profiles::New {
                name,
                printer,
                colors: &p.colors,
                material: &p.material,
                ams: p.ams,
                activate: !p.no_activate,
            },
        ),
    }
}

/// Runs the app until it stops.
fn serve(ctx: &Ctx, port: u16, host: &str, out: &Path) -> ExitCode {
    match studio3d_app::serve::serve(ctx.clone(), port, out, host) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => print(&json!({"error": e.words(), "ok": false})),
    }
}

fn way(ctx: &Ctx, out: Option<&Path>) -> Res<Way> {
    let named = std::env::var_os("STUDIO3D_APP_OUT").filter(|v| !v.is_empty());
    let usual = named.map_or_else(|| place::root().unwrap_or_default().join("output/easy"), PathBuf::from);
    Way::find(ctx, out, &usual)
}

/// Every tool the app gives agents, over stdio. Only protocol messages may reach the output.
fn mcp(ctx: &Ctx, out: Option<&Path>, every: bool) -> ExitCode {
    let went = way(ctx, out).and_then(|way| {
        let way = std::sync::Arc::new(way);
        let done = studio3d_app::stdio(&way, every);
        way.end();
        done
    });
    match went {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", e.words());
            ExitCode::FAILURE
        }
    }
}

/// One of the app's tools, or the list of them.
fn use_tool(ctx: &Ctx, u: &Use) -> Res {
    let mut given: Value = match u.json.as_deref() {
        None => json!({}),
        Some("-") => {
            serde_json::from_reader(std::io::stdin()).or_else(|e| no(format!("the input is not JSON: {e}")))?
        }
        Some(s) => serde_json::from_str(s).or_else(|e| no(format!("--json is not JSON: {e}")))?,
    };
    if !given.is_object() {
        return no("--json is an object with names and values: '{\"query\": \"box\"}'");
    }
    for s in &u.set {
        let Some((k, v)) = s.split_once('=') else {
            return no(format!("{s}: write NAME=VALUE"));
        };
        // what reads as JSON is a number, a yes or no, or a list; the rest is words
        given[k] = serde_json::from_str(v).unwrap_or_else(|_| v.into());
    }
    let way = way(ctx, u.out.as_deref())?;
    let (tool, given) = match &u.tool {
        Some(t) if !u.about => (t.as_str(), given),
        Some(t) => ("find_tools", json!({"words": t})),
        None => (
            "find_tools",
            u.find.as_ref().map_or_else(|| json!({}), |w| json!({"words": w})),
        ),
    };
    let got = local::run(&way, tool, &given);
    way.end();
    let blocks = got.or_else(no)?;
    let (mut out, mut pictures) = (json!({}), vec![]);
    for b in &blocks {
        if let Some(t) = b["text"].as_str() {
            match serde_json::from_str::<Value>(t) {
                Ok(Value::Object(d)) => d.into_iter().for_each(|(k, v)| out[&k] = v),
                Ok(v) => out["result"] = v,
                Err(_) => out["text"] = t.into(),
            }
        } else if let Some(d) = b["data"].as_str() {
            let all = STANDARD.decode(d).or_else(|_| no("a picture arrived broken"))?;
            let end = if b["mimeType"] == "image/jpeg" { "jpg" } else { "png" };
            let dir = u
                .pictures
                .clone()
                .unwrap_or_else(|| std::env::temp_dir().join("studio3d-pictures"));
            fs::create_dir_all(&dir)?;
            let file = dir.join(format!("{tool}-{}.{end}", pictures.len() + 1));
            fs::write(&file, all)?;
            pictures.push(file);
        }
    }
    if !pictures.is_empty() {
        out["pictures"] = json!(pictures);
    }
    Ok(out)
}

/// Shows the app here, and starts it when it isn't running.
fn open_app(port: u16, host: &str, out: &Path) -> Res {
    use std::{os::unix::process::CommandExt, process::Stdio, thread::sleep, time::Duration};
    let up = || studio3d_app::serve::is_up(port);
    if !up() {
        let mut run = Command::new(std::env::current_exe()?);
        run.args(["app", "serve", "--port", &port.to_string(), "--host", host, "--out"])
            .arg(out);
        // its own group, so it goes on when this ends
        run.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        run.spawn()?;
        let came = (0..60).any(|_| {
            sleep(Duration::from_millis(500));
            up()
        });
        if !came {
            return no("the app did not start; run `studio3d app serve` to see why");
        }
    }
    let url = format!("http://localhost:{port}");
    let show = place::program(if cfg!(target_os = "macos") {
        &["open"]
    } else {
        &["xdg-open"]
    });
    if let Some(show) = show {
        Command::new(show)
            .arg(&url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok();
    }
    Ok(json!({"url": url}))
}

/// Err: it wrote its own answer.
fn answer(ctx: &Ctx, command: &Do) -> Result<Res, ExitCode> {
    Ok(match command {
        Do::Health { count } => return Err(health::ask(count)),
        Do::ScriptJob { folder } => studio3d_script::job(folder).map(|()| json!({})).map_err(Into::into),
        Do::GenScript(g) => gen_script(ctx, g),
        Do::RunScript { script, out, timeout } => script.read().and_then(|s| check::run_script(ctx, &s, out, *timeout)),
        Do::Validate {
            mesh,
            check,
            slice,
            parts,
            no_repair,
        } => check::validate(ctx, mesh, &check.look(*slice, !no_repair, *parts)),
        Do::Slice {
            mesh,
            material,
            printer,
            timeout,
            slicer,
        } => check::slice(ctx, mesh, material, printer.map(Ours::key), *timeout, slicer.as_deref()),
        Do::Kb { query, k } => look::kb(ctx, query.as_deref(), *k),
        Do::Orient {
            mesh,
            out,
            overhang,
            printer,
        } => check::orient(ctx, mesh, out.as_deref(), *overhang, printer.map(Ours::key)),
        Do::Slicer {
            action: SlicerDo::Install,
            name,
            yes,
        } => slicers::install(ctx, name, *yes),
        Do::Slicer {
            action: SlicerDo::Remove,
            ..
        } => studio3d_maker::orca::remove(ctx),
        Do::App {
            action: AppDo::Reset, ..
        } => rest::reset(ctx),
        Do::App {
            action: AppDo::Password,
            port,
            ..
        } => rest::password(ctx, *port),
        Do::App {
            action: AppDo::Open,
            port,
            host,
            out,
        } => open_app(*port, host, out),
        Do::App {
            action: AppDo::Serve,
            port,
            host,
            out,
        } => return Err(serve(ctx, *port, host, out)),
        Do::Use(u) => use_tool(ctx, u),
        Do::Mcp { out, all_tools } => return Err(mcp(ctx, out.as_deref(), *all_tools)),
        Do::Part(rest::Part::Easy(e)) if e.action == rest::EasyDo::Serve => {
            return Err(serve(ctx, e.port, &e.host, &e.out));
        }
        Do::Part(p) => rest::run(ctx, p),
        Do::Slicer { action, .. } => look::slicer(ctx, matches!(action, SlicerDo::Profiles)),
        Do::Step { mesh, out } => check::to_step(mesh, out.clone()),
        Do::Manifest { out } => check::manifest(out),
        Do::History { design, back, out } => check::history(out, design.as_deref(), *back),
        Do::Examples { show } => look::examples(show.as_deref()),
        Do::Doctor => Ok(look::doctor(ctx)),
        Do::Render {
            mesh,
            out,
            views,
            color,
            size,
        } => check::render(mesh, out.clone(), views, color, *size),
        Do::Printers { search, full } => profiles::find(ctx, search).map(|all| {
            let rows = if *full {
                all
            } else {
                all.iter().map(profiles::brief).collect()
            };
            json!({"count": rows.len(), "printers": rows})
        }),
        Do::Profile(p) => profile(ctx, p),
        Do::Import {
            file,
            name,
            color,
            reorient,
            no_repair,
            out,
        } => {
            let of = file.file_name().unwrap_or_default().to_string_lossy();
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let new = check::New {
                name: name.as_deref().unwrap_or(&stem),
                prompt: &format!("imported from {of}"),
                category: "mechanical",
                style: "clean",
                color: Some(color),
                formats: "stl,3mf,glb",
                out,
                apart: false,
                script: None,
                params: Obj::new(),
            };
            let look = check::Look {
                material: "PLA",
                printer: None,
                profile: None,
                multicolor: false,
                repair: !no_repair,
                slice: false,
                pieces: 1,
                with: None,
            };
            check::bring_in(ctx, file, &new, &look, *reorient)
        }
        Do::Reference { subject, style } => look::reference(ctx, subject.as_deref(), style),
        Do::Styles { name } => look::style(ctx, name.as_deref()),
    })
}

fn print(v: &Value) -> ExitCode {
    use std::io::Write;
    let text = serde_json::to_string_pretty(v).unwrap_or_default();
    let written = writeln!(std::io::stdout(), "{text}"); // whoever reads may have gone
    if v["ok"] == true && written.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ctx = match place::ctx() {
        Ok(ctx) => ctx,
        Err(e) => return print(&json!({"error": e.words(), "ok": false})),
    };
    match answer(&ctx, &cli.command) {
        Err(code) => code,
        Ok(Ok(mut v)) => {
            if v.get("ok").is_none() {
                v["ok"] = (v.get("sliced") != Some(&Value::Bool(false))).into();
            }
            print(&v)
        }
        Ok(Err(e)) => print(&json!({"error": e.words(), "ok": false})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// Each command, and the agents' tool that does the same. The other way round needs no list: `studio3d use` runs every tool there is.
    const SAME: [(&str, &str); 48] = [
        ("gen-script", "build_model"),
        ("run-script", "build_model"),
        ("validate", "model_check"),
        ("slice", "model_check"),
        ("kb", "look_up"),
        ("orient", "model_orient"),
        ("slicer", "slicer_info"),
        ("step", "model_step"),
        ("manifest", "designs_list"),
        ("history", "design_history"),
        ("examples", "script_examples"),
        ("doctor", "app_checkup"),
        ("render", "model_views"),
        ("printers", "printers_known"),
        ("profile", "printer_profiles"),
        ("import", "library_add"),
        ("reference", "design_reference"),
        ("styles", "design_styles"),
        ("spools", "spools_list"), // and the other spools_ tools, one for each of its actions
        ("find search", "find_models"),
        ("find show", "find_models"),
        ("find downloads", "files_list"),
        ("find import", "find_import"),
        ("tools list", "design_tools"),
        ("tools show", "design_tool_details"),
        ("tools make", "design_make"),
        ("templates list", "templates_list"),
        ("templates guide", "template_guide"),
        ("templates save", "template_save"),
        ("templates add", "template_bring"),
        ("templates share", "template_share"),
        ("templates delete", "template_delete"),
        ("maker status", "overview"),
        ("maker tools", "find_tools"),
        ("maker attach", "file_send"),
        ("maker use", "use_tool"),
        ("easy prepare", "print_prepare"),
        ("easy sliced", "print_sliced"),
        ("easy settings", "settings_list"),
        ("easy downloads", "files_list"),
        ("easy open", "print_open"),
        ("easy printers", "printers_list"),
        ("easy status", "printer_status"),
        ("easy filaments", "spools_list"),
        ("easy camera", "printer_camera"),
        ("easy discover", "printers_find"),
        ("easy set-filament", "printer_set_slot"),
        ("easy request-print", "print_request"),
    ];
    /// All of these are one tool, printer_control.
    const CONTROL: [&str; 6] = ["pause", "resume", "cancel", "speed", "light", "dry"];
    /// Only in the terminal, on purpose: running the app itself, letting a person back in, and what the app starts by itself.
    const ALONE: [&str; 9] = [
        "app serve",
        "app open",
        "app password",
        "app reset",
        "easy serve",
        "mcp",
        "use",
        "health",
        "script-job",
    ];

    #[test]
    fn every_command_has_a_tool() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/studio3d/app/tools.json");
        let list: Value = serde_json::from_slice(&fs::read(root).unwrap()).unwrap();
        let tools: Vec<&str> = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        let parts = ["find", "tools", "templates", "maker", "easy", "app"];
        let mut all = vec![];
        for c in Cli::command().get_subcommands() {
            if parts.contains(&c.get_name()) {
                let action = c.get_arguments().find(|a| a.get_id() == "action").unwrap();
                let each = action.get_possible_values();
                all.extend(each.iter().map(|v| format!("{} {}", c.get_name(), v.get_name())));
            } else {
                all.push(c.get_name().to_string());
            }
        }
        for c in &all {
            if ALONE.contains(&c.as_str()) {
                continue;
            }
            let tool = match SAME.iter().find(|(n, _)| n == c) {
                Some((_, t)) => t,
                None if CONTROL.iter().any(|k| *c == format!("easy {k}")) => "printer_control",
                None => panic!("`{c}` has no tool for agents: give it one, and name it here"),
            };
            assert!(tools.contains(&tool), "`{c}` needs the tool {tool}, which is gone");
        }
        for (c, _) in SAME {
            assert!(all.iter().any(|a| a == c), "`{c}` is named here but is no command");
        }
    }
}
