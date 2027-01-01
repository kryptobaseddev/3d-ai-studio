//! OrcaSlicer, the second slicer: where it is, which printers it is for, and what was chosen for a print.
//!
//! The app fetches it itself after a person's yes (rust/maker/src/orca.rs). Only one version is used, and only for the printers it was
//! tried with: both are in data/slicers.json.

use crate::slice::{Kind, studio};
use serde_json::Value;
use std::{env, path::PathBuf};
use studio3d_settings as settings;
use studio3d_spools::{Ctx, Res, no, py::text};

/// Where the app keeps the engines it fetched.
pub fn home(ctx: &Ctx) -> PathBuf {
    env::var_os("STUDIO3D_ENGINES")
        .filter(|d| !d.is_empty())
        .map_or_else(|| ctx.config.join("engines"), PathBuf::from)
}

/// The folder of the version we use.
pub fn place(ctx: &Ctx) -> Res<PathBuf> {
    let version = text(&settings::orcaslicer(ctx)?["version"]);
    Ok(home(ctx).join(format!("orcaslicer-{version}")))
}

/// Written when it was fetched and tried.
pub fn mark(ctx: &Ctx) -> Res<PathBuf> {
    Ok(place(ctx)?.join("ready"))
}

/// The program, when it can be used: one the person named, the one the app fetched, or the one installed on a Mac.
pub fn exe(ctx: &Ctx) -> Option<PathBuf> {
    ctx.bambu.as_ref()?; // the printer's own settings come from Bambu Studio
    let named = env::var_os("STUDIO3D_ORCA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if named.is_some() {
        return named.filter(|p| p.is_file());
    }
    let ours = mark(ctx).ok().filter(|m| m.is_file()).and_then(|_| place(ctx).ok());
    let mac = PathBuf::from("/Applications/OrcaSlicer.app/Contents/MacOS/OrcaSlicer");
    ours.map(|d| d.join("AppRun"))
        .into_iter()
        .chain([mac])
        .find(|p| p.is_file())
}

/// The printers it may be used for, by their short names.
pub fn printers(ctx: &Ctx) -> Res<Vec<String>> {
    let t = settings::orcaslicer(ctx)?;
    Ok(t["printers"].as_array().into_iter().flatten().map(text).collect())
}

/// Which slicer makes this print: the one asked for, or else the one it was made with before. Bambu Studio is the usual one. An earlier
/// choice that no longer works gives a note; one asked for now is refused with the reason.
pub fn choose(ctx: &Ctx, asked: &Value, before: &Value, printer: &Value) -> Res<(Kind, Option<String>)> {
    let now = Kind::named(asked)?;
    if now.or(Kind::named(before).unwrap_or_default()) != Some(Kind::Orca) {
        return Ok((Kind::Bambu, None));
    }
    let tag = settings::tag(ctx, printer)?;
    let why = if !printers(ctx)?.contains(&tag) {
        format!("OrcaSlicer isn't ready for the {tag} yet")
    } else if exe(ctx).is_none() {
        "OrcaSlicer isn't set up here. A person can do that in Settings, under AI and tools".into()
    } else {
        return Ok((Kind::Orca, None));
    };
    if now.is_some() {
        return no(why + ". Use Bambu Studio instead");
    }
    Ok((Kind::Bambu, Some(format!("{why}, so Bambu Studio sliced this one."))))
}

/// The slicers there are to choose from for this printer.
pub fn ready_for(ctx: &Ctx, tag: &str) -> Vec<Kind> {
    let bambu = studio(ctx).map(|_| Kind::Bambu);
    let here = exe(ctx).is_some() && printers(ctx).is_ok_and(|p| p.iter().any(|t| t == tag));
    bambu.into_iter().chain(here.then_some(Kind::Orca)).collect()
}
