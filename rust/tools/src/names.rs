//! Names and gifts.

use crate::{
    Build, P, Part, Said,
    areas::{drop_specks, gray, split_at, trace_as},
    kit::*,
    sky, sound,
    sums::{Dice, along, between},
};
use qrcodegen::{QrCode, QrCodeEcc};
use std::f64::consts::{PI, TAU};

const ANY: f64 = f64::INFINITY;

/// (ring to add, hole to cut) for a key ring or string, sitting on the edge of the outline.
pub fn loop_at(c: &C, hole: f64, left: bool, wall: f64) -> (C, C) {
    let [x0, y0, x1, y1] = c.bounds();
    let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let strip = if left {
        rect(4.0 * (x1 - x0), hole + wall, 0.0)
    } else {
        rect(hole + wall, 4.0 * (y1 - y0), 0.0)
    }
    .at(xm, ym)
        ^ c.clone();
    let edge = if strip.is_empty() {
        [x0, y0, x1, y1]
    } else {
        strip.bounds()
    };
    let (x, y) = if left {
        (edge[0] - hole * 0.35, ym)
    } else {
        (xm, edge[3] + hole * 0.35)
    };
    (circle(hole + 2.0 * wall).at(x, y), circle(hole).at(x, y))
}

fn top_loop(c: &C, hole: f64) -> (C, C) {
    loop_at(c, hole, false, 2.4)
}

pub fn lettered(p: &P, plate: &C, ink: &C, thick: f64, raised: f64, piece: &str) -> Vec<Part> {
    vec![
        Part::new("base", plate.ext(thick), p.s("base_color"), piece),
        Part::new("lettering", ink.ext_at(raised, thick), p.s("ink_color"), piece),
    ]
}

/// Every character that isn't a space, with its number.
fn letters(s: &str) -> impl Iterator<Item = (usize, char)> {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .enumerate()
        .map(|(i, c)| (i + 1, c))
}

/// Several lines, without the empty ones.
fn lines(all: &[&str]) -> String {
    all.iter()
        .filter(|s| !s.trim().is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("|")
}

pub fn name_sign(p: &P) -> Said<Build> {
    let (tall, thick, raised, margin, style) = (
        p.n("height"),
        p.n("thickness"),
        p.n("raised"),
        p.n("margin"),
        p.s("style"),
    );
    if style == "tall_tag" {
        let words: Vec<String> = letters(p.s("text"))
            .filter(|(_, c)| *c != '|')
            .map(|(_, c)| c.to_string())
            .collect();
        let t = p.text(&words.join("|"), tall, ANY, ANY)?;
        let (w, h) = t.size();
        let plate = rect(w + 2.0 * margin + 4.0, h + 2.0 * margin + 12.0, 3.0).at(0.0, 4.0);
        let plate = plate - circle(5.0).at(0.0, h / 2.0 + margin + 4.0);
        return Ok(Build::of(lettered(p, &plate, &t, thick, raised, "main")));
    }
    let t = p.text(p.s("text"), tall, ANY, ANY)?;
    let (w, h) = t.size();
    match style {
        "standing" => {
            let bar = (tall * 0.14).max(3.0);
            let foot = rect(w + 6.0, bar, 1.0).at(0.0, -h / 2.0 - bar / 2.0 + tall * 0.06);
            let mut all = (t.clone() + foot).ext(thick.max(12.0));
            let loose = all.pieces() > 1;
            if loose {
                // dots, accents and upper lines need something to hold on to
                let mut rib = t.grow(1.2).fill().ext(2.0);
                if (all.clone() + rib.clone()).pieces() > 1 {
                    rib = join([rib, rect(3.0, h, 0.0).ext(2.0), rect(w, 3.0, 0.0).ext(2.0)]);
                }
                all = all + rib;
            }
            Ok(Build::of(vec![Part::new("letters", all, p.s("base_color"), "main")])
                .note(true, "Print it lying on its back, then stand it up.")
                .note(loose, "A thin backing joins the loose parts of the letters."))
        }
        "plate" => {
            let holes = p.on("holes");
            let mut plate = rect(w + 2.0 * margin + if holes { 12.0 } else { 0.0 }, h + 2.0 * margin, 4.0);
            let mut ink = t;
            if holes {
                for s in [-1.0, 1.0] {
                    let x = s * (plate.size().0 / 2.0 - 6.0);
                    plate = plate - circle(4.4).at(x, 0.0);
                }
            } else {
                ink = ink + (plate.clone() - plate.grow(-1.2));
            }
            Ok(Build::of(lettered(p, &plate, &ink, thick, raised, "main")))
        }
        _ => Ok(Build::of(lettered(p, &backing(&t, margin), &t, thick, raised, "main"))),
    }
}

pub fn initial_sign(p: &P) -> Said<Build> {
    let (tall, thick, name) = (p.n("height"), p.n("thickness"), p.s("name"));
    let first: String = name.trim().chars().take(1).collect();
    let initial = if p.s("initial").is_empty() {
        &first
    } else {
        p.s("initial")
    };
    let big = p.text(&initial.to_uppercase(), tall, ANY, ANY)?;
    let wide = (big.size().0 * 1.7).max(tall * 1.2);
    let t = p.text_in(p.s("name_font"), name, tall * 0.30, wide, ANY)?;
    let mut body = big.clone() + backing(&t, (tall * 0.03).max(1.6));
    if p.on("loop") {
        let (add, cut) = top_loop(&big, (tall * 0.05).max(4.0));
        body = body + add - cut;
    }
    Ok(Build::of(lettered(p, &body, &t, thick, (thick * 0.4).max(1.2), "main")))
}

pub fn name_keychain(p: &P) -> Said<Build> {
    let hole = p.n("hole");
    let (plate, t, (add, cut)) = if p.s("shape") == "outline" {
        let t = p.text(p.s("text"), 14.0, ANY, ANY)?;
        let k = ((p.n("size") - 6.0 - hole) / t.size().0).min(3.0);
        let t = t.scale(k, k);
        let plate = backing(&t, 2.4);
        let ring = loop_at(&plate, hole, true, 2.4);
        (plate, t, ring)
    } else {
        let plate = shape(p.s("shape"), p.n("size"), None, None)?;
        let (w, h, at) = plate_room(&plate, 2.5, 2.0);
        let t = p.text(p.s("text"), 60.0, w, h)?.at(at.0, at.1);
        let ring = top_loop(&plate, hole);
        (plate, t, ring)
    };
    let ink = t - cut.grow(0.8);
    Ok(Build::of(lettered(
        p,
        &(plate + add - cut),
        &ink,
        p.n("thickness"),
        1.0,
        "main",
    )))
}

pub fn cake_topper(p: &P) -> Said<Build> {
    let stake = p.n("stake");
    let t = p.text(p.s("text"), 40.0, ANY, ANY)?.fit(p.n("width") - 8.0);
    let mut ink = t.clone();
    if !p.s("number").is_empty() {
        let n = p.text_in("chunky", p.s("number"), t.size().0 * 0.42, ANY, ANY)?;
        ink = ink + n.at(0.0, t.bounds()[1] - n.size().1 / 2.0 - 3.0);
    }
    let mut plate = backing(&ink, 3.0);
    let [x0, y0, x1, _] = plate.bounds();
    for s in [-1.0, 1.0] {
        let x = (x0 + x1) / 2.0 + s * (x1 - x0) * 0.22;
        let column = plate.clone() ^ rect(4.0, 999.0, 0.0).at(x, 0.0);
        let top = if column.is_empty() { y0 } else { column.bounds()[1] } + 4.0;
        let tip = y0 - stake;
        plate = plate
            + poly(&[
                (x - 2.0, top),
                (x + 2.0, top),
                (x + 2.0, tip + 8.0),
                (x, tip),
                (x - 2.0, tip + 8.0),
            ]);
    }
    Ok(
        Build::of(lettered(p, &plate, &ink, p.n("thickness"), 1.0, "main")).note(
            true,
            "Wrap the stakes in food film, or push them into food-safe straws, before they touch the cake.",
        ),
    )
}

pub fn letter_beads(p: &P) -> Said<Build> {
    let (size, hole) = (p.n("size"), p.n("hole"));
    if hole > size * 0.5 {
        return Err("the cord hole is too big for that bead".into());
    }
    let flat = if p.s("shape") == "cube" {
        rect(size, size, size * 0.18)
    } else {
        circle(size)
    };
    let bead = soft(&flat, size * 0.8, size * 0.1, true) - bore(hole, size * 2.0).turn(0.0, 0.0, 90.0).up(size * 0.36);
    let mut parts = vec![];
    for (i, c) in letters(p.s("text")) {
        let ink = p
            .text(&c.to_string(), size * 0.58, size * 0.68, ANY)?
            .ext_at(1.0, size * 0.8 - 0.5);
        let piece = format!("{i} {c}");
        parts.push(Part::new(
            format!("bead {c}"),
            bead.clone() - ink.clone(),
            p.s("base_color"),
            &piece,
        ));
        parts.push(Part::new(format!("letter {c}"), ink, p.s("ink_color"), &piece));
    }
    Ok(Build::of(parts))
}

pub fn balloon_letters(p: &P) -> Said<Build> {
    let (tall, puff, color) = (p.n("height"), p.n("puff"), p.s("base_color"));
    let puffed = |c: &C| soft_in(&c.grow(tall * 0.03), puff, puff * 0.92, false, 0.3);
    if p.on("joined") {
        let t = p.text(p.s("text"), tall, ANY, ANY)?;
        let all = puffed(&t) + backing(&t, 1.5).ext(2.0);
        return Ok(Build::of(vec![Part::new("letters", all, color, "main")]));
    }
    let mut parts = vec![];
    for (i, c) in letters(p.s("text")) {
        let c = c.to_string();
        parts.push(Part::new(
            &c,
            puffed(&p.text(&c, tall, ANY, ANY)?),
            color,
            format!("{i} {c}"),
        ));
    }
    Ok(Build::of(parts).note(
        true,
        "For a rounder balloon, print two of each with the second one mirrored, and glue them back to back.",
    ))
}

pub fn name_cuff(p: &P) -> Said<Build> {
    let (wide, thick) = (p.n("width"), p.n("thickness"));
    let ratio = 0.78; // an oval sits flatter on a wrist than a circle
    let turns = steps(0.0, TAU, 1441);
    let oval = |a: f64| [a.sin(), -ratio * a.cos()];
    let mut arc = vec![0.0];
    for t in turns.windows(2) {
        let (a, b) = (oval(t[0]), oval(t[1]));
        arc.push(arc[arc.len() - 1] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt());
    }
    let round = arc[arc.len() - 1];
    let k = (p.n("wrist") + 8.0) / round;
    let long = round * k - 28.0;
    let bend = |s: M| {
        s.warp(1.2, |x, y, z| {
            let a = between((x / k).rem_euclid(round), &arc, &turns);
            let (nx, ny) = (a.sin() * ratio, -a.cos());
            let n = (nx * nx + ny * ny).sqrt();
            let on = oval(a);
            [on[0] * k + nx / n * z, on[1] * k + ny / n * z, y]
        })
    };
    let band = rect(long, wide, wide * 0.45).ext(thick);
    let ink = p
        .text(p.s("text"), wide * 0.62, long * 0.55, wide * 0.8)?
        .ext_at(1.0, thick - 0.05);
    Ok(Build::of(vec![
        Part::new("band", bend(band), p.s("base_color"), "main"),
        Part::new("lettering", bend(ink), p.s("ink_color"), "main"),
    ])
    .note(
        true,
        "It prints standing on its edge. PETG bends better than PLA for this.",
    ))
}

/// The code, `side` wide, and how wide each of its squares is.
fn qr_code(data: &str, side: f64) -> Said<(C, f64)> {
    let code = QrCode::encode_text(data, QrCodeEcc::Medium)
        .map_err(|_| "that is too much text for one code; use a shorter link")?;
    let n = code.size();
    let q = side / f64::from(n);
    let mut cells = vec![];
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let end = (x..n).find(|e| !code.get_module(*e, y)).unwrap_or(n);
            if end > x {
                let middle = f64::from(x + end) / 2.0 - f64::from(n) / 2.0;
                let bar = rect(f64::from(end - x) * q + 0.02, q + 0.02, 0.0);
                cells.push(bar.at(middle * q, (f64::from(n) / 2.0 - f64::from(y) - 0.5) * q));
            }
            x = end + 1;
        }
    }
    Ok((join_flat(cells), q))
}

/// A foot with a leaning slot for a flat panel. The bottom 7 mm of the panel goes in.
pub fn slotted_stand(w: f64, thick: f64) -> M {
    let cut = bx(w + 20.0, thick + 0.35, 40.0, 0.0)
        .turn(-12.0, 0.0, 0.0)
        .at(0.0, -2.0, 5.0);
    soft(&rect(w, 34.0, 5.0), 13.0, 2.0, false) - cut
}

/// How bright a color looks, up to 255.
fn light(color: &str) -> f64 {
    let part = |i: usize| {
        color
            .get(i..i + 2)
            .and_then(|s| u8::from_str_radix(s, 16).ok())
            .map_or(0.0, f64::from)
    };
    part(1) * 0.3 + part(3) * 0.59 + part(5) * 0.11
}

pub fn qr_sign(p: &P) -> Said<Build> {
    let (size, thick, mount, secret) = (p.n("size"), p.n("thickness"), p.s("mount"), p.s("wifi_password"));
    let safe = |s: &str| {
        s.chars()
            .flat_map(|c| r#"\;,:""#.contains(c).then_some('\\').into_iter().chain([c]))
            .collect::<String>()
    };
    let data = if secret.is_empty() {
        p.s("link").to_owned()
    } else {
        format!("WIFI:T:WPA;S:{};P:{};;", safe(p.s("link")), safe(secret))
    };
    let (code, q) = qr_code(&data, size)?;
    let edge = q * 4.0;
    let mut ink = code;
    let (w, top, mut low) = (size + 2.0 * edge, size / 2.0 + edge, -size / 2.0 - edge);
    if !p.s("caption").is_empty() {
        let t = p.text_in("bold", p.s("caption"), size * 0.11, size, ANY)?;
        let h = t.size().1;
        ink = ink + t.at(0.0, low - h / 2.0 + edge * 0.3);
        low -= h + 1.0;
    }
    let stands = mount == "stand";
    if stands {
        low -= 8.0;
    }
    let mut plate = rect(w, top - low, 3.0).at(0.0, (top + low) / 2.0);
    if mount == "keychain" {
        let (add, cut) = top_loop(&plate, 5.0);
        plate = plate + add - cut;
    }
    if mount == "wall" {
        let c = plate.bounds();
        let y = (c[1] + c[3]) / 2.0;
        plate = plate + rect(w + 22.0, 16.0, 4.0).at(0.0, y);
        for s in [-1.0, 1.0] {
            plate = plate - circle(4.4).at(s * (w / 2.0 + 5.5), y);
        }
    }
    let mut parts = lettered(p, &plate, &ink, thick, 0.8, "main");
    if stands {
        parts.push(Part::new(
            "stand",
            slotted_stand(w * 0.8, thick),
            p.s("ink_color"),
            "stand",
        ));
    }
    let least = (0.8 / q * size).ceil();
    Ok(Build::of(parts)
        .note(true, "Test the code with your phone before you print it.")
        .note(true, "It needs two colors so that phones can read it.")
        .warn(
            light(p.s("base_color")) - light(p.s("ink_color")) < 90.0,
            "Phones may not read this. Use a dark code on a light background.",
        )
        .warn(
            q < 0.8,
            format!("Each square is only {q:.1} mm. Make the code at least {least} mm for a 0.4 mm nozzle."),
        ))
}

pub fn hidden_tag(p: &P) -> Said<Build> {
    let (pocket, deep, magnet) = (p.n("pocket"), p.n("pocket_depth"), p.s("inside") == "magnet");
    let plate = shape(p.s("shape"), p.n("size"), None, None)?;
    if (circle(pocket + 2.4) - plate.clone()).area() > 0.5 {
        return Err(format!(
            "the {pocket} mm pocket does not fit in that shape; make the tag bigger or pick a rounder shape"
        ));
    }
    let under = 0.6;
    let thick = under + deep + 1.0;
    let mut body = plate.clone();
    if p.on("loop") {
        let (add, cut) = top_loop(&plate, 5.0);
        body = body + add - cut;
    }
    let base = body.ext(thick) - circle(pocket).ext_at(deep, under);
    let mut parts = vec![Part::new("base", base, p.s("base_color"), "main")];
    if !p.s("text").trim().is_empty() {
        let (w, h, at) = plate_room(&plate, 2.5, 2.0);
        let ink = p.text(p.s("text"), 60.0, w, h)?.at(at.0, at.1).ext_at(0.8, thick);
        parts.push(Part::new("lettering", ink, p.s("ink_color"), "main"));
    }
    let z = under + deep;
    let layer = (z / 0.2).round_ties_even();
    let thing = if magnet { "magnet" } else { "sticker" };
    Ok(Build::of(parts)
        .note(true, format!("Pause the print at {z:.1} mm (layer {layer} with 0.2 mm layers), drop the {thing} in, then resume. In Bambu Studio, right-click the layer slider and add a pause."))
        .warn(magnet, "Use a magnet that is no thicker than the pocket. A loose magnet can jump to the nozzle, so glue it in."))
}

pub fn jar_label(p: &P) -> Said<Build> {
    let (w, h, rim, reach, t) = (p.n("width"), p.n("height"), p.n("rim"), p.n("reach"), 1.8);
    // seen from the side, printed upside down so nothing hangs in the air
    let hook = [
        (rim + t / 2.0, 0.0),
        (rim + 1.5 * t, 0.0),
        (rim + 1.5 * t - 0.35, reach),
        (rim + t / 2.0 - 0.35, reach),
    ];
    let side = join_flat([
        rect(t, h, 0.0).at(0.0, h / 2.0),
        rect(rim + 2.0 * t, t, 0.0).at(rim / 2.0 + t / 2.0, t / 2.0),
        poly(&hook),
    ]);
    let ink = p
        .text(p.s("text"), h * 0.6, w - 5.0, h - 5.0)?
        .turn(180.0)
        .ext(0.8)
        .stand();
    Ok(Build::of(vec![
        Part::new(
            "clip",
            side.ext(w).along_x().at(-w / 2.0, 0.0, 0.0),
            p.s("base_color"),
            "main",
        ),
        Part::new(
            "lettering",
            ink.at(0.0, -t / 2.0 + 0.01, h / 2.0 + t / 2.0),
            p.s("ink_color"),
            "main",
        ),
    ])
    .note(true, "It prints upside down. That is the right way up for the printer."))
}

pub fn phone_grip_top(p: &P) -> Said<Build> {
    let thick = p.n("thickness");
    let plate = shape(p.s("shape"), p.n("size"), None, None)?;
    let (w, h, at) = plate_room(&plate, 3.2, 2.0);
    let ink = p
        .text(p.s("text"), 40.0, w, h)?
        .at(at.0, at.1)
        .ext_at(0.8 + 0.1, thick - 0.1);
    Ok(Build::of(vec![
        Part::new("top", soft(&plate, thick, 0.8, false), p.s("base_color"), "main"),
        Part::new("lettering", ink, p.s("ink_color"), "main"),
    ])
    .note(true, "Fix it to the grip with thin double-sided tape."))
}

pub fn spirit_bell(p: &P) -> Said<Build> {
    let h = p.n("height");
    let (w0, d0, w1, d1, t) = (h * 0.62, h * 0.42, h * 0.95, h * 0.66, 2.4);
    let tub = |g: f64, z: f64| {
        let low = rect(w0 - 2.0 * g, d0 - 2.0 * g, 6.0).ext_at(0.01, z);
        M::hull(&[low, rect(w1 - 2.0 * g, d1 - 2.0 * g, 9.0).ext_at(0.01, h - 0.01)])
    };
    let mut bell = tub(0.0, 0.0) - tub(t, 3.0);
    let pegs = [-w0 * 0.3, w0 * 0.3];
    for x in pegs {
        bell = bell - cyl(5.2, 10.0).at(x, 0.0, -1.0);
    }
    bell = bell - (cyl(2.5, 10.0).at(-3.5, 0.0, -1.0) + cyl(2.5, 10.0).at(3.5, 0.0, -1.0));
    let lean = ((d1 - d0) / 2.0).atan2(h).to_degrees();
    let words = lines(&[p.s("text"), p.s("number")]);
    let ink = p
        .text(
            if words.is_empty() { "GO" } else { &words },
            h * 0.26,
            w0 * 0.92,
            h * 0.62,
        )?
        .turn(180.0)
        .ext(1.6);
    let ink = ink
        .stand()
        .turn(lean, 0.0, 0.0)
        .at(0.0, -(d0 + d1) / 4.0 + 0.6, h * 0.5)
        - tub(t * 0.5, 1.0);
    let grip = rect(w0 * 0.6 + 14.0, 34.0, 12.0) - rect(w0 * 0.6 - 4.0, 18.0, 8.0).at(0.0, -1.0);
    let grip = join(
        [soft(&grip, 9.0, 2.0, true)]
            .into_iter()
            .chain(pegs.map(|x| bx(4.9, 7.0, 5.0, 0.0).at(x, -17.0 - 3.4, 2.0))),
    );
    let clapper = (ball(h * 0.2, 64).up(h * 0.09) ^ bx(99.0, 99.0, 99.0, 0.0)) + cyl(6.0, h * 0.2 + 4.0);
    let clapper = clapper - bore(2.5, 30.0).turn(0.0, 0.0, 90.0).up(h * 0.2 + 1.0);
    let (base, second) = (p.s("base_color"), p.s("ink_color"));
    Ok(Build::of(vec![
        Part::new("bell", bell - ink.clone(), base, "bell"),
        Part::new("lettering", ink, second, "bell"),
        Part::new("handle", grip, second, "handle"),
        Part::new("clapper", clapper, second, "clapper"),
    ])
    .note(true, "Glue the handle's two pegs into the top of the bell.")
    .note(true, "Tie the clapper through the two small holes with strong cord.")
    .note(true, "The bell prints with its mouth facing up."))
}

fn link(long: f64, wide: f64, bar: f64) -> M {
    let path = C::hull(&[-1.0, 1.0].map(|s| circle_of(wide, 48).at(s * (long - wide) / 2.0, 0.0)));
    soft(&(path.clone() - path.grow(-bar)), bar, bar * 0.28, true).up(-bar / 2.0)
}

pub fn chain(p: &P) -> Said<Build> {
    let (long, bar, base) = (p.n("link_length"), p.n("bar"), p.s("base_color"));
    if long < bar * 4.6 {
        return Err(format!(
            "those links are too short to move; use a link length of at least {:.0} mm",
            bar * 4.6
        ));
    }
    let (wide, pitch) = ((long * 0.66).max(bar * 3.4), long - 2.0 * bar - bar * 0.25);
    let n = (2.0 * (p.n("around") / pitch / 2.0).round_ties_even()).max(6.0);
    let r = pitch / 2.0 / (PI / n).sin();
    let one = link(long, wide, bar);
    let place = |i: usize| {
        let tilt = if i % 2 == 1 { 45.0 } else { -45.0 };
        one.turn(tilt, 0.0, 0.0)
            .at(0.0, -r, 0.0)
            .turn(0.0, 0.0, 360.0 * i as f64 / n)
    };
    let links: Vec<M> = (0..n as usize).map(place).collect();
    // a small flat, so each link grips the plate
    let floor = links[0].bottom().min(links[1].bottom()) + bar * 0.22;
    let links: Vec<M> = links.iter().map(|q| q.above(floor)).collect();
    let meet = |a: usize, b: usize| !(links[a].clone() ^ links[b].clone()).is_empty();
    if meet(0, 1) || meet(1, 2) {
        return Err("those links would fuse together; use longer or thinner links".into());
    }
    let mut parts = vec![Part::new("chain", join(links), base, "chain")];
    let pendant = !p.s("text").trim().is_empty();
    if pendant {
        let t = p.text(p.s("text"), 18.0, 110.0, ANY)?;
        let plate = backing(&t, 4.0);
        let (add, cut) = loop_at(&plate, 7.0, false, 3.0);
        parts.extend(lettered(p, &(plate + add - cut), &t, 3.5, 1.2, "pendant"));
        let clip = one.clone() - bx(bar * 0.55, wide, bar * 2.0, 0.0).at(0.0, wide / 2.0, -bar);
        parts.push(Part::new("clip link", clip, base, "clip link"));
    }
    Ok(Build::of(parts)
        .note(
            true,
            "Print it as it lies, without supports, then flex each link gently to free it.",
        )
        .note(pendant, "The clip link has a slit. Twist it open to hang the pendant.")
        .note(
            true,
            "This is a costume piece. Keep it away from small children, because a closed chain does not break open.",
        ))
}

pub fn ornament(p: &P) -> Said<Build> {
    let s = p.n("size");
    let words = p.s("text");
    let wants = !words.trim().is_empty();
    let (plate, ink) = if p.s("shape") == "wreath" {
        let leaf = shape("leaf", s, Some(s * 0.26), None)?;
        let leaves = (0..18).flat_map(|i| {
            let i = f64::from(i);
            [
                leaf.turn(35.0).at(0.0, s * 0.38).turn(i * 20.0),
                leaf.turn(-35.0).at(0.0, s * 0.34).turn(i * 20.0 + 10.0),
            ]
        });
        let mut plate = join_flat([circle(s * 0.84) - circle(s * 0.60)].into_iter().chain(leaves));
        let heart = shape("heart", s * 0.2, None, None)?;
        let bow = [
            heart.turn(90.0).at(-s * 0.1, 0.0),
            heart.turn(-90.0).at(s * 0.1, 0.0),
            circle(s * 0.07),
        ];
        let mut ink = join_flat(bow).at(0.0, -s * 0.36);
        if wants {
            let t = p.text(words, s * 0.16, s * 0.72, s * 0.42)?;
            plate = plate + (backing(&t, 2.4) + rect(s * 0.72, 5.0, 1.0));
            ink = ink + t;
        }
        (plate, ink)
    } else {
        let plate = shape(p.s("shape"), s, None, None)?;
        let (w, h, at) = plate_room(&plate, 2.5, 1.3);
        let mut ink = if wants {
            p.text(words, s * 0.3, w, h)?.at(at.0, at.1)
        } else {
            C::none()
        };
        let rim = plate.clone() - plate.grow(-1.4);
        let [x0, y0, x1, y1] = plate.bounds();
        let marks: Vec<C> = match p.s("pattern") {
            "stripes" => along(y0 + 5.0, y1, s * 0.09)
                .map(|y| rect(x1 - x0, 1.4, 0.0).at((x0 + x1) / 2.0, y))
                .collect(),
            "zigzag" => along(y0 + 6.0, y1, s * 0.12)
                .map(|y| {
                    let top: Vec<(f64, f64)> = along(x0 - 4.0, x1 + 4.0, 4.0)
                        .enumerate()
                        .map(|(i, x)| (x, y + 1.6 * (i % 2) as f64))
                        .collect();
                    let back = top.iter().rev().map(|(x, y)| (*x, y - 1.3));
                    poly(&top.iter().copied().chain(back).collect::<Vec<_>>())
                })
                .collect(),
            "dots" => along(y0 + 4.0, y1, s * 0.1)
                .enumerate()
                .flat_map(|(j, y)| {
                    along(x0, x1, s * 0.12).map(move |x| circle_of(s * 0.035, 24).at(x + (j % 2) as f64 * s * 0.06, y))
                })
                .collect(),
            _ => vec![],
        };
        if !marks.is_empty() {
            let mut marks = join_flat(marks) ^ plate.grow(-2.4);
            if wants {
                marks = marks - ink.grow(2.0).fill().grow(1.0);
            }
            ink = join_flat([ink, marks]);
        }
        (plate, join_flat([ink, rim]))
    };
    let (add, cut) = top_loop(&plate, (s * 0.045).max(3.5));
    let ink = ink - cut.grow(0.6);
    Ok(Build::of(lettered(
        p,
        &(plate + add - cut),
        &ink,
        p.n("thickness"),
        0.8,
        "main",
    )))
}

pub fn bauble(p: &P) -> Said<Build> {
    let (r, h, ribs, depth) = (
        p.n("size") / 2.0,
        p.n("size") * p.n("stretch"),
        p.n("ribs"),
        p.n("depth"),
    );
    let zs = steps(0.0, h, 110);
    let (lo, hi) = (0.16, 0.93);
    let saw = |v: f64| (v.rem_euclid(1.0) * 2.0 - 1.0).abs();
    let pattern = |a: f64, u: f64| match p.s("style") {
        "twist" => (ribs / 2.0 * (a + 2.2 * u)).sin().abs(),
        "ribs" => (ribs / 2.0 * a).sin().abs(),
        "wave" => 0.5 + 0.5 * (ribs * a).sin() * (u * 9.0 * PI).sin(),
        _ => 1.0 - 0.5 * (saw(ribs * a / TAU + 5.0 * u) + saw(ribs * a / TAU - 5.0 * u)),
    };
    let base = |u: f64| (PI * (lo + (hi - lo) * u)).sin().powf(0.8) * r;
    let row = |z: &f64| {
        let u = z / h;
        let swell = (PI * u).sin().max(0.0).sqrt();
        let at = |i: i32| base(u) - depth * swell * (1.0 - pattern(f64::from(i) * 2.0 * PI / 240.0, u)) * 0.999;
        (0..240).map(at).collect()
    };
    let body = turned(&zs.iter().map(row).collect::<Vec<_>>(), &zs)?;
    let eye = ring(12.0, 7.0, 3.0).stand().at(0.0, 1.5, h + 8.0) ^ bx(20.0, 20.0, 40.0, 0.0).up(h);
    let all = body + (cyl(base(1.0) * 2.0 + 2.0, 5.0).up(h - 1.0) + eye);
    Ok(
        Build::of(vec![Part::new("bauble", all, p.s("base_color"), "main")]).note(
            true,
            "Print it with 0% infill and 2 walls for a light ornament, or use a brim if it wobbles.",
        ),
    )
}

pub fn snowflake(p: &P) -> Said<Build> {
    let mut dice = Dice::new(p.whole("seed") as u32);
    let (size, line) = (p.n("size"), p.n("line"));
    let r = size / 2.0 - line / 2.0;
    let bar =
        |a: (f64, f64), b: (f64, f64), w: f64| C::hull(&[circle_of(w, 16).at(a.0, a.1), circle_of(w, 16).at(b.0, b.1)]);
    let mut arm = vec![bar((0.0, 0.0), (0.0, r), line)];
    let angle = f64::to_radians([45.0, 60.0, 60.0, 75.0][dice.below(4) as usize]);
    let mut places: Vec<f64> = (0..p.whole("branches")).map(|_| dice.between(0.22, 0.9)).collect();
    places.sort_by(f64::total_cmp);
    for d in places {
        let n = r * (dice.between(0.18, 0.5) * (1.15 - d));
        let (dx, dy, y) = (n * angle.sin(), n * angle.cos(), d * r);
        for s in [-1.0, 1.0] {
            arm.push(bar((0.0, y), (s * dx, y + dy), line * 0.85));
            if dice.one() < 0.45 && n > line * 4.0 {
                let (x, y) = (s * dx * 0.55, y + dy * 0.55);
                arm.push(bar((x, y), (x, y + n * 0.4), line * 0.7));
            }
        }
    }
    if dice.one() < 0.6 {
        let sides = if dice.one() < 0.5 { 6 } else { 40 };
        arm.push(circle_of(line * 2.2, sides).at(0.0, r - line * 0.6));
    }
    let arm = join_flat(arm);
    let hexagon = |w: f64| shape("hexagon", w, None, None);
    let middle = hexagon(r * dice.between(0.15, 0.45))?;
    let mut flake = join_flat((0..6).map(|i| arm.turn(60.0 * f64::from(i))).chain([middle]));
    if dice.one() < 0.6 {
        let ring = hexagon(r * dice.between(0.3, 0.6) * 2.0)?;
        flake = flake + (ring.clone() - ring.grow(-line * 0.8));
    }
    flake = flake ^ circle(size);
    if p.on("loop") {
        let (add, cut) = top_loop(&flake, 4.0);
        flake = flake + add - cut;
    }
    Ok(Build::of(vec![Part::new(
        "snowflake",
        flake.ext(p.n("thickness")),
        p.s("base_color"),
        "main",
    )]))
}

pub fn sound_wave(p: &P) -> Said<Build> {
    let (w, bars, keychain) = (p.n("width"), p.whole("bars"), p.s("style") == "keychain");
    let loud = sound::loudness(p.s("sound"), bars)?;
    let step = (w - 12.0) / bars as f64;
    if step < 1.2 {
        return Err(format!(
            "those bars are too thin to print; use at most {} bars",
            ((w - 12.0) / 1.2) as usize
        ));
    }
    let high = w * if keychain { 0.26 } else { 0.3 };
    let mut ink = join_flat(loud.iter().enumerate().map(|(i, q)| {
        let x = -w / 2.0 + 6.0 + step * (i as f64 + 0.5);
        rect(step * 0.6, (high * q).max(step * 0.6), step * 0.28).at(x, 0.0)
    }));
    let mut low = -high / 2.0 - 5.0;
    if !p.s("caption").trim().is_empty() {
        let t = p.text_in("script", p.s("caption"), w * 0.05, w - 14.0, ANY)?;
        let h = t.size().1;
        ink = ink + t.at(0.0, low - h / 2.0);
        low -= h + 4.0;
    }
    if !keychain {
        low -= 7.0;
    }
    let top = high / 2.0 + 6.0;
    let mut plate = rect(w, top - low, 4.0).at(0.0, (top + low) / 2.0);
    if keychain {
        let (add, cut) = loop_at(&plate, 5.0, true, 2.4);
        plate = plate + add - cut;
    }
    let mut parts = lettered(p, &plate, &ink, 3.0, 1.0, "main");
    if !keychain {
        parts.push(Part::new(
            "stand",
            slotted_stand(w * 0.6, 3.0),
            p.s("base_color"),
            "stand",
        ));
    }
    Ok(Build::of(parts))
}

pub fn star_map(p: &P) -> Said<Build> {
    let size = p.n("size");
    let days = sky::days(p.s("date"), p.s("time"), p.n("utc_offset"))
        .ok_or("write the date like 2026-06-21 and the time like 22:00")?;
    let sky = sky::Sky::read(p.data)?;
    let look = sky::View::new(days, p.n("latitude"), p.n("longitude"), size / 2.0 - 3.0);
    let dimmest = if size > 100.0 { 4.6 } else { 3.9 };
    let k = size / 120.0;
    let mut ink = vec![];
    for [ra, dec, m] in &sky.stars {
        let (x, y, high) = look.at(*ra, *dec);
        if high > 0.02 && *m <= dimmest {
            ink.push(circle_of(((3.4 - 0.55 * m) * k).max(0.8), 12).at(x, y));
        }
    }
    if p.on("lines") {
        let dot = circle_of(0.6, 8);
        for line in &sky.lines {
            let on: Vec<_> = line.iter().map(|[ra, dec]| look.at(*ra, *dec)).collect();
            for (a, b) in on.iter().zip(on.iter().skip(1)).filter(|(a, b)| a.2 > 0.0 && b.2 > 0.0) {
                ink.push(C::hull(&[dot.at(a.0, a.1), dot.at(b.0, b.1)]));
            }
        }
    }
    let r = size / 2.0 - 3.0;
    let mut ink = (join_flat(ink) ^ circle(2.0 * r)) + (circle(size - 2.0) - circle(size - 4.4));
    let mut low = -size / 2.0 - 2.0;
    let t = p.text_in(
        "script",
        &lines(&[p.s("caption"), p.s("date")]),
        size * 0.06,
        size * 0.9,
        ANY,
    )?;
    let h = t.size().1;
    ink = ink + t.at(0.0, low - h / 2.0);
    low -= h + 11.0;
    let top = size / 2.0 + 4.0;
    let plate = rect(size + 8.0, top - low, 5.0).at(0.0, (top + low) / 2.0);
    let mut parts = lettered(p, &plate, &ink, 3.0, 0.8, "main");
    parts.push(Part::new(
        "stand",
        slotted_stand(size * 0.7, 3.0),
        p.s("base_color"),
        "stand",
    ));
    Ok(Build::of(parts)
        .note(
            true,
            "North is at the top and east is on the left, as if you were looking up.",
        )
        .note(true, "Planets and the Moon are not shown."))
}

pub fn song_plaque(p: &P) -> Said<Build> {
    let w = p.n("width");
    let m = w * 0.08;
    let inner = w - 2.0 * m;
    let (mut ink, mut y) = (vec![], 0.0);
    if !p.s("photo").is_empty() {
        let (z, asp) = gray(p.s("photo"), 180)?;
        let high = (inner * asp).min(inner * 1.2);
        let z = z.crop(high / inner);
        let least = split_at(&z.v);
        let spot = trace_as(&z.map(|v| v > least), inner / z.wide as f64, 0.8, 0.08);
        let spot = drop_specks(&spot, 0.8) ^ rect(inner, high, 0.0);
        let at = y - m - high / 2.0;
        let frame = rect(inner + 2.0, high + 2.0, 1.0) - rect(inner, high, 0.0);
        ink.extend([spot.at(0.0, at), frame.at(0.0, at)]);
        y -= m + high;
    }
    let t = p.text_in("bold", p.s("title"), w * 0.07, inner, ANY)?;
    let high = t.size().1;
    y -= m * 0.8 + high / 2.0;
    ink.push(t.at(0.0, y));
    y -= high / 2.0;
    if !p.s("artist").trim().is_empty() {
        let a = p.text_in("plain", p.s("artist"), w * 0.042, inner, ANY)?;
        let high = a.size().1;
        y -= m * 0.5 + high / 2.0;
        ink.push(a.at(0.0, y));
        y -= high / 2.0;
    }
    y -= m * 0.9;
    ink.push(rect(inner, 1.2, 0.5).at(0.0, y));
    ink.push(circle(w * 0.035).at(-inner / 2.0 + inner * p.n("progress") / 100.0, y));
    y -= m * 1.3;
    let k = w * 0.05;
    for s in [-1.0, 1.0] {
        let skip = poly(&[(-0.5, -0.6), (0.6, 0.0), (-0.5, 0.6)]).scale(s * k, k);
        ink.push(skip.at(s * w * 0.2, y));
        ink.push(skip.at(s * (w * 0.2 + k * 0.8), y));
        ink.push(rect(1.2, k * 1.2, 0.0).at(s * (w * 0.2 + k * 1.6), y));
        ink.push(rect(k * 0.4, k * 1.5, 0.0).at(s * k * 0.45, y));
    }
    y -= m;
    let mut code = vec![];
    let mut fine = false;
    if !p.s("link").is_empty() {
        let side = (inner * 0.55).min(60.0);
        let (squares, q) = qr_code(p.s("link"), side)?;
        y -= side / 2.0 + m * 0.4;
        let patch = rect(side + 8.0 * q, side + 8.0 * q, 1.0).at(0.0, y);
        code.push(Part::new("code patch", patch.ext_at(0.4, 3.0), "#ffffff", "main"));
        code.push(Part::new(
            "code",
            squares.at(0.0, y).ext_at(0.8, 3.4),
            "#111111",
            "main",
        ));
        y -= side / 2.0 + m;
        fine = q < 0.8;
    }
    let linked = !code.is_empty();
    y -= m * 0.4 + 7.0;
    let base = rect(w, -y, 5.0).at(0.0, y / 2.0).ext(3.0);
    let mut parts = vec![
        Part::new("base", base, p.s("base_color"), "main"),
        Part::new("player", join_flat(ink).ext_at(1.0, 3.0), p.s("ink_color"), "main"),
    ];
    parts.extend(code);
    parts.push(Part::new(
        "stand",
        slotted_stand(w * 0.7, 3.0),
        p.s("base_color"),
        "stand",
    ));
    Ok(Build::of(parts)
        .note(linked, "Test the code with your phone before you print.")
        .warn(
            fine,
            "The code's squares are very small. Use a shorter link or a wider plaque.",
        ))
}
