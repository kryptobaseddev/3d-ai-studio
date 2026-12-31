//! Bolts, nuts and the parts that hold things together.

use crate::{Build, P, Part, Said, kit::*};

/// Width, ISO coarse pitch, head across its flats, head height, nut height.
fn metric(size: &str) -> Option<(f64, f64, f64, f64, f64)> {
    Some(match size {
        "M4" => (4.0, 0.7, 7.0, 2.8, 3.2),
        "M5" => (5.0, 0.8, 8.0, 3.5, 4.7),
        "M6" => (6.0, 1.0, 10.0, 4.0, 5.2),
        "M8" => (8.0, 1.25, 13.0, 5.3, 6.8),
        "M10" => (10.0, 1.5, 16.0, 6.4, 8.4),
        "M12" => (12.0, 1.75, 18.0, 7.5, 10.8),
        "M16" => (16.0, 2.0, 24.0, 10.0, 14.8),
        "M20" => (20.0, 2.5, 30.0, 12.5, 18.0),
        "M24" => (24.0, 3.0, 36.0, 15.0, 21.5),
        "M30" => (30.0, 3.5, 46.0, 18.7, 25.6),
        _ => return None,
    })
}

pub fn bolt(p: &P) -> Said<Build> {
    let known = metric(p.s("size"));
    let (d, pitch, across, head_high, nut_high) = known.unwrap_or_else(|| {
        let d = p.n("diameter");
        (d, p.n("pitch"), d * 1.6, d * 0.65, d * 0.85)
    });
    if known.is_none() && pitch > d / 3.0 {
        return Err("the threads are too far apart for that width".into());
    }
    let (color, fit) = (p.s("base_color"), p.n("fit"));
    let screw = thread(d - 0.1, pitch, p.n("length"), None, true)?;
    let mut parts = vec![];
    let head = match p.s("head") {
        "none" => None,
        "hex" => Some(prism(6, across, head_high)),
        "knob" => {
            let r = d * 1.25;
            let grips = polar_flat(&circle_of(r * 0.5, 32).at(0.0, r * 1.12), 8);
            Some(soft(
                &(circle(2.0 * r) - join_flat(grips)),
                head_high.max(6.0),
                1.2,
                true,
            ))
        }
        _ => Some(cyl(d * 1.5, d) - prism(6, d * 0.8 + 0.2, d * 0.55).up(-0.01)),
    };
    parts.push(match head {
        None => Part::new("rod", screw, color, "rod"),
        Some(head) => {
            let top = head.top();
            Part::new("bolt", join([head, screw.up(top - 0.01)]), color, "bolt")
        }
    });
    if p.on("nut") {
        let wide = d + fit + 0.3;
        let cut = join([
            thread(d + fit, pitch, nut_high + 2.0, None, false)?.up(-1.0),
            cone(wide, pitch, d - pitch).up(-0.01),
            cone(d - pitch, pitch, wide).up(nut_high - pitch + 0.01),
        ]);
        parts.push(Part::new("nut", prism(6, across, nut_high) - cut, color, "nut"));
    }
    if p.on("washer") {
        parts.push(Part::new(
            "washer",
            ring(d * 2.0, d + 0.6, (d * 0.15).max(1.2)),
            color,
            "washer",
        ));
    }
    let size = if known.is_some() { p.s("size") } else { "This size" };
    Ok(Build::of(parts)
        .note(true, "Print the bolt standing up for smooth threads, or lying down if it must take a pull. Standing bolts snap between layers.")
        .note(true, "Printed bolts are for light work, not for anything that holds a person or a heavy load.")
        .warn(d < 8.0, format!("{size} threads are very fine for a 0.4 mm nozzle. Use 0.12 mm layers, or M8 and up.")))
}

pub fn spacer(p: &P) -> Said<Build> {
    let (outside, hole, h, foot) = (p.n("outside"), p.n("hole"), p.n("height"), p.n("flange"));
    if hole > outside - 1.6 {
        return Err("the hole must be at least 1.6 mm smaller than the outside".into());
    }
    let mut b = if p.s("shape") == "round" {
        cyl(outside, h)
    } else {
        prism(6, outside, h)
    };
    if foot != 0.0 {
        b = b + cyl(outside + foot, (h / 2.0).min(2.4));
    }
    if hole != 0.0 {
        b = b - cyl(hole, h + 2.0).up(-1.0);
    }
    Ok(Build::of(vec![Part::new("spacer", b, p.s("base_color"), "main")]))
}

pub fn cable_clip(p: &P) -> Said<Build> {
    let (n, c, t, width) = (p.whole("count"), p.n("cable") + 0.3, 2.4, p.n("width"));
    let step = c + 2.0 * t;
    let long = n as f64 * step + if p.on("screw") { 14.0 } else { 0.0 };
    let y = 3.0 + c / 2.0 - 0.6;
    let spots: Vec<f64> = (0..n).map(|i| -long / 2.0 + step / 2.0 + i as f64 * step).collect();
    let mut side = rect(long, 3.0, 0.8).at(0.0, 1.5);
    for x in &spots {
        side = side + circle_of(c + 2.0 * t, 64).at(*x, y);
    }
    // the mouth is narrower than the cable, with a flared entry
    let mouth = [
        (-0.36, 0.0),
        (0.36, 0.0),
        (0.36, 0.55),
        (0.62, 0.95),
        (-0.62, 0.95),
        (-0.36, 0.55),
    ]
    .map(|(x, y)| (c * x, c * y));
    for x in &spots {
        side = side - (circle_of(c, 64).at(*x, y) + poly(&mouth).at(*x, y));
    }
    let mut b = (side ^ rect(9999.0, 9999.0, 0.0).at(0.0, 4999.5)).ext(width);
    if p.on("screw") {
        b = b - cyl(4.4, 40.0).stand().at(long / 2.0 - 6.0, 20.0, width / 2.0);
    }
    Ok(Build::of(vec![Part::new("clip", b, p.s("base_color"), "main")]).note(
        true,
        "It prints on its side so the clips flex without snapping. PETG lasts longest. Fix it with double-sided tape.",
    ))
}
