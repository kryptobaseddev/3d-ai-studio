//! Everything goes through `room` (space for the caller to fill) and `answer` (where the last result is).

use crate::{pack, paint::Painter};
use std::cell::RefCell;

#[derive(Default)]
struct State {
    painters: Vec<Option<Painter>>,
    given: Vec<u8>,
    answer: Vec<u8>,
}

thread_local!(static S: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    S.with_borrow_mut(f)
}

fn on<T: Default>(id: u32, f: impl FnOnce(&mut Painter) -> T) -> T {
    with(|s| {
        s.painters
            .get_mut(id as usize)
            .and_then(|p| p.as_mut())
            .map(f)
            .unwrap_or_default()
    })
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

/// Space for `n` bytes. The caller writes them, then makes the call that reads them.
#[unsafe(no_mangle)]
pub extern "C" fn room(n: usize) -> *mut u8 {
    with(|s| {
        s.given = vec![0; n];
        s.given.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn answer() -> *const u8 {
    with(|s| s.answer.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn answer_size() -> usize {
    with(|s| s.answer.len())
}

/// Reads a mesh from `room`: corners (3 floats each), then triangles (3 numbers each). Returns its id, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn open(corners: usize) -> i32 {
    with(|s| {
        let (v, f) = s.given.split_at((corners * 12).min(s.given.len()));
        let v: Vec<_> = floats(v).as_chunks::<3>().0.to_vec();
        let f: Vec<u32> = f.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        if v.len() != corners || f.iter().any(|i| *i as usize >= corners) {
            return -1;
        }
        let p = Some(Painter::new(v, f.as_chunks::<3>().0.to_vec()));
        s.given = vec![];
        let i = s.painters.iter().position(|p| p.is_none()).unwrap_or(s.painters.len());
        if i == s.painters.len() {
            s.painters.push(p)
        } else {
            s.painters[i] = p
        }
        i as i32
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn close(id: u32) {
    with(|s| {
        if let Some(p) = s.painters.get_mut(id as usize) {
            *p = None;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn size(id: u32, x: f32, y: f32, z: f32) {
    on(id, |p| p.size([x, y, z]));
}

#[unsafe(no_mangle)]
pub extern "C" fn dab(id: u32, face: u32, x: f32, y: f32, z: f32, r: f32, color: u32, through: u32) {
    on(id, |p| p.dab(face as usize, [x, y, z], r, color as u8, through != 0));
}

#[unsafe(no_mangle)]
pub extern "C" fn band(id: u32, x: f32, y: f32, z: f32, from: f32, to: f32, color: u32) {
    on(id, |p| p.band([x, y, z], from, to, color as u8));
}

#[unsafe(no_mangle)]
pub extern "C" fn fill(id: u32, face: u32, x: f32, y: f32, z: f32, degrees: f32, color: u32) {
    on(id, |p| p.fill(face as usize, [x, y, z], degrees, color as u8));
}

#[unsafe(no_mangle)]
pub extern "C" fn facing(id: u32, x: f32, y: f32, z: f32, degrees: f32, color: u32) {
    on(id, |p| p.facing([x, y, z], degrees, color as u8));
}

#[unsafe(no_mangle)]
pub extern "C" fn triangle(id: u32, face: u32, color: u32) {
    on(id, |p| p.triangle(face as usize, color as u8));
}

#[unsafe(no_mangle)]
pub extern "C" fn gaps(id: u32, most: f32) -> u32 {
    on(id, |p| p.gaps(most)) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn all(id: u32, color: u32) {
    on(id, |p| p.all(color as u8));
}

/// `room` holds the new number of every color.
#[unsafe(no_mangle)]
pub extern "C" fn swap(id: u32) {
    let to = with(|s| std::mem::take(&mut s.given));
    on(id, |p| p.swap(&to));
}

fn tell(b: Vec<u8>) {
    with(|s| s.answer = b);
}

/// One byte for each triangle.
#[unsafe(no_mangle)]
pub extern "C" fn colors(id: u32) {
    tell(on(id, |p| p.colors().to_vec()));
}

/// Nine floats for each small triangle, then a byte each.
#[unsafe(no_mangle)]
pub extern "C" fn pieces(id: u32) {
    tell(on(id, |p| {
        let (at, c) = p.pieces();
        at.iter().flat_map(|x| x.to_le_bytes()).chain(c).collect()
    }));
}

#[unsafe(no_mangle)]
pub extern "C" fn areas(id: u32) {
    tell(on(id, |p| p.areas().iter().flat_map(|x| x.to_le_bytes()).collect()));
}

#[unsafe(no_mangle)]
pub extern "C" fn save(id: u32) {
    tell(on(id, |p| p.save().into_bytes()));
}

/// Reads saved paint from `room`. 0 if it belongs to another mesh.
#[unsafe(no_mangle)]
pub extern "C" fn load(id: u32) -> u32 {
    let given = with(|s| std::mem::take(&mut s.given));
    on(id, |p| std::str::from_utf8(&given).is_ok_and(|s| p.load(s))) as u32
}

/// Copy the paint of `from` onto `id`.
#[unsafe(no_mangle)]
pub extern "C" fn take(id: u32, from: u32) {
    with(|s| {
        let Some(mut p) = s.painters.get_mut(id as usize).and_then(|p| p.take()) else {
            return;
        };
        if let Some(Some(old)) = s.painters.get(from as usize) {
            p.take(old);
        }
        s.painters[id as usize] = Some(p);
    });
}

/// `room` holds, for each item, a flag (1 stays where it is), the number of points, and the points. -1 points: the ones of
/// the item before it.
fn items() -> Vec<pack::Item> {
    let v = with(|s| floats(&std::mem::take(&mut s.given)));
    let (mut out, mut at): (Vec<pack::Item>, _) = (vec![], 0);
    while at + 2 <= v.len() {
        let fixed = v[at] != 0.0;
        let n = v[at + 1].max(0.0) as usize;
        let tris = match out.last() {
            Some(i) if v[at + 1] < 0.0 => i.tris.clone(),
            _ => {
                let Some(p) = v.get(at + 2..at + 2 + n * 2) else { break };
                p.as_chunks::<2>().0.to_vec().into()
            }
        };
        out.push(pack::Item { tris, fixed });
        at += 2 + n * 2;
    }
    out
}

/// Three floats for each item: how far to move it and 1 for a quarter turn; the first is NaN when there is no room.
#[unsafe(no_mangle)]
pub extern "C" fn arrange(w: f32, d: f32, gap: f32, turn: u32) {
    let got = pack::arrange([w, d], gap, turn != 0, &items());
    let f = |m: &pack::Move| m.map_or([f32::NAN, 0.0, 0.0], |(x, y, q)| [x, y, q as u8 as f32]);
    tell(got.iter().flat_map(f).flat_map(f32::to_le_bytes).collect());
}

/// Two whole numbers for each clash.
#[unsafe(no_mangle)]
pub extern "C" fn clashes(w: f32, d: f32) {
    let got = pack::clashes([w, d], &items());
    tell(
        got.iter()
            .flat_map(|(a, b)| [*a as u32, *b as u32])
            .flat_map(u32::to_le_bytes)
            .collect(),
    );
}
