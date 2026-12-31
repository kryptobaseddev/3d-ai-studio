//! Painting and arranging, with the very code the browser runs (harness/plate-core). Twin of plate/core.py.

use crate::place::{Place, V};
use plate_core::{
    pack::{self, Item, Move},
    paint::{Painter, SPLIT},
};
use std::{collections::HashMap, rc::Rc, sync::Arc};
use studio3d_spools::{Fail, Res};

/// A shape the plate keeps, around its own middle.
#[derive(Clone, Default)]
pub struct Mesh {
    pub v: Vec<[f32; 3]>,
    pub f: Vec<[u32; 3]>,
}

impl Mesh {
    pub fn of(v: &[V], f: &[[u32; 3]]) -> Self {
        Self {
            v: v.iter().map(|p| p.map(|x| x as f32)).collect(),
            f: f.to_vec(),
        }
    }

    /// Two counts, then the corners, then the triangles.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + 12 * (self.v.len() + self.f.len()));
        out.extend((self.v.len() as u32).to_le_bytes());
        out.extend((self.f.len() as u32).to_le_bytes());
        out.extend(self.v.iter().flatten().flat_map(|x| x.to_le_bytes()));
        out.extend(self.f.iter().flatten().flat_map(|x| x.to_le_bytes()));
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let four = b.as_chunks::<4>().0;
        let [nv, nf] = [four.first()?, four.get(1)?].map(|x| u32::from_le_bytes(*x) as usize);
        let v = four.get(2..2 + nv * 3)?;
        let f = four.get(2 + nv * 3..2 + (nv + nf) * 3)?;
        let made = Self {
            v: v.as_chunks::<3>().0.iter().map(|p| p.map(f32::from_le_bytes)).collect(),
            f: f.as_chunks::<3>().0.iter().map(|p| p.map(u32::from_le_bytes)).collect(),
        };
        (made.f.iter().flatten().all(|i| (*i as usize) < nv)).then_some(made)
    }

    pub fn points(&self) -> impl Iterator<Item = V> {
        self.v.iter().map(|p| p.map(f64::from))
    }

    pub fn painter(&self, size: [f64; 3], paint: &str) -> Res<Painter> {
        let mut p = Painter::new(self.v.clone(), self.f.clone());
        p.size(size.map(|x| x as f32));
        if !paint.is_empty() && !p.load(paint) {
            return Err(Fail::Value("that couldn't be done to this shape".into()));
        }
        Ok(p)
    }
}

pub const ONE: [f64; 3] = [1.0; 3];

/// A shape that was painted before, in the same place as the new one.
pub struct Old {
    pub mesh: Mesh,
    pub size: [f64; 3],
    pub paint: String,
    /// counts as painted in this color where nothing else is
    pub color: Option<usize>,
}

/// The paint of these on another shape, wherever their surface is still there.
pub fn take(new: &Mesh, from: &[Old]) -> Res<String> {
    let mut p = new.painter(ONE, "")?;
    for o in from {
        let mut old = o.mesh.painter(o.size, &o.paint)?;
        if let Some(c) = o.color {
            old.swap(&[c as u8]);
        }
        p.take(&old);
    }
    Ok(p.save())
}

/// A mirrored shape is inside out. Its triangles the right way round, with their paint.
pub fn turned_over(v: &[V], f: &[[u32; 3]], paint: String) -> Res<(Vec<[u32; 3]>, String)> {
    let over: Vec<_> = f.iter().map(|[a, b, c]| [*c, *b, *a]).collect();
    // whole triangles don't care which way round they are
    if !paint
        .split(',')
        .any(|r| r.split('*').next().is_some_and(|c| c.len() > 2))
    {
        return Ok((over, paint));
    }
    // mirrored back, and drawn mirrored: outside is outside
    let was: Vec<V> = v.iter().map(|p| [-p[0], p[1], p[2]]).collect();
    let old = Old {
        mesh: Mesh::of(&was, f),
        size: [-1.0, 1.0, 1.0],
        paint,
        color: None,
    };
    let paint = take(&Mesh::of(v, &over), &[old])?;
    Ok((over, paint))
}

/// One `paint_color` for each triangle, from the short form the plate keeps.
pub fn codes(paint: &str, count: usize) -> Res<Vec<&str>> {
    if paint.is_empty() {
        return Ok(vec![""; count]);
    }
    let mut out = Vec::with_capacity(count);
    let wrong = || Fail::Value("this paint belongs to another shape".into());
    for run in paint.split(',') {
        let (c, n) = run.split_once('*').unwrap_or((run, "1"));
        let n: usize = n.parse().map_err(|_| wrong())?;
        if n > count - out.len() {
            return Err(wrong());
        }
        out.extend(std::iter::repeat_n(c, n));
    }
    if out.len() == count { Ok(out) } else { Err(wrong()) }
}

/// The short form of those.
pub fn short<S: AsRef<str>>(all: impl IntoIterator<Item = S>) -> String {
    let mut runs: Vec<(S, usize)> = vec![];
    for c in all {
        match runs.last_mut() {
            Some((last, n)) if last.as_ref() == c.as_ref() => *n += 1,
            _ => runs.push((c, 1)),
        }
    }
    if runs.iter().all(|(c, _)| c.as_ref().is_empty()) {
        return String::new();
    }
    let each = |(c, n): &(S, usize)| match n {
        1 => c.as_ref().to_string(),
        n => format!("{}*{n}", c.as_ref()),
    };
    runs.iter().map(each).collect::<Vec<_>>().join(",")
}

/// The code of a whole triangle in this color.
pub fn code(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => "4".into(),
        2 => "8".into(),
        n => format!("{:X}C", n - 3),
    }
}

/// Every painted piece as a triangle of its own: its color number, 0 for the part's own.
pub fn leaves(m: &Mesh, paint: &str) -> Res<Vec<([[f32; 3]; 3], u8)>> {
    let p = m.painter(ONE, paint)?;
    let whole = p.colors().iter().enumerate().filter(|(_, c)| **c != SPLIT);
    let mut out: Vec<_> = whole.map(|(i, c)| (m.f[i].map(|k| m.v[k as usize]), *c)).collect();
    let (at, colors) = p.pieces();
    let small = at.as_chunks::<3>().0.as_chunks::<3>().0;
    out.extend(small.iter().copied().zip(colors));
    Ok(out)
}

/// Something to arrange: its shapes by name, and where they are.
pub struct Thing {
    pub parts: Vec<(String, Arc<Mesh>)>,
    pub place: Place,
    pub fixed: bool,
}

fn items(all: &[Thing]) -> Vec<Item> {
    // a shape in the same place is drawn once
    type Key<'a> = (Vec<&'a str>, [[u64; 4]; 3]);
    let mut known: HashMap<Key, Rc<Vec<[f32; 2]>>> = HashMap::new();
    let mut out = vec![];
    for t in all {
        let key = (
            t.parts.iter().map(|(n, _)| n.as_str()).collect(),
            t.place.map(|r| r.map(f64::to_bits)),
        );
        let tris = known.entry(key).or_insert_with(|| {
            let [a, b, _] = t.place;
            let one = |m: &Mesh| {
                let flat = |i: &u32| {
                    let [x, y, z] = m.v[*i as usize].map(f64::from);
                    [a, b].map(|r| (r[0] * x + r[1] * y + r[2] * z + r[3]) as f32)
                };
                m.f.iter().flatten().map(flat).collect::<Vec<_>>()
            };
            Rc::new(t.parts.iter().flat_map(|(_, m)| one(m)).collect())
        });
        out.push(Item {
            tris: tris.clone(),
            fixed: t.fixed,
        });
    }
    out
}

pub fn clashes(bed: [f64; 2], all: &[Thing]) -> Vec<(usize, usize)> {
    pack::clashes(bed.map(|x| x as f32), &items(all))
}

pub fn arrange(bed: [f64; 2], gap: f64, all: &[Thing]) -> Vec<Move> {
    let (bed, gap, items) = (bed.map(|x| x as f32), gap as f32, items(all));
    let got = pack::arrange(bed, gap, false, &items);
    if got.iter().all(Option::is_some) {
        return got;
    }
    // a quarter turn only when it helps
    let turned = pack::arrange(bed, gap, true, &items);
    let many = |g: &[Move]| g.iter().flatten().count();
    if many(&turned) > many(&got) { turned } else { got }
}
