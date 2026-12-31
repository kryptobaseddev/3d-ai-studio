//! The design tools (`harness/studio3d/tools`), group by group. What a tool is called and asks for is still kept in Python;
//! the settings that get here have been read and checked there.

mod fixings;
mod home;
mod kit;
mod text;

pub use kit::M;

use serde_json::{Map, Value};
use std::path::Path;

/// What the person is told when it can't be made.
pub type Said<T> = Result<T, String>;

/// The settings a person gave, all of them filled in.
pub struct P<'a> {
    pub given: &'a Map<String, Value>,
    pub fonts: &'a Path,
}

impl P<'_> {
    fn n(&self, k: &str) -> f64 {
        self.given.get(k).and_then(Value::as_f64).unwrap_or(0.0)
    }

    fn whole(&self, k: &str) -> usize {
        self.n(k) as usize
    }

    fn on(&self, k: &str) -> bool {
        self.given.get(k) == Some(&Value::Bool(true))
    }

    fn s(&self, k: &str) -> &str {
        self.given.get(k).and_then(Value::as_str).unwrap_or_default()
    }

    fn list(&self, k: &str) -> Vec<f64> {
        let v = self.given.get(k).and_then(Value::as_array);
        v.into_iter().flatten().filter_map(Value::as_f64).collect()
    }

    /// Lettering in the person's `font`, at most this wide and high.
    fn text(&self, words: &str, tall: f64, wide: f64, high: f64) -> Said<kit::C> {
        text::text(self.fonts, words, tall, self.s("font"), wide, high)
    }
}

/// One solid in one color. Parts that share a `piece` are printed joined together.
pub struct Part {
    pub name: String,
    pub solid: M,
    pub color: String,
    pub piece: String,
}

impl Part {
    fn new(name: impl Into<String>, solid: M, color: &str, piece: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            solid,
            color: color.into(),
            piece: piece.into(),
        }
    }
}

#[derive(Default)]
pub struct Build {
    pub parts: Vec<Part>,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
}

impl Build {
    fn of(parts: Vec<Part>) -> Self {
        Self {
            parts,
            ..Self::default()
        }
    }

    fn note(mut self, say: bool, text: impl Into<String>) -> Self {
        if say {
            self.notes.push(text.into());
        }
        self
    }

    fn warn(mut self, say: bool, text: impl Into<String>) -> Self {
        if say {
            self.warnings.push(text.into());
        }
        self
    }
}

type Tool = fn(&P) -> Said<Build>;

const TOOLS: &[(&str, Tool)] = &[
    ("bolt", fixings::bolt),
    ("bracket", home::bracket),
    ("cable_clip", fixings::cable_clip),
    ("cup_sleeve", home::cup_sleeve),
    ("dispenser", home::dispenser),
    ("drawers", home::drawers),
    ("grid_bin", home::grid_bin),
    ("hinged_box", home::hinged_box),
    ("lidded_box", home::lidded_box),
    ("name_organizer", home::name_organizer),
    ("pegboard", home::pegboard),
    ("plant_pot", home::plant_pot),
    ("screw_jar", home::screw_jar),
    ("shelf", home::shelf),
    ("soap_dish", home::soap_dish),
    ("spacer", fixings::spacer),
    ("stacking_bin", home::stacking_bin),
    ("swing_tower", home::swing_tower),
    ("tray", home::tray),
];

/// The tools that are here.
pub fn known() -> Vec<&'static str> {
    TOOLS.iter().map(|t| t.0).collect()
}

/// Builds a design, not laid out yet.
pub fn build(id: &str, p: &P) -> Said<Build> {
    let tool = TOOLS
        .iter()
        .find(|t| t.0 == id)
        .ok_or_else(|| format!("there is no tool called '{id}'"))?;
    tool.1(p)
}
