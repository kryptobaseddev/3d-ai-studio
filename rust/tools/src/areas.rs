//! From a picture to outlines, color areas and heights. Twin of `tools/pictures.py`; the sums follow scipy and scikit-image.

use crate::{
    Said,
    kit::{C, join_flat},
    photo::Photo,
};
use std::collections::{HashMap, HashSet};

/// One number for every dot, row by row from the top.
#[derive(Clone)]
pub struct Grid<T> {
    pub wide: usize,
    pub high: usize,
    pub v: Vec<T>,
}

pub type Mask = Grid<bool>;

impl<T: Copy> Grid<T> {
    pub fn of(im: &Photo, f: impl Fn(&[u8; 4]) -> T) -> Self {
        Self {
            wide: im.wide,
            high: im.high,
            v: im.dots.iter().map(f).collect(),
        }
    }

    pub fn map<U>(&self, f: impl Fn(T) -> U) -> Grid<U> {
        Grid {
            wide: self.wide,
            high: self.high,
            v: self.v.iter().map(|x| f(*x)).collect(),
        }
    }

    pub fn rows(&self) -> impl Iterator<Item = &[T]> {
        self.v.chunks(self.wide)
    }

    pub fn cut(&self, [x0, y0, x1, y1]: [usize; 4]) -> Self {
        Self {
            wide: x1 - x0,
            high: y1 - y0,
            v: self
                .rows()
                .take(y1)
                .skip(y0)
                .flat_map(|r| r[x0..x1].iter().copied())
                .collect(),
        }
    }

    /// The same with `by` dots more on every side, each a copy of the nearest.
    pub fn wider(&self, by: usize) -> Self {
        let near = |i: usize, n: usize| i.saturating_sub(by).min(n - 1);
        let (w, h) = (self.wide + 2 * by, self.high + 2 * by);
        let at = |i: usize| self.v[near(i / w, self.high) * self.wide + near(i % w, self.wide)];
        Self {
            wide: w,
            high: h,
            v: (0..w * h).map(at).collect(),
        }
    }

    /// The middle at the wanted height for each width.
    pub fn crop(&self, aspect: f64) -> Self {
        let (w, h) = (self.wide, self.high);
        if h as f64 / w as f64 > aspect {
            let n = ((w as f64 * aspect) as usize).max(2);
            let y = (h - n) / 2;
            return self.cut([0, y, w, y + n]);
        }
        let n = ((h as f64 / aspect) as usize).max(2);
        let x = (w - n) / 2;
        self.cut([x, 0, x + n, h])
    }
}

impl Mask {
    pub fn all(&self) -> bool {
        self.v.iter().all(|x| *x)
    }

    /// Left, top, right and bottom of what is in it, the last two just past it.
    pub fn bounds(&self) -> [usize; 4] {
        let mut b = [usize::MAX, usize::MAX, 0, 0];
        for (i, _) in self.v.iter().enumerate().filter(|(_, on)| **on) {
            let (x, y) = (i % self.wide, i / self.wide);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
        }
        b
    }
}

impl Grid<f64> {
    /// Softened over `sigma` dots; past the edge the picture is mirrored.
    pub fn soft(&self, sigma: f64) -> Self {
        let r = (4.0 * sigma + 0.5) as i64;
        let k: Vec<f64> = (-r..=r)
            .map(|x| (-0.5 / (sigma * sigma) * (x * x) as f64).exp())
            .collect();
        let sum: f64 = k.iter().sum();
        let k: Vec<f64> = k.iter().map(|x| x / sum).collect();
        let fold = |i: i64, n: usize| {
            let n = n as i64;
            let i = i.rem_euclid(2 * n);
            (if i < n { i } else { 2 * n - 1 - i }) as usize
        };
        let (w, h) = (self.wide, self.high);
        let mut down = vec![0.0; w * h];
        for (y, row) in down.chunks_mut(w).enumerate() {
            for (j, k) in k.iter().enumerate() {
                let from = fold(y as i64 + j as i64 - r, h) * w;
                for (to, v) in row.iter_mut().zip(&self.v[from..from + w]) {
                    *to += v * k;
                }
            }
        }
        let across = down.chunks(w).flat_map(|row| {
            let k = &k;
            (0..w).map(move |x| {
                k.iter()
                    .enumerate()
                    .map(|(j, k)| k * row[fold(x as i64 + j as i64 - r, w)])
                    .sum()
            })
        });
        Self {
            wide: w,
            high: h,
            v: across.collect(),
        }
    }
}

/// The value below which `share` percent of all values are.
pub fn percentile(v: &[f64], share: f64) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    let at = share / 100.0 * (v.len() - 1) as f64;
    let i = at as usize;
    let (a, b) = (v[i], v[(i + 1).min(v.len() - 1)]);
    a + (b - a) * (at - i as f64)
}

/// Brightness from 0 to 1 with the contrast stretched, and height for each width.
pub fn gray(path: &str, most: usize) -> Said<(Grid<f64>, f64)> {
    let im = Photo::open(path, most)?;
    let light = Grid::of(&im, |d| {
        let [r, g, b, a] = d.map(f64::from);
        (r * 0.299 + g * 0.587 + b * 0.114) * a / 255.0 + 255.0 - a
    });
    let (lo, hi) = (percentile(&light.v, 1.0), percentile(&light.v, 99.0));
    let z = light.map(|v| ((v - lo) / (hi - lo).max(1.0)).clamp(0.0, 1.0));
    Ok((z, im.high as f64 / im.wide as f64))
}

/// How a color looks to the eye: lightness, green to red, blue to yellow.
pub fn lab(d: [f64; 3]) -> [f64; 3] {
    let line = |v: f64| {
        if v > 0.04045 {
            ((v + 0.055) / 1.055).powf(2.4)
        } else {
            v / 12.92
        }
    };
    let (r, g, b) = (line(d[0]), line(d[1]), line(d[2]));
    let f = |t: f64| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let x = f((0.412453 * r + 0.357580 * g + 0.180423 * b) / 0.95047);
    let y = f(0.212671 * r + 0.715160 * g + 0.072169 * b);
    let z = f((0.019334 * r + 0.119193 * g + 0.950227 * b) / 1.08883);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// Otsu's best split of all values into two groups.
pub fn split_at(v: &[f64]) -> f64 {
    const N: usize = 256;
    let (lo, hi) = v
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(*x), b.max(*x)));
    if lo == hi {
        return lo;
    }
    let edges = crate::kit::steps(lo, hi, N + 1);
    let mut many = [0u32; N];
    for x in v {
        let mut i = (((x - lo) / (hi - lo) * N as f64) as usize).min(N - 1);
        if *x < edges[i] {
            i -= 1;
        } else if i < N - 1 && *x >= edges[i + 1] {
            i += 1;
        }
        many[i] += 1;
    }
    let mids: Vec<f64> = edges.windows(2).map(|e| (e[0] + e[1]) / 2.0).collect();
    let sums = |order: &mut dyn Iterator<Item = usize>| {
        let (mut n, mut s, mut out) = (0u32, 0.0, vec![]);
        for i in order {
            n += many[i];
            s += f64::from(many[i]) * mids[i];
            out.push((n as f32, s / f64::from(n)));
        }
        out
    };
    let low = sums(&mut (0..N));
    let mut high = sums(&mut (0..N).rev());
    high.reverse();
    let mut best = (f64::NEG_INFINITY, 0);
    for i in 0..N - 1 {
        let ((a, ma), (b, mb)) = (low[i], high[i + 1]);
        let apart = f64::from(a * b) * (ma - mb).powi(2);
        if apart > best.0 {
            best = (apart, i);
        }
    }
    mids[best.1]
}

/// Numbers every connected area from 1, and 0 where nothing is. Dots that only touch at a corner aren't connected.
fn number(on: &Mask) -> (Grid<usize>, usize) {
    let (w, h) = (on.wide, on.high);
    let mut out = on.map(|_| 0);
    let (mut n, mut todo) = (0, vec![]);
    for start in 0..w * h {
        if !on.v[start] || out.v[start] != 0 {
            continue;
        }
        n += 1;
        out.v[start] = n;
        todo.push(start);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            let near = [
                (x > 0, i.wrapping_sub(1)),
                (x + 1 < w, i + 1),
                (y > 0, i.wrapping_sub(w)),
                (y + 1 < h, i + w),
            ];
            for (_, j) in near.into_iter().filter(|(ok, _)| *ok) {
                if on.v[j] && out.v[j] == 0 {
                    out.v[j] = n;
                    todo.push(j);
                }
            }
        }
    }
    (out, n)
}

/// The thing in the picture: what isn't see-through, or whatever differs from the edges.
pub fn subject(im: &Photo) -> Said<Mask> {
    let (w, h) = (im.wide, im.high);
    let clear = im.dots.iter().filter(|d| d[3] < 128).count();
    let mask = if clear as f64 / im.dots.len() as f64 > 0.02 {
        Grid::of(im, |d| d[3] >= 128)
    } else {
        let mut seen: HashMap<[u8; 4], [f64; 3]> = HashMap::new();
        for d in &im.dots {
            seen.entry(*d)
                .or_insert_with(|| lab([d[0], d[1], d[2]].map(|v| f64::from(v) / 255.0)));
        }
        let looks = Grid::of(im, |d| seen[d]);
        let rim = (0..h)
            .filter(|y| *y < 3 || y + 3 >= h)
            .flat_map(|y| (0..w).map(move |x| (x, y)));
        // the corners count twice, once for each side
        let sides = (0..h).flat_map(|y| (0..w).filter(|x| *x < 3 || x + 3 >= w).map(move |x| (x, y)));
        let edge: Vec<[f64; 3]> = rim.chain(sides).map(|(x, y)| looks.v[y * w + x]).collect();
        let mid = [0, 1, 2].map(|c| {
            let mut v: Vec<f64> = edge.iter().map(|e| e[c]).collect();
            v.sort_by(f64::total_cmp);
            (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0
        });
        let off = looks
            .map(|q| q.iter().zip(mid).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt())
            .soft(1.0);
        let least = split_at(&off.v).clamp(8.0, 28.0);
        // only background that touches the border is background
        let (seen, _) = number(&off.map(|d| d <= least));
        let border: HashSet<usize> = (0..w * h)
            .filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1)
            .map(|i| seen.v[i])
            .filter(|n| *n > 0)
            .collect();
        seen.map(|n| !border.contains(&n))
    };
    let (parts, n) = number(&mask);
    if n == 0 {
        return Err("nothing stands out in that picture; use one with a plain background".into());
    }
    let mut sizes = vec![0usize; n + 1];
    for p in parts.v.iter().filter(|p| **p > 0) {
        sizes[*p] += 1;
    }
    let least = (sizes.iter().copied().max().unwrap_or(0) as f64 * 0.02).max(12.0);
    Ok(parts.map(|p| p > 0 && sizes[p] as f64 > least))
}

/// The outline in mm, with `k` mm for each dot, centered on the picture.
pub fn trace(mask: &Mask, k: f64) -> C {
    trace_as(mask, k, 1.0, 0.08)
}

pub fn trace_as(mask: &Mask, k: f64, smooth: f64, detail: f64) -> C {
    const HALF: f64 = 0.5;
    let f = mask.map(|on| f64::from(u8::from(on))).soft(smooth);
    let (w, h) = (f.wide + 4, f.high + 4);
    let mut v = vec![0.0; w * h];
    for (y, row) in f.rows().enumerate() {
        v[(y + 2) * w + 2..][..f.wide].copy_from_slice(row);
    }
    // Every crossing lies between two dots: 2i to the right of dot i, 2i + 1 below it. The inside stays on the left.
    let mut next: HashMap<usize, usize> = HashMap::new();
    let mut order = vec![];
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let i = y * w + x;
            let (top, bottom, left, right) = (2 * i, 2 * (i + w), 2 * i + 1, 2 * (i + 1) + 1);
            let on = [i, i + 1, i + w, i + w + 1].map(|j| v[j] > HALF);
            let lines: &[(usize, usize)] = match on {
                [true, false, false, false] => &[(left, top)],
                [false, true, false, false] => &[(top, right)],
                [false, false, true, false] => &[(bottom, left)],
                [false, false, false, true] => &[(right, bottom)],
                [false, true, true, true] => &[(top, left)],
                [true, false, true, true] => &[(right, top)],
                [true, true, false, true] => &[(left, bottom)],
                [true, true, true, false] => &[(bottom, right)],
                [true, true, false, false] => &[(left, right)],
                [false, false, true, true] => &[(right, left)],
                [true, false, true, false] => &[(bottom, top)],
                [false, true, false, true] => &[(top, bottom)],
                [true, false, false, true] => &[(left, top), (right, bottom)],
                [false, true, true, false] => &[(top, right), (bottom, left)],
                _ => &[],
            };
            for (a, b) in lines {
                next.insert(*a, *b);
                order.push(*a);
            }
        }
    }
    let place = |e: usize| {
        let i = e / 2;
        let j = if e.is_multiple_of(2) { i + 1 } else { i + w };
        let part = (HALF - v[i]) / (v[j] - v[i]);
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        let (x, y) = if e.is_multiple_of(2) {
            (x + part, y)
        } else {
            (x, y + part)
        };
        [
            (x - 2.0 - (mask.wide as f64 - 1.0) / 2.0) * k,
            ((mask.high as f64 - 1.0) / 2.0 - y + 2.0) * k,
        ]
    };
    let mut loops = vec![];
    for start in order {
        let (mut at, mut line) = (start, vec![]);
        while let Some(to) = next.remove(&at) {
            line.push(place(at));
            at = to;
        }
        if line.len() > 4 {
            loops.push(line);
        }
    }
    if loops.is_empty() {
        C::none()
    } else {
        C::even_odd(&loops).simplify(detail)
    }
}

pub fn drop_specks(c: &C, area: f64) -> C {
    join_flat(c.pieces().into_iter().filter(|p| p.area() >= area))
}

/// How many of the 5 by 5 dots around each one are of a kind. Rounded just as scipy does, which settles ties.
fn votes(on: &Mask) -> Vec<f64> {
    let (w, h) = (on.wide, on.high);
    let fold = |i: i64, n: usize| {
        let n = n as i64;
        let i = i.rem_euclid(2 * n);
        (if i < n { i } else { 2 * n - 1 - i }) as usize
    };
    let line = |get: &dyn Fn(usize) -> f64, n: usize| -> Vec<f64> {
        let v: Vec<f64> = (-2..n as i64 + 2).map(|i| get(fold(i, n))).collect();
        let mut sum = 0.0;
        v[..5].iter().for_each(|x| sum += x);
        let mut out = vec![sum / 5.0];
        for i in 0..n - 1 {
            sum += v[i + 5] - v[i];
            out.push(sum / 5.0);
        }
        out
    };
    let mut half = vec![0.0; w * h];
    for x in 0..w {
        for (y, v) in line(&|y| f64::from(u8::from(on.v[y * w + x])), h)
            .into_iter()
            .enumerate()
        {
            half[y * w + x] = v;
        }
    }
    (0..h).flat_map(|y| line(&|x| half[y * w + x], w)).collect()
}

pub fn hex(d: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", d[0], d[1], d[2])
}

/// Up to `n` flat colors as outlines that fit together exactly, the biggest first.
pub fn color_areas(im: &Photo, mask: &Mask, n: usize, k: f64) -> Vec<(String, C)> {
    let inside: Vec<usize> = (0..mask.v.len()).filter(|i| mask.v[*i]).collect();
    let dots: Vec<[u8; 3]> = inside
        .iter()
        .map(|i| [im.dots[*i][0], im.dots[*i][1], im.dots[*i][2]])
        .collect();
    let (palette, which) = few_colors(&dots, n);
    let mut kind = mask.map(|_| usize::MAX);
    for (i, c) in inside.iter().zip(which) {
        kind.v[*i] = c;
    }
    let used: Vec<usize> = (0..n).filter(|c| kind.v.contains(c)).collect();
    // what most neighbors are cleans up specks and soft edges
    let all: Vec<Vec<f64>> = used.iter().map(|c| votes(&kind.map(|x| x == *c))).collect();
    let mut many = vec![0usize; used.len()];
    for i in inside {
        let mut best = 0;
        for c in 1..used.len() {
            if all[c][i] > all[best][i] {
                best = c;
            }
        }
        kind.v[i] = best;
        many[best] += 1;
    }
    let mut order: Vec<usize> = (0..used.len()).collect();
    order.sort_by_key(|c| std::cmp::Reverse(many[*c]));
    let (mut left, mut out) = (trace(mask, k), vec![]);
    for (r, c) in order.iter().enumerate() {
        let rest = kind.map(|x| order[r + 1..].contains(&x));
        let upper = if rest.v.contains(&true) {
            trace(&rest, k) ^ left.clone()
        } else {
            C::none()
        };
        let area = drop_specks(&(left - upper.clone()), 1.2);
        if !area.is_empty() {
            out.push((hex(palette[used[*c]]), area));
        }
        left = upper;
    }
    out
}

/// Colors that differ most, then moved to the middle of the dots nearest to them. Pillow's "maximum coverage" (MIT-CMU
/// license), down to the order in which equally good colors are looked at.
fn few_colors(dots: &[[u8; 3]], n: usize) -> (Vec<[u8; 3]>, Vec<usize>) {
    let far = |a: [u8; 3], b: [u8; 3]| -> u32 { a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum() };
    let mean = |sum: [u64; 3], many: u64| sum.map(|s| (0.5 + s as f64 / many as f64) as u8);
    let add = |sum: &mut [u64; 3], d: &[u8; 3]| sum.iter_mut().zip(d).for_each(|(s, v)| *s += u64::from(*v));
    let mut seen: Vec<([u8; 3], u32)> = in_table_order(dots).into_iter().map(|d| (d, u32::MAX)).collect();
    let mut sum = [0; 3];
    dots.iter().for_each(|d| add(&mut sum, d));
    let mut last = mean(sum, dots.len() as u64);
    let mut colors = vec![];
    for i in 0..n {
        let mut best = (0, dots[0]);
        for (d, off) in &mut seen {
            let new = far(last, *d);
            if i == 1 || new < *off {
                *off = new;
            }
            if *off > best.0 {
                best = (*off, *d);
            }
        }
        colors.push(best.1);
        last = best.1;
    }
    // For every color, all of them from near to far. Later rounds only swap neighbors, as Pillow does, so the order can be
    // slightly off, and so can what `nearest` finds. That is kept: it decides which colors a picture gets.
    let mut order: Vec<Vec<usize>> = (0..n)
        .map(|a| {
            let mut v: Vec<usize> = (0..n).collect();
            v.sort_by_key(|b| far(colors[a], colors[*b]));
            v
        })
        .collect();
    let nearest = |colors: &[[u8; 3]], order: &[Vec<usize>], had: &dyn Fn(usize) -> usize| -> Vec<usize> {
        let mut known: HashMap<[u8; 3], usize> = HashMap::new();
        let pick = |(i, d): (usize, &[u8; 3])| {
            *known.entry(*d).or_insert_with(|| {
                let had = had(i);
                let first = far(colors[had], *d);
                let mut best = (first, had);
                for c in order[had]
                    .iter()
                    .take_while(|c| far(colors[had], colors[**c]) <= first * 4)
                {
                    let off = far(colors[*c], *d);
                    if off < best.0 {
                        best = (off, *c);
                    }
                }
                best.1
            })
        };
        dots.iter().enumerate().map(pick).collect()
    };
    let mut which = nearest(&colors, &order, &|_| 0);
    for round in 0.. {
        let (mut sums, mut many) = (vec![[0; 3]; n], vec![0; n]);
        for (d, c) in dots.iter().zip(&which) {
            add(&mut sums[*c], d);
            many[*c] += 1;
        }
        for c in (0..n).filter(|c| many[*c] > 0) {
            colors[c] = mean(sums[c], many[c]);
        }
        if round > 0 {
            for (a, row) in order.iter_mut().enumerate() {
                for j in 1..n {
                    if far(colors[a], colors[row[j - 1]]) > far(colors[a], colors[row[j]]) {
                        row.swap(j - 1, j);
                    }
                }
            }
        } else {
            for (a, row) in order.iter_mut().enumerate() {
                row.sort_unstable_by_key(|b| (far(colors[a], colors[*b]), *b));
            }
        }
        let new = nearest(&colors, &order, &|i| which[i]);
        let moved = new.iter().zip(&which).filter(|(a, b)| a != b).count();
        which = new;
        if moved <= 2 {
            break;
        }
    }
    (colors, which)
}

/// Every color once, in the order Pillow's hash table holds them.
fn in_table_order(dots: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let hash = |d: &[u8; 3]| {
        let [r, g, b] = d.map(u32::from);
        (r * 463) ^ (g << 8).wrapping_mul(10069) ^ (b << 16).wrapping_mul(64997)
    };
    let mut once: Vec<[u8; 3]> = dots.iter().copied().collect::<HashSet<_>>().into_iter().collect();
    // the table grows when it holds three times as many as it has rows
    let mut rows = 11u32;
    while (once.len() as u32) > rows * 3 {
        rows = rows * 2 + 1;
        while ![1, 3, 7, 9, 11, 13].contains(&(rows & 15)) {
            rows += 1;
        }
    }
    once.sort_by_key(|d| (hash(d) % rows, *d));
    once
}
