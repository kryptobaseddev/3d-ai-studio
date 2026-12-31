//! Flat drawings (SVG) to shapes. Twin of the second half of `tools/pictures.py`.

use crate::{
    Said,
    kit::{C, circle_of, join_flat, steps},
};
use roxmltree::{Document, Node, ParsingOptions};
use std::{collections::HashMap, f64::consts::PI, f64::consts::TAU};

type Dot = [f64; 2];
/// Closed or not, and its corners.
type Line = (bool, Vec<Dot>);
/// Two rows of three, as in SVG's own matrix.
type Turn = [[f64; 3]; 2];

const HERE: Turn = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
const SKIP: &[&str] = &[
    "defs", "clipPath", "mask", "symbol", "metadata", "title", "text", "style", "image",
];
const STYLES: [&str; 5] = ["fill", "stroke", "stroke-width", "fill-rule", "display"];

/// The length of the number that `s` starts with, or 0.
fn number(s: &[u8]) -> usize {
    let digits = |from: usize| s[from.min(s.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    let sign = usize::from(matches!(s.first(), Some(b'+' | b'-')));
    let whole = digits(sign);
    let mut end = sign + whole;
    if s.get(end) == Some(&b'.') {
        let part = digits(end + 1);
        if whole + part == 0 {
            return 0;
        }
        end += 1 + part;
    } else if whole == 0 {
        return 0;
    }
    if matches!(s.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(s.get(end + 1), Some(b'+' | b'-')));
        let power = digits(end + 1 + sign);
        if power > 0 {
            end += 1 + sign + power;
        }
    }
    end
}

/// The numbers and, if asked for, the path letters in a text. Everything else is skipped.
fn tokens(s: &str, letters: bool) -> Vec<&str> {
    let (b, mut i, mut out) = (s.as_bytes(), 0, vec![]);
    while i < b.len() {
        let n = if letters && b"MmLlHhVvCcSsQqTtAaZz".contains(&b[i]) {
            1
        } else {
            number(&b[i..])
        };
        if n > 0 {
            out.push(&s[i..i + n]);
        }
        i += n.max(1);
    }
    out
}

fn numbers(s: &str) -> Vec<f64> {
    tokens(s, false).iter().filter_map(|t| t.parse().ok()).collect()
}

fn after(a: &Turn, b: &Turn) -> Turn {
    let cell = |r: usize, c: usize| a[r][0] * b[0][c] + a[r][1] * b[1][c] + if c == 2 { a[r][2] } else { 0.0 };
    [0, 1].map(|r| [0, 1, 2].map(|c| cell(r, c)))
}

fn put(m: &Turn, [x, y]: Dot) -> Dot {
    m.map(|r| r[0] * x + r[1] * y + r[2])
}

fn matrix(t: &str) -> Turn {
    let mut m = HERE;
    let mut rest = t;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else { break };
        let head = rest[..open].trim_end();
        let from = head
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
        let a = numbers(&rest[open + 1..open + close]);
        let q = match (&head[from..], a.as_slice()) {
            ("matrix", [a, b, c, d, e, f]) => [[*a, *c, *e], [*b, *d, *f]],
            ("translate", [x, more @ ..]) => [[1.0, 0.0, *x], [0.0, 1.0, more.first().copied().unwrap_or(0.0)]],
            ("scale", [x, more @ ..]) => [[*x, 0.0, 0.0], [0.0, *more.last().unwrap_or(x), 0.0]],
            ("rotate", [turn, more @ ..]) => {
                let (s, c) = turn.to_radians().sin_cos();
                let mut q = [[c, -s, 0.0], [s, c, 0.0]];
                if let [x, y] = more {
                    let [a, b] = put(&q, [*x, *y]);
                    q[0][2] = x - a;
                    q[1][2] = y - b;
                }
                q
            }
            ("skewX", [turn, ..]) => [[1.0, turn.to_radians().tan(), 0.0], [0.0, 1.0, 0.0]],
            ("skewY", [turn, ..]) => [[1.0, 0.0, 0.0], [turn.to_radians().tan(), 1.0, 0.0]],
            _ => HERE,
        };
        m = after(&m, &q);
        rest = &rest[open + close + 1..];
    }
    m
}

fn loops(el: Node) -> Vec<Line> {
    let g = |k: &str| el.attribute(k).and_then(|v| numbers(v).first().copied()).unwrap_or(0.0);
    let or = |a: f64, b: f64| if a == 0.0 { b } else { a };
    match el.tag_name().name() {
        "path" => path(el.attribute("d").unwrap_or_default()),
        "rect" if g("width") > 0.0 && g("height") > 0.0 => {
            let (x, y, w, h) = (g("x"), g("y"), g("width"), g("height"));
            let rx = or(g("rx"), g("ry")).min(w / 2.0);
            let ry = or(g("ry"), g("rx")).min(h / 2.0);
            if rx == 0.0 || ry == 0.0 {
                return vec![(true, vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]])];
            }
            let corners = [
                (x + w - rx, y + h - ry, 0.0),
                (x + rx, y + h - ry, PI / 2.0),
                (x + rx, y + ry, PI),
                (x + w - rx, y + ry, 1.5 * PI),
            ];
            let round = |(cx, cy, s): (f64, f64, f64)| {
                steps(0.0, PI / 2.0, 12)
                    .into_iter()
                    .map(move |a| [cx + rx * (a + s).cos(), cy + ry * (a + s).sin()])
            };
            vec![(true, corners.into_iter().flat_map(round).collect())]
        }
        tag @ ("circle" | "ellipse") => {
            let (rx, ry) = if tag == "circle" {
                (g("r"), g("r"))
            } else {
                (g("rx"), g("ry"))
            };
            if rx <= 0.0 || ry <= 0.0 {
                return vec![];
            }
            let at = |i: usize| {
                let a = i as f64 * (TAU / 96.0);
                [g("cx") + rx * a.cos(), g("cy") + ry * a.sin()]
            };
            vec![(true, (0..96).map(at).collect())]
        }
        tag @ ("polygon" | "polyline") => {
            let v = numbers(el.attribute("points").unwrap_or_default());
            if v.len() < 4 {
                return vec![];
            }
            vec![(tag == "polygon", v.as_chunks().0.to_vec())]
        }
        "line" => vec![(false, vec![[g("x1"), g("y1")], [g("x2"), g("y2")]])],
        _ => vec![],
    }
}

fn path(d: &str) -> Vec<Line> {
    let mut tok: Vec<String> = tokens(d, true).into_iter().map(String::from).collect();
    let letter = |t: &str| t.len() == 1 && t.as_bytes()[0].is_ascii_alphabetic();
    let (mut out, mut line): (Vec<Line>, Vec<Dot>) = (vec![], vec![]);
    let (mut i, mut cmd, mut p, mut start) = (0, b' ', [0.0; 2], [0.0; 2]);
    // the last handle, for a smooth next curve
    let mut handle: Option<(u8, Dot)> = None;
    while i < tok.len() {
        if letter(&tok[i]) {
            cmd = tok[i].as_bytes()[0];
            i += 1;
        } else if matches!(cmd, b' ' | b'Z' | b'z') {
            break;
        }
        let (up, rel) = (cmd.to_ascii_uppercase(), cmd.is_ascii_lowercase());
        if up == b'Z' {
            if line.len() > 1 {
                out.push((true, std::mem::take(&mut line)));
            }
            p = start;
            line = vec![start];
            handle = None;
            continue;
        }
        let n = match up {
            b'H' | b'V' => 1,
            b'C' => 6,
            b'S' | b'Q' => 4,
            b'A' => 7,
            _ => 2,
        };
        // the two switches of an arc may be glued to what follows: "01 5"
        if up == b'A' && tok.len() >= i + 5 && !tok[i + 3..i + 5].iter().all(|x| x == "0" || x == "1") {
            let t = tok[i + 3].clone();
            let b = t.as_bytes();
            if b.len() > 1 && b[..2].iter().all(|c| matches!(c, b'0' | b'1')) {
                let mut new = vec![t[..1].to_string(), t[1..2].to_string()];
                if t.len() > 2 {
                    new.push(t[2..].to_string());
                }
                tok.splice(i + 3..i + 4, new);
            }
        }
        let Some(v) = tok.get(i..i + n) else { break };
        let v: Vec<f64> = v.iter().filter_map(|t| t.parse().ok()).collect();
        if v.len() < n {
            break;
        }
        i += n;
        let o = if rel { p } else { [0.0; 2] };
        let at = |k: usize| [v[k] + o[0], v[k + 1] + o[1]];
        let mirrored = |kind: u8| match handle {
            Some((k, h)) if k == kind => [2.0 * p[0] - h[0], 2.0 * p[1] - h[1]],
            _ => p,
        };
        let mix = |parts: &[(f64, Dot)]| [0, 1].map(|c| parts.iter().map(|(k, q)| k * q[c]).sum::<f64>());
        let ts = (1..=16).map(|i| f64::from(i) / 16.0);
        match up {
            b'M' => {
                if line.len() > 1 {
                    out.push((false, std::mem::take(&mut line)));
                }
                p = at(0);
                start = p;
                line = vec![p];
                handle = None;
                cmd = if rel { b'l' } else { b'L' };
                continue;
            }
            b'L' | b'H' | b'V' => {
                p = match up {
                    b'L' => at(0),
                    b'H' => [v[0] + o[0], p[1]],
                    _ => [p[0], v[0] + o[1]],
                };
                line.push(p);
                handle = None;
            }
            b'C' | b'S' => {
                let (c1, c2, e) = if up == b'C' {
                    (at(0), at(2), at(4))
                } else {
                    (mirrored(b'C'), at(0), at(2))
                };
                line.extend(ts.map(|t| {
                    let u = 1.0 - t;
                    mix(&[
                        (u * u * u, p),
                        (3.0 * u * u * t, c1),
                        (3.0 * u * t * t, c2),
                        (t * t * t, e),
                    ])
                }));
                handle = Some((b'C', c2));
                p = e;
            }
            b'Q' | b'T' => {
                let (c1, e) = if up == b'Q' {
                    (at(0), at(2))
                } else {
                    (mirrored(b'Q'), at(0))
                };
                line.extend(ts.map(|t| {
                    let u = 1.0 - t;
                    mix(&[(u * u, p), (2.0 * u * t, c1), (t * t, e)])
                }));
                handle = Some((b'Q', c1));
                p = e;
            }
            _ => {
                let e = at(5);
                line.extend(arc(
                    p,
                    e,
                    [v[0].abs(), v[1].abs()],
                    v[2].to_radians(),
                    v[3] != 0.0,
                    v[4] != 0.0,
                ));
                handle = None;
                p = e;
            }
        }
    }
    if line.len() > 1 {
        out.push((false, line));
    }
    out
}

fn arc(p: Dot, e: Dot, [mut rx, mut ry]: Dot, tilt: f64, large: bool, sweep: bool) -> Vec<Dot> {
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-8 + 1e-5 * b.abs();
    if rx == 0.0 || ry == 0.0 || (same(p[0], e[0]) && same(p[1], e[1])) {
        return vec![e];
    }
    let (s, c) = tilt.sin_cos();
    let (dx, dy) = ((p[0] - e[0]) / 2.0, (p[1] - e[1]) / 2.0);
    let q = [c * dx + s * dy, c * dy - s * dx];
    let grow = (q[0] / rx).hypot(q[1] / ry).max(1.0);
    rx *= grow;
    ry *= grow;
    let den = (rx * q[1]).powi(2) + (ry * q[0]).powi(2);
    let k = (((rx * ry).powi(2) - den).max(0.0) / den).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let mid = [k * rx * q[1] / ry, -k * ry * q[0] / rx];
    let a0 = ((q[1] - mid[1]) / ry).atan2((q[0] - mid[0]) / rx);
    let a1 = ((-q[1] - mid[1]) / ry).atan2((-q[0] - mid[0]) / rx);
    let mut turn = a1 - a0;
    if sweep && turn < 0.0 {
        turn += TAU;
    }
    if !sweep && turn > 0.0 {
        turn -= TAU;
    }
    (1..=32)
        .map(|i| {
            let a = a0 + turn * f64::from(i) / 32.0;
            let (x, y) = (rx * a.cos() + mid[0], ry * a.sin() + mid[1]);
            [c * x - s * y + (p[0] + e[0]) / 2.0, s * x + c * y + (p[1] + e[1]) / 2.0]
        })
        .collect()
}

fn text_of(path: &str) -> Said<String> {
    let b = std::fs::read(path).map_err(|_| "that SVG could not be read".to_string())?;
    let wide = |pair: fn([u8; 2]) -> u16| {
        let v: Vec<u16> = b[2..].as_chunks().0.iter().map(|c| pair(*c)).collect();
        String::from_utf16_lossy(&v)
    };
    Ok(match b.as_slice() {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8(b).unwrap_or_else(|e| e.into_bytes().iter().map(|c| char::from(*c)).collect()),
    })
}

/// The filled shapes, y up, grouped by color. Strokes become thin lines.
pub fn outlines(path: &str) -> Said<Vec<(String, C)>> {
    let text = text_of(path)?;
    let how = ParsingOptions {
        allow_dtd: true,
        nodes_limit: 2_000_000,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(&text, how).map_err(|e| format!("that SVG could not be read ({e})"))?;
    let mut layers = vec![];
    // a list and not a call within a call, so that no depth is too deep
    let mut todo = vec![(doc.root_element(), HERE, HashMap::new())];
    while let Some((el, mat, had)) = todo.pop() {
        if SKIP.contains(&el.tag_name().name()) {
            continue;
        }
        let mat = after(&mat, &matrix(el.attribute("transform").unwrap_or_default()));
        let mut style: HashMap<&str, &str> = had;
        for k in STYLES {
            if let Some(v) = el.attribute(k).filter(|v| !v.is_empty()) {
                style.insert(k, v.trim());
            }
        }
        for (k, v) in el
            .attribute("style")
            .unwrap_or_default()
            .split(';')
            .filter_map(|b| b.split_once(':'))
        {
            style.insert(k.trim(), v.trim());
        }
        if style.remove("display") == Some("none") {
            continue;
        }
        let lines: Vec<Line> = loops(el)
            .into_iter()
            .map(|(closed, l)| {
                (
                    closed,
                    l.into_iter().map(|d| put(&mat, d)).map(|[x, y]| [x, -y]).collect(),
                )
            })
            .collect();
        draw(
            &lines,
            &style,
            (mat[0][0] * mat[1][1] - mat[0][1] * mat[1][0]).abs().sqrt(),
            &mut layers,
        );
        todo.extend(
            el.children()
                .filter(Node::is_element)
                .rev()
                .map(|c| (c, mat, style.clone())),
        );
    }
    if layers.is_empty() {
        return Err(
            "that SVG has no shapes in it. If it is lettering, convert the text to paths and save it again".into(),
        );
    }
    // later shapes cover earlier ones
    let (mut out, mut over) = (vec![], C::none());
    for (color, c) in layers.into_iter().rev() {
        let seen = c.clone() - over.clone();
        over = over + c;
        if !seen.is_empty() {
            out.push((color, seen));
        }
    }
    let mut merged: Vec<(String, Vec<C>)> = vec![];
    for (color, c) in out.into_iter().rev() {
        match merged.iter_mut().find(|(k, _)| *k == color) {
            Some((_, all)) => all.push(c),
            None => merged.push((color, vec![c])),
        }
    }
    Ok(merged.into_iter().map(|(k, all)| (k, join_flat(all))).collect())
}

fn draw(lines: &[Line], style: &HashMap<&str, &str>, scale: f64, layers: &mut Vec<(String, C)>) {
    let fill = style.get("fill").copied().unwrap_or("#000000");
    if fill != "none" {
        let rings: Vec<Vec<Dot>> = lines
            .iter()
            .filter(|(_, l)| l.len() > 2)
            .map(|(_, l)| l.clone())
            .collect();
        let c = if rings.is_empty() {
            C::none()
        } else if style.get("fill-rule") == Some(&"evenodd") {
            C::even_odd(&rings)
        } else {
            let c = C::from_lines(&rings);
            if c.is_empty() {
                C::from_lines(
                    &rings
                        .into_iter()
                        .map(|r| r.into_iter().rev().collect())
                        .collect::<Vec<_>>(),
                )
            } else {
                c
            }
        };
        if !c.is_empty() {
            layers.push((hex(fill), c));
        }
    }
    let stroke = style.get("stroke").copied().unwrap_or("none");
    if stroke != "none" {
        let w = numbers(style.get("stroke-width").copied().unwrap_or("1"))
            .first()
            .copied()
            .unwrap_or(1.0)
            * scale;
        let pen = circle_of(w, 12);
        let mut all = vec![];
        for (closed, l) in lines {
            let round = closed.then(|| l[0]);
            let ends: Vec<Dot> = l.iter().copied().chain(round).collect();
            for q in ends
                .windows(2)
                .filter(|q| (q[1][0] - q[0][0]).hypot(q[1][1] - q[0][1]) > 1e-9)
            {
                all.push(C::hull(&[pen.at(q[0][0], q[0][1]), pen.at(q[1][0], q[1][1])]));
            }
        }
        if !all.is_empty() {
            layers.push((hex(stroke), join_flat(all)));
        }
    }
}

/// Any way to write a color, as "#rrggbb". What isn't one is black.
fn hex(v: &str) -> String {
    color(&v.to_lowercase()).map_or_else(|| "#000000".into(), crate::areas::hex)
}

fn color(v: &str) -> Option<[u8; 3]> {
    if let Some(h) = v.strip_prefix('#') {
        if !h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let at = |i: usize, n: usize| u8::from_str_radix(&h[i * n..(i + 1) * n], 16).ok();
        return match h.len() {
            3 | 4 => Some([at(0, 1)? * 17, at(1, 1)? * 17, at(2, 1)? * 17]),
            6 | 8 => Some([at(0, 2)?, at(1, 2)?, at(2, 2)?]),
            _ => None,
        };
    }
    if let Some((name, rest)) = v.split_once('(') {
        let parts: Vec<&str> = rest.strip_suffix(')')?.split(',').map(str::trim).collect();
        let (n, whole) = (parts.len(), |t: &str| t.parse::<u32>().ok().map(|v| v.min(255) as u8));
        let part = |t: &str| {
            t.strip_suffix('%')
                .and_then(|t| t.trim().parse::<f64>().ok())
                .map(|v| v / 100.0)
        };
        let near = |v: f64| (v * 255.0 + 0.5) as u8;
        return match name {
            "rgb" if n == 3 && parts.iter().all(|t| t.ends_with('%')) => {
                Some([near(part(parts[0])?), near(part(parts[1])?), near(part(parts[2])?)])
            }
            "rgb" | "rgba" if n == name.len() => Some([whole(parts[0])?, whole(parts[1])?, whole(parts[2])?]),
            "hsl" if n == 3 => {
                let (h, s, l) = (parts[0].parse::<f64>().ok()? / 360.0, part(parts[1])?, part(parts[2])?);
                let far = s * l.min(1.0 - l);
                Some([0.0, 8.0, 4.0].map(|k| {
                    let k = (k + h * 12.0).rem_euclid(12.0);
                    near(l - far * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0))
                }))
            }
            _ => None,
        };
    }
    let i = NAMES.binary_search_by(|(n, _)| (*n).cmp(v)).ok()?;
    let c = NAMES[i].1;
    Some([(c >> 16) as u8, (c >> 8) as u8, c as u8])
}

/// The color names every browser knows.
#[rustfmt::skip]
const NAMES: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000), ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00), ("chocolate", 0xd2691e), ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c), ("cyan", 0x00ffff),
    ("darkblue", 0x00008b), ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f), ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520),
    ("gray", 0x808080), ("green", 0x008000), ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff), ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00),
    ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc), ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080),
    ("oldlace", 0xfdf5e6), ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500),
    ("orangered", 0xff4500), ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f), ("pink", 0xffc0cb), ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("purple", 0x800080),
    ("rebeccapurple", 0x663399), ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0), ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd), ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee), ("wheat", 0xf5deb3), ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];
