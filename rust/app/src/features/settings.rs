//! Every print and filament setting, for the person and for the chat. Nothing here touches a printer.

use crate::{
    Request, Said,
    agents::{Call, Out},
};
use serde_json::{Value, json};
use studio3d_spools::{
    Ctx, Res,
    py::{Obj, at},
};

fn ask(ctx: &Ctx, path: &str, d: &Obj) -> Res {
    studio3d_settings::web(ctx, path, d).unwrap_or_else(|| crate::gone("not found"))
}

pub fn route(r: &Request, _: &str, private: bool) -> Said {
    // the chat may do all but delete. Saving is safe: the last five versions are kept
    let path = if private {
        r.path
            .strip_prefix("/private/")
            .map(|p| format!("/api/{p}"))
            .filter(|p| p != "/api/print-settings/delete")?
    } else {
        r.path.clone()
    };
    let known = path.strip_prefix("/api/print-settings")?;
    if r.method != if known == "/saved" { "GET" } else { "POST" } {
        return None;
    }
    let d = match r.json() {
        Ok(Value::Object(d)) => d,
        Ok(_) => Obj::new(),
        Err(e) => return Some(Err(e)),
    };
    studio3d_settings::web(r.desk.ctx(), &path, &d).map(|r| r.map(Into::into))
}

pub fn tool(c: &Call, name: &str, a: &Obj) -> Option<Res<Out>> {
    let end = match name {
        "settings_list" => "",
        "settings_saved" => "/saved",
        "settings_save" => "/save",
        "settings_undo" => "/undo",
        "settings_delete" => "/delete",
        _ => return None,
    };
    let done = ask(c.desk.ctx(), &format!("/api/print-settings{end}"), a);
    let deleted = json!({"deleted": at(a, "name")});
    Some(done.map(|r| if end == "/delete" { deleted } else { r }.into()))
}
