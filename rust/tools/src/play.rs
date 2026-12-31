//! Games and toys.

use crate::{
    Build, P, Part, Said,
    areas::{Grid, color_areas, subject, trace_as},
    kit::*,
    names::loop_at,
    photo::Photo,
    pictures::sized,
    space::{V, add, cross, dot, len, sub, times, unit},
    sums::{Dice, Smooth, between, slopes},
};
use std::{
    collections::{HashMap, HashSet},
    f64::consts::PI,
};

const ANY: f64 = f64::INFINITY;

// ---- dice

/// Corner points of a die, about one unit in radius.
fn corners(kind: usize) -> Vec<V> {
    let f = f64::midpoint(1.0, 5_f64.sqrt());
    let two = [-1.0, 1.0];
    let pairs = || two.into_iter().flat_map(move |a| two.map(|b| (a, b)));
    let cube = || pairs().flat_map(move |(x, y)| two.map(|z| [x, y, z]));
    match kind {
        4 => vec![[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]],
        6 => cube().collect(),
        8 => {
            let axis = |i: usize, s: f64| std::array::from_fn(|k| if k == i { s } else { 0.0 });
            (0..3)
                .map(|i| axis(i, 1.0))
                .chain((0..3).map(|i| axis(i, -1.0)))
                .collect()
        }
        12 => {
            let more = pairs().flat_map(|(a, b)| [[0.0, a / f, b * f], [a / f, b * f, 0.0], [b * f, 0.0, a / f]]);
            cube().chain(more).collect()
        }
        20 => pairs()
            .flat_map(|(a, b)| [[0.0, a, b * f], [a, b * f, 0.0], [b * f, 0.0, a]])
            .collect(),
        _ => {
            // ten sides: kite faces need this exact ratio between the zigzag and the tips
            let c = (PI / 5.0).cos();
            let z = (1.0 - c) / (1.0 + c);
            let ring = (0..10).map(|i| {
                let a = f64::from(i) * PI / 5.0;
                [a.cos(), a.sin(), z * if i % 2 == 1 { 1.0 } else { -1.0 } * 1.05]
            });
            ring.chain([[0.0, 0.0, 1.05], [0.0, 0.0, -1.05]]).collect()
        }
    }
}

/// The first of the largest, give or take a rounding.
fn largest(all: impl Iterator<Item = f64> + Clone) -> usize {
    let top = all.clone().fold(f64::NEG_INFINITY, f64::max);
    all.into_iter().position(|v| v > top - 1e-6).unwrap_or(0)
}

/// Opposite faces add up to one more than there are (ten-siders run 0 to 9), as on shop-bought dice.
fn numbering(faces: &[V]) -> Vec<usize> {
    let n = faces.len();
    if n == 4 {
        return vec![1, 2, 3, 4];
    }
    let (mut out, mut low) = (vec![0; n], 1);
    for i in 0..n {
        if out[i] != 0 {
            continue;
        }
        let other = (0..n).find(|j| dot(faces[i], faces[*j]) < -0.99).unwrap_or(i);
        let (a, b) = if low % 2 == 1 {
            (low, n + 1 - low)
        } else {
            (n + 1 - low, low)
        };
        (out[i], out[other]) = (a, b);
        low += 1;
    }
    if n == 10 {
        out.iter_mut().for_each(|x| *x %= 10);
    }
    out
}

/// How far the nearest edge is from the middle of a face.
fn to_edge(corners: &[V], middle: V, face: V) -> f64 {
    let a = unit(cross(
        face,
        if face[0].abs() < 0.8 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        },
    ));
    let b = cross(face, a);
    let angle = |c: &V| {
        let d = sub(*c, middle);
        dot(d, b).atan2(dot(d, a))
    };
    let mut round = corners.to_vec();
    round.sort_by(|p, q| angle(p).total_cmp(&angle(q)));
    let next = round.iter().cycle().skip(1);
    let far = |(p, q): (&V, &V)| len(cross(sub(*q, *p), sub(middle, *p))) / len(sub(*q, *p));
    round.iter().zip(next).map(far).fold(ANY, f64::min)
}

/// The turn that points `a` straight down.
fn down(a: V) -> [V; 4] {
    let (a, b) = (unit(a), [0.0, 0.0, -1.0]);
    let (v, c) = (cross(a, b), dot(a, b));
    if c < -0.999_999 {
        return [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [0.0; 3]];
    }
    // where each axis goes: x + v × x + v × (v × x) / (1 + c)
    let go = |i: usize| {
        let x: V = std::array::from_fn(|k| if k == i { 1.0 } else { 0.0 });
        let once = cross(v, x);
        add(add(x, once), times(cross(v, once), 1.0 / (1.0 + c)))
    };
    [go(0), go(1), go(2), [0.0; 3]]
}

pub fn dice(p: &P) -> Said<Build> {
    let kinds: Vec<usize> = if p.s("sides") == "set" {
        vec![4, 6, 8, 10, 12, 20]
    } else {
        vec![p.s("sides").parse().unwrap_or(6)]
    };
    let own: Option<Vec<&str>> =
        (!p.s("faces").trim().is_empty()).then(|| p.s("faces").split(',').map(str::trim).collect());
    if own.as_ref().is_some_and(|w| kinds != [6] || w.len() != 6) {
        return Err("your own faces need a six-sided die and exactly six words with commas between them".into());
    }
    let mut parts = vec![];
    for n in kinds {
        let points = corners(n);
        let blank = M::hull_points(&points);
        let (v, f) = blank.mesh();
        let mut faces: Vec<V> = vec![];
        for t in &f {
            let [a, b, c] = t.map(|i| v[i as usize]);
            let out = unit(cross(sub(b, a), sub(c, b)));
            if !faces.iter().any(|d| dot(out, *d) > 0.995) {
                faces.push(out);
            }
        }
        let off: Vec<f64> = faces
            .iter()
            .map(|d| points.iter().map(|p| dot(*p, *d)).fold(f64::NEG_INFINITY, f64::max))
            .collect();
        let k = p.n("size") / (off.iter().copied().fold(ANY, f64::min) * if n == 4 { 3.2 } else { 2.0 });
        let blank = blank.scale(k, k, k).simplify(1e-4);
        let mut ink = vec![];
        for ((d, o), number) in faces.iter().zip(&off).zip(numbering(&faces)) {
            let on: Vec<V> = points
                .iter()
                .filter(|p| (dot(**p, *d) - o).abs() < 1e-3)
                .map(|p| times(*p, k))
                .collect();
            let middle = times(on.iter().copied().fold([0.0; 3], add), 1.0 / on.len() as f64);
            let edge = to_edge(&on, middle, *d);
            if n == 4 {
                // read the number at the top corner: each face shows the three corners it touches
                for q in &on {
                    let u = unit(sub(*q, middle));
                    let which = points
                        .iter()
                        .position(|p| len(sub(times(*p, k), *q)) < 1e-6)
                        .unwrap_or(0)
                        + 1;
                    let t = p.text(&which.to_string(), edge * 0.55, ANY, ANY)?.ext_at(1.2, -0.6);
                    ink.push(t.moved(&[cross(u, *d), u, *d, add(middle, times(u, edge * 0.85))]));
                }
                continue;
            }
            let up = if n == 6 {
                let i = (largest(d.iter().map(|x| x.abs())) + 1) % 3;
                std::array::from_fn(|k| if k == i { 1.0 } else { 0.0 })
            } else {
                unit(sub(on[largest(on.iter().map(|c| len(sub(*c, middle))))], middle))
            };
            let mut words = own
                .as_ref()
                .map_or_else(|| number.to_string(), |w| w[number - 1].to_owned());
            if n > 8 && matches!(words.as_str(), "6" | "9") {
                words.push('.');
            }
            let tall = edge * if matches!(n, 6 | 8 | 12) { 0.95 } else { 0.8 };
            let t = p.text(&words, tall, edge * 1.45, edge * 1.3)?.ext_at(1.2, -0.6);
            ink.push(t.moved(&[cross(up, *d), up, *d, middle]));
        }
        let ink = join(ink) ^ blank.clone();
        // it sits on a face
        let rest = down(faces[largest(faces.iter().map(|d| -d[2]))]);
        let name = format!("{n}-sided die");
        parts.push(Part::new(
            &name,
            (blank - ink.clone()).moved(&rest),
            p.s("base_color"),
            &name,
        ));
        parts.push(Part::new(
            format!("numbers {n}"),
            ink.moved(&rest),
            p.s("ink_color"),
            &name,
        ));
    }
    Ok(Build::of(parts)
        .note(
            true,
            "The face on the plate needs a clean first layer to show its number.",
        )
        .note(
            true,
            "Use 100% infill for fairer rolls. Printed dice are fun but not casino fair.",
        ))
}

// ---- games

pub fn tic_tac_toe(p: &P) -> Said<Build> {
    let s = p.n("size");
    let cell = (s - 8.0) / 3.0;
    let mut board = soft(&rect(s, s, 6.0), 7.0, 1.0, false);
    for x in [-1.0, 0.0, 1.0] {
        for y in [-1.0, 0.0, 1.0] {
            board = board - bx(cell - 4.0, cell - 4.0, 9.0, 4.0).at(x * cell, y * cell, 3.0);
        }
    }
    let w = cell - 9.0;
    let piece = |kind: &str| -> Said<C> {
        Ok(match kind {
            "x" => {
                let bar = rect(w * 1.1, w * 0.28, w * 0.1);
                bar.turn(45.0) + bar.turn(-45.0)
            }
            "o" => circle(w * 0.95) - circle(w * 0.45),
            _ => fitted(kind, w, w)?,
        })
    };
    let mut parts = vec![Part::new("board", board, p.s("base_color"), "board")];
    for (kind, color, which) in [("piece_a", "a_color", "first"), ("piece_b", "b_color", "second")] {
        let one = soft(&piece(p.s(kind))?, 7.0, 1.2, false);
        for i in 1..6 {
            parts.push(Part::new(
                format!("{which} piece"),
                one.clone(),
                p.s(color),
                format!("{which} piece {i}"),
            ));
        }
    }
    Ok(Build::of(parts))
}

type Cell = (i64, i64);

pub fn maze_box(p: &P) -> Said<Build> {
    let mut chance = Dice::new(p.whole("seed") as u32);
    let (inside, high, fit) = (p.n("inside"), p.n("height"), p.n("fit"));
    let (deep, t) = (2.0, 1.6);
    let core = inside + 2.0 * t + 2.0 * deep; // outer width of the tube that carries the maze
    let cols = ((PI * core / 9.5) as i64 / 2 * 2).max(8);
    let rows = (((high - 8.0) / 9.0) as i64)
        .min(2 + 2 * p.whole("level") as i64)
        .max(4);
    let pitch = ((high - 8.0) / rows as f64).min(9.5);
    // carve a maze on a cylinder by a random walk that never makes loops
    let (mut seen, mut stack) = (HashSet::from([(0, 0)]), vec![(0_i64, 0_i64)]);
    let (mut links, mut parent): (Vec<(Cell, Cell)>, HashMap<Cell, Cell>) = (vec![], HashMap::new());
    while let Some(&(c, r)) = stack.last() {
        let near = [
            ((c + 1).rem_euclid(cols), r),
            ((c - 1).rem_euclid(cols), r),
            (c, r - 1),
            (c, r + 1),
        ];
        let near: Vec<Cell> = near
            .into_iter()
            .filter(|q| (0..rows).contains(&q.1) && !seen.contains(q))
            .collect();
        if near.is_empty() {
            stack.pop();
            continue;
        }
        let q = near[chance.below(near.len() as u32) as usize];
        seen.insert(q);
        parent.insert(q, (c, r));
        links.push(((c, r), q));
        stack.push(q);
    }
    let way = |q: Cell| std::iter::successors(Some(q), |q| parent.get(q).copied()).collect::<Vec<_>>();
    let mut exit = (0, rows - 1);
    for c in 1..cols {
        if way((c, rows - 1)).len() > way(exit).len() {
            exit = (c, rows - 1);
        }
    }
    let h = high + t;
    let height = |r: i64| 6.0 + 3.5 + pitch * r as f64;
    // sloped groove walls print without support and guide the pin
    let (w0, w1, r) = (1.8, 3.4, core / 2.0);
    let cutter = M::hull(&[
        bx(w0, 0.02, w0, 0.0).at(0.0, -r + deep, -w0 / 2.0),
        bx(w1 + 0.8, 0.02, w1 + 1.6, 0.0).at(0.0, -r - 0.3, -(w1 + 1.6) / 2.0),
    ]);
    let step = 360.0 / cols as f64;
    let cut = |along: f64, z: f64| cutter.turn(0.0, 0.0, step * along).up(z);
    let mut grooves = vec![M::hull(&[
        cut(exit.0 as f64, height(rows - 1)),
        cut(exit.0 as f64, h + 5.0),
    ])];
    for ((a, ra), (b, rb)) in links {
        let on: Vec<M> = if ra == rb {
            let d = if (b - a).rem_euclid(cols) == 1 { 1.0 } else { -1.0 };
            steps(0.0, 1.0, 5)
                .iter()
                .map(|s| cut(a as f64 + d * s, height(ra)))
                .collect()
        } else {
            vec![cut(a as f64, height(ra)), cut(a as f64, height(rb))]
        };
        grooves.extend(on.windows(2).map(M::hull));
    }
    let wide = core + 2.0 * fit + 2.0 * 2.4;
    let tube = prism(8, wide + 1.0, 6.0) + cyl(core, h) - cyl(inside, h).up(t) - join(grooves);
    let sleeve = prism(8, wide + 1.0, h - 6.0 + 2.4) - cyl(core + 2.0 * fit, 999.0).up(2.0);
    // the pin sits near the sleeve's mouth and ends up in the maze's first square when closed
    let z = h - 6.0 + 2.4 - (height(0) - 6.0) - 0.2;
    let pin = M::hull(&[
        bx(1.2, 0.02, 1.2, 0.0).at(0.0, -r + 1.5, -0.6),
        bx(3.4, 0.02, 4.2, 0.0).at(0.0, -r - fit - 0.4, -2.1),
    ]);
    let (base, second) = (p.s("base_color"), p.s("ink_color"));
    let mut parts = vec![
        Part::new("maze", tube, base, "maze"),
        Part::new("sleeve", sleeve + pin.up(z), second, "sleeve"),
    ];
    let mut path = way(exit);
    let moves = path.len() - 1;
    if p.on("hint") {
        path.reverse();
        let (s, half) = (5.0, cols / 2);
        let mut on = vec![(0.0, 0.0)];
        for w in path.windows(2) {
            let d = (w[1].0 - w[0].0 + half).rem_euclid(cols) - half;
            on.push((on[on.len() - 1].0 + d as f64 * s, w[1].1 as f64 * s));
        }
        let dot = |q: (f64, f64)| circle_of(1.0, 8).at(q.0, q.1);
        let end = on[on.len() - 1];
        let mut ink = vec![circle(3.0), circle_of(2.4, 3).turn(90.0).at(end.0, end.1 + 2.5)];
        ink.extend(on.windows(2).map(|w| C::hull(&[dot(w[0]), dot(w[1])])));
        let ink = join_flat(ink).center();
        let (w, tall) = ink.size();
        parts.push(Part::new(
            "hint card",
            bx(w + 10.0, tall + 10.0, 1.6, 2.0),
            base,
            "hint card",
        ));
        parts.push(Part::new("hint", ink.ext_at(0.6, 1.6), second, "hint card"));
    }
    Ok(Build::of(parts)
        .note(true, format!("The way out takes {moves} moves."))
        .note(
            true,
            "Put the gift in the tube, line the pin up with the open groove at the top, and work it down to close it.",
        )
        .note(
            true,
            "The hint card shows the way from the dot (closed) to the triangle (open).",
        ))
}

pub fn marble_run(p: &P) -> Said<Build> {
    let (m, long, post) = (p.n("marble"), p.n("length"), p.n("post_height"));
    let (w, t) = (m + 3.0, 2.4);
    let side = rect(w + 2.0 * t, m * 0.72 + t, 1.5).at(0.0, (m * 0.72 + t) / 2.0)
        - circle(w).at(0.0, t + w / 2.0)
        - rect(w, 99.0, 0.0).at(0.0, t + w / 2.0 + 49.5);
    let plug = 12.0; // every post top and track end shares this round plug size
    let hole = cyl(plug + 0.5, 5.0).up(-0.01);
    let (track, second) = (p.s("base_color"), p.s("ink_color"));
    let mut straight = side.ext(long).along_x().at(-long / 2.0, 0.0, 5.2) + bx(long, plug + 2.0 * t, 5.4, 0.0);
    for x in [-long / 2.0 + 10.0, long / 2.0 - 10.0] {
        straight = straight - hole.at(x, 0.0, 0.0);
    }
    let r = w * 1.6;
    let mut curve = side.at(r, 0.0).revolve(90.0).up(5.2) + rect(plug + 2.0 * t, 5.4, 0.0).at(r, 2.7).revolve(90.0);
    for a in [18_f64, 72.0].map(f64::to_radians) {
        curve = curve - hole.at(r * a.cos(), r * a.sin(), 0.0);
    }
    let (d, h) = (m * 5.0, m * 1.7);
    let bowl = cone(m + 4.0 + 2.0 * t, h, d + 2.0 * t) - cone(m + 4.0, h + 0.02, d).up(-0.01);
    let leg = bx(t + 1.0, plug, h + 20.0, 0.0).at(d * 0.36, 0.0, -20.0);
    let legs = join(polar(&leg, 3)) - cone(m + 4.0, h + 0.02, d) - cyl(m + 4.0, 60.0).up(-40.0);
    let funnel = bowl + legs;
    let stand = join([
        cyl(34.0, 3.0),
        cyl(plug + 4.0, post),
        cone(plug, 5.0, plug - 0.6).up(post - 0.01),
    ]);
    let stand = stand - cyl(plug + 0.5, 5.4).up(-0.01);
    let mut parts = vec![];
    let all = [
        ("straight", straight, track),
        ("curve", curve, track),
        ("funnel", funnel, track),
        ("post", stand, second),
    ];
    for (name, solid, color) in all {
        for i in 0..p.whole(&format!("{name}s")) {
            parts.push(Part::new(name, solid.clone(), color, format!("{name} {}", i + 1)));
        }
    }
    if parts.is_empty() {
        return Err("choose at least one piece".into());
    }
    Ok(Build::of(parts)
        .note(true, "Posts stack on each other. Make each track end a little lower than the start, about 5 mm for every 100 mm.")
        .warn(true, "Marbles are a choking hazard for children under three."))
}

pub fn fidget_slider(p: &P) -> Said<Build> {
    let (long, w, magnet, deep, fit) = (
        p.n("length"),
        p.n("width"),
        p.n("magnet"),
        p.n("magnet_depth"),
        p.n("fit"),
    );
    if magnet * 3.0 + 8.0 > long || magnet + 8.0 > w {
        return Err("those magnets are too big for this slider".into());
    }
    let (base, rail) = (deep + 2.0, 3.2);
    let (x, out) = (w * 0.28, rail * 0.5);
    let dove = poly(&[(-x, 0.0), (x, 0.0), (x + out, rail), (-x - out, rail)]);
    let r = (w * 0.25).min(6.0);
    let runner = dove.ext(long).along_x().at(-long / 2.0, 0.0, base - 0.8) ^ bx(long, w, 99.0, r);
    let mut low = soft(&rect(long, w, r), base, 0.8, true) + runner;
    let high = rail + deep + 1.6;
    let slot = dove.grow(fit).ext(long + 2.0).along_x().turn(180.0, 0.0, 0.0);
    let mut top = soft(&rect(long, w, r), high, 0.8, true)
        - slot.at(-long / 2.0 - 1.0, 0.0, high + 0.8 - fit)
        - bx(long + 2.0, w * 0.56, 9.0, 0.0).up(high - 0.9);
    let pocket = |z: f64| join([-long * 0.3, 0.0, long * 0.3].map(|x| cyl(magnet + 0.15, deep + 0.15).at(x, 0.0, z)));
    low = low - pocket(base - 0.8 + rail - deep - 0.1);
    top = top - pocket(high + 0.8 - 2.0 * fit - rail - deep - 0.1);
    let mut ink = None;
    if !p.s("text").trim().is_empty() {
        let t = p.text(p.s("text"), w * 0.4, long * 0.8, w * 0.6)?.mirror().ext(0.4);
        top = top - t.clone();
        ink = Some(Part::new("lettering", t, p.s("base_color"), "top half"));
    }
    let halves = [
        Part::new("bottom half", low, p.s("base_color"), "bottom half"),
        Part::new("top half", top, p.s("ink_color"), "top half"),
    ];
    Ok(Build::of(halves.into_iter().chain(ink).collect())
        .note(
            true,
            "You need six round magnets. Glue three in each half and check they attract before the glue sets.",
        )
        .note(true, "Slide the halves together from the end.")
        .warn(
            true,
            "Keep small magnets away from children. Swallowed magnets are very dangerous.",
        ))
}

pub fn turtle(p: &P) -> Said<Build> {
    let k = p.n("size") / 80.0;
    let words = p.s("text");
    let wants = !words.trim().is_empty();
    let round = ball(1.0, 64);
    let egg = |size: V, at: V| round.scale(size[0], size[1], size[2]).at(at[0], at[1], at[2]);
    let low = [0.0, 0.0, 8.0];
    let feet = [(17.0, 18.0), (-16.0, 18.0)]
        .into_iter()
        .flat_map(|(x, y)| [-1.0, 1.0].map(|s| egg([18.0, 14.0, 13.0], [x, s * y, 5.5])));
    let body = [
        egg([46.0, 42.0, 18.0], low),
        egg([24.0, 22.0, 22.0], [31.0, 0.0, 15.0]),
        egg([10.0, 5.0, 5.0], [-26.0, 0.0, 6.0]),
        cyl(14.0, 14.0).at(22.0, 0.0, 0.0),
    ];
    let body = join(body.into_iter().chain(feet));
    let mut shell = egg([50.0, 46.0, 46.0], low).above(8.0) + cone(50.0, 3.0, 47.0).up(6.5).scale(1.0, 0.93, 1.0);
    let cut = match p.s("pattern") {
        "hexagons" => {
            let whole = shape("hexagon", 11.0, None, None)?;
            let ring = whole.clone() - whole.grow(-0.9);
            let all = (-3..4).flat_map(|i: i32| (-3..4).map(move |j: i32| (i, j)));
            let all = all.map(|(i, j)| {
                (
                    f64::from(i) * 9.6,
                    f64::from(j) * 11.0 + f64::from(i.rem_euclid(2)) * 5.5,
                )
            });
            Some(
                join_flat(
                    all.filter(|(x, y)| x.hypot(*y) > 9.0 || !wants)
                        .map(|(x, y)| ring.at(x, y)),
                )
                .ext(60.0),
            )
        }
        "ball_seams" => {
            let seam = (circle_of(52.0, 128) - circle_of(50.4, 128)).ext(60.0);
            Some(seam.at(-34.0, 0.0, 0.0) + seam.at(34.0, 0.0, 0.0))
        }
        _ => None,
    };
    if let Some(cut) = cut {
        shell = shell - (cut - egg([48.6, 44.6, 44.6], low));
    }
    let mut body = body - shell.clone();
    let mut ink = None;
    if wants {
        let t = p.text(words, 15.0, 26.0, 17.0)?.turn(-90.0).ext(60.0);
        let t = ((t ^ egg([51.6, 47.6, 47.6], low)) - egg([49.0, 45.0, 45.0], low)).above(12.0);
        shell = shell - t.clone();
        ink = Some(Part::new("lettering", t, p.s("ink_color"), "main"));
    }
    let eyes = join([-1.0, 1.0].map(|s| egg([4.6, 4.6, 5.2], [39.5, s * 5.6, 19.0])));
    body = body - eyes.clone();
    let parts = [
        Part::new("body", body, p.s("base_color"), "main"),
        Part::new("shell", shell, p.s("shell_color"), "main"),
    ];
    let mut parts: Vec<Part> = parts
        .into_iter()
        .chain(ink)
        .chain([Part::new("eyes", eyes, "#111111", "main")])
        .collect();
    for q in &mut parts {
        q.solid = q.solid.above(0.0).scale(k, k, k);
    }
    Ok(Build::of(parts))
}

/// (how high, how wide) up the side of each bottle
fn bottle(style: &str) -> Vec<(f64, f64)> {
    let neck = [(0.68, 0.12), (0.90, 0.12), (0.92, 0.15), (1.0, 0.15)];
    let mut side = match style {
        "round" => vec![
            (0.0, 0.20),
            (0.06, 0.30),
            (0.18, 0.39),
            (0.30, 0.42),
            (0.42, 0.39),
            (0.54, 0.28),
            (0.62, 0.17),
        ],
        "cone" => vec![(0.0, 0.38), (0.05, 0.42), (0.12, 0.41), (0.62, 0.15)],
        "tall" => vec![(0.0, 0.20), (0.04, 0.23), (0.60, 0.23), (0.68, 0.20), (0.75, 0.12)],
        _ => vec![(0.0, 0.22), (0.10, 0.34), (0.34, 0.42), (0.50, 0.34), (0.64, 0.16)],
    };
    side.extend(neck.iter().filter(|n| style != "tall" || n.0 > 0.7));
    side
}

pub fn potion_bottle(p: &P) -> Said<Build> {
    let (h, t, style) = (p.n("height"), p.n("wall"), p.s("style"));
    let (zs, rs): (Vec<f64>, Vec<f64>) = bottle(style).into_iter().unzip();
    let curved = matches!(style, "round" | "tall").then(|| Smooth::through(&zs, &rs));
    let side = |u: f64| match &curved {
        Some(c) => c.at(u.clamp(0.0, 1.0)),
        None => between(u.clamp(0.0, 1.0), &zs, &rs),
    };
    let mut us: Vec<f64> = steps(0.0, 1.0, 90).into_iter().chain(zs.iter().copied()).collect();
    us.sort_by(f64::total_cmp);
    us.dedup();
    let flat = style == "faceted";
    let row = |r: f64| vec![r; if flat { 8 } else { 96 }];
    let body = turned(
        &us.iter().map(|u| row(side(*u) * h)).collect::<Vec<_>>(),
        &us.iter().map(|u| u * h).collect::<Vec<_>>(),
    )?;
    let up: Vec<f64> = [t / h]
        .into_iter()
        .chain(us.iter().copied().filter(|u| *u > t / h))
        .chain([1.001])
        .collect();
    let (z, r): (Vec<f64>, Vec<f64>) = up.iter().map(|u| (u * h, side(*u) * h)).unzip();
    let thin = |(r, slope): (&f64, f64)| row((r - t * (1.0 + slope * slope).sqrt().clamp(1.0, 1.8)).max(2.0));
    let mut body = body - turned(&r.iter().zip(slopes(&r, &z)).map(thin).collect::<Vec<_>>(), &z)?;
    let neck = 2.0 * (0.12 * h - t);
    let cork = cyl(neck * 1.5, h * 0.07) + cone(neck * 0.97, h * 0.11, neck * 0.9).up(h * 0.07 - 0.01);
    let mut label = None;
    if !p.s("text").trim().is_empty() {
        let r = side(0.3) * h;
        let words = p.text(p.s("text"), h * 0.11, r * if flat { 0.62 } else { 1.5 }, ANY)?;
        let plate = backing(&words, 2.2);
        let (tag, ink) = if flat {
            // one flat face looks forward and carries the label
            body = body.turn(0.0, 0.0, 22.5);
            let out = r * (PI / 8.0).cos();
            let put = |c: &C, thick: f64, y: f64| c.ext(thick).stand().at(0.0, -y, 0.3 * h);
            (put(&plate, 3.0, out - 1.6), put(&words, 1.6, out + 0.6))
        } else {
            let wrap = |c: &C, thick: f64, more: f64| c.ext(thick).wrap(|y| side(0.3 + y / h) * h + more).up(0.3 * h);
            (wrap(&plate, 1.4, -0.7), wrap(&words, 1.6, 0.1))
        };
        body = body + tag - ink.clone();
        label = Some(Part::new("label", ink, p.s("ink_color"), "bottle"));
    }
    let parts = [
        Part::new("bottle", body, p.s("base_color"), "bottle"),
        Part::new("stopper", cork, p.s("cork_color"), "stopper"),
    ];
    Ok(Build::of(parts.into_iter().chain(label).collect())
        .note(true, "Clear PETG with a small LED inside looks good.")
        .warn(true, "This is a prop. It is not safe for drinks."))
}

pub fn jigsaw(p: &P) -> Said<Build> {
    let w = p.n("width");
    let (nx, ny) = (p.whole("columns"), p.whole("rows"));
    let (h, areas) = if !p.s("image").is_empty() {
        let im = Photo::open(p.s("image"), 600)?;
        let k = w / im.wide as f64;
        let areas = color_areas(&im, &Grid::of(&im, |_| true), p.whole("colors"), k);
        (w * im.high as f64 / im.wide as f64, areas)
    } else if !p.s("text").trim().is_empty() {
        let h = w * ny as f64 / nx as f64;
        let words = p.text(p.s("text"), h, w * 0.85, h * 0.75)?;
        (h, vec![(p.s("ink_color").to_string(), words)])
    } else {
        return Err("add a picture, or type some words to use instead".into());
    };
    let mut dice = Dice::new(p.whole("seed") as u32);
    let (cw, ch) = (w / nx as f64, h / ny as f64);
    let r = cw.min(ch);
    if r < 14.0 {
        return Err("those pieces are too small; use fewer pieces or a bigger puzzle".into());
    }
    let neck = [
        (-r * 0.1, -0.5),
        (r * 0.1, -0.5),
        (r * 0.075, r * 0.1),
        (-r * 0.075, r * 0.1),
    ];
    let knob = circle_of(r * 0.26, 32).at(0.0, r * 0.15) + poly(&neck);
    let mid = |i: usize, j: usize| (-w / 2.0 + cw * (i as f64 + 0.5), -h / 2.0 + ch * (j as f64 + 0.5));
    let mut cells: Vec<C> = (0..nx * ny)
        .map(|k| mid(k / ny, k % ny))
        .map(|(x, y)| rect(cw, ch, 0.0).at(x, y))
        .collect();
    for i in 0..nx {
        for j in 0..ny {
            for beside in [true, false] {
                let (i2, j2) = if beside { (i + 1, j) } else { (i, j + 1) };
                if i2 >= nx || j2 >= ny {
                    continue;
                }
                let (this, next) = (i * ny + j, i2 * ny + j2);
                let mine = dice.one() < 0.5;
                let along = dice.between(-0.1, 0.1);
                let (x, y) = mid(i, j);
                let (x, y) = if beside {
                    (x + cw / 2.0, y + along * ch)
                } else {
                    (x + along * cw, y + ch / 2.0)
                };
                let turn = if beside { -90.0 } else { 0.0 } + if mine { 0.0 } else { 180.0 };
                let q = knob.turn(turn).at(x, y);
                let (a, b) = if mine { (this, next) } else { (next, this) };
                cells[a] = cells[a].clone() + q.clone();
                cells[b] = cells[b].clone() - q;
            }
        }
    }
    let (thick, mut parts) = (p.n("thickness"), vec![]);
    for (k, c) in cells.iter().enumerate() {
        let c = c.grow(-p.n("gap") / 2.0);
        let name = format!("piece {}-{}", k % ny + 1, k / ny + 1);
        parts.push(Part::new(&name, c.ext(thick), p.s("base_color"), "puzzle"));
        for (n, (color, a)) in areas.iter().enumerate() {
            let s = (c.clone() ^ a.clone()).ext_at(0.8, thick);
            parts.push(Part::new(format!("{name} color {}", n + 1), s, color, "puzzle"));
        }
    }
    if p.on("tray") {
        let tray = bx(w + 12.0, h + 12.0, thick + 3.0, 4.0) - bx(w + 1.0, h + 1.0, 99.0, 0.3).up(1.6);
        parts.push(Part::new("tray", tray, p.s("ink_color"), "tray"));
    }
    Ok(Build::of(parts).note(
        true,
        "The pieces print in place with small gaps. Flex the sheet to free them.",
    ))
}

pub fn clicker(p: &P) -> Said<Build> {
    let a = sized(p)?;
    let t = p.n("thickness").max(2.4);
    let [x0, y0, x1, y1] = a.plate.bounds();
    let mut parts = vec![Part::new("cap", a.plate.ext(t), p.s("base_color"), "cap")];
    parts.extend(a.on(p, t, "cap"));
    // the socket for a standard cross-shaped (MX style) switch is glued to the cap, so the picture prints facing up
    let stem = p.n("stem");
    let cross = rect(4.1 + stem, 1.25 + stem, 0.0) + rect(1.25 + stem, 4.1 + stem, 0.0);
    let stem = bx(13.0, 13.0, 1.6, 2.0) + cyl(6.4, 5.4) - cross.ext_at(4.0, 1.6);
    let outer = if p.s("holder") == "desk" {
        let small = a.plate.at(-(x0 + x1) / 2.0, -(y0 + y1) / 2.0).scale(0.72, 0.72);
        C::hull(&[rect(19.0, 19.0, 3.0), small])
    } else {
        rect(19.5, 19.5, 3.0)
    };
    let high = 12.0;
    let mut body = soft(&outer, high, 1.0, false)
        - bx(14.0, 14.0, 99.0, 0.3).up(high - 5.01)
        - bx(15.2, 15.2, high - 3.5, 1.0).up(2.0);
    if p.s("holder") == "keychain" {
        let (add, cut) = loop_at(&outer, 5.0, false, 2.4);
        body = body + (add - outer).ext(4.0) - cut.ext_at(99.0, -1.0);
    }
    parts.push(Part::new("stem", stem, p.s("base_color"), "stem"));
    parts.push(Part::new("holder", body, p.s("ink_color"), "holder"));
    Ok(Build::of(parts)
        .note(
            true,
            "You need one MX style keyboard switch. Press it into the holder until it snaps.",
        )
        .note(
            true,
            "Glue the stem to the middle of the picture's back, then push it onto the switch.",
        ))
}

pub fn flexi(p: &P) -> Said<Build> {
    let long = p.n("length");
    let (picture, words) = (!p.s("image").is_empty(), !p.s("text").trim().is_empty());
    let c = if picture {
        trace_as(&subject(&Photo::open(p.s("image"), 700)?)?, 0.2, 2.0, 0.08)
            .fill()
            .fit(long)
    } else if words {
        backing(
            &p.text(p.s("text"), 40.0, f64::INFINITY, f64::INFINITY)?.fit(long - 6.0),
            3.0,
        )
    } else if p.s("shape") == "snake" {
        let xs = steps(-long / 2.0, long / 2.0, 80);
        let at = [-0.5, -0.42, -0.3, -0.2, 0.1, 0.5].map(|k| k * long);
        let wide = [0.035, 0.075, 0.07, 0.05, 0.055, 0.025].map(|k| k * long);
        let half = |x: &f64| between(*x, &at, &wide);
        let top = xs.iter().map(|x| (*x, half(x)));
        let bottom = xs.iter().rev().map(|x| (*x, -half(x)));
        poly(&top.chain(bottom).collect::<Vec<_>>())
    } else {
        let c = shape(p.s("shape"), long, Some(long), None)?;
        if p.s("shape") == "leaf" { c.turn(90.0) } else { c }.fit(long)
    };
    let c = c
        .grow(-0.8)
        .grow(0.8)
        .pieces()
        .into_iter()
        .reduce(|a, b| if b.area() > a.area() { b } else { a })
        .ok_or("that shape is too thin for joints")?;
    let [x0, _, x1, _] = c.bounds();
    let solid = soft(&c, p.n("thickness"), 1.4, false);
    let high = solid.top();
    let mut made = jointed(p, &solid, (x0, x1), high, None)?;
    if p.on("face") && !picture && !words {
        let x = x0 + (x1 - x0) * 0.07;
        let band = c ^ rect(0.2, 9999.0, 0.0).at(x, 0.0);
        if !band.is_empty() {
            let [_, y0, _, y1] = band.bounds();
            for s in [-1.0, 1.0] {
                let y = (y0 + y1) / 2.0 + s * ((y1 - y0) * 0.22).min(5.0);
                let eye = cyl(2.6, 1.2).at(x + 1.5, y, high - 0.6);
                made.parts[0].solid = made.parts[0].solid.clone() - eye.clone();
                made.parts.push(Part::new("eye", eye, p.s("ink_color"), "main"));
            }
        }
    }
    Ok(made)
}

/// Cuts along x and puts a captive hinge, printed in place, at every cut. Sockets stay inside `keep`.
pub fn jointed(p: &P, solid: &M, (x0, x1): (f64, f64), high: f64, keep: Option<&M>) -> Said<Build> {
    let (n, g, t) = (p.whole("joints"), p.n("gap"), high);
    let (mut body, mut adds) = (solid.clone(), vec![]);
    for x in &steps(x0, x1, n + 2)[1..=n] {
        let band = solid.slice(t / 2.0) ^ rect(0.2, 9999.0, 0.0).at(*x, 0.0);
        let widest = band
            .pieces()
            .into_iter()
            .reduce(|a, b| if b.area() > a.area() { b } else { a });
        let [_, y0, _, y1] = widest
            .ok_or("a joint landed in empty space; change the number of joints")?
            .bounds();
        let (y, wide) = ((y0 + y1) / 2.0, y1 - y0);
        let r = (t * 0.33).clamp(2.6, 5.0).min(wide / 4.4);
        if r < 1.9 {
            return Err("the model is too narrow for a joint there; use fewer joints or a bigger model".into());
        }
        let gap = 2.0 * r * 0.55 + 1.2;
        // clear a slot right across, then rebuild a round-headed tongue in a round socket
        body = body - bx(gap, 9999.0, t * 3.0, 0.0).at(*x, 0.0, -t);
        let neck = r * 0.8;
        let sx = x + gap / 2.0 + r * 0.9;
        let from = x - gap / 2.0;
        let tongue = spindle(r, t, 0.0).at(sx, y, 0.0)
            + bx(sx - from + 1.2, neck, t * 0.5, 0.0).at((sx + from) / 2.0 - 0.6, y, t * 0.25);
        let (far, side) = (-(r * 0.9 + gap * 0.6), neck / 2.0 + g);
        let swing = poly(&[
            (0.0, side),
            (far, side + r * 0.33),
            (far, -side - r * 0.33),
            (0.0, -side),
        ])
        .ext_at(t * 0.5 + 2.0 * g, t * 0.25 - g)
        .at(sx, y, 0.0);
        let need = circle(2.0 * r + 2.0 * g + 3.2).ext(t).at(sx, y, 0.0)
            ^ bx(9999.0, 9999.0, 9999.0, 0.0).at(x + gap / 2.0 + 4999.5, 0.0, -1.0);
        adds.push((need, spindle(r + g, t, g).at(sx, y, 0.0) + swing, tongue));
    }
    let mut tongues = vec![];
    for (need, socket, tongue) in adds {
        let need = match keep {
            Some(k) => need ^ k.clone(),
            None => need,
        };
        body = body + need - socket;
        tongues.push(tongue);
    }
    let body = join([body].into_iter().chain(tongues));
    let bits = body.split();
    let big: Vec<M> = bits.iter().filter(|b| b.volume() > 20.0).cloned().collect();
    let moving = big.len();
    let body = join(if big.is_empty() { bits } else { big });
    Ok(Build::of(vec![Part::new("body", body, p.s("base_color"), "main")])
        .note(true, "Print it flat with no supports. Bend each joint gently once it is cool.")
        .note(true, "If the joints fuse, raise the joint gap by 0.05 mm.")
        .warn(
            moving != n + 1,
            format!(
                "This made {moving} moving pieces instead of {}. Check the preview, and change the number of joints if some look loose.",
                n + 1
            ),
        ))
}

/// A double cone: wide in the middle so it can't fall out, narrow at both ends so it prints without support.
fn spindle(r: f64, high: f64, g: f64) -> M {
    let a = r * 0.62 + g * 0.4;
    let e = if g > 0.0 { 0.01 } else { 0.0 };
    let half = high * 0.5;
    cone(2.0 * a, half + e, 2.0 * r).up(-e) + cone(2.0 * r, half + e, 2.0 * a).up(half)
}
