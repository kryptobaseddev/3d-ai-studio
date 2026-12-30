//! Finding free places on the plate. Every part is drawn from above on a 1 mm grid, so round and hollow shapes nest.

use std::rc::Rc;

/// Rows of 64-cell words.
#[derive(Clone)]
struct Mask {
    w: usize,
    h: usize,
    rows: Vec<Vec<u64>>,
    /// The grid cell of the mask's corner, from the part's own zero.
    x0: i32,
    y0: i32,
}

impl Mask {
    fn new(w: usize, h: usize, x0: i32, y0: i32) -> Self {
        Mask {
            w,
            h,
            rows: vec![vec![0; w / 64 + 1]; h],
            x0,
            y0,
        }
    }
    fn set(&mut self, x: usize, y: usize) {
        if x < self.w && y < self.h {
            self.rows[y][x / 64] |= 1 << (x % 64);
        }
    }
    fn get(&self, x: usize, y: usize) -> bool {
        self.rows[y][x / 64] >> (x % 64) & 1 == 1
    }

    /// From triangles seen from above. `grow` is the room to keep around them, in mm.
    fn draw(tris: &[[f32; 2]], grow: f32) -> Option<Self> {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in tris {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if tris.is_empty() || !(hi[0] - lo[0]).is_finite() || (hi[0] - lo[0]).max(hi[1] - lo[1]) > 2000.0 {
            return None;
        }
        let pad = grow.ceil() as i32 + 1;
        let (x0, y0) = (lo[0].floor() as i32 - pad, lo[1].floor() as i32 - pad);
        let (w, h) = (
            (hi[0].ceil() as i32 + pad - x0) as usize,
            (hi[1].ceil() as i32 + pad - y0) as usize,
        );
        let mut m = Mask::new(w, h, x0, y0);
        for t in tris.chunks_exact(3) {
            let q = [0, 1, 2].map(|i| [t[i][0] - x0 as f32, t[i][1] - y0 as f32]);
            // its sides, so thin parts are not missed, then its inside
            for i in 0..3 {
                let (a, b) = (q[i], q[(i + 1) % 3]);
                let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) * 2.0).ceil().max(1.0);
                for k in 0..=n as i32 {
                    let s = k as f32 / n;
                    m.set((a[0] + (b[0] - a[0]) * s) as usize, (a[1] + (b[1] - a[1]) * s) as usize);
                }
            }
            let y = |f: fn(f32, f32) -> f32| f(f(q[0][1], q[1][1]), q[2][1]);
            for r in y(f32::min) as usize..=(y(f32::max) as usize).min(h - 1) {
                let c = r as f32 + 0.5;
                let (mut l, mut g) = (f32::MAX, f32::MIN);
                for i in 0..3 {
                    let (a, b) = (q[i], q[(i + 1) % 3]);
                    if (a[1] <= c) != (b[1] <= c) {
                        let x = a[0] + (c - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                        l = l.min(x);
                        g = g.max(x);
                    }
                }
                if l < g {
                    (l as usize..=g as usize).for_each(|x| m.set(x, r));
                }
            }
        }
        if grow <= 0.0 {
            return Some(m);
        }
        let mut out = Mask::new(w, h, x0, y0);
        let r = grow.ceil() as i32;
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if !m.get(x as usize, y as usize) {
                    continue;
                }
                // only the rim has to spread; the inside is covered by its neighbors
                let inside = x > 0
                    && y > 0
                    && x + 1 < w as i32
                    && y + 1 < h as i32
                    && m.get(x as usize - 1, y as usize)
                    && m.get(x as usize + 1, y as usize)
                    && m.get(x as usize, y as usize - 1)
                    && m.get(x as usize, y as usize + 1);
                if inside {
                    out.set(x as usize, y as usize);
                    continue;
                }
                for dy in -r..=r {
                    for dx in -r..=r {
                        if (dx * dx + dy * dy) as f32 <= grow * grow && x + dx >= 0 && y + dy >= 0 {
                            out.set((x + dx) as usize, (y + dy) as usize);
                        }
                    }
                }
            }
        }
        Some(out)
    }

    fn count(&self) -> u32 {
        self.rows.iter().flatten().map(|w| w.count_ones()).sum()
    }

    /// Whether `m`, moved by (x, y) cells, meets anything here. Outside is free here; `fits` checks the plate's edge.
    fn meets(&self, m: &Mask, x: i32, y: i32) -> bool {
        for (r, row) in m.rows.iter().enumerate() {
            let yy = y + r as i32;
            if yy < 0 || yy >= self.h as i32 {
                continue;
            }
            let mine = &self.rows[yy as usize];
            let (word, bit) = (x.div_euclid(64), x.rem_euclid(64) as u32);
            for (k, &b) in row.iter().enumerate() {
                if b == 0 {
                    continue;
                }
                let at = |i: i32| usize::try_from(i).ok().and_then(|i| mine.get(i)).copied().unwrap_or(0);
                let i = word + k as i32;
                if at(i) & (b << bit) != 0 || bit > 0 && at(i + 1) & (b >> (64 - bit)) != 0 {
                    return true;
                }
            }
        }
        false
    }

    fn put(&mut self, m: &Mask, x: i32, y: i32) {
        for r in 0..m.h {
            for c in 0..m.w {
                let (xx, yy) = (x + c as i32, y + r as i32);
                if xx >= 0 && yy >= 0 && m.get(c, r) {
                    self.set(xx as usize, yy as usize);
                }
            }
        }
    }
}

pub struct Item {
    /// Corners seen from above, three for each triangle. Copies share them.
    pub tris: Rc<Vec<[f32; 2]>>,
    pub fixed: bool,
}

/// Where to move each item, in whole mm, and whether to turn it a quarter first (around its own zero). None: no room.
pub type Move = Option<(f32, f32, bool)>;

struct Todo {
    item: usize,
    /// With room around it, as it is and turned a quarter.
    ways: Rc<Vec<Mask>>,
    shape: (u32, usize, usize),
}

/// Parts go in the middle of the plate. When they don't all fit that way, row by row from the front fits more.
pub fn arrange(bed: [f32; 2], gap: f32, turn: bool, items: &[Item]) -> Vec<Move> {
    let (w, h) = (bed[0] as i32, bed[1] as i32);
    let mut used = Mask::new(w as usize, h as usize, 0, 0);
    let grow = gap / 2.0; // half the gap around each of two neighbors
    let mut todo: Vec<Todo> = vec![];
    let mut drawn: Option<(Rc<Vec<[f32; 2]>>, Rc<Vec<Mask>>)> = None;
    for (i, it) in items.iter().enumerate() {
        if it.fixed {
            if let Some(m) = Mask::draw(&it.tris, grow) {
                used.put(&m, m.x0, m.y0);
            }
            continue;
        }
        let ways = match &drawn {
            Some((t, w)) if Rc::ptr_eq(t, &it.tris) => w.clone(),
            _ => {
                let quarter = || it.tris.iter().map(|p| [-p[1], p[0]]).collect::<Vec<_>>();
                let first = Mask::draw(&it.tris, grow).into_iter();
                let w: Rc<Vec<_>> = Rc::new(
                    first
                        .chain(turn.then(|| Mask::draw(&quarter(), grow)).flatten())
                        .collect(),
                );
                drawn = Some((it.tris.clone(), w.clone()));
                w
            }
        };
        if let Some(m) = ways.first() {
            let shape = (m.count(), m.w, m.h);
            todo.push(Todo { item: i, ways, shape });
        }
    }
    todo.sort_by_key(|t| (std::cmp::Reverse(t.shape.0), t.item));
    let mut spots: Vec<(i32, i32)> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).collect();
    let mut out = vec![None; items.len()];
    items
        .iter()
        .zip(&mut out)
        .filter(|x| x.0.fixed)
        .for_each(|x| *x.1 = Some((0.0, 0.0, false)));
    let rows = place(&todo, &spots, used.clone(), grow, false, out.clone());
    spots.sort_by_key(|s| (s.0 * 2 - w).pow(2) + (s.1 * 2 - h).pow(2));
    let middle = place(&todo, &spots, used, grow, true, out);
    let fit = |o: &[Move]| o.iter().flatten().count();
    if fit(&rows) <= fit(&middle) {
        return middle;
    }
    if items.iter().any(|i| i.fixed) {
        rows
    } else {
        center(bed, items, rows)
    }
}

/// `spots` are cells for the middle of a part, or for its front left corner.
fn place(
    todo: &[Todo],
    spots: &[(i32, i32)],
    mut used: Mask,
    grow: f32,
    middle: bool,
    mut out: Vec<Move>,
) -> Vec<Move> {
    let (w, h, edge) = (used.w as i32, used.h as i32, grow.ceil() as i32 + 1);
    // copies of one shape take the next free spot, not all spots again
    let mut last = ((0, 0, 0), [0; 2]);
    for t in todo {
        if last.0 != t.shape {
            last = (t.shape, [0; 2]);
        }
        let mut found: Option<(usize, i32, i32, usize)> = None;
        for (k, m) in t.ways.iter().enumerate() {
            let until = found.map_or(spots.len(), |f| f.3);
            for (n, s) in spots.iter().enumerate().take(until).skip(last.1[k]) {
                let off = if middle {
                    (m.w as i32 / 2, m.h as i32 / 2)
                } else {
                    (edge, edge)
                };
                let (x, y) = (s.0 - off.0, s.1 - off.1);
                last.1[k] = n;
                let on = x + edge >= 0 && y + edge >= 0 && x + m.w as i32 - edge <= w && y + m.h as i32 - edge <= h;
                if on && !used.meets(m, x, y) {
                    found = Some((k, x, y, n));
                    break;
                }
            }
        }
        if let Some((k, x, y, _)) = found {
            let m = &t.ways[k];
            used.put(m, x, y);
            out[t.item] = Some(((x - m.x0) as f32, (y - m.y0) as f32, k == 1));
        }
    }
    out
}

fn center(bed: [f32; 2], items: &[Item], mut moves: Vec<Move>) -> Vec<Move> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for (i, m) in items.iter().zip(&moves) {
        let Some((x, y, q)) = m else { continue };
        for p in i.tris.iter() {
            let p = if *q {
                [-p[1] + x, p[0] + y]
            } else {
                [p[0] + x, p[1] + y]
            };
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    let by = [0, 1].map(|k| (bed[k] - lo[k] - hi[k]) / 2.0);
    moves
        .iter_mut()
        .flatten()
        .for_each(|m| *m = (m.0 + by[0], m.1 + by[1], m.2));
    moves
}

/// Pairs of items that stand in each other's way, and (i, i) for one that hangs over the edge.
pub fn clashes(bed: [f32; 2], items: &[Item]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let ms: Vec<_> = items.iter().map(|i| Mask::draw(&i.tris, 0.0)).collect();
    for i in 0..ms.len() {
        if items[i]
            .tris
            .iter()
            .any(|p| p[0] < -0.01 || p[1] < -0.01 || p[0] > bed[0] + 0.01 || p[1] > bed[1] + 0.01)
        {
            out.push((i, i));
        }
        for j in i + 1..ms.len() {
            if let (Some(a), Some(b)) = (&ms[i], &ms[j])
                && a.meets(b, b.x0 - a.x0, b.y0 - a.y0)
            {
                out.push((i, j));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, s: f32) -> Vec<[f32; 2]> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y], [x + s, y + s], [x, y + s]]
    }
    fn at(t: &[[f32; 2]], m: Move) -> Vec<[f32; 2]> {
        let (x, y, q) = m.unwrap();
        t.iter()
            .map(|p| if q { [-p[1] + x, p[0] + y] } else { [p[0] + x, p[1] + y] })
            .collect()
    }

    #[test]
    fn copies_keep_their_distance_and_stay_on() {
        let items: Vec<_> = (0..12)
            .map(|_| Item {
                tris: Rc::new(square(-10.0, -10.0, 20.0)),
                fixed: false,
            })
            .collect();
        let got = arrange([100.0, 100.0], 4.0, true, &items);
        let boxes: Vec<_> = got.iter().map(|m| at(&items[0].tris, *m)).collect();
        for (i, a) in boxes.iter().enumerate() {
            assert!(a.iter().flatten().all(|v| (0.0..=100.0).contains(v)));
            for b in &boxes[i + 1..] {
                let away = (a[0][0] - b[0][0]).abs().max((a[0][1] - b[0][1]).abs());
                assert!(away >= 24.0, "{away}");
            }
        }
    }

    #[test]
    fn what_is_fixed_stays_and_what_has_no_room_says_so() {
        let fixed = Item {
            tris: Rc::new(square(0.0, 0.0, 60.0)),
            fixed: true,
        };
        let small = Item {
            tris: Rc::new(square(0.0, 0.0, 30.0)),
            fixed: false,
        };
        let big = Item {
            tris: Rc::new(square(0.0, 0.0, 60.0)),
            fixed: false,
        };
        let got = arrange([100.0, 100.0], 2.0, true, &[fixed, small, big]);
        assert_eq!(got[0], Some((0.0, 0.0, false)));
        assert!(got[1].is_some() && got[2].is_none());
    }

    #[test]
    fn clashes_are_named() {
        let items = [
            square(10.0, 10.0, 20.0),
            square(25.0, 10.0, 20.0),
            square(90.0, 50.0, 20.0),
        ]
        .map(|tris| Item {
            tris: Rc::new(tris),
            fixed: false,
        });
        assert_eq!(clashes([100.0, 100.0], &items), vec![(0, 1), (2, 2)]);
    }
}
