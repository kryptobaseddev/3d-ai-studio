//! OrcaSlicer, fetched and set up by the app after a person's yes. It is its own program (AGPL-3.0, github.com/OrcaSlicer/OrcaSlicer),
//! taken unchanged from its makers' release page, and run without its window.

use crate::{
    engines::clean,
    setup::{self, Setup, State},
    web,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
};
use studio3d_ready::{
    orca::{exe, home, mark, place, printers},
    program,
    slice::{Job, Kind, one, version},
};
use studio3d_settings as settings;
use studio3d_spools::{
    Ctx, Fail, Res, journal, no,
    py::{Obj, text},
};

/// the download and what comes out of it, side by side
const ROOM: u64 = 1_200_000_000;
static SETUP: Setup = Setup::new("OrcaSlicer");

fn stop<T>(why: impl Into<String>) -> Res<T> {
    Err(Fail::Runtime(why.into()))
}

/// Its makers give out one that runs by itself for Linux on Intel and AMD. On a Mac the installed one is used. On ARM it is untried.
fn possible(ctx: &Ctx) -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64")) && ctx.bambu.is_some()
}

/// `{ready, possible, ours, version, printers, state, text}`; `ours`: the app fetched it, so the app can remove it.
pub fn status(ctx: &Ctx) -> Res {
    let (state, text) = SETUP.now(&home(ctx).join(".new-orcaslicer"));
    let (here, ours) = (exe(ctx), mark(ctx)?.is_file());
    let version = match &here {
        Some(p) if !ours => version(p).map(Value::from).unwrap_or_default(),
        _ => settings::orcaslicer(ctx)?["version"].clone(),
    };
    Ok(
        json!({"ready": here.is_some(), "possible": possible(ctx), "ours": ours, "version": version, "printers": printers(ctx)?,
               "state": state.word(), "text": text}),
    )
}

pub fn working() -> bool {
    SETUP.working()
}

/// Starts fetching it, unless it is here or on its way. Only after a person said yes.
pub fn set_up(ctx: &Ctx, wait: bool) -> Res {
    if exe(ctx).is_none() {
        let c = ctx.clone();
        SETUP.start(move || {
            let got = fetch(&c);
            fs::remove_dir_all(home(&c).join(".new-orcaslicer")).ok();
            if let Err(e) = &got {
                if let Ok(d) = place(&c) {
                    fs::remove_dir_all(d).ok();
                }
                journal::line("slicing.setup", &json!({"error": journal::kind(e)}));
            }
            got
        });
    }
    if wait {
        SETUP.wait();
    }
    status(ctx)
}

fn fetch(ctx: &Ctx) -> Res<String> {
    if !possible(ctx) {
        return stop("The app can't set up OrcaSlicer on this kind of computer");
    }
    let t = settings::orcaslicer(ctx)?;
    let (home, place) = (home(ctx), place(ctx)?);
    let new = home.join(".new-orcaslicer");
    fs::create_dir_all(&home)?;
    fs::remove_dir_all(&new).ok();
    fs::create_dir(&new)?;
    setup::room(&home, "OrcaSlicer", ROOM)?;
    SETUP.say("Downloading OrcaSlicer", State::Working);
    let file = new.join("OrcaSlicer.AppImage");
    let d = &t["download"];
    download(
        &text(&d["url"]),
        d["bytes"].as_u64().unwrap_or(0),
        &text(&d["sha256"]),
        &file,
    )?;
    SETUP.say("Unpacking it", State::Working);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o700))?;
    let mut c = clean(&file);
    c.arg("--appimage-extract").current_dir(&new);
    let done = program::ask(&mut c, None, 600.0)?;
    let out = new.join("squashfs-root");
    if done.is_none_or(|r| r.code != 0) || !out.join("AppRun").is_file() {
        return stop("OrcaSlicer was downloaded but could not be unpacked");
    }
    fs::remove_file(&file)?;
    for old in fs::read_dir(&home)?.flatten() {
        if old.file_name().to_string_lossy().starts_with("orcaslicer-") {
            fs::remove_dir_all(old.path())?;
        }
    }
    fs::rename(&out, &place)?;
    SETUP.say("Trying it out", State::Working);
    // from here it counts as there, so the try goes the way every print goes
    fs::write(mark(ctx)?, "")?;
    try_out(ctx, &new)?;
    Ok(text(&t["version"]))
}

/// Takes the file in, and keeps it only when it is exactly the one this version of the app was tried with.
fn download(url: &str, bytes: u64, sha: &str, to: &Path) -> Res<()> {
    let away = || Fail::Runtime("Couldn't download OrcaSlicer. Check the internet connection and try again".into());
    let mut r = web::open(url).map_err(|_| away())?;
    if !r.status().is_success() {
        return Err(away());
    }
    let (mut out, mut sum, mut buf) = (File::create(to)?, Sha256::new(), vec![0; 1 << 16]);
    let mut from = r.body_mut().as_reader().take(bytes + 1);
    loop {
        let n = from.read(&mut buf).map_err(|_| away())?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    out.sync_all()?;
    let got: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sha {
        return stop("The download was not the file it should be, so it was thrown away");
    }
    Ok(())
}

/// Slices a small block, as it will slice prints.
fn try_out(ctx: &Ctx, dir: &Path) -> Res<()> {
    let printer = json!(printers(ctx)?.first());
    let asked = json!({"printer_key": printer, "material": "PLA", "goal": "everyday"});
    let preset = settings::call(ctx, "settings.build", asked.as_object().unwrap_or(&Obj::new()))?;
    fs::write(dir.join("print.stl"), block())?;
    let job = Job {
        ctx,
        dir,
        printer: &printer,
        seconds: 120.0,
        with: Kind::Orca,
    };
    let got = one(&job, &dir.join("print.stl"), &preset)?;
    if got["sliced"] != true {
        return stop(format!(
            "OrcaSlicer doesn't work on this computer: {}",
            text(&got["reason"])
        ));
    }
    Ok(())
}

/// A block of 10 x 10 x 2 mm, as an STL.
fn block() -> Vec<u8> {
    const SIDES: [[usize; 3]; 12] = [
        [0, 2, 1],
        [1, 2, 3],
        [4, 5, 6],
        [5, 7, 6],
        [0, 1, 4],
        [1, 5, 4],
        [2, 6, 3],
        [3, 6, 7],
        [0, 4, 2],
        [2, 4, 6],
        [1, 3, 5],
        [3, 7, 5],
    ];
    let mut out = vec![0; 80];
    out.extend(12u32.to_le_bytes());
    for side in SIDES {
        out.extend([0; 12]);
        for i in side {
            let at = [(i & 1) as f32 * 10.0, (i >> 1 & 1) as f32 * 10.0, (i >> 2) as f32 * 2.0];
            out.extend(at.iter().flat_map(|x| x.to_le_bytes()));
        }
        out.extend([0; 2]);
    }
    out
}

pub fn remove(ctx: &Ctx) -> Res {
    if SETUP.working() {
        return no("OrcaSlicer is still being set up");
    }
    fs::remove_file(mark(ctx)?).ok();
    fs::remove_dir_all(place(ctx)?).ok();
    SETUP.say("", State::Idle);
    status(ctx)
}
