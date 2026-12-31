//! Sums that numpy does in the Python version, with the same answers.

/// Numbers from `from`, `step` apart, up to but not `to`.
pub fn along(from: f64, to: f64, step: f64) -> impl Iterator<Item = f64> {
    (0..((to - from) / step).ceil().max(0.0) as usize).map(move |i| from + i as f64 * step)
}

/// The value at `x` on a line through the points. `xs` go up.
pub fn between(x: f64, xs: &[f64], ys: &[f64]) -> f64 {
    let i = xs.partition_point(|v| *v <= x);
    if i == 0 {
        return ys[0];
    }
    if i == xs.len() {
        return ys[i - 1];
    }
    ys[i - 1] + (ys[i] - ys[i - 1]) / (xs[i] - xs[i - 1]) * (x - xs[i - 1])
}

/// How steep a line through the points is at each of them. (numpy's `gradient`)
pub fn slopes(ys: &[f64], xs: &[f64]) -> Vec<f64> {
    let n = xs.len();
    let one = |i: usize, j: usize| (ys[j] - ys[i]) / (xs[j] - xs[i]);
    (0..n)
        .map(|i| match i {
            0 => one(0, 1),
            _ if i == n - 1 => one(n - 2, n - 1),
            _ => {
                let (a, b) = (xs[i] - xs[i - 1], xs[i + 1] - xs[i]);
                (a * a * ys[i + 1] + (b * b - a * a) * ys[i] - b * b * ys[i - 1]) / (a * b * (a + b))
            }
        })
        .collect()
}

/// A smooth curve through points that never swings past them. (scipy's `PchipInterpolator`)
pub struct Smooth {
    xs: Vec<f64>,
    ys: Vec<f64>,
    slope: Vec<f64>,
}

impl Smooth {
    pub fn through(xs: &[f64], ys: &[f64]) -> Self {
        let n = xs.len();
        let h: Vec<f64> = xs.windows(2).map(|x| x[1] - x[0]).collect();
        let m: Vec<f64> = ys.windows(2).zip(&h).map(|(y, h)| (y[1] - y[0]) / h).collect();
        let end = |h0: f64, h1: f64, m0: f64, m1: f64| {
            let d = ((2.0 * h0 + h1) * m0 - h0 * m1) / (h0 + h1);
            if d * m0 <= 0.0 {
                0.0
            } else if m0 * m1 <= 0.0 && d.abs() > 3.0 * m0.abs() {
                3.0 * m0
            } else {
                d
            }
        };
        let mut slope = vec![end(h[0], h[1], m[0], m[1])];
        for k in 1..n - 1 {
            let (w1, w2) = (2.0 * h[k] + h[k - 1], h[k] + 2.0 * h[k - 1]);
            slope.push(if m[k - 1] * m[k] <= 0.0 {
                0.0
            } else {
                (w1 + w2) / (w1 / m[k - 1] + w2 / m[k])
            });
        }
        slope.push(end(h[n - 2], h[n - 3], m[n - 2], m[n - 3]));
        Self {
            xs: xs.to_vec(),
            ys: ys.to_vec(),
            slope,
        }
    }

    pub fn at(&self, x: f64) -> f64 {
        let i = self.xs.partition_point(|v| *v <= x).clamp(1, self.xs.len() - 1) - 1;
        let h = self.xs[i + 1] - self.xs[i];
        let t = (x - self.xs[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        self.ys[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
            + self.slope[i] * h * (t3 - 2.0 * t2 + t)
            + self.ys[i + 1] * (3.0 * t2 - 2.0 * t3)
            + self.slope[i + 1] * h * (t3 - t2)
    }
}

/// Chance that comes out the same for the same number, as numpy's `default_rng` rolls it: a design someone saved by its
/// number must stay the same. (PCG64, seeded through SeedSequence)
pub struct Dice {
    state: u128,
    step: u128,
    /// the other half of the last small roll
    half: Option<u32>,
}

fn fold(x: u32) -> u32 {
    x ^ (x >> 16)
}

impl Dice {
    pub fn new(seed: u32) -> Self {
        let mut key = 0x43b0_d7e5_u32;
        let mut stir = |x: u32| {
            let x = x ^ key;
            key = key.wrapping_mul(0x931e_8875);
            fold(x.wrapping_mul(key))
        };
        let mut pool = [seed, 0, 0, 0].map(&mut stir);
        for from in 0..4 {
            for to in (0..4).filter(|to| *to != from) {
                let other = stir(pool[from]).wrapping_mul(0x4973_f715);
                pool[to] = fold(pool[to].wrapping_mul(0xca01_f9dd).wrapping_sub(other));
            }
        }
        let mut key = 0x8b51_f9dd_u32;
        let words: [u128; 8] = std::array::from_fn(|i| {
            let x = pool[i % 4] ^ key;
            key = key.wrapping_mul(0x58f3_8ded);
            fold(x.wrapping_mul(key)).into()
        });
        // each pair is one number, low half first; each pair of those is a bigger one, high half first
        let big = |i: usize| (words[i] | words[i + 1] << 32) << 64 | words[i + 2] | words[i + 3] << 32;
        let step = big(4) << 1 | 1;
        let mut dice = Self {
            state: step,
            step,
            half: None,
        };
        dice.state = dice.state.wrapping_add(big(0));
        dice.turn();
        dice
    }

    fn turn(&mut self) {
        self.state = self
            .state
            .wrapping_mul(0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645)
            .wrapping_add(self.step);
    }

    fn next(&mut self) -> u64 {
        self.turn();
        ((self.state >> 64) as u64 ^ self.state as u64).rotate_right((self.state >> 122) as u32)
    }

    /// 0 to 1.
    pub fn one(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.one()
    }

    fn small(&mut self) -> u32 {
        self.half.take().unwrap_or_else(|| {
            let both = self.next();
            self.half = Some((both >> 32) as u32);
            both as u32
        })
    }

    /// A whole number from 0, below `n`.
    pub fn below(&mut self, n: u32) -> u32 {
        if n < 2 {
            return 0;
        }
        loop {
            let m = u64::from(self.small()) * u64::from(n);
            if m as u32 >= n.wrapping_neg() % n {
                return (m >> 32) as u32;
            }
        }
    }

    /// Around 0, most of them between -1 and 1 (a bell curve, by numpy's "ziggurat" with 256 steps).
    pub fn bell(&mut self, steps: &Bell) -> f64 {
        loop {
            let r = self.next();
            let i = (r & 255) as usize;
            let far = r >> 9 & ((1 << 52) - 1);
            let sign = if r >> 8 & 1 == 1 { -1.0 } else { 1.0 };
            let x = sign * far as f64 * steps.wide[i];
            if far < steps.sure[i] {
                return x;
            }
            if i == 0 {
                loop {
                    let a = -(-self.one()).ln_1p() / Bell::END;
                    let b = -(-self.one()).ln_1p();
                    if b + b > a * a {
                        return if far >> 8 & 1 == 1 {
                            -(Bell::END + a)
                        } else {
                            Bell::END + a
                        };
                    }
                }
            }
            let high = steps.high[i];
            if (steps.high[i - 1] - high) * self.one() + high < (-0.5 * x * x).exp() {
                return x;
            }
        }
    }
}

/// The steps under the bell curve.
pub struct Bell {
    sure: [u64; 256],
    wide: [f64; 256],
    high: [f64; 256],
}

impl Bell {
    const END: f64 = 3.654_152_885_361_009;

    pub fn new() -> Self {
        const EACH: f64 = 0.004_928_673_233_974_655;
        let (m, e) = ((1_u64 << 52) as f64, |x: f64| (-0.5 * x * x).exp());
        let mut x = Self::END;
        let q = EACH / e(x);
        let mut b = Self {
            sure: [0; 256],
            wide: [q / m; 256],
            high: [1.0; 256],
        };
        b.sure[0] = (x / q * m) as u64;
        b.wide[255] = x / m;
        b.high[255] = e(x);
        for i in (1..255).rev() {
            let was = x;
            x = (-2.0 * (EACH / x + e(x)).ln()).sqrt();
            b.sure[i + 1] = (x / was * m) as u64;
            b.high[i] = e(x);
            b.wide[i] = x / m;
        }
        b
    }
}
