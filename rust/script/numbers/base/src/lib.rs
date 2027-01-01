//! The few names the script runner takes from here.

pub mod rounding_modes {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RoundingMode {
        Nearest,
    }
}

pub mod num {
    pub mod basic {
        pub mod floats {
            pub trait PrimitiveFloat: Copy {
                fn is_negative_zero(self) -> bool;
            }

            impl PrimitiveFloat for f64 {
                fn is_negative_zero(self) -> bool {
                    self == 0.0 && self.is_sign_negative()
                }
            }
        }
    }

    pub mod conversion {
        pub mod traits {
            use crate::rounding_modes::RoundingMode;
            use std::cmp::Ordering;

            pub trait RoundingInto<T> {
                fn rounding_into(self, how: RoundingMode) -> (T, Ordering);
            }
        }
    }
}
