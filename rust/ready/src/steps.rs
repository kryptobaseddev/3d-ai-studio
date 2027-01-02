//! Test prints that change something on the way up: another heat, or another flow dynamics number, from a height on. Bambu Studio's
//! window can do that, its command line can't, so the lines go into the finished instructions, in the slicer's own words.

use crate::slice::{broken, replace};
use md5::{Digest, Md5};
use std::{fs::File, io::Read, path::Path};
use studio3d_spools::{Fail, Res};
use zip::ZipArchive;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Heat(i64),
    Advance(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// from the first layer that lies wholly above this, in mm
    pub from: f64,
    pub turn: Turn,
}

/// How this printer's own file sets the nozzle: the last one before the end that isn't off. On the H3C that is `M104 M S245`.
fn heat_line(text: &str) -> Option<&str> {
    text.lines()
        .find(|l| l.starts_with("M104 ") && l.contains("; set nozzle temperature"))
}

fn with_heat(line: &str, c: i64) -> String {
    let code = line.split(';').next().unwrap_or_default().split_whitespace();
    let words: Vec<String> = code
        .map(|w| {
            if w.starts_with('S') {
                format!("S{c}")
            } else {
                w.to_string()
            }
        })
        .collect();
    words.join(" ")
}

/// The same instructions with each step's line at the start of its layer. None: a step had no layer, or there is no way to say it.
pub fn into(text: &str, steps: &[Step]) -> Option<String> {
    let heat = heat_line(text).unwrap_or("M104 S0");
    let mut out = String::with_capacity(text.len() + 64 * steps.len());
    let mut left = steps.iter().peekable();
    // steps wait until the layer's own opening lines are over
    let mut ready: Vec<String> = vec![];
    for line in text.split_inclusive('\n') {
        // the slicer's own change after the first layer would undo a step that came before it
        out.push_str(line);
        if line.starts_with("; LAYER_HEIGHT:") {
            for said in ready.drain(..) {
                out += &said;
                out.push('\n');
            }
        } else if let Some(z) = line
            .strip_prefix("; Z_HEIGHT:")
            .and_then(|z| z.trim().parse::<f64>().ok())
        {
            while let Some(s) = left.next_if(|s| z > s.from + 0.01) {
                ready.push(match s.turn {
                    Turn::Heat(c) => with_heat(heat, c),
                    Turn::Advance(k) => format!("M900 K{k:.3} L1000 M10"),
                });
            }
        }
    }
    (left.peek().is_none() && ready.is_empty()).then_some(out)
}

/// Puts the steps into a sliced file, lowest first.
pub fn put(path: &Path, steps: &[Step]) -> Res<()> {
    if steps.is_empty() {
        return Ok(());
    }
    const MOVES: &str = "Metadata/plate_1.gcode";
    let mut raw = vec![];
    {
        let mut z = ZipArchive::new(File::open(path).map_err(broken)?).map_err(broken)?;
        z.by_name(MOVES)
            .map_err(broken)?
            .read_to_end(&mut raw)
            .map_err(broken)?;
    }
    // a model's name in there can be in any letters, so each byte is taken for itself
    let text: String = raw.iter().map(|b| char::from(*b)).collect();
    let Some(new) = into(&text, steps) else {
        return Err(Fail::Broken("the steps of this test don't fit its layers".into()));
    };
    let new: Vec<u8> = new.chars().map(|c| c as u8).collect();
    let sum: String = Md5::digest(&new).iter().map(|b| format!("{b:02X}")).collect();
    replace(path, |name, out| match name {
        MOVES => out.write_all(&new).map(|()| true),
        "Metadata/plate_1.gcode.md5" => out.write_all(sum.as_bytes()).map(|()| true),
        _ => Ok(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PART: &str = "M104 S250 ; rise\n; CHANGE_LAYER\n; Z_HEIGHT: 0.2\n; LAYER_HEIGHT: 0.2\nG1 X1\n; CHANGE_LAYER\n; Z_HEIGHT: 0.4\n; LAYER_HEIGHT: 0.2\nM104 M S245 ; set nozzle temperature\nG1 X2\n; CHANGE_LAYER\n; Z_HEIGHT: 0.6\n; LAYER_HEIGHT: 0.2\nG1 X3\n";

    #[test]
    fn each_step_starts_its_layer_in_the_printers_own_words() {
        let steps = [
            Step {
                from: 0.4,
                turn: Turn::Heat(240),
            },
            Step {
                from: 0.4,
                turn: Turn::Advance(0.03),
            },
        ];
        let out = into(PART, &steps).unwrap();
        assert!(
            out.contains("; Z_HEIGHT: 0.6\n; LAYER_HEIGHT: 0.2\nM104 M S240\nM900 K0.030 L1000 M10\nG1 X3"),
            "{out}"
        );
        assert_eq!(out.lines().count(), PART.lines().count() + 2);
    }

    #[test]
    fn a_step_above_the_print_is_an_error() {
        assert!(
            into(
                PART,
                &[Step {
                    from: 9.0,
                    turn: Turn::Heat(240)
                }]
            )
            .is_none()
        );
    }
}
