/// A parameter value that is not a number or lies outside the range of its
/// type.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError;

impl core::fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("parameter out of range")
    }
}

impl core::error::Error for RangeError {}

macro_rules! parameter {
    ($(#[$doc:meta])* $name:ident as $getter:ident from $min:literal to $max:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
        pub struct $name(f32);

        impl $name {
            /// The smallest value.
            pub const MIN: Self = Self($min);

            /// The largest value.
            pub const MAX: Self = Self($max);

            /// Checks `value`, which is in the unit of the type.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`](crate::RangeError) when `value` lies
            /// outside [`MIN`](Self::MIN) to [`MAX`](Self::MAX) or is not a
            /// number.
            #[inline]
            pub const fn new(value: f32) -> Result<Self, crate::RangeError> {
                if value >= $min && value <= $max {
                    Ok(Self(value))
                } else {
                    Err(crate::RangeError)
                }
            }

            /// Returns the parameter for `value`, limited to the range of the type.
            /// Something that is not a number gives [`MIN`](Self::MIN).
            #[inline]
            #[must_use]
            pub const fn limited(value: f32) -> Self {
                if value >= $min {
                    Self(if value < $max { value } else { $max })
                } else {
                    Self($min)
                }
            }

            /// Returns the value in the unit of the type.
            #[inline]
            #[must_use]
            pub const fn $getter(self) -> f32 {
                self.0
            }
        }
    };
}

pub(crate) use parameter;

parameter! {
    /// The frequency of an oscillator, from 1 to 20,000 Hz.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::Frequency;
    ///
    /// assert_eq!(Frequency::new(440.0)?.hertz(), 440.0);
    /// assert!(Frequency::new(f32::NAN).is_err());
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    Frequency as hertz from 1.0 to 20_000.0
}
