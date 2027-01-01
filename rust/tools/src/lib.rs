//! The design tools (`harness/studio3d/tools`), group by group. What a tool is called and asks for is still kept in Python;
//! the settings that get here have been read and checked there.

mod areas;
mod cases;
mod change;
pub mod files;
mod fixings;
pub mod forms;
mod home;
mod inside;
pub mod kit;
mod land;
pub mod lay;
mod names;
pub mod older;
mod onto;
mod painted;
mod panes;
mod photo;
mod pictures;
mod play;
pub mod rows;
mod sell;
mod sky;
mod sound;
mod space;
mod sums;
mod svg;
pub mod text;
mod wear;

pub use change::{Halves, Joint, halves, loose_peg};
pub use kit::{M, join};

use serde_json::{Map, Value};
use std::{path::Path, sync::OnceLock};

pub use onto::{centered, look};

/// The outlines of plain words `tall` high, around the middle, for a label on a picture.
pub fn label(fonts: &Path, words: &str, tall: f64) -> Result<Vec<Vec<[f64; 2]>>, String> {
    text::text(fonts, words, tall, "plain", f64::INFINITY, f64::INFINITY).map(|c| c.lines())
}

/// What the person is told when it can't be made.
pub type Said<T> = Result<T, String>;

/// The settings a person gave, all of them filled in.
pub struct P<'a> {
    pub given: &'a Map<String, Value>,
    /// `tools/data`: the fonts and the stars
    pub data: &'a Path,
    /// the model in the setting `model`, where a tool changes one
    pub model: Option<&'a Model>,
}

/// A model a person already had, opened.
pub struct Model {
    pub solid: M,
    /// what had to be repaired
    pub notes: Vec<String>,
    /// worked out the first time something is laid on it
    ground: OnceLock<onto::Ground>,
}

impl Model {
    pub fn new(points: &[[f64; 3]], faces: &[[i64; 3]], notes: Vec<String>) -> Said<Self> {
        let faces = faces.iter().map(|f| f.map(|i| i as u64)).collect();
        Ok(Self::from_solid(M::from_mesh(points, faces)?, notes))
    }

    pub fn from_solid(solid: M, notes: Vec<String>) -> Self {
        Self {
            solid,
            notes,
            ground: OnceLock::new(),
        }
    }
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
    /// the parts already lie where they print
    pub laid: bool,
    /// what to look at, when that isn't how it prints
    pub show: Vec<Part>,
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
    ("add_text", change::add_text),
    ("add_texture", change::add_texture),
    ("add_to_model", onto::add_to_model),
    ("any_model", change::any_model),
    ("armor_cuff", wear::armor_cuff),
    ("badge_reel", pictures::badge_reel),
    ("bag_charm", pictures::bag_charm),
    ("balloon_letters", names::balloon_letters),
    ("bauble", names::bauble),
    ("bolt", fixings::bolt),
    ("bracket", home::bracket),
    ("cable_clip", fixings::cable_clip),
    ("cake_topper", names::cake_topper),
    ("can_opener", pictures::can_opener),
    ("cap_topper", pictures::cap_topper),
    ("chain", names::chain),
    ("charm", pictures::with_loop),
    ("clicker", play::clicker),
    ("coaster", pictures::coaster),
    ("cookie_cutter", pictures::cookie_cutter),
    ("cup_sleeve", home::cup_sleeve),
    ("dice", play::dice),
    ("dispenser", home::dispenser),
    ("drawers", home::drawers),
    ("earrings", pictures::earrings),
    ("fidget_slider", play::fidget_slider),
    ("filament_art", pictures::filament_art),
    ("flat_base", change::flat_base),
    ("flexi", play::flexi),
    ("grid_bin", home::grid_bin),
    ("hair_tie_holder", pictures::hair_tie_holder),
    ("hidden_tag", names::hidden_tag),
    ("hinged_box", home::hinged_box),
    ("hollow_model", change::hollow_model),
    ("initial_sign", names::initial_sign),
    ("jar_label", names::jar_label),
    ("jigsaw", play::jigsaw),
    ("letter_beads", names::letter_beads),
    ("lidded_box", home::lidded_box),
    ("lithophane", pictures::lithophane),
    ("magnet", pictures::magnet),
    ("make_flexi", change::make_flexi),
    ("make_holder", change::make_holder),
    ("make_wearable", change::make_wearable),
    ("marble_run", play::marble_run),
    ("maze_box", play::maze_box),
    ("mold", change::mold),
    ("name_cuff", names::name_cuff),
    ("name_keychain", names::name_keychain),
    ("name_organizer", home::name_organizer),
    ("name_sign", names::name_sign),
    ("note_holder", pictures::note_holder),
    ("ornament", names::ornament),
    ("papel_picado", pictures::papel_picado),
    ("party_glasses", wear::party_glasses),
    ("pegboard", home::pegboard),
    ("pen_case", cases::pen_case),
    ("phone_grip_top", names::phone_grip_top),
    ("phone_stand", pictures::phone_stand),
    ("picture_holder", pictures::picture_holder),
    ("picture_keychain", pictures::with_loop),
    ("picture_ornament", pictures::with_loop),
    ("picture_to_model", pictures::picture_to_model),
    ("plant_pot", home::plant_pot),
    ("play_cookie", pictures::play_cookie),
    ("potion_bottle", play::potion_bottle),
    ("qr_sign", names::qr_sign),
    ("screw_jar", home::screw_jar),
    ("shelf", home::shelf),
    ("snowflake", names::snowflake),
    ("soap_dish", home::soap_dish),
    ("song_plaque", names::song_plaque),
    ("sound_wave", names::sound_wave),
    ("space_helmet", wear::space_helmet),
    ("space_sword", wear::space_sword),
    ("spacer", fixings::spacer),
    ("spirit_bell", names::spirit_bell),
    ("split_colors", change::split_colors),
    ("split_model", change::split_model),
    ("stacking_bin", home::stacking_bin),
    ("stained_glass", pictures::stained_glass),
    ("star_map", names::star_map),
    ("straw_topper", pictures::straw_topper),
    ("svg_to_model", pictures::svg_to_model),
    ("swing_tower", home::swing_tower),
    ("terrain", land::terrain),
    ("tic_tac_toe", play::tic_tac_toe),
    ("tool_tracer", pictures::tool_tracer),
    ("tray", home::tray),
    ("trinket_tray", pictures::trinket_tray),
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

type Answer = fn(&P) -> Said<Value>;

/// The one answer that comes with a picture.
const PHOTO: &str = "listing_photo";

/// The tools that work something out and make no model.
const ANSWERS: &[(&str, Answer)] = &[
    ("listing_text", sell::listing_text),
    ("print_cost", sell::print_cost),
    ("sales_plan", sell::sales_plan),
    ("shop_profit", sell::shop_profit),
];

pub fn answers() -> Vec<&'static str> {
    ANSWERS.iter().map(|(id, _)| *id).chain([PHOTO]).collect()
}

/// What such a tool says: lines for the screen, the bare numbers, and notes. One of them also gives a JPEG file.
pub fn answer(id: &str, p: &P) -> Said<(Value, Option<Vec<u8>>)> {
    if id == PHOTO {
        return sell::listing_photo(p).map(|(said, photo)| (said, Some(photo)));
    }
    let (_, f) = ANSWERS
        .iter()
        .find(|(k, _)| *k == id)
        .ok_or("there is no tool with that name")?;
    f(p).map(|said| (said, None))
}

/// As short as it can be: "40" and "2.5", with at most six digits.
fn short(v: f64) -> String {
    let digits = if v == 0.0 {
        1
    } else {
        v.abs().log10().floor() as i32 + 1
    };
    let n = (6 - digits).max(0) as usize;
    format!("{v:.n$}").parse::<f64>().unwrap_or(v).to_string()
}
