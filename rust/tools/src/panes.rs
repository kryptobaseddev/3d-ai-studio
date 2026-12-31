//! A picture in patches of about one color, for stained glass. Follows scikit-image's "slic" (BSD license) and scipy's
//! grouping (BSD license) step by step, with the same random numbers, so that both versions give the same panes.

use crate::areas::{Grid, Mask, lab};
use crate::photo::Photo;

/// numpy's older random numbers, the Mersenne Twister.
struct Twister {
    state: [u32; 624],
    at: usize,
}

impl Twister {
    fn new(seed: u32) -> Self {
        let mut state = [seed; 624];
        for i in 1..624 {
            let was = state[i - 1];
            state[i] = (was ^ (was >> 30)).wrapping_mul(1_812_433_253).wrapping_add(i as u32);
        }
        Self { state, at: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.at == 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % 624] & 0x7fff_ffff);
                let odd = if y & 1 == 1 { 0x9908_b0df } else { 0 };
                self.state[i] = self.state[(i + 397) % 624] ^ (y >> 1) ^ odd;
            }
            self.at = 0;
        }
        let mut y = self.state[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// From 0 to `most`, that one too.
    fn up_to(&mut self, most: usize) -> usize {
        if most == 0 {
            return 0;
        }
        let mask = u32::MAX >> (most as u32).leading_zeros();
        loop {
            let v = (self.next() & mask) as usize;
            if v <= most {
                return v;
            }
        }
    }

    fn part(&mut self) -> f64 {
        let (a, b) = (self.next() >> 5, self.next() >> 6);
        (f64::from(a) * 67_108_864.0 + f64::from(b)) / 9_007_199_254_740_992.0
    }

    /// `many` different numbers below `n`, in order.
    fn some(&mut self, n: usize, many: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            all.swap(i, self.up_to(i));
        }
        all.truncate(many);
        all.sort_unstable();
        all
    }
}

fn off<const N: usize>(a: &[f64; N], b: &[f64; N]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum()
}

/// Moves every middle to the middle of the points nearest to it, a few times. A middle without points stays.
fn group<const N: usize>(points: &[[f64; N]], mut mids: Vec<[f64; N]>, times: usize) -> (Vec<[f64; N]>, Vec<usize>) {
    let mut which = vec![];
    for _ in 0..times {
        which = points
            .iter()
            .map(|p| {
                let mut best = (f64::INFINITY, 0);
                for (i, m) in mids.iter().enumerate() {
                    let d = off(p, m);
                    if d < best.0 {
                        best = (d, i);
                    }
                }
                best.1
            })
            .collect();
        let mut sums = vec![([0.0; N], 0usize); mids.len()];
        for (p, i) in points.iter().zip(&which) {
            sums[*i].0.iter_mut().zip(p).for_each(|(s, v)| *s += v);
            sums[*i].1 += 1;
        }
        for (m, (sum, n)) in mids.iter_mut().zip(sums).filter(|(_, (_, n))| *n > 0) {
            *m = sum.map(|s| s / n as f64);
        }
    }
    (mids, which)
}

/// The colors sorted into `n` groups: the color of each group, and the group of each color.
pub fn few(colors: &[[f64; 3]], n: usize) -> (Vec<[f64; 3]>, Vec<usize>) {
    let mut dice = Twister::new(1);
    let mut mids = vec![colors[dice.up_to(colors.len() - 1)]];
    while mids.len() < n {
        let far: Vec<f64> = colors
            .iter()
            .map(|c| mids.iter().map(|m| off(m, c)).fold(f64::INFINITY, f64::min))
            .collect();
        let all: f64 = far.iter().sum();
        let (r, mut sum) = (dice.part(), 0.0);
        let at = far.iter().position(|d| {
            sum += d / all;
            sum >= r
        });
        mids.push(colors[at.unwrap_or(colors.len() - 1)]);
    }
    group(colors, mids, 10)
}

/// The first one and the step to the next, down and across, for about `n` points spread evenly.
fn spread(high: usize, wide: usize, n: usize) -> [(usize, usize); 2] {
    let all = (high * wide) as f64;
    if all <= n as f64 {
        return [(0, 1); 2];
    }
    // as if the picture were a box one dot deep, which is how the original sees it
    let dims = [1.0, high.min(wide) as f64, high.max(wide) as f64];
    let mut step = [(all / n as f64).cbrt(); 3];
    if dims.iter().zip(step).any(|(d, s)| *d < s) {
        step[0] = dims[0];
        step[1..].fill((all / n as f64).sqrt());
        if !dims.iter().zip(step).all(|(d, s)| *d >= s) {
            step[1] = dims[1];
            step[2] = dims[2] / n as f64;
        }
    }
    let [_, short, long] = step.map(|s| ((s / 2.0).floor() as usize, (s.round_ties_even() as usize).max(1)));
    if high <= wide { [short, long] } else { [long, short] }
}

/// Patches numbered from 1, about `n` of them; 0 is outside the mask.
pub fn patches(im: &Photo, mask: Option<&Mask>, n: usize) -> Grid<usize> {
    let (w, h) = (im.wide, im.high);
    let inside = |i: usize| mask.is_none_or(|m| m.v[i]);
    let (mut lo, mut hi) = (u8::MAX, 0);
    for d in im
        .dots
        .iter()
        .enumerate()
        .filter(|(i, _)| inside(*i))
        .flat_map(|(_, d)| &d[..3])
    {
        (lo, hi) = (lo.min(*d), hi.max(*d));
    }
    let (low, high) = (f64::from(lo) / 255.0, f64::from(hi) / 255.0);
    let span = if hi == lo { 1.0 } else { high - low };
    let seen = Grid::of(im, |d| {
        lab([d[0], d[1], d[2]].map(|v| (f64::from(v) / 255.0 - low) / span))
    });
    let soft = [0, 1, 2].map(|c| seen.map(|q| q[c]).soft(1.5));
    let looks: Vec<[f64; 3]> = (0..w * h)
        .map(|i| [0, 1, 2].map(|c| soft[c].v[i] * (1.0 / 14.0)))
        .collect();

    let place = |i: usize| [(i / w) as f64, (i % w) as f64];
    let (mids, step) = if mask.is_some() {
        let all: Vec<[f64; 2]> = (0..w * h).filter(|i| inside(*i)).map(place).collect();
        let mut dice = Twister::new(123);
        let first = dice.some(all.len(), n);
        let many = 100 * n;
        let mids = first.iter().map(|i| all[*i]).collect();
        let (mids, _) = if all.len() > many {
            let some: Vec<[f64; 2]> = dice.some(all.len(), many).into_iter().map(|i| all[i]).collect();
            group(&some, mids, 5)
        } else {
            group(&all, mids, 5)
        };
        let mut sum = [0.0; 2];
        for (i, a) in mids.iter().enumerate() {
            let mut best = (f64::INFINITY, 0);
            for (j, b) in mids.iter().enumerate().filter(|(j, _)| *j != i) {
                let d = off(a, b).sqrt();
                if d < best.0 {
                    best = (d, j);
                }
            }
            let b = mids[best.1];
            sum = [sum[0] + (a[0] - b[0]).abs(), sum[1] + (a[1] - b[1]).abs()];
        }
        let step = sum.map(|s| s / mids.len() as f64);
        (mids, step[0].max(step[1]))
    } else {
        let [(y0, dy), (x0, dx)] = spread(h, w, n);
        let ys = (y0..h).step_by(dy);
        let mids = ys
            .flat_map(|y| (x0..w).step_by(dx).map(move |x| [y as f64, x as f64]))
            .collect();
        (mids, dy.max(dx) as f64)
    };
    let count = mids.len();
    let mut spots: Vec<[f64; 5]> = mids.iter().map(|m| [m[0], m[1], 0.0, 0.0, 0.0]).collect();
    let step = step as f32;
    let near = 1.0 / f64::from(step * step);
    if mask.is_some() {
        settle(&mut spots, &looks, (w, h), &inside, near, false);
    }
    let labels = settle(&mut spots, &looks, (w, h), &inside, near, true);
    let all = (0..w * h).filter(|i| inside(*i)).count();
    let size = all as f64 / count as f64;
    Grid {
        wide: w,
        high: h,
        v: connected(&labels, (w, h), (0.5 * size) as usize, (3.0 * size) as usize),
    }
}

/// Gives every dot to the closest spot by place and, with `colors`, by color, and moves the spots; at most ten times.
fn settle(
    spots: &mut [[f64; 5]],
    looks: &[[f64; 3]],
    (w, h): (usize, usize),
    inside: &dyn Fn(usize) -> bool,
    near: f64,
    colors: bool,
) -> Vec<usize> {
    let [(_, dy), (_, dx)] = spread(h, w, spots.len());
    let mut labels = vec![0; w * h];
    for _ in 0..10 {
        let mut best = vec![f64::MAX; w * h];
        let mut moved = false;
        for (k, s) in spots.iter().enumerate() {
            let reach = |at: f64, step: usize, most: usize| {
                let r = 2.0 * step as f64;
                ((at - r).max(0.0) as usize)..((at + r + 1.0).min(most as f64) as usize)
            };
            if s[0].is_nan() {
                continue;
            }
            for y in reach(s[0], dy, h) {
                let far = (s[0] - y as f64).powi(2);
                for x in reach(s[1], dx, w) {
                    let i = y * w + x;
                    if !inside(i) {
                        continue;
                    }
                    let mut d = (far + (s[1] - x as f64).powi(2)) * near;
                    if colors {
                        d += off(&looks[i], &[s[2], s[3], s[4]]);
                    }
                    if best[i] > d {
                        best[i] = d;
                        labels[i] = k + 1;
                        moved = true;
                    }
                }
            }
        }
        if !moved {
            break;
        }
        let mut many = vec![0usize; spots.len()];
        spots.fill([0.0; 5]);
        for (i, k) in labels.iter().enumerate().filter(|(_, k)| **k > 0) {
            many[k - 1] += 1;
            let l = looks[i];
            let add = [(i / w) as f64, (i % w) as f64, l[0], l[1], l[2]];
            spots[k - 1].iter_mut().zip(add).for_each(|(s, v)| *s += v);
        }
        for (s, n) in spots.iter_mut().zip(many) {
            *s = s.map(|v| v / n as f64);
        }
    }
    labels
}

/// Every patch in one piece: loose bits smaller than `least` join a neighbor.
fn connected(labels: &[usize], (w, h): (usize, usize), least: usize, most: usize) -> Vec<usize> {
    let mut out = vec![0; w * h];
    let mut new = 1;
    for start in 0..w * h {
        if labels[start] == 0 || out[start] > 0 {
            continue;
        }
        let (mut beside, label) = (new, labels[start]);
        out[start] = new;
        let (mut list, mut at) = (vec![start], 0);
        while at < list.len() && list.len() < most {
            let i = list[at];
            let (x, y) = (i % w, i / w);
            let near = [
                (x + 1 < w, i + 1),
                (x > 0, i.wrapping_sub(1)),
                (y + 1 < h, i + w),
                (y > 0, i.wrapping_sub(w)),
            ];
            for (_, j) in near.into_iter().filter(|(ok, _)| *ok) {
                if labels[j] == label && out[j] == 0 {
                    out[j] = new;
                    list.push(j);
                    if list.len() >= most {
                        break;
                    }
                } else if out[j] > 0 && out[j] != new {
                    beside = out[j];
                }
            }
            at += 1;
        }
        if list.len() < least {
            list.iter().for_each(|i| out[*i] = beside);
        } else {
            new += 1;
        }
    }
    out
}
