//! Lettering as flat shapes, from the fonts that ship with the app. Laid out and rounded as FreeType and matplotlib do it in the
//! Python version, so that a design made there keeps its shape.

use crate::{
    Said,
    kit::{C, join_flat},
};
use rustybuzz::{
    Face, UnicodeBuffer,
    ttf_parser::{GlyphId, OutlineBuilder, Tag},
};
use std::{fs, path::Path};

/// Letters are drawn this big, then made the size that is asked for.
const SIZE: f64 = 100.0;
/// How far a curve may be from its straight lines at that size, squared.
const OFF: f64 = 0.25;
const SPACING: f64 = 1.45;

type Point = [f64; 2];
/// A curve's handle, and where it ends, as the font has them.
type Stretch = (Option<(f32, f32)>, (f32, f32));

struct Pen {
    k: f64,
    shift: Point,
    start: (f32, f32),
    parts: Vec<Stretch>,
    lines: Vec<Vec<Point>>,
}

impl Pen {
    /// To the nearest 64th, as FreeType keeps its corners.
    fn place(&self, (x, y): (f32, f32)) -> Point {
        [x, y].map(|v| (f64::from(v) * self.k * 64.0).round() / 64.0)
    }
}

fn middle(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn far(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// Halves a curve until each half is as good as straight. (Anti-Grain Geometry's rule, which matplotlib uses)
fn bend(a: Point, b: Point, c: Point, deep: u8, out: &mut Vec<Point>) {
    if deep > 32 {
        return;
    }
    let (ab, bc) = (middle(a, b), middle(b, c));
    let mid = middle(ab, bc);
    let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
    let d = ((b[0] - c[0]) * dy - (b[1] - c[1]) * dx).abs();
    let long = dx * dx + dy * dy;
    if d > 1e-30 {
        if d * d <= OFF * long {
            out.push(mid);
            return;
        }
    } else {
        let t = if long == 0.0 {
            -1.0
        } else {
            ((b[0] - a[0]) * dx + (b[1] - a[1]) * dy) / long
        };
        if t > 0.0 && t < 1.0 {
            return;
        }
        if (if t <= 0.0 { far(a, b) } else { far(b, c) }) < OFF {
            out.push(b);
            return;
        }
    }
    bend(a, ab, mid, deep + 1, out);
    bend(mid, bc, c, deep + 1, out);
}

/// The point halfway, as FreeType works it out in whole 64ths.
fn halfway(a: Point, b: Point) -> Point {
    [0, 1].map(|k| ((a[k] + b[k]) * 32.0).trunc() / 64.0)
}

impl Pen {
    /// Draws one closed line. The font leaves out points that lie halfway between two handles; those are worked out from the
    /// rounded handles.
    fn finish(&mut self, start: (f32, f32), parts: &[Stretch]) {
        let mid = |i: usize, j: usize| match (parts[i], parts[j].0) {
            ((Some(a), end), Some(b)) if end == ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0) => {
                Some(halfway(self.place(a), self.place(b)))
            }
            _ => None,
        };
        let n = parts.len();
        if n == 0 {
            return;
        }
        let from = Some(n - 1).filter(|i| parts[*i].1 == start).and_then(|i| mid(i, 0));
        let from = from.unwrap_or_else(|| self.place(start));
        let mut line = vec![from];
        for (i, (handle, end)) in parts.iter().enumerate() {
            let a = line[line.len() - 1];
            let c = if i + 1 == n && *end == start {
                from
            } else {
                mid(i, (i + 1) % n).unwrap_or_else(|| self.place(*end))
            };
            if let Some(b) = handle {
                bend(a, self.place(*b), c, 0, &mut line);
            }
            line.push(c);
        }
        let shift = self.shift;
        self.lines
            .push(line.into_iter().map(|p| [p[0] + shift[0], p[1] + shift[1]]).collect());
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = (x, y);
        self.parts.clear();
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.parts.push((None, (x, y)));
    }

    fn quad_to(&mut self, bx: f32, by: f32, x: f32, y: f32) {
        self.parts.push((Some((bx, by)), (x, y)));
    }

    /// None of our fonts has these.
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
        self.line_to(x, y);
    }

    fn close(&mut self) {
        let parts = std::mem::take(&mut self.parts);
        self.finish(self.start, &parts);
    }
}

/// Where a letter starts by its own header. (The parser works it out from the drawing, which some fonts disagree with.)
fn left_edge(face: &Face, id: usize) -> Option<i32> {
    let table = |name| face.raw_face().table(Tag::from_bytes(name));
    let two = |t: &[u8], at: usize| Some([*t.get(at)?, *t.get(at + 1)?]);
    let places = table(b"loca")?;
    let at = |i: usize| -> Option<usize> {
        Some(match two(table(b"head")?, 50)? {
            [0, 0] => usize::from(u16::from_be_bytes(two(places, i * 2)?)) * 2,
            _ => u32::from_be_bytes(places.get(i * 4..i * 4 + 4)?.try_into().ok()?) as usize,
        })
    };
    let from = at(id)?;
    if from == at(id + 1)? {
        return None; // nothing to draw, like a space
    }
    Some(i16::from_be_bytes(two(table(b"glyf")?, from + 2)?).into())
}

fn quoted(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{s}\"")
    } else {
        format!("'{s}'")
    }
}

fn line(face: &Face, font: &str, s: &str) -> Said<C> {
    let k = SIZE / f64::from(face.units_per_em());
    let mut words = UnicodeBuffer::new();
    words.push_str(s);
    let set = rustybuzz::shape(face, &[], words);
    let mut pen = Pen {
        k,
        shift: [0.0; 2],
        start: (0.0, 0.0),
        parts: vec![],
        lines: vec![],
    };
    let near = |v: i32| (f64::from(v) * k * 64.0 + 0.5).floor() / 64.0;
    let mut x = 0.0;
    for (g, p) in set.glyph_infos().iter().zip(set.glyph_positions()) {
        if g.glyph_id == 0 {
            return Err(format!(
                "the {font} lettering has no shape for some characters in {}; leave out emoji or try another style",
                quoted(s)
            ));
        }
        let id = GlyphId(g.glyph_id as u16);
        // a letter starts where the table of widths says, even if it was drawn somewhere else
        let drawn = left_edge(face, g.glyph_id as usize).unwrap_or(0);
        let left = face.glyph_hor_side_bearing(id).map_or(drawn, i32::from);
        pen.shift = [x + near(p.x_offset) - near(drawn - left), near(p.y_offset)];
        face.outline_glyph(id, &mut pen);
        let wide = i32::from(face.glyph_hor_advance(id).unwrap_or(0));
        x += near(wide) + near(p.x_advance - wide); // rounded one by one there
    }
    pen.lines.retain(|l| l.len() > 2);
    Ok(if pen.lines.is_empty() {
        C::none()
    } else {
        C::from_lines(&pen.lines)
    })
}

/// Lettering with capitals `tall` high, shrunk to fit. Several lines, with | between them. Centered.
pub fn text(fonts: &Path, words: &str, tall: f64, font: &str, wide: f64, high: f64) -> Said<C> {
    let unknown = || format!("unknown lettering '{font}'");
    if font.is_empty() || !font.bytes().all(|b| b.is_ascii_lowercase()) {
        return Err(unknown());
    }
    let data = fs::read(fonts.join(font).with_extension("ttf")).map_err(|_| unknown())?;
    let face = Face::from_slice(&data, 0).ok_or("that lettering can't be read")?;
    let cap = line(&face, font, "H")?.size().1;
    let mut out = vec![];
    for (i, s) in words
        .replace("\\n", "\n")
        .replace('|', "\n")
        .split('\n')
        .map(str::trim)
        .enumerate()
    {
        if s.is_empty() {
            continue;
        }
        let c = line(&face, font, s)?;
        if !c.is_empty() {
            let [x0, _, x1, _] = c.bounds();
            out.push(c.at(-(x0 + x1) / 2.0, -(i as f64) * SPACING * cap));
        }
    }
    if out.is_empty() {
        return Err("type some letters or numbers first".into());
    }
    let k = tall / cap;
    let c = join_flat(out).scale(k, k).center();
    let (w, h) = c.size();
    let f = (wide / w).min(high / h).min(1.0);
    Ok(if f < 1.0 { c.scale(f, f) } else { c }.simplify(0.01))
}

/// One line of lettering as a font has it: `size` for its whole height, starting at zero. For model scripts.
pub fn plain(font: &[u8], words: &str, size: f64) -> Said<C> {
    let face = Face::from_slice(font, 0).ok_or("that lettering can't be read")?;
    Ok(line(&face, "plain", words)?.scale(size / SIZE, size / SIZE))
}
