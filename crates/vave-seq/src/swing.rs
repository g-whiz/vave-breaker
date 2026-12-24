use crate::{PULSES_PER_QUARTER, RangeError, SongTime, number::divided_up};

/// The interval of a swing, of which every second one starts late.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the interval, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwingGrid {
    /// An eighth note.
    Eighth,
    /// A sixteenth note.
    Sixteenth,
}

impl SwingGrid {
    const fn pulses(self) -> u16 {
        match self {
            Self::Eighth => PULSES_PER_QUARTER / 2,
            Self::Sixteenth => PULSES_PER_QUARTER / 4,
        }
    }
}

/// Moves the times of a clip so that every second interval starts late.
///
/// Two intervals make a pair, and pairs count from the start of the song. The
/// first interval of a pair takes a larger share of it, and the times inside
/// both are stretched evenly, so no two times change their order.
///
/// # Examples
///
/// ```
/// use vave_seq::{SongTime, Swing, SwingGrid};
///
/// let swing = Swing::new(SwingGrid::Sixteenth, 75)?;
/// let second_sixteenth = SongTime::new(3, 240)?;
/// assert_eq!(swing.apply(second_sixteenth), SongTime::new(3, 360)?);
/// assert_eq!(swing.remove(SongTime::new(3, 360)?), second_sixteenth);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Swing {
    grid: SwingGrid,
    delay: u16,
}

impl Swing {
    /// Times that stay as they are.
    pub const STRAIGHT: Self = Self {
        grid: SwingGrid::Sixteenth,
        delay: 0,
    };

    /// Creates a swing whose first intervals take `share` percent of each pair.
    ///
    /// The middle of a pair moves to the nearest pulse. A share of 50 changes
    /// nothing.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `share` lies outside 50 to 75.
    pub const fn new(grid: SwingGrid, share: u8) -> Result<Self, RangeError> {
        if share < 50 || share > 75 {
            return Err(RangeError);
        }
        let delay = (grid.pulses() * (2 * share as u16 - 100) + 50) / 100;
        Ok(Self { grid, delay })
    }

    /// Returns the interval.
    #[must_use]
    pub const fn grid(self) -> SwingGrid {
        self.grid
    }

    /// Returns the share of the first intervals in percent, from 50 to 75.
    #[must_use]
    pub const fn share(self) -> u8 {
        let grid = self.grid.pulses();
        50 + ((self.delay * 100 + grid) / (2 * grid)).to_le_bytes()[0]
    }

    /// Returns the time at which something at `time` in a clip happens.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn apply(self, time: SongTime) -> SongTime {
        let (start, x) = self.pair(time);
        let (grid, delay) = (self.grid.pulses() as u32, self.delay as u32);
        start.plus(if x < grid {
            x * (grid + delay) / grid
        } else {
            grid + delay + (x - grid) * (grid - delay) / grid
        })
    }

    /// Returns the earliest time that [`apply`](Self::apply) moves to `time` or
    /// a later one.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub const fn remove(self, time: SongTime) -> SongTime {
        let (start, y) = self.pair(time);
        let (grid, delay) = (self.grid.pulses() as u32, self.delay as u32);
        let middle = grid + delay;
        start.plus(if y < middle {
            divided_up(y * grid, middle)
        } else {
            grid + divided_up((y - middle) * grid, grid - delay)
        })
    }

    /// Returns the latest time that [`apply`](Self::apply) moves to `time` or an
    /// earlier one.
    pub(crate) const fn latest_until(self, time: SongTime) -> SongTime {
        self.remove(time.plus(1)).minus(1)
    }

    const fn pair(self, time: SongTime) -> (SongTime, u32) {
        let x = time.pulse() as u32 % (2 * self.grid.pulses() as u32);
        (time.minus(x), x)
    }
}
