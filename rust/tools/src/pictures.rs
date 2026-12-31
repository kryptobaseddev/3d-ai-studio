//! Things made from a picture. Most of them also work with words when there is no picture. Twin of `tools/picture_tools.py`.

use crate::{
    Build, P, Part, Said,
    areas::{Grid, Mask, color_areas, drop_specks, gray, hex, percentile, split_at, subject, trace, trace_as},
    kit::*,
    names::{loop_at, slotted_stand},
    panes,
    photo::Photo,
    svg,
};
use std::f64::consts::{PI, TAU};

const ANY: f64 = f64::INFINITY;

/// The outline of the plate, and what goes on top of it.
pub struct Art {
    pub plate: C,
    /// name, outline, height and color
    flat: Vec<(String, C, f64, String)>,
    raised: Option<M>,
}

impl Art {
    pub fn on(&self, p: &P, z: f64, piece: &str) -> Vec<Part> {
        let flat = self
            .flat
            .iter()
            .map(|(name, c, h, color)| Part::new(name, c.ext_at(*h, z), color, piece));
        let raised = self
            .raised
            .iter()
            .map(|r| Part::new("picture", r.up(z - 0.1), p.s("base_color"), piece));
        flat.chain(raised).collect()
    }
}

fn art(p: &P, w: f64) -> Said<Art> {
    let (outline, look, margin) = (p.s("outline"), p.s("look"), p.n("margin"));
    let follow = outline == "follow";
    if p.s("image").is_empty() {
        let words = p.s("text");
        if words.trim().is_empty() {
            return Err("add a picture, or type some words to use instead".into());
        }
        let (plate, t) = if follow {
            let t = p.text(words, 40.0, ANY, ANY)?.fit_in(w - 2.0 * margin, w * 1.1);
            (backing(&t, margin), t)
        } else {
            let plate = shape(outline, w, None, None)?;
            let (rw, rh, at) = plate_room(&plate, 2.5, 2.0);
            let t = p.text(words, 90.0, rw, rh)?.at(at.0, at.1);
            (plate, t)
        };
        let flat = vec![("lettering".into(), t, 1.0, p.s("ink_color").into())];
        return Ok(Art {
            plate,
            flat,
            raised: None,
        });
    }
    let im = Photo::open(p.s("image"), 700)?;
    let mask = if follow || look == "silhouette" {
        subject(&im)?
    } else {
        Grid::of(&im, |_| true)
    };
    let b = mask.bounds();
    let (im, mask) = (im.cut(b), mask.cut(b));
    let (iw, ih) = (mask.wide as f64, mask.high as f64);
    let mut k = (w - 2.0 * margin) / iw.max(ih);
    let mut spot = (0.0, 0.0);
    let (plate, clip) = if follow {
        (backing(&trace(&mask, k), margin), None)
    } else {
        let plate = shape(outline, w, None, None)?;
        let inner = plate.grow(-1.2);
        if look == "silhouette" {
            let (rw, rh, at) = plate_room(&plate, 3.0, iw / ih);
            spot = at;
            k = (rw / iw).min(rh / ih);
        } else {
            // fill the shape, cropping what sticks out
            let (sw, sh) = inner.size();
            k = (sw / iw).max(sh / ih);
        }
        (plate, Some(inner))
    };
    if look == "relief" {
        let step = ((iw.max(ih) / 320.0) as usize).max(1);
        let light = im.light();
        let v: Vec<f64> = light
            .chunks(im.wide)
            .step_by(step)
            .flat_map(|r| r.iter().step_by(step).map(|v| v / 255.0))
            .collect();
        let wide = im.wide.div_ceil(step);
        let f = Grid {
            wide,
            high: v.len() / wide,
            v,
        }
        .soft(0.8);
        let (lo, hi) = (percentile(&f.v, 2.0), percentile(&f.v, 98.0));
        let f = f.map(|v| 0.5 + 1.9 * ((v - lo) / (hi - lo).max(0.05)).clamp(0.0, 1.0));
        let cut = clip.unwrap_or_else(|| trace(&mask, k));
        let raised = Some(relief(f.rows(), iw * k, ih * k)? ^ cut.ext(9.0));
        return Ok(Art {
            plate,
            flat: vec![],
            raised,
        });
    }
    let areas = if look == "silhouette" {
        vec![(
            p.s("ink_color").to_string(),
            drop_specks(&trace(&mask, k), 1.0).at(spot.0, spot.1),
        )]
    } else {
        color_areas(&im, &mask, p.whole("colors"), k)
    };
    let one = |(i, (color, c)): (usize, (String, C))| {
        let c = match &clip {
            Some(clip) => c ^ clip.clone(),
            None => c,
        };
        (format!("color {}", i + 1), c, 0.8, color)
    };
    let flat = areas.into_iter().enumerate().map(one).collect();
    Ok(Art {
        plate,
        flat,
        raised: None,
    })
}

fn body_in(p: &P, art: &Art, plate: &C, piece: &str, thick: f64) -> Vec<Part> {
    let mut parts = vec![Part::new("base", plate.ext(thick), p.s("base_color"), piece)];
    parts.extend(art.on(p, thick, piece));
    parts
}

fn body(p: &P, art: &Art) -> Vec<Part> {
    body_in(p, art, &art.plate, "main", p.n("thickness"))
}

fn cut_all(mut parts: Vec<Part>, tool: &M) -> Vec<Part> {
    for q in &mut parts {
        q.solid = q.solid.clone() - tool.clone();
    }
    parts
}

pub fn sized(p: &P) -> Said<Art> {
    art(p, p.n("size"))
}

fn on_ring(p: &P) -> Said<Vec<Part>> {
    let a = sized(p)?;
    let (add, cut) = loop_at(&a.plate, p.n("hole"), false, 2.4);
    let plate = a.plate.clone() + add;
    Ok(cut_all(
        body_in(p, &a, &plate, "main", p.n("thickness")),
        &cut.ext_at(40.0, -1.0),
    ))
}

/// Keychain, charm and ornament.
pub fn with_loop(p: &P) -> Said<Build> {
    on_ring(p).map(Build::of)
}

pub fn earrings(p: &P) -> Said<Build> {
    let mut parts = on_ring(p)?;
    let two: Vec<Part> = parts
        .iter()
        .map(|q| Part::new(&q.name, q.solid.flip([1.0, 0.0, 0.0]), &q.color, "right"))
        .collect();
    parts.iter_mut().for_each(|q| q.piece = "left".into());
    parts.extend(two);
    Ok(Build::of(parts).note(
        true,
        "Use nickel-free hooks. Printed plastic should not go through the ear itself.",
    ))
}

pub fn magnet(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let hole = circle(p.n("magnet") + 0.3);
    if (hole.grow(1.0) - a.plate.clone()).area() > 0.5 {
        return Err("that magnet does not fit; make the picture bigger".into());
    }
    let deep = p.n("magnet_depth");
    let mut parts = body_in(p, &a, &a.plate, "main", p.n("thickness").max(deep + 1.0));
    parts[0].solid = parts[0].solid.clone() - hole.ext(deep + 0.1);
    Ok(Build::of(parts)
        .note(true, "Glue the magnet into the hole on the back.")
        .warn(true, "Keep small magnets away from young children."))
}

pub fn coaster(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let t = p.n("thickness");
    let mut parts = body(p, &a);
    if p.on("rim") {
        let rim = a.plate.clone() - a.plate.grow(-2.2);
        let top = parts.iter().map(|q| q.solid.top()).fold(f64::NEG_INFINITY, f64::max);
        parts = cut_all(parts, &rim.ext_at(9.0, t));
        parts.push(Part::new("rim", rim.ext_at(top - t + 0.8, t), p.s("ink_color"), "main"));
    }
    Ok(Build::of(parts).note(
        true,
        "PLA goes soft at about 60 °C, so use PETG if hot mugs will sit on it.",
    ))
}

pub fn badge_reel(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let reel = p.n("reel");
    let mut parts = body(p, &a);
    if (circle(reel).grow(1.0) - a.plate).area() < 0.5 {
        parts[0].solid = parts[0].solid.clone() - circle(reel + 0.4).ext(0.8);
    }
    Ok(Build::of(parts).note(
        true,
        "Glue it to the front of a badge reel. The shallow circle on the back lines it up.",
    ))
}

pub fn straw_topper(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let hole = p.n("straw") + 0.4;
    let t = hole + 2.6;
    let mut parts = body_in(p, &a, &a.plate, "main", t);
    let [x0, y0, x1, y1] = a.plate.bounds();
    let deep = p.n("straw_depth").min((y1 - y0) * 0.7);
    let x = (x0 + x1) / 2.0;
    let neck = rect(p.n("straw") + 5.0, deep + 4.0, 1.0).at(x, y0 + deep / 2.0);
    let straw = bore(hole, 2.0 * deep).at(x, y0 - 2.0, t / 2.0 - hole * 0.1);
    parts[0].solid = parts[0].solid.clone() + neck.ext(t) - straw;
    Ok(Build::of(parts).note(
        true,
        "Wash it by hand and use it as a decoration. Printed plastic is not food safe.",
    ))
}

pub fn hair_tie_holder(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let [x0, y0, x1, _] = a.plate.bounds();
    let w = ((x1 - x0) * 0.55).max(22.0);
    let (x, n) = ((x0 + x1) / 2.0, p.n("room"));
    let bar = rect(w * 0.6, n + 14.0, 0.0).at(x, y0 - n / 2.0) + rect(w, 7.0, 3.0).at(x, y0 - n - 3.0);
    let plate = a.plate.clone() + bar;
    let parts = body_in(p, &a, &plate, "main", p.n("thickness"));
    Ok(Build::of(parts).note(true, "Wrap hair ties around the narrow part."))
}

pub fn can_opener(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let [x0, y0, x1, _] = a.plate.bounds();
    let x = (x0 + x1) / 2.0;
    let (add, cut) = loop_at(&a.plate, 5.0, false, 2.4);
    let tongue = C::hull(&[
        rect(16.0, 2.0, 0.0).at(x, y0 + 6.0),
        rect(11.0, 2.0, 0.9).at(x, y0 - 19.0),
    ]);
    let t = p.n("thickness").max(3.0);
    let plate = join_flat([a.plate.clone(), add, tongue]);
    let mut parts = cut_all(body_in(p, &a, &plate, "main", t), &cut.ext_at(40.0, -1.0));
    let wedge = poly(&[(y0 - 21.0, 0.9), (y0 - 21.0, 9.0), (y0 - 2.0, 9.0), (y0 - 2.0, t)])
        .ext_at(40.0, -20.0)
        .along_x()
        .at(x, 0.0, 0.0);
    parts[0].solid = parts[0].solid.clone() - wedge;
    Ok(Build::of(parts)
        .note(true, "Slide the thin tip under a can's ring and lift.")
        .note(true, "Use PETG and 5 walls, because PLA tips snap."))
}

/// The plate with a foot to stand in a slot, and how wide it was.
fn footed(plate: &C) -> (C, f64) {
    let [x0, y0, x1, _] = plate.bounds();
    let w = x1 - x0;
    (
        plate.clone() + rect(w * 0.6, 12.0, 1.0).at((x0 + x1) / 2.0, y0 - 2.0),
        w,
    )
}

pub fn phone_stand(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let (plate, w) = footed(&a.plate);
    let (t, phone) = (p.n("thickness").max(3.2), p.n("phone"));
    let mut parts = body_in(p, &a, &plate, "picture", t);
    let deep = phone + 34.0;
    let slot = |wide: f64, y: f64| bx(200.0, wide, 40.0, 0.0).turn(-14.0, 0.0, 0.0).at(0.0, y, 5.0);
    let front = -deep / 2.0 + 6.0;
    let base = soft(&rect((w * 0.75).max(64.0), deep + 22.0, 6.0), 14.0, 2.0, false)
        - slot(phone, front)
        - slot(t + 0.35, front + phone / 2.0 + t / 2.0 + 9.0);
    parts.push(Part::new("stand", base, p.s("ink_color"), "stand"));
    Ok(Build::of(parts).note(
        true,
        "Slide the picture into the back slot. The phone rests in the front slot.",
    ))
}

pub fn note_holder(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let (pad, t, size, thick) = (p.n("pad") + 2.0, 2.4, p.n("size"), p.n("thickness"));
    let wide = pad + 2.0 * t;
    let back = pad / 2.0 + t + thick / 2.0 + 1.0;
    let tray = bx(wide, wide, p.n("depth") + t, 3.0)
        - bx(pad, pad, 99.0, 1.0).up(t)
        - bx(pad * 0.4, 40.0, 99.0, 4.0).at(0.0, -pad / 2.0, t);
    let tray = tray + bx(wide, thick + 5.0, 14.0, 2.0).at(0.0, back, 0.0)
        - bx(size * 0.6 + 0.6, thick + 0.35, 40.0, 0.0).at(0.0, back, 3.0);
    let (plate, _) = footed(&a.plate);
    let mut parts = body_in(p, &a, &plate, "picture", thick);
    parts.push(Part::new("tray", tray, p.s("ink_color"), "tray"));
    Ok(Build::of(parts).note(true, "Press the picture into the slot behind the pad."))
}

pub fn picture_holder(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let (d, t, thick, size) = (p.n("holds") + 1.2, 2.4, p.n("thickness"), p.n("size"));
    let cup = cyl(d + 2.0 * t, p.n("cup") + t) - cyl(d, 99.0).up(t);
    let back = d / 2.0 + t + thick / 2.0 + 1.5;
    let w = size * 0.6 + 10.0;
    let base = join([
        cup,
        bx(w, thick + 7.0, 16.0, 2.0).at(0.0, back, 0.0),
        bx(w.min(d), back, 4.0, 0.0).at(0.0, back / 2.0, 0.0),
    ]) - bx(size * 0.6 + 0.6, thick + 0.35, 60.0, 0.0).at(0.0, back, 3.0)
        - cyl(d, 99.0).up(t);
    let (plate, _) = footed(&a.plate);
    let mut parts = body_in(p, &a, &plate, "picture", thick);
    parts.push(Part::new("holder", base, p.s("ink_color"), "holder"));
    Ok(Build::of(parts)
        .note(true, "Measure what you want it to hold and set the width to match.")
        .warn(
            p.s("what") == "candle",
            "Use battery candles only. A real flame will melt it and can start a fire.",
        ))
}

pub fn cap_topper(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let (cap, wide) = (p.n("cap") + 0.4, p.n("cap") + 4.4);
    let sock = (circle(wide) - circle(cap)).ext(p.n("grip") + 1.6) + cyl(wide, 1.6);
    let mut parts = body_in(p, &a, &a.plate, "picture", p.n("thickness"));
    parts.push(Part::new("socket", sock, p.s("base_color"), "socket"));
    Ok(Build::of(parts).note(
        true,
        "Glue the socket to the back of the picture, then push it onto the cap.",
    ))
}

pub fn bag_charm(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let hole = p.n("bag_hole");
    let peg = cyl(hole - 0.5, p.n("wall") + 1.2) + soft(&circle(hole + 9.0), 2.4, 1.0, false);
    let mut parts = body_in(p, &a, &a.plate, "picture", p.n("thickness"));
    parts.push(Part::new("back button", peg, p.s("ink_color"), "back button"));
    Ok(Build::of(parts)
        .note(
            true,
            "Push the button through the bag from the inside and glue the picture to it.",
        )
        .note(true, "Measure your bag's holes first. Sizes differ between brands."))
}

pub fn trinket_tray(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let t = p.n("thickness");
    let wall = a.plate.clone() - a.plate.grow(-2.4);
    let mut parts = cut_all(body(p, &a), &wall.ext_at(9.0, t));
    parts.push(Part::new(
        "wall",
        wall.ext_at(p.n("depth"), t),
        p.s("ink_color"),
        "main",
    ));
    Ok(Build::of(parts))
}

pub fn play_cookie(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let t = p.n("thickness");
    let mut parts = vec![Part::new("cookie", soft(&a.plate, t, 1.6, true), "#d9a05b", "main")];
    parts.extend(a.on(p, t, "main"));
    Ok(Build::of(parts).note(true, "This is a toy or decoration. Do not put it in food."))
}

// ---- light and layers

pub fn lithophane(p: &P) -> Said<Build> {
    let (thin, thick) = (p.n("thinnest"), p.n("thickest"));
    if thick <= thin {
        return Err("the thickest part must be thicker than the thinnest part".into());
    }
    let (z, asp) = gray(p.s("image"), 420)?;
    let dark = !p.on("invert");
    let t = z.map(|v| thin + if dark { 1.0 - v } else { v } * (thick - thin));
    let (w, h, color) = (p.n("width"), p.n("width") * asp, p.s("base_color"));
    let note = "Print it standing up in white PLA with 100% infill and 0.12 to 0.16 mm layers.";
    let zs = steps(h, 0.0, t.high);
    match p.s("style") {
        "lamp" => {
            // every other copy is mirrored, so the edges meet
            let rows: Vec<Vec<f64>> = t
                .rows()
                .map(|r| {
                    let pair: Vec<f64> = r.iter().chain(r.iter().rev()).copied().collect();
                    pair.repeat(2)
                })
                .collect();
            let r = w * 4.0 / 2.0 / PI;
            let turns = 4 * t.wide;
            let wall = |thick: bool| -> Vec<Vec<[f64; 3]>> {
                (0..turns)
                    .map(|j| {
                        let (s, c) = (j as f64 * (TAU / turns as f64)).sin_cos();
                        let at = |(row, z): (&Vec<f64>, &f64)| {
                            let r = if thick { r + row[j] } else { r };
                            [r * s, -r * c, *z]
                        };
                        rows.iter().zip(&zs).map(at).collect()
                    })
                    .collect()
            };
            let wide = 2.0 * (r + thick);
            let rim = ring(wide, 2.0 * r - 2.0, 2.4);
            let shade = join([between(&wall(true), &wall(false), true)?, rim.clone(), rim.up(h - 2.4)]);
            let light = (2.0 * r - 14.0).min(42.0);
            let base = cyl(wide + 8.0, 4.0) + ring(2.0 * r - 3.0, 2.0 * r - 7.0, 12.0)
                - (cyl(light, 99.0).up(-1.0) + bx(9.0, 3.0 * r, 3.0, 0.0).at(0.0, r * 1.5, 0.0));
            let parts = vec![
                Part::new("shade", shade, color, "shade"),
                Part::new("base", base, "#4a4a4a", "base"),
            ];
            Ok(Build::of(parts)
                .note(true, note)
                .note(
                    true,
                    format!("The base has a {light:.0} mm hole for a small LED light and a slot for its cable."),
                )
                .warn(true, "Use an LED light only. Other bulbs get hot enough to melt it."))
        }
        "curved" => {
            let r = w * 0.8;
            let turns = steps(-w / 2.0, w / 2.0, t.wide);
            let wall = |thick: bool| -> Vec<Vec<[f64; 3]>> {
                let line = |(row, z): (&[f64], &f64)| {
                    let at = |(t, x): (&f64, &f64)| {
                        let (s, c) = (x / r).sin_cos();
                        let far = if thick { r + t } else { r };
                        [far * s, r - far * c, *z]
                    };
                    row.iter().zip(&turns).map(at).collect()
                };
                t.rows().zip(&zs).map(line).collect()
            };
            let s = between(&wall(true), &wall(false), false)?;
            Ok(Build::of(vec![Part::new("panel", s, color, "main")]).note(true, note))
        }
        style => {
            let s = relief(t.rows(), w, h)?;
            let hole = rect(w - 0.4, h - 0.4, 0.0);
            if style != "card" {
                let edge = (rect(w + 4.0, h + 4.0, 0.0) - hole).ext(thick);
                let parts = vec![
                    Part::new("panel", (s + edge).stand(), color, "panel"),
                    Part::new("stand", slotted_stand(w * 0.7, thick), color, "stand"),
                ];
                return Ok(Build::of(parts).note(true, note));
            }
            let words = p.s("caption");
            let cap = if words.trim().is_empty() { 0.0 } else { 12.0 };
            let out = rect(w + 10.0, h + 10.0 + cap, 4.0).at(0.0, -cap / 2.0);
            let frame = (out - hole).ext(thick + 1.0) - s.clone();
            let mut parts = vec![
                Part::new("photo", s, color, "main"),
                Part::new("frame", frame, "#22223b", "main"),
            ];
            if cap > 0.0 {
                let t = p
                    .text_in("bold", words, 7.0, w, ANY)?
                    .at(0.0, -h / 2.0 - cap / 2.0 - 1.0);
                parts.push(Part::new("caption", t.ext_at(0.8, thick + 1.0), color, "main"));
            }
            parts.push(Part::new(
                "stand",
                slotted_stand(w * 0.7, thick + 1.4),
                "#22223b",
                "stand",
            ));
            Ok(Build::of(parts).note(
                true,
                "Print it with 100% infill. Hold it to a window or put a light behind it.",
            ))
        }
    }
}

/// The color `f` of the way from one to the other.
fn blend(a: &str, b: &str, f: f64) -> String {
    let part = |s: &str, i: usize| {
        s.get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .map_or(0.0, f64::from)
    };
    hex([1, 3, 5].map(|i| (part(a, i) * (1.0 - f) + part(b, i) * f).round_ties_even() as u8))
}

pub fn filament_art(p: &P) -> Said<Build> {
    let (z, asp) = gray(p.s("image"), 420)?;
    let (w, h, layer, thick) = (p.n("width"), p.n("width") * asp, p.n("layer"), p.n("base"));
    let z = z.soft(0.8);
    let k = w / z.wide as f64;
    let (tones, each) = (p.whole("tones"), p.whole("layers_per_tone"));
    let n = tones * each - 1;
    let base = rect(w, h, 0.0);
    let mm = |v: f64| (v * 1e6).round() / 1e6;
    let mut out = Build::default().note(
        true,
        format!(
            "Slice with {0} mm layers, a {0} mm first layer and 100% infill.",
            mm(layer)
        ),
    );
    for t in 0..tones {
        let mut slabs = if t == 0 { vec![base.ext(thick)] } else { vec![] };
        for i in (t * each..(t + 1) * each).filter(|i| *i > 0) {
            let mask = z.map(|v| v > i as f64 / (n + 1) as f64).wider(3);
            let c = trace_as(&mask, k, 0.6, 0.05) ^ base.clone();
            slabs.push(c.ext_at(layer, thick + (i - 1) as f64 * layer));
        }
        let color = blend(p.s("dark"), p.s("light"), t as f64 / (tones - 1).max(1) as f64);
        out.parts
            .push(Part::new(format!("filament {}", t + 1), join(slabs), &color, "main"));
        let from = thick + (t * each).saturating_sub(1) as f64 * layer;
        out = out.note(t > 0, format!("Change to filament {} at {from:.2} mm.", t + 1));
    }
    if p.on("frame") {
        let frame = rect(w + 8.0, h + 8.0, 1.0) - rect(w - 0.5, h - 0.5, 0.0);
        let frame = frame.ext(thick + n as f64 * layer + 1.5);
        out.parts.push(Part::new("frame", frame, p.s("dark"), "main"));
    }
    Ok(out.note(
        true,
        "With an AMS, the 3MF already has the colors. How they blend depends on how see-through your filaments are.",
    ))
}

pub fn cookie_cutter(p: &P) -> Said<Build> {
    let size = p.n("size");
    let (c, lines) = if !p.s("image").is_empty() {
        let im = Photo::open(p.s("image"), 700)?;
        let mask = subject(&im)?;
        let [x0, y0, x1, y1] = mask.bounds();
        let k = size / (x1 - x0 - 1).max(y1 - y0 - 1) as f64;
        let c = trace_as(&mask, k, 1.5, 0.08).fill();
        let light = im.light();
        let inside: Vec<f64> = light
            .iter()
            .zip(&mask.v)
            .filter(|(_, on)| **on)
            .map(|(v, _)| *v)
            .collect();
        let mid = percentile(&inside, 50.0) - 35.0;
        let dark: Mask = Grid {
            wide: im.wide,
            high: im.high,
            v: light.iter().zip(&mask.v).map(|(v, on)| *on && *v < mid).collect(),
        };
        let lines = if dark.v.contains(&true) {
            drop_specks(&trace(&dark, k).grow(0.25), 1.5)
        } else {
            C::none()
        };
        let b = c.bounds();
        let (x, y) = (-(b[0] + b[2]) / 2.0, -(b[1] + b[3]) / 2.0);
        (c.at(x, y), lines.at(x, y))
    } else if !p.s("text").trim().is_empty() {
        let t = p.text_in("rounded", p.s("text"), 40.0, ANY, ANY)?.fit(size);
        (backing(&t, 4.0), t.grow(-0.8) - t.grow(-2.0))
    } else {
        let c = shape(p.s("shape"), size, None, None)?;
        let lines = c.grow(-5.0) - c.grow(-6.4);
        (c, lines)
    };
    // round off corners that would trap dough
    let bits = c.grow(1.5).grow(-1.5).pieces();
    let many = bits.len();
    let c = bits
        .into_iter()
        .reduce(|a, b| if b.area() > a.area() { b } else { a })
        .ok_or("that shape is too thin to cut with")?;
    let edge = |by: f64, h: f64| (c.grow(by) - c.clone()).ext(h);
    let high = p.n("height");
    let cutter = join([edge(4.0, 2.4), edge(1.6, high * 0.6), edge(p.n("blade"), high)]);
    let color = p.s("base_color");
    let mut parts = vec![Part::new("cutter", cutter, color, "cutter")];
    if p.on("stamp") {
        let face = c.grow(-0.7);
        let inner = lines ^ face.grow(-1.0);
        let stamp = (face.ext(2.4) + inner.ext_at(3.0, 2.4)).flip([1.0, 0.0, 0.0]);
        parts.push(Part::new("stamp", stamp, color, "stamp"));
        let handle = bx((size * 0.4).min(26.0), 8.0, 14.0, 2.0);
        parts.push(Part::new("stamp handle", handle, color, "stamp handle"));
    }
    Ok(Build::of(parts)
        .note(
            p.on("stamp"),
            "The stamp is mirrored so the dough comes out the right way. Glue the handle to its back.",
        )
        .note(
            true,
            "Printed layers can hold bacteria. Wash it by hand, use it for one session, or put food film over the dough.",
        )
        .warn(many > 1, "Only the largest shape was used, because a cutter must be one piece."))
}

pub fn stained_glass(p: &P) -> Said<Build> {
    let im = Photo::open(p.s("image"), 420)?;
    let mask = Grid::of(&im, |d| d[3] > 128);
    let full = mask.all();
    let (width, thick) = (p.n("width"), p.n("thickness"));
    let seg = panes::patches(&im, (!full).then_some(&mask), p.whole("panes"));
    let k = width / seg.wide as f64;
    let most = seg.v.iter().copied().max().unwrap_or(0);
    let mut sums = vec![([0.0; 3], 0.0); most + 1];
    for (i, d) in seg.v.iter().zip(&im.dots) {
        sums[*i].0.iter_mut().zip(d).for_each(|(s, v)| *s += f64::from(*v));
        sums[*i].1 += 1.0;
    }
    let ids: Vec<usize> = (1..=most).filter(|i| sums[*i].1 > 0.0).collect();
    if ids.is_empty() {
        return Err("that picture is empty; use one with something in it".into());
    }
    let colors: Vec<[f64; 3]> = ids.iter().map(|i| sums[*i].0.map(|s| s / sums[*i].1)).collect();
    let (mids, which) = panes::few(&colors, p.whole("colors").min(ids.len()));
    let whole = if full {
        rect(width, seg.high as f64 * k, 0.0)
    } else {
        trace(&mask, k)
    };
    let mut glass: Vec<(usize, Vec<C>)> = vec![];
    for (i, l) in ids.iter().zip(which) {
        let c = trace_as(&seg.map(|s| s == *i), k, 1.2, 0.08).grow(-p.n("lead") / 2.0);
        if c.is_empty() {
            continue;
        }
        match glass.iter_mut().find(|(k, _)| *k == l) {
            Some((_, all)) => all.push(c),
            None => glass.push((l, vec![c])),
        }
    }
    let outer = whole.clone() + whole.grow(2.4);
    let mut glass: Vec<(usize, C)> = glass
        .into_iter()
        .map(|(l, all)| (l, join_flat(all) ^ whole.clone()))
        .collect();
    let mut lead = outer.clone() - join_flat(glass.iter().map(|(_, c)| c.clone()));
    if p.on("loop") {
        let (add, cut) = loop_at(&outer, 4.0, false, 2.4);
        lead = lead + (add - outer) - cut.clone();
        for (_, c) in &mut glass {
            *c = c.clone() - cut.clone();
        }
    }
    let mut parts = vec![Part::new("lines", lead.ext(thick + 0.8), p.s("ink_color"), "main")];
    parts.extend(glass.iter().map(|(l, c)| {
        let color = hex(mids[*l].map(|v| v.clamp(0.0, 255.0) as u8));
        Part::new(format!("glass {}", l + 1), c.ext(thick), &color, "main")
    }));
    Ok(Build::of(parts).note(
        true,
        "Use clear or see-through filament for the glass colors, then hang it in a window.",
    ))
}

pub fn papel_picado(p: &P) -> Said<Build> {
    let (w, bridge) = (p.n("width"), p.n("bridge"));
    let (drawn, ih) = if p.s("image").is_empty() {
        let words = if p.s("text").is_empty() { "Fiesta" } else { p.s("text") };
        let t = p.text(words, w * 0.3, w - 30.0, ANY)?;
        let h = t.size().1 + 14.0;
        (t, h)
    } else {
        let (z, asp) = gray(p.s("image"), 360)?;
        let ih = ((w - 24.0) * asp).min(w * 1.3);
        let z = z.crop(ih / (w - 24.0)).soft(1.5);
        let least = split_at(&z.v);
        (trace(&z.map(|v| v > least), (w - 24.0) / z.wide as f64), ih)
    };
    let h = ih + 46.0;
    let along = |i: usize| -w / 2.0 + w / 16.0 + i as f64 * w / 8.0;
    let sheet = join_flat(
        [rect(w, h - 8.0, 0.0).at(0.0, 4.0)]
            .into_iter()
            .chain((0..8).map(|i| circle(w / 8.0).at(along(i), -h / 2.0 + 8.0))),
    );
    let mut holes = vec![drawn.grow(-bridge / 2.0).grow(bridge / 2.0).at(0.0, 6.0)];
    let n = (w / 14.0).floor() as usize;
    for y in [6.0 + ih / 2.0 + 8.0, 6.0 - ih / 2.0 - 8.0] {
        holes.extend((0..n).map(|i| {
            let x = (i as f64 - (n - 1) as f64 / 2.0) * 14.0;
            circle_of(6.0, if i % 2 == 1 { 4 } else { 24 }).at(x, y)
        }));
    }
    holes.extend((0..8).map(|i| circle(w / 22.0).at(along(i), -h / 2.0 + 7.0)));
    let mut bits = (sheet.clone() - join_flat(holes)).pieces();
    bits.sort_by(|a, b| b.area().total_cmp(&a.area()));
    let loose = bits.len().saturating_sub(1);
    // islands would fall out: hold each one with straight strips to the sheet
    let mut bits = bits.into_iter();
    let mut keep = bits.next().unwrap_or_else(C::none);
    for b in bits.filter(|b| b.area() >= 4.0) {
        let [x0, y0, x1, y1] = b.bounds();
        let strip = if y1 - y0 < (x1 - x0) * 3.0 {
            rect(w - 6.0, bridge, 0.0).at(0.0, (y0 + y1) / 2.0)
        } else {
            rect(bridge, h - 12.0, 0.0).at((x0 + x1) / 2.0, 0.0)
        };
        keep = join_flat([keep, b, strip ^ sheet.clone()]);
    }
    keep = keep + rect(w, 7.0, 3.0).at(0.0, h / 2.0 + 1.0);
    for s in [-1.0, 1.0] {
        keep = keep - circle(3.2).at(s * (w / 2.0 - 5.0), h / 2.0 + 0.8);
    }
    let parts = vec![Part::new(
        "panel",
        keep.ext(p.n("thickness")),
        p.s("base_color"),
        "main",
    )];
    Ok(Build::of(parts)
        .note(true, "Thread string through the two top holes to hang it.")
        .warn(
            loose > 0,
            format!("{loose} loose islands were tied in with thin strips."),
        ))
}

pub fn svg_to_model(p: &P) -> Said<Build> {
    let layers = svg::outlines(p.s("svg"))?;
    let [x0, y0, x1, y1] = join_flat(layers.iter().map(|(_, c)| c.clone())).bounds();
    let k = p.n("width") / (x1 - x0);
    let put = |c: &C| c.at(-(x0 + x1) / 2.0, -(y0 + y1) / 2.0).scale(k, k).simplify(0.01);
    let layers: Vec<(String, C)> = layers.iter().map(|(color, c)| (color.clone(), put(c))).collect();
    let (base, edge, thick) = (p.on("base"), p.n("edge"), p.n("thickness"));
    let z = if base { p.n("base_thickness") } else { 0.0 };
    let mut parts = vec![];
    if base {
        let (all, margin) = (join_flat(layers.iter().map(|(_, c)| c.clone())), p.n("margin"));
        let plate = if margin > 0.0 {
            backing(&all, margin)
        } else {
            all.fill()
        };
        parts.push(Part::new("base", plate.ext(z), p.s("base_color"), "main"));
    }
    for (i, (color, c)) in layers.iter().enumerate() {
        let s = if edge > 0.0 {
            soft(c, thick, edge, false)
        } else {
            c.ext(thick)
        };
        parts.push(Part::new(format!("shape {}", i + 1), s.up(z), color, "main"));
    }
    Ok(Build::of(parts))
}

pub fn picture_to_model(p: &P) -> Said<Build> {
    let (width, thick, color) = (p.n("width"), p.n("thickness"), p.s("base_color"));
    if p.s("look") == "relief" {
        let (z, asp) = gray(p.s("image"), 420)?;
        let invert = p.on("invert");
        let z = z.map(|v| 1.0 + if invert { 1.0 - v } else { v } * thick);
        let (w, h) = if asp <= 1.0 {
            (width, width * asp)
        } else {
            (width / asp, width)
        };
        return Ok(Build::of(vec![Part::new(
            "relief",
            relief(z.rows(), w, h)?,
            color,
            "main",
        )]));
    }
    let im = Photo::open(p.s("image"), 700)?;
    let mask = subject(&im)?;
    let [x0, y0, x1, y1] = mask.bounds();
    let k = width / (x1 - x0 - 1).max(y1 - y0 - 1) as f64;
    let base = trace(&mask, k);
    if p.s("look") == "solid" {
        return Ok(Build::of(vec![Part::new("shape", base.ext(thick), color, "main")]));
    }
    let areas = color_areas(&im, &mask, p.whole("colors"), k);
    let first = areas
        .first()
        .ok_or("nothing in that picture is large enough; make it bigger")?;
    let mut parts = vec![Part::new("back", base.ext(thick * 0.5), &first.0, "main")];
    parts.extend(areas.iter().enumerate().map(|(i, (color, c))| {
        let s = c.ext_at(thick * (0.5 + 0.12 * i as f64), thick * 0.5);
        Part::new(format!("color {}", i + 1), s, color, "main")
    }));
    Ok(Build::of(parts))
}

pub fn tool_tracer(p: &P) -> Said<Build> {
    let im = Photo::open(p.s("image"), 900)?;
    let k = p.n("photo_width") / im.wide as f64;
    let found = trace_as(&subject(&im)?, k, 1.5, 0.08).fill().grow(p.n("clearance"));
    let c = drop_specks(&found, 40.0);
    if c.is_empty() {
        return Err("no items were found; use plain paper and even light".into());
    }
    let [x0, y0, x1, y1] = c.bounds();
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (border, deep) = (p.n("border"), p.n("depth"));
    let (w, d) = (x1 - x0 + 2.0 * border, y1 - y0 + 2.0 * border);
    let mut tray = soft(&rect(w, d, 6.0), deep + 2.0, 1.0, false).at(mx, my, 0.0) - c.ext_at(99.0, 2.0);
    let bits = c.pieces();
    if p.on("finger") {
        for [a, b, c, d2] in bits.iter().map(C::bounds) {
            if (c - a).min(d2 - b) <= 8.0 {
                continue;
            }
            let (nw, nd) = if c - a < d2 - b {
                (c - a + 16.0, 20.0)
            } else {
                (20.0, d2 - b + 16.0)
            };
            let notch = rect(nw, nd, 9.0).at((a + c) / 2.0, (b + d2) / 2.0) ^ rect(w - 5.0, d - 5.0, 0.0).at(mx, my);
            tray = tray - notch.ext_at(99.0, 2.0 + deep * 0.45);
        }
    }
    let n = bits.len();
    let s = if n == 1 { "" } else { "s" };
    let parts = vec![Part::new("tray", tray, p.s("base_color"), "main")];
    Ok(Build::of(parts).note(
        true,
        format!("Found {n} item{s}. Measure one hole in the preview against the real thing before you print."),
    ))
}
