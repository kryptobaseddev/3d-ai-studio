//! Opening a model file: STL, 3MF, OBJ, PLY or GLB, to one shape of triangles in the file's own numbers (3MF: in mm). Files come from
//! strangers: sizes are checked before anything is set aside for them.

use crate::solid::{Face, Solid};
use base64::Engine;
use roxmltree::{Document, Node};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufReader, Read},
    path::Path,
};
use zip::ZipArchive;

const BIG: u64 = 800_000_000;
pub const KINDS: [&str; 5] = [".stl", ".3mf", ".obj", ".ply", ".glb"];

type Said<T> = Result<T, String>;
type V = [f64; 3];
/// Three rows of four: a turn and a move.
type Move = [[f64; 4]; 3];
const STAY: Move = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

fn no<T>(why: &str) -> Said<T> {
    Err(why.into())
}

/// A small file can use one shape a million times over.
pub const MOST: usize = 60_000_000;
pub const MOST_USES: usize = 100_000;

#[derive(Default)]
struct Soup {
    points: Vec<V>,
    faces: Vec<Face>,
    uses: usize,
}

impl Soup {
    /// A flat shape with any number of corners, as a fan.
    fn face(&mut self, corners: &[i64]) {
        for w in corners.windows(2).skip(1) {
            self.faces.push([corners[0], w[0], w[1]]);
        }
    }

    fn add(&mut self, points: &[V], faces: &[Face], m: &Move) -> Said<()> {
        self.uses += 1;
        if self.uses > MOST_USES || self.points.len() + points.len() > MOST || self.faces.len() + faces.len() > MOST {
            return no("that file is too large");
        }
        let n = self.points.len() as i64;
        let over = det(m) < 0.0; // mirrored, so the outside would be inside
        self.points.extend(points.iter().map(|p| moved(m, p)));
        self.faces.extend(faces.iter().map(|[a, b, c]| {
            if over {
                [c + n, b + n, a + n]
            } else {
                [a + n, b + n, c + n]
            }
        }));
        Ok(())
    }

    /// Corners in the same place become one, and what no triangle uses goes, as in trimesh.
    fn merged(self) -> Said<Solid> {
        let n = self.points.len() as i64;
        if self.faces.iter().flatten().any(|i| !(0..n).contains(i)) {
            return no("a triangle has a corner that isn't there");
        }
        let fine: Vec<bool> = self.points.iter().map(|p| p.iter().all(|x| x.is_finite())).collect();
        let faces: Vec<Face> = self
            .faces
            .into_iter()
            .filter(|f| f.iter().all(|i| fine[*i as usize]))
            .collect();
        let mut used = vec![false; self.points.len()];
        faces.iter().flatten().for_each(|i| used[*i as usize] = true);
        let mut seen: HashMap<[i64; 3], i64> = HashMap::with_capacity(self.points.len() / 4);
        let (mut points, mut now) = (vec![], vec![0; self.points.len()]);
        for (i, p) in self.points.iter().enumerate().filter(|(i, _)| used[*i]) {
            let key = p.map(|x| (x * 1e8).round_ties_even() as i64);
            now[i] = *seen.entry(key).or_insert_with(|| {
                points.push(*p);
                points.len() as i64 - 1
            });
        }
        let faces = faces.into_iter().map(|f| f.map(|i| now[i as usize])).collect();
        Ok(Solid { points, faces })
    }
}

fn det(m: &Move) -> f64 {
    let [a, b, c] = m;
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])
}

fn moved(m: &Move, p: &V) -> V {
    m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
}

/// `b` first, then `a`.
fn then(a: &Move, b: &Move) -> Move {
    a.map(|r| {
        let mut out = [0, 1, 2, 3].map(|c| r[0] * b[0][c] + r[1] * b[1][c] + r[2] * b[2][c]);
        out[3] += r[3];
        out
    })
}

/// The shape in a file. The error is for a person to read.
pub fn open(path: &Path) -> Said<Solid> {
    let name = path.to_string_lossy().to_lowercase();
    if !KINDS.iter().any(|k| name.ends_with(k)) {
        return no("that isn't a kind of file this app can open");
    }
    let soup = if name.ends_with(".3mf") {
        if crate::given::is(path) {
            return no(
                "that file is sliced already, so there is no model in it to change. Print it as it is, or add the model itself",
            );
        }
        threemf(path)
    } else {
        if fs::metadata(path).map_err(|e| e.to_string())?.len() > BIG {
            return no("that file is too large");
        }
        let raw = fs::read(path).map_err(|e| e.to_string())?;
        match &name[name.len() - 4..] {
            ".stl" => stl(&raw),
            ".obj" => obj(&raw),
            ".ply" => ply(&raw),
            _ => glb(&raw),
        }
    };
    let s = soup?.merged()?;
    if s.faces.is_empty() {
        no("no printable shape was found in that file")
    } else {
        Ok(s)
    }
}

fn floats<const N: usize>(b: &[u8]) -> [f64; N] {
    std::array::from_fn(|i| f64::from(f32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])))
}

fn stl(raw: &[u8]) -> Said<Soup> {
    let mut s = Soup::default();
    let count = raw
        .get(80..84)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if raw.len() >= 84 && raw.len() - 84 == count * 50 {
        s.points.reserve(count * 3);
        for t in raw[84..].as_chunks::<50>().0 {
            s.points.extend([12, 24, 36].map(|at| floats::<3>(&t[at..])));
        }
    } else {
        let text = String::from_utf8_lossy(raw);
        let mut whole = 0;
        for line in text.lines() {
            let mut words = line.split_ascii_whitespace();
            while let Some(w) = words.next() {
                if w.eq_ignore_ascii_case("solid") {
                    break; // its name may be anything
                }
                if w.eq_ignore_ascii_case("endsolid") {
                    whole = s.points.len();
                    break;
                }
                if w.eq_ignore_ascii_case("vertex") {
                    let mut one = || {
                        words
                            .next()
                            .and_then(|x| x.parse().ok())
                            .ok_or("that STL has a corner without numbers")
                    };
                    s.points.push([one()?, one()?, one()?]);
                }
            }
        }
        if whole == 0 || !whole.is_multiple_of(3) {
            return no("that STL is damaged or not complete");
        }
        s.points.truncate(whole);
    }
    s.faces = (0..s.points.len() as i64 / 3)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    Ok(s)
}

fn obj(raw: &[u8]) -> Said<Soup> {
    let bad = "that OBJ is damaged";
    let text = String::from_utf8_lossy(raw).replace("\\\r\n", " ").replace("\\\n", " ");
    let mut s = Soup::default();
    let mut corners = vec![];
    for line in text.lines() {
        let mut words = line.split_ascii_whitespace();
        match words.next() {
            Some("v") => {
                let mut one = || words.next().and_then(|x| x.parse().ok()).ok_or(bad);
                s.points.push([one()?, one()?, one()?]);
            }
            Some("f") => {
                corners.clear();
                for w in words.take_while(|w| !w.starts_with('#')) {
                    let i: i64 = w.split('/').next().and_then(|i| i.parse().ok()).ok_or(bad)?;
                    corners.push(if i < 0 { s.points.len() as i64 + i } else { i - 1 }); // from 1, or back from the last
                }
                s.face(&corners);
            }
            _ => {}
        }
    }
    Ok(s)
}

/// A PLY number: how many bytes, and what they are.
#[derive(Clone, Copy)]
enum Num {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

impl Num {
    fn named(s: &str) -> Option<Self> {
        Some(match s {
            "char" | "int8" => Self::I8,
            "uchar" | "uint8" => Self::U8,
            "short" | "int16" => Self::I16,
            "ushort" | "uint16" => Self::U16,
            "int" | "int32" => Self::I32,
            "uint" | "uint32" => Self::U32,
            "float" | "float32" => Self::F32,
            "double" | "float64" => Self::F64,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    fn read(self, b: &[u8], big: bool) -> f64 {
        let mut x = [0_u8; 8];
        let n = self.size();
        x[..n].copy_from_slice(&b[..n]);
        if big {
            x[..n].reverse();
        }
        let four = [x[0], x[1], x[2], x[3]];
        match self {
            Self::I8 => f64::from(i8::from_le_bytes([x[0]])),
            Self::U8 => f64::from(x[0]),
            Self::I16 => f64::from(i16::from_le_bytes([x[0], x[1]])),
            Self::U16 => f64::from(u16::from_le_bytes([x[0], x[1]])),
            Self::I32 => f64::from(i32::from_le_bytes(four)),
            Self::U32 => f64::from(u32::from_le_bytes(four)),
            Self::F32 => f64::from(f32::from_le_bytes(four)),
            Self::F64 => f64::from_le_bytes(x),
        }
    }
}

/// The numbers after a PLY's head, one by one.
enum Numbers<'a> {
    Words(std::str::SplitAsciiWhitespace<'a>),
    Bytes(&'a [u8], bool),
}

impl Numbers<'_> {
    fn next(&mut self, kind: Num) -> Said<f64> {
        let short = "that PLY is damaged or not complete";
        match self {
            Self::Words(w) => w.next().and_then(|x| x.parse().ok()).ok_or(short.into()),
            Self::Bytes(b, big) => {
                let (now, rest) = b.split_at_checked(kind.size()).ok_or(short)?;
                *b = rest;
                Ok(kind.read(now, *big))
            }
        }
    }
}

struct Column {
    name: String,
    kind: Num,
    /// a list has its length first, of this kind
    count: Option<Num>,
}

fn ply(raw: &[u8]) -> Said<Soup> {
    let bad = "that PLY is damaged";
    let end = raw.windows(10).position(|w| w == b"end_header").ok_or(bad)?;
    let start = end + raw[end..].iter().position(|b| *b == b'\n').ok_or(bad)? + 1;
    let head = String::from_utf8_lossy(&raw[..end]);
    if !head.starts_with("ply") {
        return no(bad);
    }
    let mut kind = "";
    let mut tables: Vec<(String, usize, Vec<Column>)> = vec![];
    for line in head.lines() {
        match line.split_ascii_whitespace().collect::<Vec<_>>()[..] {
            ["format", f, ..] => kind = if f == "ascii" { "" } else { f },
            ["element", name, n] => tables.push((name.into(), n.parse().map_err(|_| bad)?, vec![])),
            ["property", "list", n, k, name] => {
                let (count, kind) = (Num::named(n).ok_or(bad)?, Num::named(k).ok_or(bad)?);
                let name = name.into();
                tables.last_mut().ok_or(bad)?.2.push(Column {
                    name,
                    kind,
                    count: Some(count),
                });
            }
            ["property", k, name] => {
                let (kind, name) = (Num::named(k).ok_or(bad)?, name.into());
                tables.last_mut().ok_or(bad)?.2.push(Column {
                    name,
                    kind,
                    count: None,
                });
            }
            _ => {}
        }
    }
    let words;
    let mut from = match kind {
        "" => {
            words = String::from_utf8_lossy(&raw[start..]);
            Numbers::Words(words.split_ascii_whitespace())
        }
        "binary_little_endian" => Numbers::Bytes(&raw[start..], false),
        "binary_big_endian" => Numbers::Bytes(&raw[start..], true),
        _ => return no(bad),
    };
    let mut s = Soup::default();
    let mut corners = vec![];
    for (name, count, columns) in tables {
        if columns.is_empty() {
            continue;
        }
        for _ in 0..count {
            let mut p = [f64::NAN; 3];
            for c in &columns {
                let n = c.count.map(|k| from.next(k)).transpose()?;
                let many = n.map_or(1, |n| n as usize);
                let ours = name == "face" && c.count.is_some() && c.name.starts_with("vertex_ind");
                corners.clear();
                for _ in 0..many {
                    let x = from.next(c.kind)?;
                    if ours {
                        corners.push(x as i64);
                    } else if name == "vertex"
                        && let Some(i) = ["x", "y", "z"].iter().position(|a| *a == c.name)
                    {
                        p[i] = x;
                    }
                }
                if ours {
                    s.face(&corners);
                }
            }
            if name == "vertex" {
                s.points.push(p);
            }
        }
    }
    Ok(s)
}

const BAD_GLB: &str = "that GLB is damaged";

struct Glb {
    j: Value,
    data: Vec<Vec<u8>>,
}

impl Glb {
    /// The numbers of one accessor, `n` at a time.
    fn numbers(&self, i: &Value, n: usize) -> Said<Vec<f64>> {
        let find = |list: &str, i: &Value| i.as_u64().and_then(|i| self.j[list].get(i as usize)).ok_or(BAD_GLB);
        let count = |v: &Value| v.as_u64().unwrap_or(0) as usize;
        let a = find("accessors", i)?;
        if a.get("sparse").is_some() || a.get("bufferView").is_none() {
            return no("that GLB is packed in a way this app can't read; export it again without compression");
        }
        let view = find("bufferViews", &a["bufferView"])?;
        let kind = match count(&a["componentType"]) {
            5120 => Num::I8,
            5121 => Num::U8,
            5122 => Num::I16,
            5123 => Num::U16,
            5125 => Num::U32,
            5126 => Num::F32,
            _ => return no(BAD_GLB),
        };
        let most = match (a["normalized"].as_bool().unwrap_or(false), kind) {
            (true, Num::I8) => 127.0,
            (true, Num::U8) => 255.0,
            (true, Num::I16) => 32767.0,
            (true, Num::U16) => 65535.0,
            _ => 1.0,
        };
        let data = self.data.get(count(&view["buffer"])).ok_or(BAD_GLB)?;
        let from = count(&view["byteOffset"]);
        let data = data
            .get(from..from.saturating_add(count(&view["byteLength"])))
            .ok_or(BAD_GLB)?;
        let (at, many, size) = (count(&a["byteOffset"]), count(&a["count"]), kind.size() * n);
        let step = view["byteStride"].as_u64().map_or(size, |s| s as usize).max(1);
        if many == 0 {
            return Ok(vec![]);
        }
        let last = many
            .checked_sub(1)
            .and_then(|m| m.checked_mul(step))
            .and_then(|x| x.checked_add(at)?.checked_add(size));
        if last.is_none_or(|l| l > data.len()) {
            return no(BAD_GLB);
        }
        let mut out = Vec::with_capacity(many * n);
        for k in 0..many {
            for c in 0..n {
                let x = kind.read(&data[at + k * step + c * kind.size()..], false) / most;
                out.push(if most > 1.0 { x.max(-1.0) } else { x });
            }
        }
        Ok(out)
    }

    fn mesh(&self, i: &Value, m: &Move, out: &mut Soup) -> Said<()> {
        let mesh = i
            .as_u64()
            .and_then(|i| self.j["meshes"].get(i as usize))
            .ok_or(BAD_GLB)?;
        for p in mesh["primitives"].as_array().ok_or(BAD_GLB)? {
            let mode = p["mode"].as_u64().unwrap_or(4);
            if !(4..=6).contains(&mode) || p["attributes"].get("POSITION").is_none() {
                continue; // points and lines
            }
            let flat = self.numbers(&p["attributes"]["POSITION"], 3)?;
            let points: Vec<V> = flat.as_chunks::<3>().0.to_vec();
            let order: Vec<i64> = match p.get("indices") {
                Some(i) => self.numbers(i, 1)?.into_iter().map(|x| x as i64).collect(),
                None => (0..points.len() as i64).collect(),
            };
            if order.iter().any(|i| *i >= points.len() as i64) {
                return no(BAD_GLB);
            }
            let faces: Vec<Face> = match mode {
                4 => order.as_chunks::<3>().0.to_vec(),
                5 => order
                    .windows(3)
                    .enumerate()
                    .map(|(k, c)| {
                        if k % 2 == 0 {
                            [c[0], c[1], c[2]]
                        } else {
                            [c[1], c[0], c[2]]
                        }
                    })
                    .collect(),
                _ => order.windows(2).skip(1).map(|c| [order[0], c[0], c[1]]).collect(),
            };
            out.add(&points, &faces, m)?;
        }
        Ok(())
    }

    fn node(&self, i: &Value, m: &Move, depth: usize, out: &mut Soup) -> Said<()> {
        let n = i
            .as_u64()
            .and_then(|i| self.j["nodes"].get(i as usize))
            .ok_or(BAD_GLB)?;
        if depth > 64 || out.uses > MOST_USES {
            return no(BAD_GLB);
        }
        out.uses += 1;
        let m = then(m, &place(n)?);
        if let Some(mesh) = n.get("mesh") {
            self.mesh(mesh, &m, out)?;
        }
        n["children"]
            .as_array()
            .into_iter()
            .flatten()
            .try_for_each(|c| self.node(c, &m, depth + 1, out))
    }
}

/// Where a glTF node is: a matrix, or a size, a turn and a move.
fn place(n: &Value) -> Said<Move> {
    let list = |k: &str, usual: &[f64]| -> Said<Vec<f64>> {
        let Some(v) = n.get(k) else { return Ok(usual.to_vec()) };
        let v: Vec<f64> = v.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
        if v.len() == usual.len() { Ok(v) } else { no(BAD_GLB) }
    };
    if n.get("matrix").is_some() {
        let m = list("matrix", &[0.0; 16])?;
        return Ok([0, 1, 2].map(|r| [0, 1, 2, 3].map(|c| m[c * 4 + r])));
    }
    let (t, s) = (list("translation", &[0.0; 3])?, list("scale", &[1.0; 3])?);
    let q = list("rotation", &[0.0, 0.0, 0.0, 1.0])?;
    let long = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    let [x, y, z, w] = if long > 0.0 {
        [0, 1, 2, 3].map(|i| q[i] / long)
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    Ok([0, 1, 2].map(|i| [r[i][0] * s[0], r[i][1] * s[1], r[i][2] * s[2], t[i]]))
}

fn glb(raw: &[u8]) -> Said<Soup> {
    let four = |at: usize| {
        raw.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if raw.get(..4) != Some(b"glTF") {
        return no(BAD_GLB);
    }
    let (mut at, mut chunks) = (12, vec![]);
    while let Some(n) = four(at) {
        chunks.push(raw.get(at + 8..at + 8 + n).ok_or(BAD_GLB)?);
        at += 8 + n;
    }
    let j: Value = serde_json::from_slice(chunks.first().ok_or(BAD_GLB)?).map_err(|_| BAD_GLB)?;
    let mut data = vec![];
    for (i, b) in j["buffers"].as_array().into_iter().flatten().enumerate() {
        data.push(match b["uri"].as_str() {
            Some(u) => {
                let (_, b) = u
                    .split_once(";base64,")
                    .ok_or("that GLB keeps its shape in another file")?;
                base64::engine::general_purpose::STANDARD
                    .decode(b)
                    .map_err(|_| BAD_GLB)?
            }
            None if i == 0 => chunks.get(1).ok_or(BAD_GLB)?.to_vec(),
            None => return no(BAD_GLB),
        });
    }
    let g = Glb { j, data };
    let mut out = Soup::default();
    let scene = &g.j["scenes"][g.j["scene"].as_u64().unwrap_or(0) as usize]["nodes"];
    for n in scene.as_array().ok_or(BAD_GLB)? {
        g.node(n, &STAY, 0, &mut out)?;
    }
    Ok(out)
}

const BAD_3MF: &str = "that 3MF could not be read";

fn is(n: &Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}

/// 3MF writes a move as 12 numbers, column by column.
fn matrix(text: Option<&str>) -> Said<Move> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(STAY);
    };
    let n: Result<Vec<f64>, _> = text.split_ascii_whitespace().map(str::parse).collect();
    let n = n
        .ok()
        .filter(|n| n.len() == 12 && n.iter().all(|x| x.is_finite()))
        .ok_or(BAD_3MF)?;
    Ok([0, 1, 2].map(|r| [n[r], n[3 + r], n[6 + r], n[9 + r]]))
}

/// The shapes of one `.model` file in it.
struct Object {
    points: Vec<V>,
    faces: Vec<Face>,
    /// (file, object, where)
    made_of: Vec<(String, String, Move)>,
}

type Zip = ZipArchive<BufReader<File>>;

fn text(z: &mut Zip, name: &str) -> Said<String> {
    let mut raw = vec![];
    z.by_name(name)
        .map_err(|_| BAD_3MF)?
        .take(BIG)
        .read_to_end(&mut raw)
        .map_err(|_| BAD_3MF)?;
    let t = String::from_utf8(raw).map_err(|_| BAD_3MF)?;
    Ok(t.strip_prefix('\u{feff}').map(String::from).unwrap_or(t))
}

fn objects(d: &Document, file: &str) -> Said<HashMap<String, Object>> {
    let mut out = HashMap::new();
    for ob in d.descendants().filter(|n| is(n, "object")) {
        let mut o = Object {
            points: vec![],
            faces: vec![],
            made_of: vec![],
        };
        if let Some(mesh) = ob.children().find(|n| is(n, "mesh")) {
            let list = |name: &str| mesh.children().find(|n| is(n, name)).ok_or(BAD_3MF);
            let num = |n: &Node, k: &str| n.attribute(k).and_then(|v| v.trim().parse::<f64>().ok()).ok_or(BAD_3MF);
            for v in list("vertices")?.children().filter(|n| is(n, "vertex")) {
                o.points.push([num(&v, "x")?, num(&v, "y")?, num(&v, "z")?]);
            }
            let count = o.points.len() as i64;
            let int = |n: &Node, k: &str| {
                let i = n.attribute(k).and_then(|v| v.trim().parse::<i64>().ok());
                i.filter(|i| (0..count).contains(i)).ok_or(BAD_3MF)
            };
            for t in list("triangles")?.children().filter(|n| is(n, "triangle")) {
                o.faces.push([int(&t, "v1")?, int(&t, "v2")?, int(&t, "v3")?]);
            }
        } else if let Some(all) = ob.children().find(|n| is(n, "components")) {
            for c in all.children().filter(|n| is(n, "component")) {
                let to = c
                    .attributes()
                    .find(|a| a.name() == "path" && a.namespace().is_some())
                    .map(|a| a.value());
                let to = to.map_or(file.to_string(), |p| p.trim_start_matches('/').to_string());
                let id = c.attribute("objectid").ok_or(BAD_3MF)?;
                o.made_of.push((to, id.into(), matrix(c.attribute("transform"))?));
            }
        }
        out.insert(ob.attribute("id").ok_or(BAD_3MF)?.to_string(), o);
    }
    Ok(out)
}

/// Parts that only change how others print, such as a support blocker: (object, part).
fn helpers(z: &mut Zip) -> Said<Vec<(String, String)>> {
    let raw = text(z, "Metadata/model_settings.config")?;
    let d = Document::parse(&raw).map_err(|_| BAD_3MF)?;
    let mut out = vec![];
    for ob in d.descendants().filter(|n| is(n, "object")) {
        for p in ob
            .descendants()
            .filter(|n| is(n, "part") && !matches!(n.attribute("subtype"), None | Some("normal_part")))
        {
            let id = |n: &Node| n.attribute("id").unwrap_or_default().to_string();
            out.push((id(&ob), id(&p)));
        }
    }
    Ok(out)
}

struct Walk {
    zip: Zip,
    files: HashMap<String, HashMap<String, Object>>,
    helpers: Vec<(String, String)>,
    out: Soup,
}

impl Walk {
    fn load(&mut self, file: &str) -> Said<()> {
        if !self.files.contains_key(file) {
            let raw = text(&mut self.zip, file)?;
            let d = Document::parse(&raw).map_err(|_| BAD_3MF)?;
            self.files.insert(file.into(), objects(&d, file)?);
        }
        Ok(())
    }

    fn go(&mut self, file: &str, id: &str, m: &Move, top: &str, part: Option<&str>, depth: usize) -> Said<()> {
        if depth > 8 || part.is_some_and(|p| self.helpers.iter().any(|(o, q)| o == top && q == p)) {
            return Ok(());
        }
        self.load(file)?;
        let o = self.files.get(file).and_then(|f| f.get(id)).ok_or(BAD_3MF)?;
        self.out.add(&o.points, &o.faces, m)?;
        for (to, id, at) in o.made_of.clone() {
            self.go(&to, &id, &then(m, &at), top, part.or(Some(&id)), depth + 1)?;
        }
        Ok(())
    }
}

fn threemf(path: &Path) -> Said<Soup> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|_| BAD_3MF)?;
    let mut size = 0_u64;
    for i in 0..zip.len() {
        size = size.saturating_add(zip.by_index_raw(i).map_err(|_| BAD_3MF)?.size());
    }
    if size > BIG {
        return no("that 3MF is too large");
    }
    let names: Vec<String> = zip.file_names().flatten().map(String::from).collect();
    let main = names.iter().find(|n| n.eq_ignore_ascii_case("3d/3dmodel.model"));
    let main = main
        .or_else(|| names.iter().find(|n| n.to_lowercase().ends_with(".model")))
        .ok_or(BAD_3MF)?;
    let helpers = if names.iter().any(|n| n == "Metadata/model_settings.config") {
        helpers(&mut zip)?
    } else {
        vec![]
    };
    let raw = text(&mut zip, main)?;
    let d = Document::parse(&raw).map_err(|_| BAD_3MF)?;
    let mut w = Walk {
        zip,
        files: HashMap::from([(main.clone(), objects(&d, main)?)]),
        helpers,
        out: Soup::default(),
    };
    for item in d
        .descendants()
        .filter(|n| is(n, "item") && n.attribute("printable") != Some("0"))
    {
        let id = item.attribute("objectid").ok_or(BAD_3MF)?;
        w.go(main, id, &matrix(item.attribute("transform"))?, id, None, 0)?;
    }
    let unit = match d.root_element().attribute("unit") {
        Some("micron") => 0.001,
        Some("centimeter") => 10.0,
        Some("inch") => 25.4,
        Some("foot") => 304.8,
        Some("meter") => 1000.0,
        _ => 1.0,
    };
    if unit != 1.0 {
        w.out.points.iter_mut().flatten().for_each(|x| *x *= unit);
    }
    Ok(w.out)
}
