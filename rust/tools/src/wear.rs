//! Costumes and things to wear.

use crate::{Build, P, Part, Said, kit::*};
use std::f64::consts::{PI, TAU};

const ANY: f64 = f64::INFINITY;

pub fn party_glasses(p: &P) -> Said<Build> {
    let (w, arm, t) = (p.n("face"), p.n("arm"), p.n("thickness"));
    let lens = w * 0.36;
    let mid = lens * 0.12;
    let sides = [-1.0, 1.0];
    let one = fitted(p.s("shape"), lens, lens * 0.95)?;
    let holes = sides.map(|s| one.at(s * w * 0.235, 0.0));
    let tab = rect(w * 0.5 - w * 0.235 - lens * 0.3, 9.0, 1.0);
    let tabs = sides.map(|s| tab.at(s * (w * 0.5 + w * 0.235 + lens * 0.3) / 2.0, mid));
    let mut out = join_flat(
        holes
            .iter()
            .map(|c| c.grow(3.4))
            .chain([rect(w * 0.2, 7.0, 2.0).at(0.0, mid)])
            .chain(tabs),
    );
    let mut ink = C::none();
    let top = lens / 2.0 + 2.0;
    if !p.s("text").trim().is_empty() {
        let words = p.text(p.s("text"), w * 0.16, w * 0.85, ANY)?;
        ink = words.at(0.0, top + words.size().1 / 2.0 + 1.0);
        out = join_flat([out, backing(&ink, 2.4), rect(w * 0.6, 6.0, 2.0).at(0.0, top)]);
    }
    let ear = match p.s("ears") {
        "cat" => Some(poly(&[(-13.0, 0.0), (13.0, 0.0), (3.0, 30.0)])),
        "bear" => Some(circle(30.0).at(0.0, 10.0)),
        "bunny" => Some(circle(1.0).scale(17.0, 58.0).at(0.0, 26.0)),
        _ => None,
    };
    if let Some(ear) = ear.map(|e| e.grow(-1.0).grow(1.0)) {
        for s in sides {
            let q = if s > 0.0 { ear.clone() } else { ear.mirror() }
                .turn(-12.0 * s)
                .at(s * w * 0.34, top);
            ink = ink.clone() + (q.grow(-4.5) - ink.grow(1.5));
            out = join_flat([out, q, rect(10.0, 12.0, 0.0).at(s * w * 0.32, top - 2.0)]);
        }
    }
    // the arms push onto square studs behind the tabs
    let studs = |a: f64, b: f64, h: f64| join(sides.map(|s| bx(a, b, h, 0.0).at(s * (w * 0.5 - 3.0), mid, 0.0)));
    let front = (out - join_flat(holes)).ext(t) + studs(4.0, 6.0, 9.0);
    let bend = circle(6.0).at(arm * 0.74, 1.0);
    let side = C::hull(&[rect(16.0, 11.0, 2.0).at(8.0, 0.0), bend.clone()])
        + C::hull(&[bend, circle(5.0).at(arm, -arm * 0.16)]);
    let left = side.ext(4.4) - bx(4.25, 6.25, 99.0, 0.0).at(5.0, 0.0, -1.0);
    let base = p.s("base_color");
    Ok(Build::of(vec![
        Part::new("front", front, base, "front"),
        Part::new(
            "lettering",
            ink.ext_at(0.8, t) - studs(5.0, 7.0, 30.0),
            p.s("ink_color"),
            "front",
        ),
        Part::new("left arm", left.clone(), base, "left arm"),
        Part::new("right arm", left.flip([0.0, 1.0, 0.0]), base, "right arm"),
    ])
    .note(
        true,
        "Push the arms onto the two square studs. A drop of glue makes them permanent.",
    )
    .warn(true, "These are for fun. They do not protect eyes from the sun."))
}

pub fn space_sword(p: &P) -> Said<Build> {
    let (long, w, gap, over, n) = (p.n("segment"), p.n("wall"), p.n("gap"), 14.0, p.n("sections"));
    let slope = gap / (long - over); // each section wedges in the one below when it is nearly all the way out
    let cone = |r: f64, h: f64| cone_of(2.0 * r, h, 2.0 * (r - slope * long), 80);
    let radius = |i: f64| 3.2 + slope * long + (n - 1.0 - i) * (w + gap);
    let (base, blade) = (p.s("base_color"), p.s("ink_color"));
    let mut parts = vec![];
    for i in 0..n as usize {
        let r = radius(i as f64);
        let mut inside = cone(r - w, long + 0.02).up(-0.01);
        if i + 1 == n as usize {
            inside = inside.trim([0.0, 0.0, -1.0], -(long - 2.0));
        }
        parts.push(Part::new(
            format!("blade {}", i + 1),
            cone(r, long) - inside,
            blade,
            "blade",
        ));
    }
    let r = radius(0.0) + gap + 0.1; // the handle holds the widest section the same way
    let h = long + 12.0;
    let d = 2.0 * (r + 3.2);
    let mut hilt = vec![
        cyl(d, h),
        crate::kit::cone(d, 3.0, d + 5.0).up(h - 13.0),
        cyl(d + 5.0, 10.0).up(h - 10.0),
    ];
    match p.s("grip") {
        "ribs" => hilt.extend(polar(&bx(3.0, 3.4, h * 0.6, 1.0).at(0.0, -d / 2.0, h * 0.12), 12)),
        "rings" => {
            for z in steps(h * 0.15, h * 0.7, 7) {
                hilt.push(crate::kit::cone(d, 1.6, d + 3.2).up(z - 1.6));
                hilt.push(cyl(d + 3.2, 1.6).up(z));
                hilt.push(crate::kit::cone(d + 3.2, 1.6, d).up(z + 1.6));
            }
        }
        _ => {}
    }
    let hilt =
        join(hilt) - cone(r, long + 0.02).up(12.0) - thread(d - 4.4 + 0.5, 2.5, 12.02, Some(1.2), false)?.up(-0.01);
    let cap = soft(&circle(d + 4.0), 8.0, 2.0, false) + thread(d - 4.4, 2.5, 10.0, Some(1.2), true)?.up(7.99);
    parts.push(Part::new("handle", hilt, base, "handle"));
    parts.push(Part::new("end cap", cap, base, "end cap"));
    let total = n * (long - over) + h;
    Ok(Build::of(parts)
        .note(
            true,
            "The blade prints nested, all sections at once. Use a brim, because the rings are thin.",
        )
        .note(
            true,
            "Drop the blade into the handle from the bottom, widest end down, then screw on the cap.",
        )
        .note(
            true,
            format!("Fully open it is about {total:.0} mm long. Flick it to open."),
        )
        .warn(true, "This is a costume toy. It will break if you fight with it."))
}

pub fn space_helmet(p: &P) -> Said<Build> {
    // heads are longer than wide by about 1.27 to 1
    let k = p.n("head") / PI / 1.135;
    let (ix, iy) = (k / 2.0 + p.n("room"), k * 1.27 / 2.0 + p.n("room"));
    let (iz, t, high) = (iy * 1.12, p.n("wall"), p.n("visor"));
    let (round, flat) = (ball(2.0, 128), circle_of(2.0, 128));
    let dome = |g: f64| {
        let low = flat.ext(1.0).scale(ix + g, iy + g, iz * 0.78).up(-iz * 0.78);
        round.scale(ix + g, iy + g, iz + g).above(0.0) + low
    };
    let shell = (dome(t) - dome(0.0)).above(-iz * 0.775);
    let front = [0.0, -1.0, 0.0];
    let v = rect(ix * 1.62, high, high * 0.38);
    let through = |c: &C, from: f64| c.ext(3.0 * iy).stand().trim(front, from);
    let visor = through(&v, iy * 0.18).up(iz * 0.02);
    let vent = through(&rect(5.0, 26.0, 2.4), 0.0);
    let vents = join([-18.0, -9.0, 0.0, 9.0, 18.0].map(|x| vent.at(x, 0.0, -iz * 0.52)));
    let brow = through(&(v.grow(6.0) - v.clone()), iy * 0.18).up(iz * 0.02) ^ (dome(t + 3.0) - dome(t - 0.5));
    let mut body = shell + brow - visor - vents;
    let mut extra: Vec<(&str, M)> = vec![];
    if p.on("crest") {
        let arch = |more: f64| flat.scale(iy + t + more, iz + t + more);
        let crest = (arch(12.0) - arch(-1.0)).ext(12.0).along_x().at(-6.0, 0.0, 0.0);
        extra.push(("crest", crest.above(iz * 0.35) - dome(t - 0.3)));
    }
    if p.on("ears") {
        let pod = soft(&circle(58.0), 14.0, 4.0, false);
        for (s, name) in [(-1.0, "left pod"), (1.0, "right pod")] {
            extra.push((
                name,
                pod.turn(0.0, 90.0 * s, 0.0).at(s * (ix + t - 5.0), 0.0, -iz * 0.05) - dome(t - 0.3),
            ));
        }
    }
    if !extra.is_empty() {
        body = body - join(extra.iter().map(|e| e.1.clone()));
    }
    let cuts: &[(&str, f64, f64)] = match p.s("split") {
        "1" => &[("helmet", 0.0, 0.0)],
        "2" => &[("front", 0.0, -1.0), ("back", 0.0, 1.0)],
        _ => &[
            ("front left", -1.0, -1.0),
            ("front right", 1.0, -1.0),
            ("back left", -1.0, 1.0),
            ("back right", 1.0, 1.0),
        ],
    };
    let mut parts = vec![];
    for (name, x, y) in cuts {
        let cut = |m: &M| {
            let m = if *x == 0.0 {
                m.clone()
            } else {
                m.trim([*x, 0.0, 0.0], 0.0)
            };
            if *y == 0.0 { m } else { m.trim([0.0, *y, 0.0], 0.0) }
        };
        parts.push(Part::new(*name, cut(&body), p.s("base_color"), *name));
        let more = extra
            .iter()
            .map(|(what, m)| Part::new(format!("{what} {name}"), cut(m), p.s("ink_color"), *name));
        parts.extend(more.filter(|q| !q.solid.is_empty()));
    }
    Ok(Build::of(parts)
        .note(true, "Print it upright with tree supports inside. The dome needs them.")
        .note(true, "Glue the seams, then line it with foam pads.")
        .note(true, "Tape dark film behind the visor opening.")
        .warn(
            true,
            "You cannot see well to the sides in a helmet. Do not wear it on stairs or near traffic.",
        ))
}

pub fn armor_cuff(p: &P) -> Said<Build> {
    let (top, bottom, long, t) = (p.n("top"), p.n("bottom"), p.n("length"), p.n("wall"));
    if bottom > top {
        return Err("the wide end must be bigger than the narrow end".into());
    }
    let (r1, r0) = (top / 2.0 / PI + p.n("room"), bottom / 2.0 / PI + p.n("room"));
    let seg = 192;
    let zs = steps(0.0, long, 100);
    let inner = |z: f64| r0 + (r1 - r0) * z / long;
    let detail = |a: f64, z: f64| {
        let front = ((a - 1.5 * PI + PI).rem_euclid(TAU) - PI).abs();
        match p.s("style") {
            "ridge" => 7.0 * (1.0 - front / 0.35).clamp(0.0, 1.0) * (z.min(long - z) / 25.0).clamp(0.0, 1.0),
            "plates" => 4.5 * (z / long * 5.0).rem_euclid(1.0) * ((1.35 - front) / 0.1).clamp(0.0, 1.0),
            _ => 0.0,
        }
    };
    let row = |z: &f64| {
        (0..seg)
            .map(|i| inner(*z) + t + detail(f64::from(i) * 2.0 * PI / f64::from(seg), *z))
            .collect()
    };
    let body =
        turned(&zs.iter().map(row).collect::<Vec<_>>(), &zs)? - cone_of(2.0 * r0, long + 0.02, 2.0 * r1, seg).up(-0.01);
    let mut parts = vec![];
    for (s, name) in [(-1.0, "front"), (1.0, "back")] {
        if s > 0.0 && !p.on("both") {
            continue;
        }
        let mut half = body.trim([0.0, s, 0.0], 1.5);
        for z in [long * 0.2, long * 0.8] {
            for x in [-1.0, 1.0] {
                half = half - bx(60.0, 4.0, 27.0, 0.0).at(x * inner(z), s * 9.0, z - 13.5);
            }
        }
        parts.push(Part::new(name, half, p.s("base_color"), name));
    }
    Ok(Build::of(parts)
        .note(true, "The slots fit 25 mm straps. Print it standing up.")
        .note(
            true,
            "Warm water makes PLA bend a little if you need to adjust the fit.",
        ))
}
