use crate::{CONNECTIONS, INSERTS, LANES, MACROS, PARAMETERS, SLOTS, STEPS, VOICES};

/// A number that lies outside the range of its type.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError;

impl core::fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("number out of range")
    }
}

impl core::error::Error for RangeError {}

/// A stored parameter value from 0 to 1, in steps of 1/32,768.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Norm(u16);

impl Norm {
    /// The value 0.
    pub const ZERO: Self = Self(0);

    /// The value 0.5.
    pub const HALF: Self = Self(1 << 14);

    /// The value 1.
    pub const ONE: Self = Self(1 << 15);

    /// Creates a value from its number of steps.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `steps` is above 32,768.
    pub const fn new(steps: u16) -> Result<Self, RangeError> {
        if steps > Self::ONE.0 {
            return Err(RangeError);
        }
        Ok(Self(steps))
    }

    /// Creates a value from its number of steps, or 1 when there are more than
    /// 32,768.
    #[must_use]
    pub const fn saturating(steps: u16) -> Self {
        if steps > Self::ONE.0 {
            Self::ONE
        } else {
            Self(steps)
        }
    }

    /// Returns the value in the middle of the range that selects the entry
    /// `index` of a list of `count` names.
    ///
    /// An index past the end gives a value that selects the last entry.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the quotient is at most 32,768"
    )]
    #[must_use]
    pub const fn for_choice(index: u8, count: u8) -> Self {
        if index >= count {
            return Self::ONE;
        }
        Self(((2 * index as u32 + 1) * (1 << 14) / count as u32) as u16)
    }

    /// Returns the index of the entry that the value selects in a list of `count`
    /// names, as [`Curve::Choices`](crate::Curve::Choices) does.
    ///
    /// For an empty list, the result is 0.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the entry is at most the count"
    )]
    #[must_use]
    pub const fn choice(self, count: u8) -> u8 {
        let entry = ((self.0 as u32 * count as u32) >> 15) as u8;
        if entry < count {
            entry
        } else {
            count.saturating_sub(1)
        }
    }

    /// Returns the number of steps, from 0 to 32,768.
    #[must_use]
    pub const fn steps(self) -> u16 {
        self.0
    }

    /// Returns the value from 0 to 1, which is exact.
    #[must_use]
    pub fn to_f32(self) -> f32 {
        f32::from(self.0) / 32_768.0
    }
}

/// A stored amount from -1 to 1, in steps of 1/16,384.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Amount(i16);

impl Amount {
    /// The amount 0.
    pub const ZERO: Self = Self(0);

    /// The amount 1.
    pub const ONE: Self = Self(1 << 14);

    /// Creates an amount from its number of steps.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `steps` lies outside -16,384 to 16,384.
    pub const fn new(steps: i16) -> Result<Self, RangeError> {
        if steps < -Self::ONE.0 || steps > Self::ONE.0 {
            return Err(RangeError);
        }
        Ok(Self(steps))
    }

    /// Returns the number of steps, from -16,384 to 16,384.
    #[must_use]
    pub const fn steps(self) -> i16 {
        self.0
    }

    /// Returns the amount from -1 to 1, which is exact.
    #[must_use]
    pub fn to_f32(self) -> f32 {
        f32::from(self.0) / 16_384.0
    }
}

macro_rules! index {
    ($(#[$doc:meta])* $name:ident($number:ty) below $count:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name($number);

        impl $name {
            /// Creates an index, counted from 0.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`] when a track has no such item.
            pub const fn new(index: $number) -> Result<Self, RangeError> {
                if (index as usize) < $count {
                    Ok(Self(index))
                } else {
                    Err(RangeError)
                }
            }

            /// Returns every index, in ascending order.
            pub fn all() -> impl Iterator<Item = Self> {
                (0..=<$number>::MAX).map_while(|index| Self::new(index).ok())
            }

            /// Returns the number of the item, counted from 0.
            #[must_use]
            pub const fn number(self) -> $number {
                self.0
            }

            pub(crate) fn position(self) -> usize {
                usize::from(self.0)
            }
        }
    };
}

index! {
    /// The place of a modulator in a track.
    SlotIndex(u8) below SLOTS
}

index! {
    /// The place of a connection in the table of a track.
    ConnectionIndex(u8) below CONNECTIONS
}

index! {
    /// The place of an automated parameter in the current clip.
    LaneIndex(u8) below LANES
}

index! {
    /// A voice of a track.
    VoiceIndex(u8) below VOICES
}

index! {
    /// A macro of a track.
    MacroIndex(u8) below MACROS
}

index! {
    /// The place of an insert effect in a track.
    InsertIndex(u8) below INSERTS
}

index! {
    /// The place of a value in the step modulator.
    StepIndex(u8) below STEPS
}

index! {
    /// The place of a parameter in the table of a track.
    ///
    /// The place depends on the modules of the track and is not for storage.
    /// [`Patch::parameter`](crate::Patch::parameter) finds it.
    ParameterIndex(u16) below PARAMETERS
}

impl ParameterIndex {
    pub(crate) const FIRST: Self = Self(0);

    /// Returns the position among the parameters of a slot, for a parameter of a
    /// slot.
    #[expect(clippy::cast_possible_truncation, reason = "a slot has 8 parameters")]
    pub(crate) const fn slot_offset(self) -> u8 {
        (self.0 as usize % crate::SLOT_PARAMETERS) as u8
    }
}
