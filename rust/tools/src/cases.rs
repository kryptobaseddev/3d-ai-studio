//! Cases with a lid, a catch and a lift-out tray.

use crate::{
    Build, P, Part, Said,
    areas::{drop_specks, gray, subject, trace},
    kit::*,
    photo::Photo,
    short, svg,
};

// Walls are 4 or 2 lines thick, and floors a whole number of 0.24 mm layers on a 0.2 mm first one: nothing to fill, so quick to print.
const WALL: f64 = 1.7;
const THIN: f64 = 0.88;
/// under the case, then the lid, then the tray
const FLOOR: f64 = 1.4;
const TOP: f64 = 1.64;
const TRAY: f64 = 0.92;
/// lettering goes 3 layers into the lid
const INK: f64 = 0.68;
/// hinge barrel, and how far its middle stands off the wall
const R: f64 = 6.0;
const OFF: f64 = 6.5;
/// an M5 screw or a printed pin, and the hole for it
const PIN: f64 = 5.0;
const HOLE: f64 = 5.5;
/// deep enough for an M5 x 40 socket head screw and its lock nut
const HEAD: f64 = 5.2;
const NUT: f64 = 5.0;
const SPAN: f64 = 45.5;
/// between knuckles
const GAP: f64 = 0.35;
/// width of the latch
const LATCH: f64 = 25.1;
/// how deep a foot sits in the bottom, and what is left over it and over its dimple
const SEAT: f64 = 1.4;
const LIP: f64 = 0.96;
/// from the rim down to the bar that the latch grabs
const DROP: f64 = 12.0;

/// A box that starts at `z`.
fn bz(w: f64, d: f64, h: f64, r: f64, z: f64) -> M {
    bx(w, d, h, r).up(z)
}

/// A drawing with (distance from the wall, height) as its x and y, pulled out from x0 to x1.
fn along(c: &C, x0: f64, x1: f64) -> M {
    let turn = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [x0, 0.0, 0.0]];
    c.ext(x1 - x0).moved(&turn)
}

fn upside(m: &M) -> M {
    m.flip([0.0, 0.0, 1.0])
}

/// Sideways, with a pointed roof. `flip` for parts that print upside down.
fn hole(d: f64, x0: f64, x1: f64, z: f64, flip: bool) -> M {
    let s = bore(d, x1 - x0).turn(0.0, 0.0, 90.0).at((x0 + x1) / 2.0, 0.0, 0.0);
    if flip { upside(&s) } else { s }.at(0.0, OFF, z)
}

/// A barrel at height z, grown out of the wall from `foot` to `rim`, no steeper than 45 degrees.
fn knuckle(x0: f64, x1: f64, z: f64, foot: f64, rim: f64) -> M {
    let out = (OFF + R * 1.5 - (z - foot).abs()).max(0.0);
    let grown = poly(&[(-0.6, foot), (out, foot), (0.0, rim), (-0.6, rim)]);
    along(&C::hull(&[circle(2.0 * R).at(OFF, z), grown]), x0, x1)
}

/// What the two outer knuckles lose: the hole, the seat for the head and the pocket for the nut.
fn ends(z: f64, flip: bool) -> M {
    let h = SPAN / 2.0;
    let corner = |i: i32| {
        let (s, c) = f64::from(60 * i).to_radians().sin_cos();
        (8.2 / 3.0_f64.sqrt() * s, 8.2 / 3.0_f64.sqrt() * c)
    };
    let nut = poly(&(0..6).map(corner).collect::<Vec<_>>()).ext(NUT + 1.0);
    let turn = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [h - NUT, OFF, z]];
    join([
        hole(HOLE, -h - 1.0, h + 1.0, z, flip),
        hole(9.0, -h - 1.0, -h + HEAD, z, flip),
        nut.moved(&turn),
    ])
}

fn pin() -> M {
    let (r, grip) = (PIN / 2.0 - 0.02, SPAN - HEAD - NUT);
    let wide = 2.0 * r + 1.1;
    let tip = cyl(wide, 1.4) + cone(wide, 2.6, 2.0 * r - 1.6).up(1.4);
    let s = join([
        cyl(8.4, 4.4),
        cyl(2.0 * r, grip + 4.6).up(4.3),
        tip.up(4.4 + grip + 0.35),
    ]) - bz(1.5, 20.0, 40.0, 0.0, 4.4 + grip - 13.0);
    let s = s.turn(0.0, 0.0, 90.0).turn(0.0, 90.0, 0.0);
    (s ^ bz(200.0, 20.0, 3.6, 0.0, -1.8)).up(1.8)
}

/// From the side: an eye for the pin, a springy strip, and a hook that clicks under the bar. The eye's middle is 0, 0.
fn latch(apart: f64) -> M {
    let (t, inner) = (2.0, PIN / 2.0 + 0.25);
    let floor = -(apart + PIN / 2.0 - 0.6);
    let (top, out, low) = (floor + 0.35, inner + t, floor - 2.4);
    let blade = join_flat([
        circle(11.0),
        poly(&[(inner, 0.0), (out, 0.0), (out, low), (inner, low)]),
        poly(&[
            (out, floor),
            (-1.3, floor),
            (-1.6, top),
            (-2.0, top),
            (-3.3, floor - 1.0),
            (-3.3, floor - 1.6),
            (-2.6, low),
            (out, low),
        ]),
        poly(&[(inner, floor), (inner, floor + 1.0), (inner - 1.0, floor)]),
        poly(&[
            (inner, low),
            (inner, floor - 0.6),
            (out, floor - 0.2),
            (out + 4.6, floor - 6.0),
            (out + 4.6, floor - 8.0),
            (out + 2.8, floor - 8.0),
            (inner + 0.5, floor - 4.6),
        ]),
    ]);
    (blade.grow(0.3).grow(-0.3) - circle(PIN + 0.4)).ext(LATCH)
}

/// Everything that follows from the size of a pen. Heights are of the closed case standing on the table.
struct Sizes {
    slot: f64,
    lin: f64,
    win: f64,
    /// the row for cartridges, needles and wipes
    strip: f64,
    long: f64,
    wide: f64,
    room: f64,
    tray: f64,
    rim: f64,
    top: f64,
    /// the latch's pin, and the bar it grabs
    catch: (f64, f64),
    hinge: f64,
    feet: Vec<(f64, f64)>,
    dimple: f64,
    boss: f64,
}

/// The middle of the tray, for a hand.
const BAY: f64 = 32.0;

impl Sizes {
    fn of(p: &P) -> Self {
        let pen = p.n("pen_width");
        let slot = pen + 1.0;
        let lin = p.n("pen_length") + 4.0 + 2.0 * WALL + 1.0;
        let win = (4.0 * slot + 6.0 * THIN + BAY + 1.0).max(3.0 * slot + 2.0 * THIN + WALL + 54.0);
        let (long, wide) = (lin + 2.0 * WALL, win + 2.0 * WALL);
        let room = pen.max(17.0) + 1.2;
        let tray = FLOOR + room;
        let rim = tray + room * 0.56;
        let rim = format!("{rim:.2}").parse().unwrap_or(rim);
        let mut feet = vec![];
        if p.s("feet") != "none" {
            for x in [-1.0, 1.0] {
                feet.extend([-1.0, 1.0].map(|y| (x * (long / 2.0 - 14.0), y * (wide / 2.0 - 14.0))));
            }
        }
        Self {
            slot,
            lin,
            win,
            strip: win - 3.0 * slot - 2.0 * THIN - WALL,
            long,
            wide,
            room,
            tray,
            rim,
            top: tray + TRAY + room + TOP,
            catch: (rim + OFF, rim - DROP),
            hinge: long / 2.0 - 36.0,
            feet,
            dimple: (p.n("foot_height") - SEAT - 0.4).min(1.64),
            boss: p.n("foot_width") + 8.2,
        }
    }

    fn each(&self, m: &M) -> M {
        join(self.feet.iter().map(|(x, y)| m.at(*x, *y, 0.0)))
    }

    /// The outside, with a slanted edge where it meets the plate.
    fn shell(&self, high: f64) -> M {
        let c = rect(self.long, self.wide, 8.0);
        c.ext_at(high - 1.2, 1.2) + M::hull(&[c.grow(-1.0).ext(0.01), c.ext_at(0.2, 1.0)])
    }

    /// Puts something made at the wall y = 0 on the back or the front of the case.
    fn outside(&self, x: f64, back: bool, part: &M) -> M {
        let part = part.at(x, self.wide / 2.0, 0.0);
        if back { part } else { part.flip([0.0, 1.0, 0.0]) }
    }

    fn under(&self) -> M {
        bz(400.0, 400.0, 200.0, 0.0, self.top - 200.0)
    }
}

/// A printed foot, the size of a bought bumper, with three thin ribs that hold it in the pocket.
fn foot(p: &P) -> M {
    let (d, h) = (p.n("foot_width"), p.n("foot_height"));
    let rib = bz(0.5, 0.8, SEAT - 0.3, 0.0, h - SEAT).at(d / 2.0 + 0.1, 0.0, 0.0);
    let body = [
        cone(d - 1.6, 0.8, d),
        cyl(d, h - 1.1).up(0.8),
        cone(d, 0.3, d - 0.6).up(h - 0.3),
    ];
    join(
        body.into_iter()
            .chain([0.0, 120.0, 240.0].map(|a| rib.turn(0.0, 0.0, a))),
    )
}

/// The walls between pens: half as high as a pen, lower in the middle for fingers, and as high as `posts` at the ends.
fn fences(lines: &[f64], long: f64, tall: f64, floor: f64, posts: f64) -> M {
    let end = long / 2.0 + 0.5;
    let side = poly(&[
        (-end, 0.0),
        (end, 0.0),
        (end, tall),
        (34.0, tall),
        (26.0, tall * 0.45),
        (-26.0, tall * 0.45),
        (-34.0, tall),
        (-end, tall),
    ])
    .ext(THIN)
    .stand();
    join(lines.iter().flat_map(|y| {
        let mut all = vec![side.at(0.0, y + THIN / 2.0, floor)];
        if posts > 0.0 {
            let post = bz(14.0, THIN, posts, 0.0, floor);
            all.extend([-1.0, 1.0].map(|k| post.at(k * (long / 2.0 - 6.5), *y, 0.0)));
        }
        all
    }))
}

fn base(s: &Sizes, p: &P) -> M {
    let deep = s.room - 0.1;
    let low = FLOOR - 0.01;
    let y0 = -s.win / 2.0;
    let lines = [0.0, 1.0].map(|k| y0 + (k + 1.0) * s.slot + (k + 0.5) * THIN);
    // the full wall behind the pens
    let y = y0 + 3.0 * s.slot + 2.0 * THIN + WALL / 2.0;
    let mut all = vec![
        s.shell(s.rim) - bz(s.lin, s.win, 200.0, 4.0, FLOOR),
        fences(&lines, s.lin, s.slot / 2.0, low, deep),
        bz(s.lin + 1.0, WALL, deep, 0.0, low).at(0.0, y, 0.0),
    ];
    let (mid, mut x) = (y + (WALL + s.strip) / 2.0, -s.lin / 2.0);
    for w in [76.0, (s.lin - 76.0 - 2.0 * THIN) * 0.42] {
        x += w + THIN;
        all.push(bz(THIN, s.strip + 1.0, deep, 0.0, low).at(x - THIN / 2.0, mid, 0.0));
    }
    // two combs hold the cartridges up near the top, with air under them for a finger
    let n = (s.strip / 13.4).floor();
    let round = |i: usize| circle(12.6).at((i as f64 - (n - 1.0) / 2.0) * s.strip / n, s.room - 7.4);
    let comb = rect(s.strip + 1.0, 14.0, 0.0).at(0.0, 7.0) - join_flat((0..n as usize).map(round));
    let comb = comb.ext(WALL).along_x();
    all.extend([17.0, 55.0].map(|at| comb.at(-s.lin / 2.0 + at, mid, low)));
    let mut b = join(all);
    if !s.feet.is_empty() {
        b = b + s.each(&cyl(s.boss, SEAT + LIP - 0.5).up(0.5))
            - s.each(&cyl(p.n("foot_width") + 0.5, SEAT + 0.01).up(-0.01));
    }
    let (h, inner, foot) = (SPAN / 2.0, 7.78, s.rim - 20.0);
    let one = join([
        knuckle(-h, -h + 10.38, s.rim, foot, s.rim),
        knuckle(-inner / 2.0, inner / 2.0, s.rim, foot, s.rim),
        knuckle(h - 10.38, h, s.rim, foot, s.rim),
    ]) - bz(200.0, 20.0, 20.0, 0.0, s.rim).at(0.0, -9.8, 0.0)
        - ends(s.rim, false);
    b = b + s.outside(-s.hinge, true, &one) + s.outside(s.hinge, true, &one);
    let z = s.catch.1;
    let ears = knuckle(-h, -h + 10.0, z, z - 16.0, z + 6.0) + knuckle(h - 10.0, h, z, z - 16.0, z + 6.0);
    b + s.outside(0.0, false, &(ears - ends(z, false)))
}

/// As it sits on the closed case. It prints the other way up.
fn lid(s: &Sizes, p: &P) -> M {
    let mut b = upside(&(s.shell(s.top - s.rim) - bz(s.lin, s.win, 200.0, 4.0, TOP))).up(s.top);
    if !s.feet.is_empty() {
        // wider at the mouth, so the next case finds its place
        let (deep, d) = (s.dimple, p.n("foot_width") + 1.2);
        b = b + s.each(&cyl(s.boss, deep + LIP - 0.5).up(s.top - deep - LIP));
        b = b - s.each(&(cyl(d, deep + 0.01).up(s.top - deep) + cone(d, 0.61, d + 1.22).up(s.top - 0.6)));
    }
    let (a, w) = (7.78 / 2.0 + GAP, 7.78);
    let k = knuckle(a, a + w, s.rim, s.top, s.rim) + knuckle(-a - w, -a, s.rim, s.top, s.rim);
    let k = (k ^ s.under())
        - bz(200.0, 20.0, 20.0, 0.0, s.rim - 20.0).at(0.0, -9.8, 0.0)
        - hole(HOLE, -30.0, 30.0, s.rim, true);
    b = b + s.outside(-s.hinge, true, &k) + s.outside(s.hinge, true, &k);
    let (z, h) = (s.catch.0, SPAN / 2.0);
    let ears = knuckle(-h, -h + 10.0, z, s.top, s.rim) + knuckle(h - 10.0, h, z, s.top, s.rim);
    b + s.outside(0.0, false, &((ears ^ s.under()) - ends(z, true)))
}

/// Standing on the table. The handle is a fin in the middle with room for fingers on both sides, just lower than the lid.
fn tray(s: &Sizes) -> M {
    let (long, wide, tall) = (s.lin - 1.0, s.win - 1.0, s.rim - s.tray + 2.6);
    let slot = (wide - BAY - 6.0 * THIN) / 4.0;
    let b = rect(long, wide, 5.5).ext(tall) - bz(long - 2.0 * WALL, wide - 2.0 * THIN, 99.0, 4.0, TRAY);
    let (near, half) = (BAY / 2.0 + THIN / 2.0, s.slot / 2.0);
    let far = near + slot + THIN;
    let b = b + fences(&[-near, -far, near, far], long - 2.0 * WALL, half, TRAY - 0.01, 0.0);
    // two cross walls carry the fin and tie it to the rest; what is left at each end is a tray for needle tips
    let h = s.room - 0.8;
    let fin = poly(&[
        (-1.6, 0.0),
        (1.6, 0.0),
        (1.6, h - 7.0),
        (3.6, h - 5.0),
        (3.6, h - 1.5),
        (2.1, h),
        (-2.1, h),
        (-3.6, h - 1.5),
        (-3.6, h - 5.0),
        (-1.6, h - 7.0),
    ]);
    let side = poly(&[
        (-37.0, 0.0),
        (37.0, 0.0),
        (37.0, half),
        (32.0, h - 3.0),
        (29.0, h),
        (-29.0, h),
        (-32.0, h - 3.0),
        (-37.0, half),
    ]);
    let fin = along(&fin, -40.0, 40.0) ^ side.ext(40.0).stand().at(0.0, 20.0, 0.0);
    let cross = bx(WALL, BAY + 0.5, half, 0.0);
    let middle = [
        fin,
        bx(72.0, BAY + 0.5, 0.73, 0.0), // a thicker floor where it is pulled
        cross.at(-36.15, 0.0, 0.0),
        cross.at(36.15, 0.0, 0.0),
    ];
    b + join(middle).up(TRAY - 0.01)
}

/// The logo, at any size, or nothing.
fn artwork(p: &P) -> Said<Option<C>> {
    let (path, look) = (p.s("picture"), p.s("picture_look"));
    if !path.is_empty() {
        let logo = if path.to_lowercase().ends_with(".svg") {
            join_flat(svg::outlines(path)?.into_iter().map(|(_, c)| c))
        } else {
            let im = Photo::open(path, 700)?;
            let mask = if look == "shape" {
                subject(&im)?
            } else {
                gray(path, 700)?.0.map(|v| v < 0.5)
            };
            let mask = if look == "light" { mask.map(|on| !on) } else { mask };
            drop_specks(&trace(&mask, 100.0 / im.wide as f64), 0.15)
        };
        if logo.is_empty() {
            return Err("nothing in that picture stands out; try another look".into());
        }
        return Ok(Some(logo));
    }
    Ok(match p.s("emblem") {
        "plus" => Some(rect(1.0, 0.34, 0.05) + rect(0.34, 1.0, 0.05)),
        "none" => None,
        kind => Some(shape(kind, 1.0, None, None)?),
    })
}

/// What goes on the lid, seen from above. The logo starts over the words, and each can be moved anywhere in w x h.
fn drawing(p: &P, w: f64, h: f64) -> Said<Vec<(&'static str, C, String)>> {
    let has = !p.s("text").trim().is_empty();
    let room = p.n("logo_size").min(if has { h * 0.62 } else { h });
    let logo = artwork(p)?.map(|c| c.fit_in(w, room));
    let tall = logo.as_ref().map_or(0.0, |c| c.size().1);
    let space = if logo.is_some() { h - tall - 6.0 } else { h };
    let words = if has {
        Some(p.text(p.s("text"), p.n("text_size"), w, space)?)
    } else {
        None
    };
    let high = words.as_ref().map_or(0.0, |c| c.size().1);
    let total = high + tall + if high > 0.0 && tall > 0.0 { 6.0 } else { 0.0 };
    let put = |c: &C, x: f64, y: f64| {
        let (cw, ch) = c.size();
        let lim = |v: f64, room: f64| v.min(room).max(-room);
        c.center().at(lim(x, (w - cw) / 2.0), lim(y, (h - ch) / 2.0))
    };
    let words = words.map(|t| put(&t, p.n("text_x"), p.n("text_y") - total / 2.0 + high / 2.0));
    let mut out = vec![];
    if let Some(logo) = logo {
        let logo = put(&logo, p.n("logo_x"), p.n("logo_y") + total / 2.0 - tall / 2.0);
        // where they cross, the words are on top
        let logo = match &words {
            Some(t) => logo - t.grow(0.01),
            None => logo,
        };
        out.push(("logo", logo, p.s("logo_color").to_string()));
    }
    if let Some(t) = words {
        out.insert(0, ("words", t, p.s("ink_color").to_string()));
    }
    out.retain(|(_, c, _)| !c.is_empty());
    Ok(out)
}

/// The three big parts where they are in the closed case, and the lid's drawings.
struct Made {
    base: M,
    lid: M,
    tray: M,
    inks: Vec<(&'static str, M, String)>,
}

fn closed(s: &Sizes, p: &P) -> Said<Made> {
    let mut top = lid(s, p);
    let mut art = drawing(p, s.long - 12.0, s.wide - 12.0)?;
    if !s.feet.is_empty() {
        let round = circle(p.n("foot_width") + 4.0);
        let sockets = join_flat(s.feet.iter().map(|(x, y)| round.at(*x, *y)));
        for (_, c, _) in &mut art {
            *c = c.clone() - sockets.clone();
        }
    }
    // a hair wider, so the colors touch but share no faces
    for (_, c, _) in &art {
        top = top - c.grow(0.01).ext_at(INK + 1.0, s.top - INK - 0.005);
    }
    let inks = art
        .into_iter()
        .map(|(n, c, hue)| (n, c.ext_at(INK, s.top - INK), hue))
        .collect();
    Ok(Made {
        base: base(s, p),
        lid: top,
        tray: tray(s).up(s.tray),
        inks,
    })
}

/// The case with its lid and tray lifted off, to look at: on the plate the lid lies on its face.
fn apart(s: &Sizes, made: &Made, p: &P) -> Vec<Part> {
    let color = p.s("base_color");
    let turn = [
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [-LATCH / 2.0, OFF, s.catch.0 - 0.7],
    ];
    let blade = s.outside(0.0, false, &latch(s.catch.0 - s.catch.1).moved(&turn));
    let mut parts = vec![Part::new("base", made.base.clone(), color, "main")];
    if !s.feet.is_empty() {
        let h = p.n("foot_height");
        let feet = s.each(&cyl(p.n("foot_width"), h).up(SEAT - h));
        parts.push(Part::new(
            "feet",
            feet,
            if p.s("feet") == "printed" { color } else { "#3a3d42" },
            "main",
        ));
    }
    parts.push(Part::new("tray", made.tray.up(34.0), p.s("tray_color"), "main"));
    parts.push(Part::new("lid", made.lid.up(78.0), color, "main"));
    parts.push(Part::new("latch", blade.up(78.0), p.s("latch_color"), "main"));
    parts.extend(
        made.inks
            .iter()
            .map(|(n, m, hue)| Part::new(*n, m.up(78.0), hue, "main")),
    );
    parts
}

/// The corners that matter, cut out of the real case: one hinge and the latch, to try before the long print.
fn trial(s: &Sizes, made: &Made, p: &P) -> Build {
    let front = bx(56.0, 30.0, 200.0, 0.0).at(0.0, -s.wide / 2.0 - 5.0, 0.0);
    let back = bz(56.0, 30.0, 200.0, 0.0, s.rim - 21.0).at(s.hinge, s.wide / 2.0 + 5.0, 0.0);
    let over = |m: M| m.turn(0.0, 180.0, 0.0);
    let cut = |m: &M, by: &M| m.clone() ^ by.clone();
    let hue = p.s("base_color");
    let mut parts = vec![
        Part::new("latch side of the case", cut(&made.base, &front), hue, "a"),
        Part::new("latch side of the lid", over(cut(&made.lid, &front)), hue, "b"),
        Part::new("hinge side of the case", cut(&made.base, &back), hue, "c"),
        Part::new("hinge side of the lid", over(cut(&made.lid, &back)), hue, "d"),
        Part::new("latch", latch(s.catch.0 - s.catch.1), p.s("latch_color"), "latch"),
    ];
    if p.s("pins") == "printed" {
        parts.extend((1..=3).map(|i| Part::new(format!("pin {i}"), pin(), hue, format!("pin {i}"))));
    }
    let last = s.feet.last().copied();
    // one pocket, one dimple and a foot, to try bought bumpers in
    if let Some((x, y)) = last {
        let pocket = cyl(23.0, SEAT + LIP).at(x, y, 0.0);
        let dimple = cyl(23.0, s.dimple + LIP).at(x, y, s.top - s.dimple - LIP);
        parts.push(Part::new(
            "pocket under the case",
            cut(&made.base, &pocket),
            hue,
            "pocket",
        ));
        parts.push(Part::new(
            "dimple in the lid",
            over(cut(&made.lid, &dimple)),
            hue,
            "dimple",
        ));
        parts.push(Part::new("foot", foot(p), hue, "foot"));
    }
    Build::of(parts)
        .note(
            true,
            "Put it together like the real case: the lid should swing freely, and the latch should click with a firm thumb press.",
        )
        .note(
            last.is_some(),
            "The two round pieces show how a foot or a bought bumper sits under the case and in the lid.",
        )
}

pub fn pen_case(p: &P) -> Said<Build> {
    let s = Sizes::of(p);
    let made = closed(&s, p)?;
    if p.s("make") == "test" {
        return Ok(trial(&s, &made, p));
    }
    // the lid's ears fit between the hinges
    let flip = |m: &M| m.turn(0.0, 180.0, 0.0).at(0.0, s.wide + OFF + R + 3.0, s.top);
    let white = p.s("base_color");
    let mut parts = vec![
        Part::new("base", made.base.clone(), white, "base"),
        Part::new("lid", flip(&made.lid), white, "lid"),
    ];
    parts.extend(made.inks.iter().map(|(n, m, hue)| Part::new(*n, flip(m), hue, "lid")));
    // everything else goes to the right of them
    let side = s.long / 2.0 + 4.0;
    let mut y = -s.wide / 2.0 - 12.0;
    let t = made.tray.up(-s.tray).turn(0.0, 0.0, 90.0);
    let b = t.bounds();
    parts.push(Part::new(
        "tray",
        t.at(side - b[0], y - b[1], 0.0),
        p.s("tray_color"),
        "tray",
    ));
    y += b[4] - b[1] + 6.0;
    let printed = p.s("pins") == "printed";
    if printed {
        let one = pin().turn(0.0, 0.0, 90.0);
        parts.extend((0..4).map(|i| {
            let name = format!("pin {}", i + 1);
            Part::new(
                name.clone(),
                one.at(side + 5.0 + f64::from(i) * 11.5, y, 0.0),
                white,
                name,
            )
        }));
    }
    let blade = latch(s.catch.0 - s.catch.1).turn(0.0, 0.0, 90.0);
    let b = blade.bounds();
    let blade = blade.at(side + 48.0 - b[0], y - b[1], 0.0);
    parts.push(Part::new("latch", blade, p.s("latch_color"), "latch"));
    if p.s("feet") == "printed" {
        let one = foot(p);
        parts.extend((0..4).map(|i| {
            let name = format!("foot {}", i + 1);
            let at = one.at(
                side + 94.0 + f64::from(i % 2) * 20.0,
                y + 8.6 + f64::from(i / 2) * 20.0,
                0.0,
            );
            Part::new(name.clone(), at, white, name)
        }));
    }
    let how = if printed {
        "Push a printed pin into each hinge and two into the latch, from the round side, until the split end clicks."
    } else {
        "Use four M5 x 40 socket head screws with lock nuts: two hinges, the latch, and the bar it grabs. Stop tightening while the lid still swings freely."
    };
    let mut b = Build::of(parts)
        .note(
            true,
            format!(
                "Holds pens up to {} mm long and {} mm thick: 4 in the tray and 3 under it.",
                short(p.n("pen_length")),
                short(p.n("pen_width"))
            ),
        )
        .note(true, how)
        .note(true, "No supports needed. 4 walls and 0.24 mm layers are fast and strong here.")
        .note(
            p.s("feet") == "printed",
            "Press the four feet into the pockets under the case, ribs first, with a drop of glue. Bumpers of the same size fit there too.",
        )
        .note(
            p.s("feet") == "bumpers",
            format!(
                "Stick four bumpers, {} mm wide and {} mm high, into the pockets under the case.",
                short(p.n("foot_width")),
                short(p.n("foot_height"))
            ),
        )
        .warn(
            s.long + s.win + 3.0 > 326.5 || s.wide > 138.0,
            "At this length not everything fits on one H3C plate. Print the tray by itself.",
        );
    b.laid = true;
    b.show = apart(&s, &made, p);
    Ok(b)
}
