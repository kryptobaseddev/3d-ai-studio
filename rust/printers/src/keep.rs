//! What must not be forgotten across a restart.

use crate::saved::{Printers, broke, hold};
use serde_json::Value;
use std::fs;
use studio3d_spools::{
    Res,
    keep::{PRIVATE, write},
    py::Obj,
};

/// When heat must go off: {printer: {part: unix time}}.
pub const COOLING: &str = "cooling.json";
/// Files on their way: {printer: {printer, job, title, at, step}}.
pub const SENDING: &str = "sending.json";

/// The models of the print that was sent last: {printer: {title, objects: [{id, name, box}]}}.
pub const MODELS: &str = "models.json";

impl Printers {
    /// A file that is missing or damaged holds nothing.
    pub fn notes(&self, file: &str) -> Obj {
        let text = fs::read(self.ctx.config.join(file)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    /// Changes what is remembered for one printer. None forgets it. `also` runs with it, so that what is in memory and
    /// what is in the file never differ; when it says no, the file stays as it is.
    pub fn note(
        &self,
        file: &str,
        name: &str,
        also: impl FnOnce() -> bool,
        how: impl FnOnce(Option<Value>) -> Option<Value>,
    ) -> Res<()> {
        let _one = hold(&self.noting);
        if !also() {
            return Ok(());
        }
        let mut all = self.notes(file);
        let old = all.shift_remove(name);
        let had = old.is_some();
        match how(old) {
            Some(new) => drop(all.insert(name.into(), new)),
            None if !had => return Ok(()),
            None => (),
        }
        write(&self.ctx.config.join(file), Value::from(all).to_string(), PRIVATE).map_err(broke)
    }
}
