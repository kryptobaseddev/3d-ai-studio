//! Flat outlines: rounded rectangles, stars, hulls of circles, lettering. Curves stay curves.
use springrep::math::Vec2;
use springrep::profile::region::Region;
use springrep::profile::{NamedSegment, Profile, ProfileLoop, Segment};
use std::f64::consts::{PI, TAU};

pub type R<T> = Result<T, String>;
/// A round corner: center x, centre y, radius. A sharp corner has radius 0.
pub type Corner = (f64, f64, f64);

pub fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn line(a: Vec2, b: Vec2) -> Segment {
    Segment::Line { a, b }
}

fn outline(segments: Vec<Segment>) -> Profile {
    Profile::outline(segments.into_iter().enumerate().map(|(i, s)| NamedSegment::new(s, format!("e{i}"))).collect())
}

pub fn rect(w: f64, d: f64, r: f64) -> Vec<Corner> {
    let r = r.min(w / 2.0 - 0.01).min(d / 2.0 - 0.01);
    let r = if r <= 0.01 { 0.0 } else { r };
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| (x * (w / 2.0 - r), y * (d / 2.0 - r), r)).to_vec()
}

/// The outline a rubber band makes round some circles and points: true arcs joined by straight tangents.
pub fn band(corners: &[Corner]) -> R<Profile> {
    // Which circles the band touches, and in what order, seen from every direction.
    let reach = |c: &Corner, a: f64| c.0 * a.cos() + c.1 * a.sin() + c.2;
    let mut order: Vec<Corner> = vec![];
    for i in 0..720 {
        let a = TAU * (i as f64 + 0.37) / 720.0;
        let far = corners.iter().max_by(|p, q| reach(p, a).total_cmp(&reach(q, a))).ok_or("nothing to put a band round")?;
        if order.last() != Some(far) {
            order.push(*far);
        }
    }
    if order.len() > 1 && order.first() == order.last() {
        order.pop();
    }
    if order.len() == 1 {
        let (x, y, r) = order[0];
        return if r > 0.0 { Ok(Profile::circle(v(x, y), 2.0 * r)) } else { Err("a shape came out as a single point".into()) };
    }
    // the direction in which the band leaves p for q, both to its left
    let lean = |p: Corner, q: Corner| {
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        dy.atan2(dx) - PI / 2.0 + ((p.2 - q.2) / dx.hypot(dy)).clamp(-1.0, 1.0).asin()
    };
    let at = |c: Corner, a: f64| v(c.0 + c.2 * a.cos(), c.1 + c.2 * a.sin());
    let n = order.len();
    let mut out = vec![];
    for i in 0..n {
        let (before, c, next) = (order[(i + n - 1) % n], order[i], order[(i + 1) % n]);
        let (from, to) = (lean(before, c), lean(c, next));
        let sweep = (to - from).rem_euclid(TAU);
        if c.2 > 0.0 && sweep > 1e-9 && sweep < TAU - 1e-9 {
            out.push(Segment::Arc { center: v(c.0, c.1), radius: c.2, start: from, sweep });
        }
        out.push(line(at(c, to), at(next, to)));
    }
    Ok(outline(out))
}

pub fn polygon(points: &[(f64, f64)]) -> Profile {
    let n = points.len();
    let area: f64 = (0..n).map(|i| points[i].0 * points[(i + 1) % n].1 - points[(i + 1) % n].0 * points[i].1).sum();
    let mut p: Vec<Vec2> = points.iter().map(|p| v(p.0, p.1)).collect();
    if area < 0.0 {
        p.reverse();
    }
    p.dedup_by(|a, b| (*a - *b).norm() < 1e-7);
    if p.len() > 1 && (p[0] - p[p.len() - 1]).norm() < 1e-7 {
        p.pop();
    }
    outline((0..p.len()).map(|i| line(p[i], p[(i + 1) % p.len()])).collect())
}

/// A polygon with every corner rounded, inside and outside ones. Short edges get as much as fits.
pub fn softened(points: &[(f64, f64)], by: f64) -> R<Profile> {
    let sharp = polygon(points);
    let p: Vec<Vec2> = sharp.loops[0].segments.iter().map(|s| s.segment.start()).collect();
    let n = p.len();
    // how far along its edges the rounding of corner i reaches, for each mm of radius
    let reach: Vec<f64> = (0..n).map(|i| {
        let (a, b) = (p[i] - p[(i + n - 1) % n], p[(i + 1) % n] - p[i]);
        (a.cross(b).atan2(a.dot(b)) / 2.0).tan().abs()
    }).collect();
    let r = |i: usize| {
        let (h, j) = ((i + n - 1) % n, (i + 1) % n);
        let fits = |a: usize, b: usize| p[a].dist(p[b]) * 0.999 / (reach[a] + reach[b]).max(1e-9);
        by.min(fits(h, i)).min(fits(i, j))
    };
    let mut out = vec![];
    let mut from = None;
    let mut first = p[0];
    for i in 0..=n {
        let i = i % n;
        let (u, w) = (p[i] - p[(i + n - 1) % n], p[(i + 1) % n] - p[i]);
        let (u, w) = (u * (1.0 / u.norm()), w * (1.0 / w.norm()));
        let angle = u.cross(w).atan2(u.dot(w));
        let (rad, cut) = (r(i), r(i) * reach[i]);
        let (a, b) = (p[i] - u * cut, p[i] + w * cut);
        if let Some(f) = from {
            out.push(line(f, if i == 0 { first } else { a }));
        } else {
            first = a;
        }
        if i == 0 && from.is_some() {
            break;
        }
        if angle.abs() > 1e-6 {
            let c = a + v(-u.y, u.x) * (rad * angle.signum());
            let out_way = a - c;
            out.push(Segment::Arc { center: c, radius: rad, start: out_way.y.atan2(out_way.x), sweep: angle });
        }
        from = Some(b);
    }
    Ok(outline(out))
}

fn turn(n: usize, f: impl Fn(usize) -> f64, start: f64) -> Vec<(f64, f64)> {
    (0..n).map(|i| (f(i), start + TAU * i as f64 / n as f64)).map(|(r, a)| (r * a.cos(), r * a.sin())).collect()
}

/// A named outline, filled to w x d. The same shapes as shapes.py; some are left for later.
pub fn named(kind: &str, w: f64, d: Option<f64>) -> R<Profile> {
    let h = d.unwrap_or(w);
    let fitted = |p: Vec<(f64, f64)>, soft: f64| {
        let ends = |f: fn(&(f64, f64)) -> f64| p.iter().map(f).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        let ((x0, x1), (y0, y1)) = (ends(|p| p.0), ends(|p| p.1));
        let k = (w / (x1 - x0 + 2.0 * soft)).min(h / (y1 - y0 + 2.0 * soft));
        let q = polygon(&p.iter().map(|p| ((p.0 - (x0 + x1) / 2.0) * k, (p.1 - (y0 + y1) / 2.0) * k)).collect::<Vec<_>>());
        if soft == 0.0 {
            return Ok(q);
        }
        let grown = Region::of(&q).and_then(|r| r.offset(soft * k)).and_then(|r| r.profiles()).map_err(|e| e.to_string())?;
        grown.into_iter().next().ok_or("an outline came out empty".to_string())
    };
    match kind {
        "circle" if h == w => Ok(Profile::circle(v(0.0, 0.0), w)),
        "square" => band(&rect(w, h, 0.0)),
        "rounded" => band(&rect(w, h, w.min(h) * 0.14)),
        "star" => fitted(turn(10, |i| if i % 2 == 1 { 0.48 } else { 1.0 }, PI / 2.0), 0.04),
        "hexagon" => fitted(turn(6, |_| 1.0, 0.0), 0.0),
        "octagon" => fitted(turn(8, |_| 1.0, PI / 8.0), 0.0),
        "shield" => {
            let side: Vec<_> = (0..24).map(|i| i as f64 / 23.0 * PI / 2.0).map(|t| (0.5 * t.cos().max(0.0).powf(0.8), -0.62 * t.sin())).collect();
            let back = side.iter().rev().map(|p| (-p.0, p.1));
            fitted([(-0.5, 0.5), (0.5, 0.5)].into_iter().chain(side.iter().copied()).chain(back).collect(), 0.0)
        }
        _ => Err(format!("this prototype does not draw the outline {kind:?} yet")),
    }
}

pub fn prism(sides: usize, across: f64) -> Profile {
    let r = across / 2.0 / (PI / sides as f64).cos();
    polygon(&turn(sides, |_| r, PI / sides as f64))
}

// ---------------------------------------------------------------- lettering

const HEAVY: [&str; 3] = ["bold", "rounded", "chunky"];
const FONTS: [(&str, &[&str]); 7] = [
    ("bold", &["Arial Rounded MT Bold", "Poppins", "Montserrat", "Inter", "Helvetica Neue", "DejaVu Sans"]),
    ("rounded", &["Fredoka", "Baloo 2", "Nunito", "Arial Rounded MT Bold", "Quicksand", "Comfortaa", "Varela Round", "DejaVu Sans"]),
    ("script", &["Pacifico", "Lobster", "Snell Roundhand", "Brush Script MT", "Dancing Script", "Great Vibes", "Z003", "URW Chancery L", "DejaVu Serif"]),
    ("serif", &["Playfair Display", "Georgia", "Times New Roman", "Liberation Serif", "DejaVu Serif"]),
    ("chunky", &["Luckiest Guy", "Bangers", "Lilita One", "Impact", "Titan One", "Anton", "DejaVu Sans"]),
    ("plain", &["Inter", "Helvetica Neue", "Arial", "Liberation Sans", "DejaVu Sans"]),
    ("typewriter", &["American Typewriter", "Courier New", "JetBrains Mono", "Liberation Mono", "DejaVu Sans Mono"]),
];

/// One closed curve of a letter: every stretch as its control points, the first being where the last one ended.
type Curve = Vec<Vec<Vec2>>;

#[derive(Default)]
struct Pen {
    curves: Vec<Curve>,
    at: Vec2Opt,
    shift: Vec2Opt,
}
type Vec2Opt = (f64, f64);

impl Pen {
    fn to(&mut self, ctrl: &[(f32, f32)]) {
        let p = |q: &(f32, f32)| (q.0 as f64 + self.shift.0, q.1 as f64 + self.shift.1);
        let pts: Vec<Vec2Opt> = ctrl.iter().map(p).collect();
        let end = pts[pts.len() - 1];
        if (end.0 - self.at.0).hypot(end.1 - self.at.1) > 1e-6 {
            let all = std::iter::once(self.at).chain(pts).map(|p| v(p.0, p.1)).collect();
            self.curves.last_mut().unwrap().push(all);
        }
        self.at = end;
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.curves.push(vec![]);
        self.at = (x as f64 + self.shift.0, y as f64 + self.shift.1);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.to(&[(x, y)]);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.to(&[(a, b), (x, y)]);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.to(&[(a, b), (c, d), (x, y)]);
    }
    fn close(&mut self) {
        let Some(start) = self.curves.last().and_then(|c| c.first()).map(|s| s[0]) else { return };
        let back = ((start.x - self.shift.0) as f32, (start.y - self.shift.1) as f32);
        self.to(&[back]);
    }
}

fn along(c: &[Vec2], t: f64) -> Vec2 {
    let mut p = c.to_vec();
    while p.len() > 1 {
        p = p.windows(2).map(|w| w[0] * (1.0 - t) + w[1] * t).collect();
    }
    p[0]
}

fn trace(c: &Curve) -> Vec<Vec2> {
    c.iter().flat_map(|s| (0..if s.len() == 2 { 1 } else { 16 }).map(move |i| along(s, i as f64 / 16.0))).collect()
}

fn area(p: &[Vec2]) -> f64 {
    (0..p.len()).map(|i| p[i].cross(p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

fn inside(q: Vec2, p: &[Vec2]) -> bool {
    (0..p.len()).filter(|&i| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        (a.y > q.y) != (b.y > q.y) && q.x < (b.x - a.x) * (q.y - a.y) / (b.y - a.y) + a.x
    }).count() % 2 == 1
}

/// Lettering with capitals `tall` high, shrunk to fit, centred. One outline for each separate piece of ink.
pub fn text(words: &str, tall: f64, font: &str, most: (f64, f64)) -> R<Vec<Profile>> {
    use fontdb::{Database, Family, Query, Style, Weight};
    static FONT_FILES: std::sync::LazyLock<Database> = std::sync::LazyLock::new(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        if let Ok(more) = std::env::var("BAMBULY_FONTS") {
            db.load_fonts_dir(more);
        }
        db
    });
    let wanted = FONTS.iter().find(|f| f.0 == font).ok_or(format!("unknown lettering {font:?}"))?.1;
    let families: Vec<Family> = wanted.iter().map(|f| Family::Name(f)).collect();
    let weight = if HEAVY.contains(&font) { Weight::BOLD } else { Weight::NORMAL };
    let find = |style| FONT_FILES.query(&Query { families: &families, weight, style, ..Default::default() });
    let mut id = find(Style::Normal).ok_or("no lettering is installed on this machine")?;
    if font == "script" && FONT_FILES.face(id).is_some_and(|f| f.families[0].0.starts_with("DejaVu")) {
        id = find(Style::Italic).unwrap_or(id); // nothing handwritten here: slanted letters come closest
    }
    let draw = |data: &[u8], face: u32| -> R<(Vec<Curve>, f64)> {
        let f = ttf_parser::Face::parse(data, face).map_err(|e| e.to_string())?;
        let line = |s: &str| -> R<Vec<Curve>> {
            let mut pen = Pen::default();
            let mut last = None;
            for c in s.chars() {
                let g = f.glyph_index(c).ok_or(format!("the {font} lettering has no shape for {c:?}; leave out emoji or try another style"))?;
                let kern = f.tables().kern.filter(|_| last.is_some()).and_then(|k| k.subtables.into_iter().find_map(|t| t.glyphs_kerning(last.unwrap(), g)));
                pen.shift.0 += kern.unwrap_or(0) as f64;
                f.outline_glyph(g, &mut pen);
                pen.shift.0 += f.glyph_hor_advance(g).unwrap_or(0) as f64;
                last = Some(g);
            }
            pen.curves.retain(|c| c.len() > 1);
            Ok(pen.curves)
        };
        let size = |c: &[Curve]| bounds(c);
        let h = size(&line("H")?);
        let cap = h.3 - h.1;
        let mut all = vec![];
        for (i, s) in words.replace("\\n", "\n").replace('|', "\n").split('\n').map(str::trim).enumerate() {
            let mut c = line(s)?;
            if !c.is_empty() {
                let b = size(&c);
                shift(&mut c, -(b.0 + b.2) / 2.0, -(i as f64) * 1.45 * cap, 1.0);
                all.extend(c);
            }
        }
        Ok((all, cap))
    };
    let (mut curves, cap) = FONT_FILES.with_face_data(id, draw).ok_or("that lettering can't be read")??;
    if curves.is_empty() {
        return Err("type some letters or numbers first".into());
    }
    let b = bounds(&curves);
    let k = tall / cap;
    let k = k * (most.0 / ((b.2 - b.0) * k)).min(most.1 / ((b.3 - b.1) * k)).min(1.0);
    shift(&mut curves, -(b.0 + b.2) / 2.0, -(b.1 + b.3) / 2.0, k);
    // Holes run the other way round from the ink. Which way that is depends on the font.
    let traced: Vec<Vec<Vec2>> = curves.iter().map(trace).collect();
    let big = traced.iter().map(|t| area(t)).max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
    let ink: Vec<usize> = (0..curves.len()).filter(|&i| area(&traced[i]) * big > 0.0).collect();
    let part = |i: usize| ProfileLoop {
        segments: curves[i].iter().enumerate().map(|(n, s)| NamedSegment::new(match s.as_slice() {
            [a, b] => line(*a, *b),
            s => Segment::Bezier { ctrl: s.to_vec(), weights: vec![1.0; s.len()] },
        }, format!("c{i}_{n}"))).collect(),
    };
    ink.iter().map(|&i| {
        let holes = (0..curves.len()).filter(|&h| area(&traced[h]) * big < 0.0 && inside(traced[h][0], &traced[i])
            && !ink.iter().any(|&j| j != i && inside(traced[j][0], &traced[i]) && inside(traced[h][0], &traced[j])));
        Profile { loops: vec![part(i)] }.with_holes(holes.map(part)).normalized().map_err(|e| e.to_string())
    }).collect()
}

fn bounds(c: &[Curve]) -> (f64, f64, f64, f64) {
    c.iter().flat_map(trace).fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y)))
}

fn shift(c: &mut [Curve], x: f64, y: f64, k: f64) {
    c.iter_mut().flatten().flatten().for_each(|p| *p = (*p + v(x, y)) * k);
}
