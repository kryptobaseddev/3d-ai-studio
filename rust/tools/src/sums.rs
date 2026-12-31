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

/// Chance that comes out the same for the same number, as numpy's `default_rng` rolls it: a design someone saved by its
/// number must stay the same. (PCG64, seeded through SeedSequence)
pub struct Dice {
    state: u128,
    step: u128,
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
        let mut dice = Self { state: step, step };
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

    /// 0, 1, 2 or 3.
    pub fn quarter(&mut self) -> usize {
        (self.next() as u32 >> 30) as usize
    }
}
