//! Opening a picture and making it smaller, dot for dot as Pillow does it (Pillow's own method, MIT-CMU license).

use crate::Said;
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::{f64::consts::PI, path::Path};

/// A picture of red, green, blue and opacity, row by row from the top.
#[derive(Clone)]
pub struct Photo {
    pub wide: usize,
    pub high: usize,
    pub dots: Vec<[u8; 4]>,
}

const MOST_DOTS: u64 = 80_000_000;

fn dots(im: DynamicImage) -> Vec<[u8; 4]> {
    let deep = |v: u16| (v >> 8) as u8;
    match im {
        // Pillow keeps the upper half of a 16-bit color
        DynamicImage::ImageRgb16(p) => p.pixels().map(|q| [deep(q[0]), deep(q[1]), deep(q[2]), 255]).collect(),
        DynamicImage::ImageRgba16(p) => p.pixels().map(|q| q.0.map(deep)).collect(),
        DynamicImage::ImageLuma16(p) => p.pixels().map(|q| [deep(q[0]), deep(q[0]), deep(q[0]), 255]).collect(),
        DynamicImage::ImageLumaA16(p) => p
            .pixels()
            .map(|q| [deep(q[0]), deep(q[0]), deep(q[0]), deep(q[1])])
            .collect(),
        im => im.into_rgba8().pixels().map(|q| q.0).collect(),
    }
}

impl Photo {
    /// The picture the right way up, at most `most` dots wide and high.
    pub fn open(path: &str, most: usize) -> Said<Self> {
        let bad = |why: &str| format!("that picture could not be opened ({why})");
        let mut from = ImageReader::open(Path::new(path))
            .and_then(ImageReader::with_guessed_format)
            .map_err(|_| bad("the file can't be read"))?;
        from.no_limits();
        let mut from = from.into_decoder().map_err(|_| bad("it is no picture, or damaged"))?;
        let (w, h) = from.dimensions();
        if u64::from(w) * u64::from(h) > MOST_DOTS {
            return Err("that picture is too large; save a smaller copy first".into());
        }
        let turn = from.orientation();
        let mut im = DynamicImage::from_decoder(from).map_err(|_| bad("it is no picture, or damaged"))?;
        if let Ok(turn) = turn {
            im.apply_orientation(turn);
        }
        let (wide, high) = (im.width() as usize, im.height() as usize);
        let whole = Self {
            wide,
            high,
            dots: dots(im),
        };
        let small = whole.shrink(most);
        if small.wide.min(small.high) < 8 {
            return Err("that picture is too small".into());
        }
        Ok(small)
    }

    fn shrink(self, most: usize) -> Self {
        let (wide, high) = (self.wide, self.high);
        if most >= wide && most >= high {
            return self;
        }
        let aspect = wide as f64 / high as f64;
        let m = most as f64;
        // of the two whole numbers around the exact size, the one that keeps the shape best
        let near = |exact: f64, off: &dyn Fn(f64) -> f64| {
            let (lo, hi) = (exact.floor(), exact.ceil());
            (if off(hi) < off(lo) { hi } else { lo }).max(1.0) as usize
        };
        let (w, h) = if 1.0 >= aspect {
            (near(m * aspect, &|n| (aspect - n / m).abs()), most)
        } else {
            let off = |n: f64| if n == 0.0 { 0.0 } else { (aspect - m / n).abs() };
            (most, near(m / aspect, &off))
        };
        if (w, h) == (wide, high) {
            return self;
        }
        // see-through dots weigh less while dots are mixed
        let mut im = self;
        for d in &mut im.dots {
            let a = u32::from(d[3]);
            for v in &mut d[..3] {
                let t = u32::from(*v) * a + 128;
                *v = (((t >> 8) + t) >> 8) as u8;
            }
        }
        let by = |all: usize, to: usize| ((all as f64 / to as f64 / 2.0) as usize).max(1);
        let (fx, fy) = (by(wide, w), by(high, h));
        if fx > 1 || fy > 1 {
            im = im.reduced(fx, fy);
        }
        let part = [0.0, 0.0, wide as f64 / fx as f64, high as f64 / fy as f64];
        let mut im = im.resized(w, h, part, Mix::Lanczos);
        for d in &mut im.dots {
            let a = u32::from(d[3]);
            if a != 0 && a != 255 {
                for v in &mut d[..3] {
                    *v = (255 * u32::from(*v) / a).min(255) as u8;
                }
            }
        }
        im
    }

    /// Every block of `fx` by `fy` dots becomes one.
    fn reduced(&self, fx: usize, fy: usize) -> Self {
        let (w, h) = (self.wide.div_ceil(fx), self.high.div_ceil(fy));
        let mut dots = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (x0, y0) = (x * fx, y * fy);
                let (x1, y1) = ((x0 + fx).min(self.wide), (y0 + fy).min(self.high));
                let many = ((x1 - x0) * (y1 - y0)) as u32;
                let mut sum = [many / 2; 4];
                for row in y0..y1 {
                    for d in &self.dots[row * self.wide + x0..row * self.wide + x1] {
                        for (s, v) in sum.iter_mut().zip(d) {
                            *s += u32::from(*v);
                        }
                    }
                }
                let times = ((1u64 << 32) as f32 / (256 * many) as f32) as u64;
                dots.push(sum.map(|s| ((u64::from(s) * times) as u32 >> 24) as u8));
            }
        }
        Self { wide: w, high: h, dots }
    }

    /// The `part` from (x0, y0) to (x1, y1), at another size.
    pub fn resized(&self, w: usize, h: usize, part: [f64; 4], how: Mix) -> Self {
        let [x0, y0, x1, y1] = part.map(|v| f64::from(v as f32));
        let mix = |dots: &mut dyn Iterator<Item = [u8; 4]>, k: &[i32]| {
            let mut sum = [1i32 << 21; 4];
            for (d, k) in dots.zip(k) {
                for (s, v) in sum.iter_mut().zip(d) {
                    *s += i32::from(v) * k;
                }
            }
            sum.map(|s| (s >> 22).clamp(0, 255) as u8)
        };
        let across = |im: &Self| {
            let ks = weights(im.wide, (x0, x1), w, how);
            let mut dots = Vec::with_capacity(w * im.high);
            for row in im.dots.chunks(im.wide) {
                dots.extend(ks.iter().map(|(at, k)| mix(&mut row[*at..].iter().copied(), k)));
            }
            Self {
                wide: w,
                high: im.high,
                dots,
            }
        };
        let down = |im: &Self| {
            let mut dots = Vec::with_capacity(im.wide * h);
            for (at, k) in weights(im.high, (y0, y1), h, how) {
                dots.extend(
                    (0..im.wide).map(|x| mix(&mut im.dots[at * im.wide + x..].iter().step_by(im.wide).copied(), &k)),
                );
            }
            Self {
                wide: im.wide,
                high: h,
                dots,
            }
        };
        let (dx, dy) = (self.wide as i64 - w as i64, self.high as i64 - h as i64);
        let (need_x, need_y) = (
            w != self.wide || x0 != 0.0 || x1 != w as f64,
            h != self.high || y0 != 0.0 || y1 != h as f64,
        );
        let mut im = self.clone();
        let down_first = dy > 0 && dy > dx * 2;
        if down_first && need_y {
            im = down(&im);
        }
        if need_x {
            im = across(&im);
        }
        if !down_first && need_y {
            im = down(&im);
        }
        im
    }

    /// The part from (x0, y0) up to (x1, y1).
    pub fn cut(&self, [x0, y0, x1, y1]: [usize; 4]) -> Self {
        let rows = self.dots.chunks(self.wide).take(y1).skip(y0);
        Self {
            wide: x1 - x0,
            high: y1 - y0,
            dots: rows.flat_map(|r| r[x0..x1].iter().copied()).collect(),
        }
    }

    /// Every value of red, green, blue and opacity through `f`.
    pub fn each(&mut self, f: impl Fn(u8) -> u8) {
        self.dots.iter_mut().flatten().for_each(|v| *v = f(*v));
    }

    /// Softened over `sigma` dots: three rounds of averages over a box, across and down.
    pub fn soft(&self, sigma: f64) -> Self {
        let each = sigma as f32 * sigma as f32 / 3.0;
        let long = (12.0 * f64::from(each) + 1.0).sqrt() as f32;
        let l = ((f64::from(long) - 1.0) / 2.0).floor() as f32;
        let part = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * each) / (6.0 * (each - (l + 1.0) * (l + 1.0)));
        let r = l + part;
        let mut im = self.clone();
        for _ in 0..2 {
            for row in im.dots.chunks_mut(im.wide) {
                for _ in 0..3 {
                    average(row, r);
                }
            }
            im = im.flipped();
        }
        im
    }

    /// Across becomes down.
    fn flipped(&self) -> Self {
        let dots = (0..self.wide).flat_map(|x| self.dots[x..].iter().step_by(self.wide).copied());
        Self {
            wide: self.high,
            high: self.wide,
            dots: dots.collect(),
        }
    }

    /// Edges made clearer by the difference with a soft copy.
    pub fn sharper(&self, sigma: f64, percent: i32, least: i32) -> Self {
        let mut out = self.soft(sigma);
        for (to, from) in out.dots.iter_mut().flatten().zip(self.dots.iter().flatten()) {
            let off = i32::from(*from) - i32::from(*to);
            let more = if off.abs() > least { off * percent / 100 } else { 0 };
            *to = (i32::from(*from) + more).clamp(0, 255) as u8;
        }
        out
    }

    /// Another picture laid on this one, as far as its `mask` is white. What hangs over the edge is left out.
    pub fn lay(&mut self, on: &Self, mask: &Self, at: [usize; 2]) {
        for y in 0..on.high.min(self.high.saturating_sub(at[1])) {
            for x in 0..on.wide.min(self.wide.saturating_sub(at[0])) {
                let i = y * on.wide + x;
                let m = u32::from(mask.dots[i][0]);
                let to = &mut self.dots[(y + at[1]) * self.wide + x + at[0]];
                for (to, from) in to.iter_mut().zip(on.dots[i]) {
                    let t = u32::from(*to) * (255 - m) + u32::from(from) * m + 128;
                    *to = (((t >> 8) + t) >> 8) as u8;
                }
            }
        }
    }

    pub fn plain(wide: usize, high: usize, dot: [u8; 4]) -> Self {
        Self {
            wide,
            high,
            dots: vec![dot; wide * high],
        }
    }

    /// Without its opacity.
    pub fn png(&self) -> Said<Vec<u8>> {
        let rgb: Vec<u8> = self.dots.iter().flat_map(|d| [d[0], d[1], d[2]]).collect();
        let mut out = vec![];
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut out),
            &rgb,
            self.wide as u32,
            self.high as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("the picture could not be saved ({e})"))?;
        Ok(out)
    }

    pub fn jpeg(&self, quality: u8) -> Said<Vec<u8>> {
        let rgb: Vec<u8> = self.dots.iter().flat_map(|d| [d[0], d[1], d[2]]).collect();
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&rgb, self.wide as u32, self.high as u32, image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("the photo could not be saved ({e})"))?;
        Ok(out)
    }

    /// How bright each dot is, 0 to 255.
    pub fn light(&self) -> Vec<f64> {
        let one = |d: &[u8; 4]| {
            let [r, g, b, _] = d.map(u32::from);
            f64::from((r * 19595 + g * 38470 + b * 7471 + 0x8000) >> 16)
        };
        self.dots.iter().map(one).collect()
    }
}

/// Each dot becomes the average of the `r` dots on both sides; past an end the last one goes on.
fn average(row: &mut [[u8; 4]], r: f32) {
    let old = row.to_vec();
    let whole = r as i64;
    let ww = ((1 << 24) as f32 / (r * 2.0 + 1.0)) as u32;
    let fw = ((1 << 24) - (whole as u32 * 2 + 1) * ww) / 2;
    let at = |i: i64| old[i.clamp(0, old.len() as i64 - 1) as usize].map(u32::from);
    let mut sum = [0u32; 4];
    for i in -whole - 1..whole {
        sum.iter_mut().zip(at(i)).for_each(|(s, v)| *s += v);
    }
    for (x, to) in (0..).zip(row.iter_mut()) {
        let (gone, new, before, after) = (at(x - whole - 1), at(x + whole), at(x - whole - 1), at(x + whole + 1));
        for k in 0..4 {
            sum[k] = sum[k] + new[k] - gone[k];
            to[k] = ((sum[k] * ww + (before[k] + after[k]) * fw + (1 << 23)) >> 24) as u8;
        }
    }
}

/// How dots are mixed at another size.
#[derive(Clone, Copy)]
pub enum Mix {
    Lanczos,
    Cubic,
}

impl Mix {
    fn reach(self) -> f64 {
        match self {
            Self::Lanczos => 3.0,
            Self::Cubic => 2.0,
        }
    }

    fn at(self, x: f64) -> f64 {
        let sinc = |x: f64| if x == 0.0 { 1.0 } else { (x * PI).sin() / (x * PI) };
        match self {
            Self::Lanczos if (-3.0..3.0).contains(&x) => sinc(x) * sinc(x / 3.0),
            Self::Cubic if x.abs() < 1.0 => (1.5 * x.abs() - 2.5) * x * x + 1.0,
            Self::Cubic if x.abs() < 2.0 => (((x.abs() - 5.0) * x.abs() + 8.0) * x.abs() - 4.0) * -0.5,
            _ => 0.0,
        }
    }
}

/// For each new dot: the first old one it takes from, and how much of each.
fn weights(size: usize, (from, until): (f64, f64), to: usize, how: Mix) -> Vec<(usize, Vec<i32>)> {
    let scale = (until - from) / to as f64;
    let wide = scale.max(1.0);
    let reach = how.reach() * wide;
    (0..to)
        .map(|i| {
            let mid = from + (i as f64 + 0.5) * scale;
            let lo = (mid - reach + 0.5).max(0.0) as usize;
            let hi = ((mid + reach + 0.5) as usize).min(size);
            let k: Vec<f64> = (lo..hi)
                .map(|x| how.at((x as f64 - mid + 0.5) * (1.0 / wide)))
                .collect();
            let sum: f64 = k.iter().sum();
            let whole = |k: &f64| {
                let v = if sum == 0.0 { *k } else { k / sum } * f64::from(1 << 22);
                (if v < 0.0 { v - 0.5 } else { v + 0.5 }) as i32
            };
            (lo, k.iter().map(whole).collect())
        })
        .collect()
}
