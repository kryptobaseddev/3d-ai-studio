//! The command line, for people and for agents on this computer. Every command prints one JSON object, so an agent can read the answer;
//! words for people go to stderr.

mod health;
mod rest;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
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
    A1,
    H3c,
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
            Self::A1 => "a1",
            Self::H3c => "h3c",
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

/// Every tool the app gives agents, over stdio. Only protocol messages may reach the output.
fn mcp(ctx: &Ctx, out: Option<&Path>, every: bool) -> ExitCode {
    let usual = || {
        let named = std::env::var_os("STUDIO3D_APP_OUT").filter(|v| !v.is_empty());
        named.map_or_else(|| place::root().unwrap_or_default().join("output/easy"), PathBuf::from)
    };
    let out = out.map_or_else(usual, Path::to_path_buf);
    let went = studio3d_app::App::new(ctx.clone(), &out, None, None).and_then(|app| {
        let done = studio3d_app::stdio(&app, every);
        app.end(false);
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
