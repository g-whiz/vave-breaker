use crate::{ClipStep, RangeError};

/// How late a note on the second of two steps plays.
///
/// The steps of a clip form pairs that count from its start. The swing is the share
/// of a pair in percent that its first step takes, so the second step comes later.
/// The times between the two follow evenly, and a last step without a partner stays
/// as it is.
///
/// # Examples
///
/// ```
/// use vave_seq::{ClipStep, Note, NoteLength, NoteNumber, Pitch, Swing};
///
/// let hat = Pitch::Note(NoteNumber::new(42)?);
/// let note = Note::new(ClipStep::new(1)?, NoteLength::new(60)?, hat);
/// assert_eq!(note.swing(), Swing::STRAIGHT);
/// assert_eq!(note.with_swing(Swing::new(62)?).swing().share(), 62);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Swing(u8);

impl Swing {
    const LEAST: u8 = 50;
    const MOST: u8 = 75;

    /// Two steps of the same length.
    pub const STRAIGHT: Self = Self(Self::LEAST);

    /// Creates a swing from the share of the first step in percent.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `share` lies outside 50 to 75.
    pub const fn new(share: u8) -> Result<Self, RangeError> {
        match share {
            Self::LEAST..=Self::MOST => Ok(Self(share)),
            _ => Err(RangeError),
        }
    }

    /// Returns the share of the first step in percent.
    #[must_use]
    pub const fn share(self) -> u8 {
        self.0
    }

    /// Returns the pulses by which a step comes later.
    #[inline]
    pub(crate) fn delay_of_step(self, step: ClipStep, step_length: u16) -> u32 {
        if step.number().is_multiple_of(2) {
            0
        } else {
            self.delay(step_length.into())
        }
    }

    /// Returns the pulses by which something `distance` pulses away from the nearest
    /// start of a pair comes later.
    #[inline]
    fn delay(self, distance: u32) -> u32 {
        (distance * u32::from(self.0 - Self::LEAST) + 25) / 50
    }

    /// Returns the pulses by which a time `offset` pulses after the start of a pair of
    /// steps comes later, or after that of a pair before it.
    #[inline]
    pub(crate) fn delay_in_pair(self, offset: u32, step_length: u32) -> u32 {
        let pair = 2 * step_length;
        let place = offset.checked_rem(pair).unwrap_or_default();
        self.delay(place.min(pair - place))
    }
}
