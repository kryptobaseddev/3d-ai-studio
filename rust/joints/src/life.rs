//! Opens and closes a joint thousands of times, on many pretend prints that each came out a little different.

use crate::plastics::{ACROSS, LEFT, LUCK, Plastic, RUB, WEAR};
use rayon::prelude::*;
use std::f64::consts::TAU;

/// Numbers by chance, the same ones every time.
pub struct Dice(u64);

impl Dice {
    pub fn new(n: usize) -> Self {
        Self((n as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    pub fn even(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Around this, mostly within twice `wide`.
    pub fn about(&mut self, middle: f64, wide: f64) -> f64 {
        middle + wide * (-2.0 * (1.0 - self.even()).ln()).sqrt() * (TAU * self.even()).cos()
    }
}

/// Something that bends each time.
#[derive(Clone)]
pub struct Flex {
    /// how far it is pushed aside, mm
    pub push: f64,
    /// how much that differs from print to print
    pub differs: f64,
    /// the pull in the plastic at that push, along and across its layers, MPa
    pub along: f64,
    pub across: f64,
    /// the force aside at that push, N
    pub force: f64,
    /// how wide it touches, mm
    pub wide: f64,
    /// it stays pushed while closed
    pub loaded: bool,
}

pub struct Life {
    /// how many of 100 are still good at the end
    pub good: f64,
    /// when half of them, and when 1 in 20, has failed
    pub half: f64,
    pub first: f64,
    pub cracked: usize,
    pub loose: usize,
    pub broke: usize,
    pub prints: usize,
    /// what is left of its hold at the end
    pub hold: f64,
}

enum End {
    Good,
    Cracked,
    Loose,
    Broke,
}

/// One print. When it failed, or would have; how; and how much of its hold is left.
fn one(p: &Plastic, f: &Flex, often: usize, d: &mut Dice) -> (f64, End, f64) {
    let new = d.about(f.push, f.differs).max(0.02);
    let weld = d.about(ACROSS, 0.05).clamp(0.3, 0.8);
    let luck = 10f64.powf(d.about(0.0, LUCK));
    let rub = d.about(RUB, 0.05).max(0.1);
    let left = if f.loaded {
        LEFT.0 + (LEFT.1 - LEFT.0) * d.even()
    } else {
        1.0
    };
    let pull = |push: f64| (f.along.max(f.across / weld)) * push / f.push;
    // straight away
    if f.across * new / f.push > p.strong * weld * 1.3 || pull(new) / p.stiff > p.stretch {
        return (1.0, End::Broke, 0.0);
    }
    // what is bent too far doesn't come all the way back
    let most = p.strong / p.stiff;
    let bent = pull(new) / p.stiff;
    let mut push = if bent > most { new * most / bent } else { new };
    let (mut harm, mut figured, mut each) = (0.0, f64::MAX, 0.0);
    for n in 1..=often {
        if (figured - push).abs() > 1e-4 {
            figured = push;
            each = 1.0 / (p.openings(pull(push)) * luck);
        }
        harm += each;
        if harm >= 1.0 {
            return (n as f64, End::Cracked, push * left / new);
        }
        let force = f.force * push / f.push;
        // it slides over the catch and back: about four times the push
        push -= WEAR * rub / RUB * force * (4.0 * push / 1000.0) / (f.wide * 1.0);
        if push * left < 0.35 * new {
            return (n as f64, End::Loose, push * left / new);
        }
    }
    (often as f64 / harm, End::Good, push * left / new)
}

pub fn live(p: &Plastic, f: &Flex, often: usize, prints: usize) -> Life {
    let all: Vec<_> = (0..prints)
        .into_par_iter()
        .map(|n| one(p, f, often, &mut Dice::new(n)))
        .collect();
    let mut when: Vec<f64> = all.iter().map(|a| a.0).collect();
    when.sort_unstable_by(f64::total_cmp);
    let count = |is: fn(&End) -> bool| all.iter().filter(|a| is(&a.1)).count();
    Life {
        good: 100.0 * count(|e| matches!(e, End::Good)) as f64 / prints as f64,
        half: when[prints / 2],
        first: when[prints / 20],
        cracked: count(|e| matches!(e, End::Cracked)),
        loose: count(|e| matches!(e, End::Loose)),
        broke: count(|e| matches!(e, End::Broke)),
        prints,
        hold: all.iter().map(|a| a.2).sum::<f64>() / prints as f64,
    }
}

/// The part of pretend prints where this comes out true, in 100.
pub fn share(prints: usize, ok: impl Fn(&mut Dice) -> bool) -> f64 {
    let n = (0..prints).filter(|n| ok(&mut Dice::new(*n))).count();
    100.0 * n as f64 / prints as f64
}
