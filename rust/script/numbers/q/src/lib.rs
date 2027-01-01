//! Fractions, for the script runner: dividing two whole numbers of any size, and a number as a fraction.

use malachite_base::{num::conversion::traits::RoundingInto, rounding_modes::RoundingMode};
use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;
use num_traits::ToPrimitive;
use std::cmp::Ordering;

pub struct Rational(BigRational);

impl Rational {
    pub fn from_integers_ref(above: &BigInt, below: &BigInt) -> Self {
        Self(BigRational::new(above.clone(), below.clone()))
    }

    /// Both without their sign.
    pub fn into_numerator_and_denominator(self) -> (BigUint, BigUint) {
        let (above, below) = self.0.into_raw();
        (above.into_parts().1, below.into_parts().1)
    }
}

impl RoundingInto<f64> for Rational {
    fn rounding_into(self, _: RoundingMode) -> (f64, Ordering) {
        (self.0.to_f64().unwrap_or(f64::NAN), Ordering::Equal)
    }
}

impl TryFrom<f64> for Rational {
    type Error = ();

    fn try_from(x: f64) -> Result<Self, ()> {
        BigRational::from_float(x).map(Self).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divides_to_the_nearest_number() {
        let by = |a: i128, b: i128| {
            Rational::from_integers_ref(&a.into(), &b.into())
                .rounding_into(RoundingMode::Nearest)
                .0
        };
        for (a, b) in [(1, 3), (-7, 9), (1, 1 << 90), (123_456_789_012_345, 7)] {
            assert_eq!(by(a, b), a as f64 / b as f64);
        }
        // halfway between two numbers: to the even one
        assert_eq!(by((1 << 53) + 1, 1), 9_007_199_254_740_992.0);
        assert_eq!(by((1 << 54) + 3, 2), 9_007_199_254_740_994.0);
        let huge = BigInt::from(10).pow(400);
        assert_eq!(
            Rational::from_integers_ref(&huge, &1.into())
                .rounding_into(RoundingMode::Nearest)
                .0,
            f64::INFINITY
        );
        let near = &huge * 3;
        assert_eq!(
            Rational::from_integers_ref(&near, &huge)
                .rounding_into(RoundingMode::Nearest)
                .0,
            3.0
        );
        assert_eq!(
            Rational::try_from(-0.75).unwrap().into_numerator_and_denominator(),
            (3u8.into(), 4u8.into())
        );
    }
}
