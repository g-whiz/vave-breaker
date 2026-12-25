use crate::{ClipSettings, RangeError, StepLength};

/// The distance between the times that a swing moves apart.
#[expect(clippy::exhaustive_enums, reason = "a screen has to name each of them")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwingGrid {
    /// A quarter note.
    Quarter,
    /// An eighth note.
    Eighth,
    /// A sixteenth note.
    Sixteenth,
    /// A thirty-second note.
    ThirtySecond,
}

impl SwingGrid {
    /// Returns whether a grid interval consists of whole steps, so that a clip with this
    /// step length can swing at it.
    #[must_use]
    pub const fn fits(self, step_length: StepLength) -> bool {
        self.pulses().is_multiple_of(step_length.pulses())
    }

    const fn pulses(self) -> u16 {
        match self {
            Self::Quarter => StepLength::Quarter.pulses(),
            Self::Eighth => StepLength::Eighth.pulses(),
            Self::Sixteenth => StepLength::Sixteenth.pulses(),
            Self::ThirtySecond => StepLength::ThirtySecond.pulses(),
        }
    }
}

/// How far a swing moves notes: the share of a pair of grid intervals, in percent, that
/// its first half takes afterwards.
///
/// # Examples
///
/// ```
/// use vave_seq::Swing;
///
/// assert_eq!(Swing::new(66)?.share(), 66);
/// assert!(Swing::new(80).is_err());
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Swing(u8);

impl Swing {
    const LEAST: u8 = 50;
    const MOST: u8 = 75;

    /// Two halves of the same length, which moves nothing.
    pub const STRAIGHT: Self = Self(Self::LEAST);

    /// Creates a swing from the share of the first half in percent.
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

    /// Returns the share of the first half in percent.
    #[must_use]
    pub const fn share(self) -> u8 {
        self.0
    }

    /// Returns the pulses by which something `distance` pulses away from the nearest
    /// border of a pair comes later.
    fn delay(self, distance: i32) -> i32 {
        (distance * i32::from(self.0 - Self::LEAST) + 25) / 50
    }
}

/// Moves times of a clip by a swing.
///
/// The first half of each pair of grid intervals becomes longer and the second half
/// shorter, so the times in it keep their order and never leave the pair.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stretch {
    swing: Swing,
    pair: i32,
    /// The pulses of the clip.
    clip: i32,
    /// The pulses after which the times start again.
    ring: i32,
}

impl Stretch {
    /// Creates the movement of the times up to `ring`, which is the length of the clip
    /// or of all steps that it can have.
    pub(crate) fn new(grid: SwingGrid, swing: Swing, clip: ClipSettings, ring: i32) -> Self {
        Self {
            swing,
            pair: 2 * i32::from(grid.pulses()),
            clip: clip.pulses().into(),
            ring,
        }
    }

    pub(crate) fn ring(&self) -> i32 {
        self.ring
    }

    /// Returns the pulses by which something at `time` comes later. A pair that the end
    /// of the clip or of the ring cuts stays as it is.
    pub(crate) fn delay(&self, time: i32) -> i32 {
        let time = time.checked_rem_euclid(self.ring).unwrap_or_default();
        let place = time.checked_rem(self.pair).unwrap_or_default();
        let end = time - place + self.pair;
        let is_whole = end <= self.clip || (end - self.pair >= self.clip && end <= self.ring);
        if is_whole {
            self.swing.delay(place.min(self.pair - place))
        } else {
            0
        }
    }
}
