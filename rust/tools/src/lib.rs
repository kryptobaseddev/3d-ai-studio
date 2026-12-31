//! The design tools (`harness/studio3d/tools`), group by group. What a tool is called and asks for is still kept in Python;
//! the settings that get here have been read and checked there.

mod fixings;
mod home;
mod kit;
mod names;
mod play;
mod sky;
mod sound;
mod space;
mod sums;
mod text;
mod wear;

pub use kit::M;

use serde_json::{Map, Value};
use std::path::Path;

/// What the person is told when it can't be made.
pub type Said<T> = Result<T, String>;

/// The settings a person gave, all of them filled in.
pub struct P<'a> {
    pub given: &'a Map<String, Value>,
    /// `tools/data`: the fonts and the stars
    pub data: &'a Path,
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
        self.text_in(self.s("font"), words, tall, wide, high)
    }

    fn text_in(&self, font: &str, words: &str, tall: f64, wide: f64, high: f64) -> Said<kit::C> {
        text::text(&self.data.join("fonts"), words, tall, font, wide, high)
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
    ("armor_cuff", wear::armor_cuff),
    ("balloon_letters", names::balloon_letters),
    ("bauble", names::bauble),
    ("bolt", fixings::bolt),
    ("bracket", home::bracket),
    ("cable_clip", fixings::cable_clip),
    ("cake_topper", names::cake_topper),
    ("chain", names::chain),
    ("cup_sleeve", home::cup_sleeve),
    ("dice", play::dice),
    ("dispenser", home::dispenser),
    ("drawers", home::drawers),
    ("fidget_slider", play::fidget_slider),
    ("grid_bin", home::grid_bin),
    ("hidden_tag", names::hidden_tag),
    ("hinged_box", home::hinged_box),
    ("initial_sign", names::initial_sign),
    ("jar_label", names::jar_label),
    ("letter_beads", names::letter_beads),
    ("lidded_box", home::lidded_box),
    ("marble_run", play::marble_run),
    ("maze_box", play::maze_box),
    ("name_cuff", names::name_cuff),
    ("name_keychain", names::name_keychain),
    ("name_organizer", home::name_organizer),
    ("name_sign", names::name_sign),
    ("ornament", names::ornament),
    ("party_glasses", wear::party_glasses),
    ("pegboard", home::pegboard),
    ("phone_grip_top", names::phone_grip_top),
    ("plant_pot", home::plant_pot),
    ("potion_bottle", play::potion_bottle),
    ("qr_sign", names::qr_sign),
    ("screw_jar", home::screw_jar),
    ("shelf", home::shelf),
    ("snowflake", names::snowflake),
    ("soap_dish", home::soap_dish),
    ("sound_wave", names::sound_wave),
    ("space_helmet", wear::space_helmet),
    ("space_sword", wear::space_sword),
    ("spacer", fixings::spacer),
    ("spirit_bell", names::spirit_bell),
    ("stacking_bin", home::stacking_bin),
    ("star_map", names::star_map),
    ("swing_tower", home::swing_tower),
    ("tic_tac_toe", play::tic_tac_toe),
    ("tray", home::tray),
    ("turtle", play::turtle),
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
