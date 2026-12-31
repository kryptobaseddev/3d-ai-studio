//! Home and storage, and the bracket.

use crate::{Build, P, Part, Said, kit::*};
use std::f64::consts::{FRAC_1_SQRT_2, PI};

const ANY: f64 = f64::INFINITY;

/// (center, width) of each compartment along one direction.
fn cells(total: f64, wall: f64, count: usize, ratios: Vec<f64>) -> Said<Vec<(f64, f64)>> {
    let r = if ratios.is_empty() { vec![1.0; count] } else { ratios };
    let all: f64 = r.iter().sum();
    let room = total - wall * (r.len() + 1) as f64;
    if room / all * r.iter().copied().fold(ANY, f64::min) < 4.0 {
        return Err("those compartments are too narrow; use fewer, or make it bigger".into());
    }
    let mut x = -total / 2.0 + wall;
    Ok(r.iter()
        .map(|q| {
            let w = room * q / all;
            let at = x + w / 2.0;
            x += w + wall;
            (at, w)
        })
        .collect())
}

/// One label for each part, with | between them.
fn labels(p: &P) -> Vec<String> {
    p.s("labels").split('|').map(|s| s.trim().to_owned()).collect()
}

/// Lettering `thick` in front of a wall.
fn front(p: &P, words: &str, tall: f64, wide: f64, high: f64, thick: f64) -> Said<M> {
    Ok(p.text(words, tall, wide, high)?.ext(thick).stand())
}

fn wants_text(p: &P) -> bool {
    !p.s("text").trim().is_empty()
}

pub fn tray(p: &P) -> Said<Build> {
    let (w, d, h, t) = (p.n("width"), p.n("depth"), p.n("height"), p.n("wall"));
    let (floor, corner, cup) = (1.2, p.n("corner"), p.n("cup"));
    let mut body = soft(&rect(w, d, corner), h, (t * 0.3).min(0.6), false);
    let rows = cells(d, t, p.whole("rows"), p.list("row_sizes"))?;
    for (x, cw) in cells(w, t, p.whole("columns"), p.list("column_sizes"))? {
        for (y, cd) in &rows {
            let r = (corner - t).min(cw / 2.0 - 0.1).min(cd / 2.0 - 0.1).max(0.8);
            let mut hole = bx(cw, *cd, h + 1.0, r).up(floor);
            if p.on("scoop") {
                // a rounded corner along the front
                let r = (h - floor - 1.0).min(cd * 0.45);
                let curve = rect(r, r, 0.0).at(r / 2.0, r / 2.0) - circle(2.0 * r).at(r, r);
                hole = hole - curve.ext(cw + 2.0).along_x().at(-cw / 2.0 - 1.0, -cd / 2.0, floor);
            }
            body = body - hole.at(x, *y, 0.0);
        }
    }
    if cup != 0.0 {
        if cup + 2.0 * t > w.min(d) {
            return Err("that cup does not fit in the tray".into());
        }
        body = body + cyl(cup + 1.0 + 2.0 * t, h) - cyl(cup + 1.0, h + 1.0).up(floor);
    }
    let mut parts = vec![Part::new("tray", body, p.s("base_color"), "main")];
    if wants_text(p) {
        let ink = front(p, p.s("text"), (h * 0.5).min(18.0), w * 0.8, h - 5.0, 0.8)?.at(0.0, -d / 2.0 + 0.01, h / 2.0);
        parts.push(Part::new("label", ink, p.s("ink_color"), "main"));
    }
    Ok(Build::of(parts))
}

pub fn stacking_bin(p: &P) -> Said<Build> {
    let (w, d, h, t) = (p.n("width"), p.n("depth"), p.n("height"), p.n("wall"));
    let (n, open, lip, foot) = (p.whole("sections"), p.n("opening"), 4.0, 4.0);
    let mut body = bx(w, d, h, 4.0) - bx(w - 2.0 * t, d - 2.0 * t, h, 2.5).up(t + foot - 2.0);
    for i in 1..n {
        body = body + bx(t, d - t, h - lip - 0.5, 0.0).at(-w / 2.0 + i as f64 * w / n as f64, 0.0, 0.0);
    }
    let front_h = h * (1.0 - open / 100.0);
    let cut = poly(&[
        (-d / 2.0 - 1.0, front_h),
        (-d / 2.0 + t + 1.0, front_h),
        (-d / 2.0 + (h * open / 100.0).min(d * 0.45) + t, h + 1.0),
        (-d / 2.0 - 1.0, h + 1.0),
    ]);
    body = body - cut.ext(w + 2.0).along_x().at(-w / 2.0 - 1.0, 0.0, 0.0);
    // the foot is smaller than the rim, so the next bin drops inside it
    let g = t + 0.35;
    let (gw, gd) = (w - 2.0 * g, d - 2.0 * g);
    body = body
        - (bx(w + 1.0, d + 1.0, foot, 0.0)
            - slab((gw - 2.0, gd - 2.0, 2.0, 0.0), (gw, gd, 2.0, foot - 1.5))
            - slab((gw, gd, 2.0, foot - 1.5), (w + 1.0, d + 1.0, 4.0, foot + 0.4)));
    let mut parts = vec![Part::new("bin", body, p.s("base_color"), "main")];
    if wants_text(p) && front_h > 12.0 {
        let ink = front(p, p.s("text"), front_h * 0.4, w * 0.8, front_h - foot - 5.0, 0.8)?;
        parts.push(Part::new(
            "label",
            ink.at(0.0, -d / 2.0 + 0.01, (front_h + foot) / 2.0),
            p.s("ink_color"),
            "main",
        ));
    }
    Ok(Build::of(parts))
}

/// Gridfinity is an open standard by Zack Freedman (MIT): 42 mm squares, 7 mm height steps.
const G: f64 = 42.0;

fn foot(e: f64) -> M {
    let step = |w: f64, r: f64, z: f64| (w + e, w + e, r + e / 2.0, z);
    join([
        slab(step(35.6, 0.8, 0.0), step(37.2, 1.6, 0.8)),
        slab(step(37.2, 1.6, 0.799), step(37.2, 1.6, 2.6)),
        slab(step(37.2, 1.6, 2.599), step(41.5, 3.75, 4.75)),
    ])
}

fn at_all(m: &M, spots: &[(f64, f64)]) -> M {
    join(spots.iter().map(|(x, y)| m.at(*x, *y, 0.0)))
}

pub fn grid_bin(p: &P) -> Said<Build> {
    let (nx, ny, magnets, color) = (p.n("columns"), p.n("rows"), p.on("magnets"), p.s("base_color"));
    let along = |n: f64| (0..n as usize).map(move |i| (i as f64 - (n - 1.0) / 2.0) * G);
    let spots: Vec<(f64, f64)> = along(nx).flat_map(|x| along(ny).map(move |y| (x, y))).collect();
    let corners = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)];
    let mags: Vec<(f64, f64)> = spots
        .iter()
        .flat_map(|(x, y)| corners.map(|(a, b)| (x + a * 13.0, y + b * 13.0)))
        .collect();
    if p.s("what") == "base" {
        let low = if magnets { 2.8 } else { 0.0 };
        let mut b = bx(nx * G, ny * G, 4.65 + low, 4.0) - at_all(&foot(0.5).up(low), &spots);
        if magnets {
            b = b - at_all(&cyl(6.3, 9.0).up(0.5), &mags) - at_all(&cyl(18.0, 9.0).up(-1.0), &spots);
        } else {
            b = b - at_all(&bx(36.1, 36.1, 9.0, 1.0).up(-1.0), &spots);
        }
        let parts = vec![Part::new("base", b, color, "main")];
        return Ok(Build::of(parts).note(magnets, "Press 6 x 2 mm magnets into the holes with a drop of glue."));
    }
    let (w, d, h, n) = (nx * G - 0.5, ny * G - 0.5, p.n("height") * 7.0, p.whole("dividers"));
    let mut body = at_all(&foot(0.0), &spots) + bx(w, d, h - 4.75, 3.75).up(4.74);
    if n as f64 * 8.0 > w {
        return Err("that is too many compartments for this width".into());
    }
    let t = 1.2;
    for (x, cw) in cells(w, t, n, vec![])? {
        body = body - bx(cw, d - 2.0 * t, h, 2.5).at(x, 0.0, 7.0);
    }
    if p.on("lip") {
        let step = |less: f64, r: f64, z: f64| (w - less, d - less, r, h + z);
        let room = join([
            slab(step(5.2, 1.2, -0.1), step(3.8, 1.9, 0.7)),
            slab(step(3.8, 1.9, 0.69), step(3.8, 1.9, 2.5)),
            slab(step(3.8, 1.9, 2.49), step(-0.3, 3.9, 4.5)),
        ]);
        let rim = bx(w, d, 4.4, 3.75).up(h - 0.01) - room;
        let ledge = bx(w, d, 3.0, 3.75).up(h - 2.99) - slab(step(2.0 * t, 2.5, -3.01), step(5.2, 1.2, 0.02));
        body = join([body, rim, ledge]);
    }
    if magnets {
        body = body - at_all(&cyl(6.3, 2.2).up(-0.01), &mags);
    }
    let mut parts = vec![Part::new("bin", body, color, "main")];
    if wants_text(p) {
        let ink = front(p, p.s("text"), (h * 0.4).min(12.0), w * 0.85, h - 12.0, 0.6)?;
        parts.push(Part::new(
            "label",
            ink.at(0.0, -d / 2.0 + 0.01, h / 2.0 + 2.0),
            p.s("ink_color"),
            "main",
        ));
    }
    Ok(Build::of(parts).note(
        wants_text(p),
        "Lettering sticks out 0.6 mm, so leave a gap in front of it or turn the label to the side.",
    ))
}

pub fn hinged_box(p: &P) -> Said<Build> {
    let (t, g, color) = (p.n("wall"), p.n("gap"), p.s("base_color"));
    let (w, d) = (p.n("width") + 2.0 * t, p.n("depth") + 2.0 * t);
    let h = p.n("height") / 2.0 + t; // two equal halves, so both rims meet at the hinge's axis
    let (pin, away) = (6.5, 6.5 / 2.0 + 1.2); // the barrel, and how far each half stands off its axis
    let tub = bx(w, d, h, 4.0) - bx(p.n("width"), p.n("depth"), 999.0, 2.5).up(t);
    let mut base = tub.at(0.0, -d / 2.0 - away, 0.0);
    let mut lid = tub.at(0.0, d / 2.0 + away, 0.0);
    let (n, seg) = (5, w * 0.8 / 5.0);
    let point = |extra: f64| cone_of(4.0 + 2.0 * extra, 2.0 + extra * 0.5, 0.6 + 2.0 * extra, 40).turn(0.0, 90.0, 0.0);
    for i in 0..n {
        let side = if i % 2 == 1 { 1.0 } else { -1.0 };
        let (x0, long) = (-w * 0.4 + f64::from(i) * seg + g / 2.0, seg - g);
        let roll = cone_of(pin, long, pin, 48).turn(0.0, 90.0, 0.0).at(x0, 0.0, h);
        // the arm slopes up from the wall, so it prints without support
        let low = (h - pin * 1.6 - 1.0).max(0.2);
        let root = bx(long, 0.8, (h - 0.5 - low).max(0.5), 0.0).at(x0 + long / 2.0, side * (away + 0.8), low);
        // it stays under the rim, or it holds the other half open
        let mut arm =
            M::hull(&[roll, root]) - bx(w * 2.0, 40.0, 40.0, 0.0).at(0.0, side * (away - 0.4 + 20.0), h - 0.05);
        if i < n - 1 {
            arm = arm + point(0.0).at(x0 + long - 0.01, 0.0, h);
        }
        if i > 0 {
            arm = arm - point(g * 0.75).at(x0 - g * 0.9, 0.0, h);
        }
        let half = if i % 2 == 1 { &mut lid } else { &mut base };
        *half = half.clone() + arm;
    }
    // a springy tab on the lid with a bump, and a groove for it in the base
    let tab = (w * 0.35).min(18.0);
    let catch = [
        (0.0, -6.0),
        (2.0, -4.0),
        (2.0, 7.0),
        (0.4, 7.0),
        (-0.75, 5.2),
        (0.4, 3.6),
        (0.4, 0.0),
        (0.0, 0.0),
    ];
    let catch = poly(&catch.map(|(x, y)| (x, h + y)));
    lid = lid + catch.ext(tab).along_x().at(-tab / 2.0, d + away - 0.01, 0.0);
    let groove = poly(&[(-0.1, h - 7.3), (1.0, h - 5.4), (-0.1, h - 3.3)]);
    base = base - groove.ext(tab + 2.0).along_x().at(-tab / 2.0 - 1.0, -d - away, 0.0);
    if !(lid.clone() ^ base.clone()).is_empty() {
        return Err("the hinge would fuse at that size; use a bigger hinge gap".into());
    }
    let mut letters = None;
    if wants_text(p) {
        let ink = p
            .text(p.s("text"), 14.0, w * 0.8, d * 0.7)?
            .mirror()
            .ext(0.6)
            .at(0.0, d / 2.0 + away, 0.0);
        lid = lid - ink.clone();
        letters = Some(Part::new("lettering", ink, p.s("ink_color"), "main"));
    }
    let halves = [
        Part::new("base", base, color, "main"),
        Part::new("lid", lid, color, "main"),
    ];
    Ok(Build::of(halves.into_iter().chain(letters).collect())
        .note(
            true,
            "Print it open, as it lies. When it is cool, work the hinge back and forth to free it.",
        )
        .note(true, "If the hinge sticks, raise the hinge gap to 0.5 mm."))
}

pub fn lidded_box(p: &P) -> Said<Build> {
    let (depth, h, t, fit, color) = (p.n("depth"), p.n("height"), p.n("wall"), p.n("fit"), p.s("base_color"));
    let own = depth != 0.0;
    let c = shape(p.s("shape"), p.n("width"), own.then_some(depth), own.then_some(true))?
        .grow(1.0)
        .grow(-1.0);
    let inner = c.grow(-t);
    if inner.is_empty() || inner.pieces().len() > 1 {
        return Err("that shape gets too thin to be a box at this size; make it bigger or pick another shape".into());
    }
    let mut parts = vec![Part::new("box", c.ext(h) - inner.ext_at(h, t), color, "box")];
    let lip = 6.0;
    let rim = inner.grow(-fit) - inner.grow(-fit - 1.4);
    let top = soft(&c, t + 1.0, 0.8, false);
    if !wants_text(p) {
        let lid = (top + rim.ext(lip).up(-lip)).turn(180.0, 0.0, 0.0).up(t + 1.0);
        parts.push(Part::new("lid", lid, color, "lid"));
        return Ok(Build::of(parts));
    }
    // lettering must face up, so the lip becomes its own piece
    let (w, tall, at) = plate_room(&c, 3.0, 2.0);
    let ink = p
        .text(p.s("text"), 60.0, w, tall)?
        .at(at.0, at.1)
        .ext_at(0.8 + 0.05, t + 0.95);
    parts.push(Part::new("lid", top, color, "lid"));
    parts.push(Part::new("lettering", ink, p.s("ink_color"), "lid"));
    parts.push(Part::new("lid rim", rim.mirror().ext(lip), color, "lid rim"));
    Ok(Build::of(parts).note(
        true,
        "Glue the thin rim under the lid. It lets the lettering print facing up.",
    ))
}

pub fn screw_jar(p: &P) -> Said<Build> {
    let (w, tall, t, fit, jars, color) = (
        p.n("width"),
        p.n("height"),
        p.n("wall"),
        p.n("fit"),
        p.whole("jars"),
        p.s("base_color"),
    );
    let (pitch, long, deep) = (4.0, 9.0, 1.5);
    let neck = w - 2.0 * t - 1.0;
    let inner = neck - 2.0 * deep - 2.0 * t;
    if inner < 12.0 {
        return Err("that jar is too narrow for its threads; make it wider or the wall thinner".into());
    }
    let outer = |h: f64| match p.s("texture") {
        "facets" => prism(16, w, h),
        "ribs" => (circle(w)
            - join_flat(polar_flat(
                &circle_of(2.4, 16).at(0.0, w / 2.0 + 0.5),
                (w * 0.5) as usize,
            )))
        .ext(h),
        _ => circle(w).ext(h),
    };
    let screw = thread(neck, pitch, long, Some(deep), true)?;
    let wide = neck + fit + 0.4;
    let socket = thread(neck + fit, pitch, long + 2.0, Some(deep), false)?
        + slab((wide, wide, 999.0, -0.01), (neck - 2.0, neck - 2.0, 999.0, 1.6));
    let mut parts: Vec<Part> = vec![];
    for i in 0..jars {
        let floor = if i > 0 { long + 2.0 + t + 1.0 } else { t };
        let h = tall + if i > 0 { long + 2.0 } else { 0.0 };
        let roof = (w - 2.0 * t - inner) / 2.0; // a 45 degree shoulder up to the neck
        let room = join([
            cyl(neck, h - floor - roof).up(floor),
            cone(neck, roof, inner).up(h - roof - 0.01),
            cyl(inner, long + 5.0).up(h - 0.02),
        ]);
        let mut body = outer(h) + screw.up(h - 0.01) - room;
        if i > 0 {
            body = body - socket.clone();
        }
        let name = if jars > 1 {
            format!("jar {}", i + 1)
        } else {
            "jar".into()
        };
        let mut label = None;
        if wants_text(p) && i == 0 {
            let flat = p.text(p.s("text"), tall * 0.3, w * 1.3, tall * 0.6)?.ext(1.4);
            let ink = flat.wrap(|_| w / 2.0 - 0.6).up(tall / 2.0);
            body = body - ink.clone();
            label = Some(Part::new("label", ink, p.s("ink_color"), &name));
        }
        parts.push(Part::new(&name, body, color, &name));
        parts.extend(label);
    }
    let lid = outer(long + 2.0 + t) - socket.turn(180.0, 0.0, 0.0).up(long + 2.0 + t + 0.01);
    parts.push(Part::new("lid", lid, color, "lid"));
    Ok(Build::of(parts).note(true, "Print the threads without supports.").note(
        jars > 1,
        "Stacked jars have a screw socket in the bottom. Its flat roof prints as a bridge.",
    ))
}

pub fn drawers(p: &P) -> Said<Build> {
    let (t, g, n) = (p.n("wall"), p.n("gap"), p.whole("drawers"));
    let (ow, od, oh) = (p.n("width") + 2.0 * t, p.n("depth") + 2.0 * t, p.n("height") + t);
    let (w, d) = (ow + 2.0 * g + 2.0 * t, od + g + t);
    let step = oh + 2.0 * g + t;
    let h = n as f64 * step + t;
    let under = p.s("mount") == "under";
    let mut cab = bx(w, d, h, 0.8);
    for i in 0..n {
        cab = cab - bx(ow + 2.0 * g, d, oh + 2.0 * g, 0.0).at(0.0, -t, t + i as f64 * step);
    }
    if under {
        let screw = cyl(4.4, 9.0) + cone(4.4, 2.3, 9.0).turn(180.0, 0.0, 0.0).up(2.2);
        for s in [-1.0, 1.0] {
            let mut wing = bx(18.0, d, 4.0, 1.0).at(s * (w / 2.0 + 8.0), 0.0, h - 4.0);
            for y in [-d * 0.35, d * 0.35] {
                wing = wing - screw.at(s * (w / 2.0 + 10.0), y, h - 5.0);
            }
            let prop = poly(&[(0.0, 0.0), (s * 9.0, 9.0), (0.0, 9.0)]);
            cab = join([
                cab,
                wing,
                prop.ext(d).stand().at(s * (w / 2.0 - 0.5), d / 2.0, h - 12.0),
            ]);
        }
    }
    // prints standing on its back, open side up
    let cab = cab.stand().turn(180.0, 0.0, 0.0);
    let mut parts = vec![Part::new("cabinet", cab, p.s("base_color"), "cabinet")];
    let labels = labels(p);
    let wide = (ow * 0.4).min(40.0);
    let pull = poly(&[(0.0, 0.0), (-9.0, 9.0), (-9.0, 12.0), (0.0, 12.0)])
        .ext(wide)
        .along_x();
    let pull = pull.at(-wide / 2.0, -od / 2.0 + 0.05, oh * 0.5 - 8.0).above(0.0);
    let drawer = bx(ow, od, oh, 2.0) - bx(p.n("width"), p.n("depth"), oh, 1.5).up(t) + pull;
    for i in 0..n {
        let name = format!("drawer {}", i + 1);
        parts.push(Part::new(&name, drawer.clone(), p.s("drawer_color"), &name));
        if let Some(s) = labels.get(i).filter(|s| !s.is_empty()) {
            let ink = front(p, s, oh * 0.22, ow * 0.85, oh * 0.28, 0.6)?.at(0.0, -od / 2.0 + 0.01, oh * 0.82);
            parts.push(Part::new(format!("label {}", i + 1), ink, p.s("ink_color"), &name));
        }
    }
    Ok(Build::of(parts)
        .note(true, "The cabinet prints on its back with the opening facing up.")
        .note(
            under,
            "Screw it up through the two side wings. Check that the screws are shorter than the desk top.",
        ))
}

pub fn swing_tower(p: &P) -> Said<Build> {
    let (s, h, t, n, fit) = (p.n("size"), p.n("height"), p.n("wall"), p.whole("trays"), p.n("fit"));
    let (post, eye) = (9.0, 17.0);
    let c = s / 2.0 - eye * 0.15;
    let total = n as f64 * (h + 0.6) + 3.0;
    let base = bx(s, s, 5.0, 8.0) + cyl(eye + 4.0, 5.0).at(c, c, 0.0) - prism(6, post + 0.15, 9.0).at(c, c, 1.2);
    let rod = join([
        cyl(post, total + 8.0).above(3.9),
        prism(6, post, 4.0),
        cyl(post, 0.5).up(3.8),
    ]);
    let top = soft(&circle(eye), 12.0, 2.0, false) - prism(6, post + 0.3, 1.0) - cyl(post + 0.25, 8.0).up(-1.0);
    let color = p.s("base_color");
    let mut parts = vec![
        Part::new("base", base, color, "base"),
        Part::new("post", rod, color, "post"),
        Part::new("cap", top.turn(180.0, 0.0, 0.0).up(12.0), color, "cap"),
    ];
    let tray = bx(s, s, h, 8.0) - bx(s - 2.0 * t, s - 2.0 * t, h, 6.5).up(t) + cyl(eye, h).at(c, c, 0.0);
    let tray = tray - cyl(post + 2.0 * fit, h * 3.0).at(c, c, -1.0);
    let labels = labels(p);
    for i in 0..n {
        let name = format!("tray {}", i + 1);
        parts.push(Part::new(&name, tray.clone(), p.s("tray_color"), &name));
        if let Some(words) = labels.get(i).filter(|s| !s.is_empty()) {
            let ink = front(p, words, h * 0.42, s * 0.7, h - 5.0, 0.6)?.at(-eye * 0.2, -s / 2.0 + 0.01, h / 2.0);
            parts.push(Part::new(format!("label {}", i + 1), ink, p.s("ink_color"), &name));
        }
    }
    Ok(Build::of(parts)
        .note(
            true,
            "Glue the post into the base, drop the trays on, then push the cap on top.",
        )
        .warn(
            total > 90.0,
            "The post is tall and thin. Print it lying down, or add a wide brim.",
        ))
}

pub fn dispenser(p: &P) -> Said<Build> {
    let (t, h) = (p.n("wall"), p.n("height"));
    let (iw, id, ih) = (
        p.n("item_width") + 2.0,
        p.n("item_depth") + 3.0,
        p.n("item_height") * 1.5 + 3.0,
    );
    let slope = id * 0.35;
    let least = ih + slope + 20.0;
    if h < least {
        return Err(format!("make it at least {least:.0} mm tall for items that size"));
    }
    let (w, d) = (iw + 2.0 * t, id + 2.0 * t);
    let (y0, y1) = (-id / 2.0, id / 2.0);
    let room = poly(&[(y0, t), (y1, t + slope), (y1, h + 1.0), (y0, h + 1.0)]);
    let mut body = bx(w, d, h, 2.0) - room.ext(iw).along_x().at(-iw / 2.0, 0.0, 0.0);
    let lip = 14.0;
    let y = -d / 2.0 - lip / 2.0 + t / 2.0;
    let tray = bx(w, lip + t, t + (ih * 0.5).min(12.0), 2.0).at(0.0, y, 0.0)
        - bx(iw, lip + 2.0, 99.0, 1.0).at(0.0, -d / 2.0 - lip / 2.0 + t + 1.0, t);
    body = body + tray - bx(iw, t + 12.0, ih, 0.0).at(0.0, -d / 2.0 + t / 2.0 - 5.0, t);
    if p.on("window") {
        let high = h - ih - t - 24.0;
        body = body
            - rect((iw * 0.3).max(4.0), t * 3.0, 0.0)
                .ext(high)
                .at(0.0, -d / 2.0, ih + t + 12.0);
    }
    if p.on("holes") {
        for z in [h - 12.0, ih + slope + 8.0] {
            body = body - bore(4.4, 4.0 * t).at(0.0, d / 2.0, z);
            if !p.on("window") {
                body = body - bore(9.0, d + 20.0).at(0.0, -t - 12.0, z);
            }
        }
    }
    Ok(Build::of(vec![Part::new("dispenser", body, p.s("base_color"), "main")]))
}

pub fn pegboard(p: &P) -> Said<Build> {
    let (mut w, d, gap, board) = (p.n("width"), p.n("depth"), p.n("spacing"), p.n("board"));
    let h = p.n("height").max(gap + 12.0);
    let (t, wide, y) = (3.0, p.n("hole") - 0.5, -1.5);
    let what = p.s("what");
    if what == "hook" {
        w = w.clamp(14.0, 30.0);
    }
    let holder = match what {
        "bin" => (bx(w, d, h * 0.85, 3.0) - bx(w - 4.0, d - 4.0, 999.0, 2.0).up(2.0)).at(0.0, y - d / 2.0 + 1.5, 0.0),
        "cup" => (cyl(w, h * 0.7) - cyl(w - 5.0, 999.0).up(2.4)).at(0.0, y - w / 2.0 + 2.0, 0.0),
        "rack" => {
            let hole = p.n("holes");
            let mut s = bx(w, d, 6.0, 2.0).at(0.0, y - d / 2.0 + 1.0, 0.0);
            let n = ((w - 4.0) / (hole + 5.0)).floor().max(1.0);
            for i in 0..n as usize {
                s = s - cyl(hole, 99.0).at((i as f64 - (n - 1.0) / 2.0) * (w / n), y - d / 2.0, -1.0);
            }
            let side = poly(&[(0.0, 0.0), (0.0, h.min(d)), (-d + 2.0, 6.0), (-d + 2.0, 0.0)])
                .ext(3.0)
                .along_x();
            for x in [-w / 2.0 + 1.5, w / 2.0 - 1.5] {
                s = s + side.at(x - 1.5, y, 0.0);
            }
            s
        }
        _ => {
            let hook = [
                (0.0, 0.0),
                (-d, 0.0),
                (-d - 5.0, 14.0),
                (-d + 1.0, 14.0),
                (-d + 3.0, 9.0),
                (-9.0, 9.0),
                (0.0, 22.0),
            ];
            poly(&hook)
                .grow(-1.0)
                .grow(1.0)
                .ext(9.0)
                .along_x()
                .at(-4.5, y + 0.5, 0.0)
        }
    };
    let mut body = bx(w, t, h, 0.8) + holder;
    let n = (((w - wide) / gap) as i64 + 1).max(1) as usize;
    let r = wide / 2.0;
    // the pointed underside prints without support
    let round = circle_of(wide, 32)
        + poly(&[
            (-r * FRAC_1_SQRT_2, -r * FRAC_1_SQRT_2),
            (r * FRAC_1_SQRT_2, -r * FRAC_1_SQRT_2),
            (0.0, -r * 1.2),
        ]);
    let high = h - 7.0;
    for i in 0..n {
        let x = (i as f64 - (n as f64 - 1.0) / 2.0) * gap;
        for (z, top) in [(high, true), (high - gap, false)] {
            if z < 4.0 {
                continue;
            }
            let long = board + if top { wide * 0.7 } else { 1.5 };
            let mut peg = round.ext(long).stand().turn(0.0, 0.0, 180.0).at(x, t / 2.0 - 0.1, z);
            if top {
                peg = peg
                    + M::hull(&[
                        ball(wide * 0.9, 24).at(x, t / 2.0 + board + wide * 0.5, z),
                        ball(wide * 0.7, 24).at(x, t / 2.0 + board + wide * 0.85, z + wide * 0.8),
                    ]);
            }
            body = body + peg;
        }
    }
    Ok(Build::of(vec![Part::new("holder", body, p.s("base_color"), "main")])
        .note(true, "Tilt the top pegs in first, then swing the bottom ones in.")
        .note(
            true,
            "Check the hole width against your board. Metric boards differ from the usual 25.4 mm ones.",
        ))
}

pub fn bracket(p: &P) -> Said<Build> {
    let (t, w, arm_a, arm_b) = (p.n("thickness"), p.n("width"), p.n("arm_a"), p.n("arm_b"));
    let (holes, screw, brace) = (p.whole("holes"), p.n("screw"), p.on("brace"));
    let a = p.n("angle").to_radians();
    let u = [a.cos(), a.sin()];
    let n = [u[1], -u[0]]; // toward the inside of the corner
    let on = |s: f64, t: f64| (u[0] * s + n[0] * t, u[1] * s + n[1] * t);
    let second = poly(&[(0.0, 0.0), on(arm_b, 0.0), on(arm_b, t), on(0.0, t)]);
    let side = (rect(arm_a, t, 0.0).at(arm_a / 2.0, t / 2.0) + second)
        .grow(1.0)
        .grow(-1.0)
        .fill();
    let mut b = side.ext(w);
    let rib = (w * 0.16).max(3.0);
    if brace {
        let k = arm_a.min(arm_b) * 0.62;
        let corner = hull_of(&[(0.0, 0.0), (k, t), (k, 0.0), on(k, 0.0), on(k, t)]);
        b = if w < 30.0 && holes == 0 {
            b + corner.ext_at(rib, (w - rib) / 2.0)
        } else {
            join([b, corner.ext(rib), corner.ext_at(rib, w - rib)])
        };
    }
    if holes > 0 {
        if screw * 2.0 > w - if brace { 2.0 * rib } else { 0.0 } {
            return Err(
                "the screw heads do not fit between the braces; make the bracket wider or turn the brace off".into(),
            );
        }
        let mut cut = cyl(screw, 4.0 * t).up(-2.0 * t) + cyl(screw * 2.05, 60.0).up(t);
        if p.on("countersink") {
            cut = cut + cone(screw, screw * 0.5, screw * 2.0).up(t - screw * 0.5 + 0.01);
        }
        for (long, along, out) in [(arm_a, [1.0, 0.0], [0.0, 1.0]), (arm_b, u, n)] {
            let from = t + screw * 1.6;
            for i in 0..holes {
                let part = if holes > 1 || brace {
                    (i + 1) as f64 / holes as f64
                } else {
                    0.6
                };
                let s = from + (long - from - screw * 1.3) * part;
                // a drill stays a drill, so turn it over rather than mirror it
                let up = if along[1] * out[0] - along[0] * out[1] < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                let place = [
                    [along[0], along[1], 0.0],
                    [0.0, 0.0, up],
                    [out[0], out[1], 0.0],
                    [along[0] * s, along[1] * s, w / 2.0],
                ];
                b = b - cut.moved(&place);
            }
        }
    }
    Ok(
        Build::of(vec![Part::new("bracket", b, p.s("base_color"), "main")]).note(
            true,
            "It prints on its side, so the layers run along the bend. That is the strong way.",
        ),
    )
}

pub fn shelf(p: &P) -> Said<Build> {
    let (t, w, d, h) = (p.n("thickness"), p.n("width"), p.n("depth"), p.n("height"));
    let (rim, screw, color) = (p.n("rim"), p.n("screw"), p.s("base_color"));
    // printed upside down: the top lies on the plate, the back rises from it
    let mut b = bx(w, d, t, 2.0) + bx(w, t, h, 0.8).at(0.0, d / 2.0 - t / 2.0, 0.0);
    let rib = t.max(4.0);
    let xs = match p.whole("braces") {
        1 => vec![0.0],
        n => steps(-w / 2.0 + rib / 2.0, w / 2.0 - rib / 2.0, n),
    };
    let front = -d / 2.0 + 3.0;
    let brace = poly(&[(d / 2.0, 0.0), (front, 0.0), (front, t + 1.0), (d / 2.0, h)])
        .ext(rib)
        .along_x();
    for x in &xs {
        b = b + brace.at(x - rib / 2.0, 0.0, 0.0);
    }
    let holes = match xs.len() {
        1 => vec![-w * 0.3, w * 0.3],
        _ => xs.windows(2).map(|x| (x[0] + x[1]) / 2.0).collect(),
    };
    for x in holes {
        b = b - bore(screw, 4.0 * t).turn(0.0, 180.0, 0.0).at(x, d / 2.0, h - 10.0);
    }
    let mut parts = vec![Part::new("shelf", b, color, "shelf")];
    if rim != 0.0 {
        parts.push(Part::new(
            "front rim",
            bx(w, 3.0, rim + t, 1.0).stand(),
            color,
            "front rim",
        ));
    }
    Ok(Build::of(parts)
        .note(
            true,
            "It prints upside down. The top of the shelf gets the smooth plate finish.",
        )
        .note(rim != 0.0, "Glue the rim along the front edge.")
        .warn(
            true,
            "This is for light things. Screw it into wall plugs or a stud, and do not hang it over a bed.",
        ))
}

pub fn plant_pot(p: &P) -> Said<Build> {
    let (h, r1, wall, relief, ribs) = (
        p.n("height"),
        p.n("width") / 2.0,
        p.n("wall"),
        p.n("relief"),
        p.n("ribs"),
    );
    let r0 = r1 * (1.0 - p.n("taper") / 100.0);
    let zs = steps(0.0, h, ((h / 1.5) as usize).max(40));
    let saw = |v: f64| (v.rem_euclid(1.0) * 2.0 - 1.0).abs();
    let pattern = |a: f64, u: f64| match p.s("pattern") {
        "ribs" => (ribs / 2.0 * a).cos().abs(),
        "twist" => (ribs / 2.0 * (a + 1.1 * u)).cos().abs(),
        "facets" => {
            let at = ribs * a / 2.0 / PI;
            1.0 - 0.5 * (saw(at + 4.0 * u) + saw(at - 4.0 * u))
        }
        "waves" => 0.5 + 0.5 * (ribs * a).sin() * (u * 8.0 * PI).cos(),
        _ => 1.0,
    };
    let radius = |z: &f64| {
        let u = z / h;
        let at = |i: i32| r0 + (r1 - r0) * u - relief * (1.0 - pattern(f64::from(i) * 2.0 * PI / 288.0, u));
        (0..288).map(at).collect()
    };
    let t = wall + relief;
    if r0 - t < 8.0 {
        return Err("the bottom gets too narrow; use less taper or a thinner wall".into());
    }
    let mut pot = turned(&zs.iter().map(radius).collect::<Vec<_>>(), &zs)?
        - cone(2.0 * (r0 - t), h, 2.0 * (r1 - t)).up(wall + 0.6);
    if p.on("drain") {
        let hole = cyl(6.0, 20.0).at((r0 - t) * 0.6, 0.0, -1.0);
        pot = pot - (cyl(8.0, 20.0).up(-1.0) + join(polar(&hole, 5)));
    }
    let mut parts = vec![Part::new("pot", pot, p.s("base_color"), "pot")];
    if p.on("saucer") {
        let d = 2.0 * r0 + 16.0;
        let dish = cone(d, 14.0, d + 8.0) - cone(d - 2.0 * wall, 14.0, d + 8.0 - 2.0 * wall).up(wall);
        let rib = bx(r0 * 0.9, 3.0, 2.6, 0.0).at(r0 * 0.5, 0.0, wall - 0.1);
        parts.push(Part::new(
            "saucer",
            join([dish].into_iter().chain(polar(&rib, 5))),
            p.s("base_color"),
            "saucer",
        ));
    }
    Ok(Build::of(parts).note(true, "Use PETG outdoors. PLA goes soft in hot sun."))
}

pub fn cup_sleeve(p: &P) -> Said<Build> {
    let what = p.s("what");
    let (top, bottom, h) = match what {
        "coffee" => (87.0, 74.0, 60.0),
        "can" => (66.4, 66.4, 95.0),
        "slim_can" => (58.2, 58.2, 110.0),
        "bottle" => (61.5, 61.5, 110.0),
        "ice_cream_pint" => (98.0, 84.0, 80.0),
        _ => (p.n("top"), p.n("bottom"), p.n("height")),
    };
    if top < bottom {
        return Err("the top must be at least as wide as the bottom".into());
    }
    let (t, g) = (p.n("wall"), 0.8);
    let open = what == "coffee";
    let floor = if open { 0.0 } else { 2.4 };
    let all = h + floor;
    let room = cone(bottom + g, h + 0.02, top + g).up(if open { -0.01 } else { floor });
    let mut body = cone(bottom + g + 2.0 * t, all, top + g + 2.0 * t) - room;
    if !open {
        body = body - cyl(16.0, 9.0).up(-1.0); // lets air in so the can comes out again
    }
    let mut ink = None;
    if wants_text(p) {
        let radius = |y: f64| (bottom + g + 2.0 * t) / 2.0 + (top - bottom) / 2.0 * (y + all / 2.0) / all - 0.3;
        let letters = p
            .text(p.s("text"), h * 0.28, bottom * 1.5, h * 0.7)?
            .ext(1.1)
            .wrap(radius)
            .up(all / 2.0);
        body = body - letters.clone();
        ink = Some(Part::new("lettering", letters, p.s("ink_color"), "main"));
    }
    let sleeve = Part::new("sleeve", body, p.s("base_color"), "main");
    Ok(Build::of([sleeve].into_iter().chain(ink).collect()).note(
        what != "custom",
        "Cup sizes differ between shops. Measure yours and use My own size if it matters.",
    ))
}

pub fn soap_dish(p: &P) -> Said<Build> {
    let (t, w, d, h, n) = (2.0, p.n("width"), p.n("depth"), p.n("height"), p.n("slats"));
    let mut b = bx(w, d, h, 12.0) - bx(w - 2.0 * t, d - 2.0 * t, h, 10.0).up(2.4);
    for i in 0..n as usize {
        let x = (i as f64 - (n - 1.0) / 2.0) * (w - 14.0) / n;
        b = b + bx(2.4, d - 2.0, h * 0.55, 0.0).at(x, 0.0, 0.0) - bx(4.0, 14.0, 3.5, 0.0).at(x, 0.0, 2.4);
    }
    if p.on("spout") {
        let away = bx(12.0, 30.0, 99.0, 0.0).at(0.0, -d / 2.0, 2.4);
        b = b - (away ^ bx(12.0, 30.0, h, 0.0).at(0.0, -d / 2.0 - 15.0 + t + 0.5, 2.4));
        b = b + bx(16.0, 16.0, 2.4, 1.0).at(0.0, -d / 2.0 - 6.0, 0.0);
    }
    Ok(Build::of(vec![Part::new("dish", b, p.s("base_color"), "main")]))
}

pub fn name_organizer(p: &P) -> Said<Build> {
    let wall = p.n("wall");
    let fat = p.text(p.s("text"), p.n("letter_height"), ANY, ANY)?.grow(5.0);
    let plate = backing(&fat, 1.0);
    if fat.grow(-wall - 3.5).is_empty() {
        return Err("the letters are too thin to hold pens; make them bigger or use Chunky lettering".into());
    }
    let walls = fat.clone() - fat.grow(-wall);
    Ok(Build::of(vec![
        Part::new("floor", plate.ext(2.0), p.s("ink_color"), "main"),
        Part::new("letters", walls.ext_at(p.n("height"), 2.0), p.s("base_color"), "main"),
    ]))
}
