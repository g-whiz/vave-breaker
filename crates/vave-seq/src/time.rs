use vave_mod::{SongPosition, TICK_FRAMES};

use crate::{BLOCK_FRAMES, Frame, PULSES_PER_QUARTER, RangeError, TickIndex, number::divided_up};

/// The units of the clock in a pulse. A frame lasts [`UNITS_PER_TEMPO_STEP`]
/// units for each 0.01 BPM, because the sample rate is 750,000 / 17 Hz.
pub(crate) const UNITS_PER_PULSE: u32 = 4_687_500;
const UNITS_PER_TEMPO_STEP: u32 = 17;

const PULSES: u32 = PULSES_PER_QUARTER as u32;

/// The most quarter notes whose pulses fit into an `i32`. A saturating multiply
/// would do without this limit, but it compiles to one with a result of 64 bits,
/// which is not reliable on the device.
const MAX_QUARTERS: i32 = i32::MAX / PULSES.cast_signed();

const FRAMES: u32 = BLOCK_FRAMES as u32;
const FRAMES_PER_TICK: u32 = TICK_FRAMES as u32;

const _: () = assert!(size_of::<SongTime>() == 8);
const _: () = assert!(PULSES == 960, "the fraction of a position assumes 960");
const _: () = assert!(
    UNITS_PER_TEMPO_STEP * Tempo::MAX.0 as u32 <= (u32::MAX - UNITS_PER_PULSE) / FRAMES,
    "a block must fit into 32 bits"
);

/// A tempo from 20 to 300 quarter notes per minute, in steps of 0.01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tempo(u16);

impl Tempo {
    /// The slowest tempo, 20 BPM.
    pub const MIN: Self = Self(2_000);

    /// The fastest tempo, 300 BPM.
    pub const MAX: Self = Self(30_000);

    pub(crate) const DEFAULT: Self = Self(12_000);

    /// Creates a tempo from hundredths of a quarter note per minute.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] below 2,000 and above 30,000.
    pub const fn new(hundredths: u16) -> Result<Self, RangeError> {
        if hundredths < Self::MIN.0 || hundredths > Self::MAX.0 {
            return Err(RangeError);
        }
        Ok(Self(hundredths))
    }

    /// Returns the tempo in hundredths of a quarter note per minute.
    #[must_use]
    pub const fn hundredths(self) -> u16 {
        self.0
    }

    const fn units_per_frame(self) -> u32 {
        UNITS_PER_TEMPO_STEP * self.0 as u32
    }
}

/// A time in the song, in whole pulses.
///
/// Times wrap around after 2 to the power of 32 quarter notes, which is 27 years
/// at 300 BPM. The time before the start of the song is therefore a late one, and
/// only [`pulses_since`](Self::pulses_since) compares two times.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SongTime {
    quarter: u32,
    pulse: u16,
}

impl SongTime {
    /// The start of the song.
    pub const START: Self = Self {
        quarter: 0,
        pulse: 0,
    };

    /// Creates a time from whole quarter notes and the pulses after them.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `pulse` is not below [`PULSES_PER_QUARTER`].
    pub const fn new(quarter: u32, pulse: u16) -> Result<Self, RangeError> {
        if pulse >= PULSES_PER_QUARTER {
            return Err(RangeError);
        }
        Ok(Self { quarter, pulse })
    }

    /// Returns the number of whole quarter notes.
    #[must_use]
    pub const fn quarter(self) -> u32 {
        self.quarter
    }

    /// Returns the number of pulses after the quarter note.
    #[must_use]
    pub const fn pulse(self) -> u16 {
        self.pulse
    }

    /// Returns the time `pulses` later.
    #[must_use]
    #[inline]
    pub const fn plus(self, pulses: u32) -> Self {
        let pulse = self.pulse as u32 + pulses % PULSES;
        Self {
            quarter: self.quarter.wrapping_add(pulses / PULSES + pulse / PULSES),
            pulse: (pulse % PULSES) as u16,
        }
    }

    /// Returns the time `pulses` earlier, which may lie before the start of the
    /// song.
    #[must_use]
    #[inline]
    pub const fn minus(self, pulses: u32) -> Self {
        let before = Self {
            quarter: self.quarter.wrapping_sub(pulses / PULSES + 1),
            pulse: self.pulse,
        };
        before.plus(PULSES - pulses % PULSES)
    }

    /// Returns the pulses from `earlier` to this time.
    ///
    /// The result is negative when `earlier` is the later one. It is the nearest
    /// `i32` when the times are more than 2,236,962 quarter notes apart.
    #[must_use]
    #[inline]
    pub const fn pulses_since(self, earlier: Self) -> i32 {
        let quarters = self.quarters_since(earlier);
        if quarters > MAX_QUARTERS {
            return i32::MAX;
        }
        if quarters < -MAX_QUARTERS {
            return i32::MIN;
        }
        (quarters * PULSES.cast_signed()).saturating_add(self.pulse as i32 - earlier.pulse as i32)
    }

    /// Returns the later one of two times.
    pub(crate) const fn later(self, other: Self) -> Self {
        if self.pulses_since(other) < 0 {
            other
        } else {
            self
        }
    }

    /// Returns the earlier one of two times.
    pub(crate) const fn earlier(self, other: Self) -> Self {
        if self.pulses_since(other) < 0 {
            self
        } else {
            other
        }
    }

    /// Returns the pulses from `origin` to this time modulo `length`, which is
    /// from 1 to 65,536. For a length of 0, the result is 0.
    ///
    /// The times are less than 2 to the power of 31 quarter notes apart.
    pub(crate) const fn offset_in(self, origin: Self, length: u32) -> u32 {
        if length == 0 {
            return 0;
        }
        let from = origin.pulse as u32;
        let (borrow, pulses) = if self.pulse as u32 >= from {
            (0, self.pulse as u32 - from)
        } else {
            (1, self.pulse as u32 + PULSES - from)
        };
        let quarters = self.quarters_since(origin).wrapping_sub(borrow);
        let distance = quarters.unsigned_abs() % length;
        let quarters = if quarters < 0 {
            (length - distance) % length
        } else {
            distance
        };
        (quarters * PULSES + pulses) % length
    }

    /// Returns how many times `length`, which is from 1 to 65,536, has passed
    /// since `origin`, which is not later. For a length of 0, the result is 0.
    pub(crate) const fn passes_since(self, origin: Self, length: u32) -> u32 {
        if length == 0 {
            return 0;
        }
        let time = self.minus(origin.pulse as u32);
        let quarters = time.quarter.wrapping_sub(origin.quarter);
        let rest = (quarters % length) * PULSES + time.pulse as u32;
        (quarters / length)
            .wrapping_mul(PULSES)
            .wrapping_add(rest / length)
    }

    const fn quarters_since(self, earlier: Self) -> i32 {
        self.quarter.wrapping_sub(earlier.quarter).cast_signed()
    }

    /// Returns the position of this time.
    pub(crate) const fn exact_position(self) -> SongPosition {
        self.position(0)
    }

    /// Returns the position that lies `remainder` units of the clock after this
    /// time. It is at most 6 units of the position early.
    const fn position(self, remainder: u32) -> SongPosition {
        let pulse = self.pulse as u32;
        let fraction = 4_473_924 * pulse + 4 * pulse / 15 + 398 * remainder / 417;
        SongPosition::new(self.quarter, fraction)
    }
}

/// Counts pulses at a tempo, block by block, without a rounding error that adds
/// up.
///
/// The count goes on whether or not the song plays, and no command changes it.
/// The caller moves the position of the song by [`BlockTime::pulses`]. All
/// functions are safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_seq::{Clock, Frame, SongTime, Tempo, TickIndex};
///
/// let mut clock = Clock::new(Tempo::new(12_000)?);
/// let mut time = SongTime::START;
///
/// let block = clock.next_block();
/// assert_eq!(block.frame(0), Some(Frame::new(0)?));
/// assert_eq!(block.frame(1), Some(Frame::new(23)?));
/// let first_tick = block.tick(time, TickIndex::new(0)?);
/// assert_eq!(first_tick.last_pulse(), SongTime::new(0, 1)?);
///
/// time = time.plus(block.pulses());
/// assert_eq!(time, SongTime::new(0, 5)?);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    tempo: Tempo,
    remainder: u32,
    pulse_count: u32,
}

impl Clock {
    /// Creates a clock that starts exactly on a pulse.
    #[must_use]
    pub const fn new(tempo: Tempo) -> Self {
        Self {
            tempo,
            remainder: 0,
            pulse_count: 0,
        }
    }

    /// Returns the tempo.
    #[must_use]
    pub const fn tempo(&self) -> Tempo {
        self.tempo
    }

    /// Sets the tempo from the first frame of the next block on.
    pub const fn set_tempo(&mut self, tempo: Tempo) {
        self.tempo = tempo;
    }

    /// Returns the times of the next block, and moves on to its end.
    pub const fn next_block(&mut self) -> BlockTime {
        let block = BlockTime {
            remainder: self.remainder,
            units_per_frame: self.tempo.units_per_frame(),
            first_pulse: self.pulse_count,
        };
        self.remainder = block.units_at(FRAMES) % UNITS_PER_PULSE;
        self.pulse_count = self.pulse_count.wrapping_add(block.pulses());
        block
    }
}

/// The times of the pulses in a block.
///
/// The current pulse at the start of the block has the number 0. All functions
/// are safe to call in the audio path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockTime {
    remainder: u32,
    units_per_frame: u32,
    first_pulse: u32,
}

impl BlockTime {
    /// Returns the count of pulses at the start of the block, which wraps around
    /// and which no command changes.
    #[must_use]
    pub const fn first_pulse(self) -> u32 {
        self.first_pulse
    }

    /// Returns the number of pulses from the start of the block to the start of
    /// the next one, which is at most 14.
    #[must_use]
    pub const fn pulses(self) -> u32 {
        self.units_at(FRAMES) / UNITS_PER_PULSE
    }

    /// Returns the number of the last pulse with a frame in this block.
    ///
    /// It is below [`pulses`](Self::pulses) when the next block starts exactly on
    /// a pulse or in the frame that first reaches one.
    #[must_use]
    pub const fn last_pulse(self) -> u32 {
        self.units_at(FRAMES - 1) / UNITS_PER_PULSE
    }

    /// Returns the first frame at or after a pulse, or `None` when it lies in a
    /// later block.
    #[must_use]
    pub fn frame(self, pulse: u32) -> Option<Frame> {
        if pulse == 0 {
            return Some(Frame::FIRST);
        }
        if pulse > self.last_pulse() {
            return None;
        }
        let units = pulse * UNITS_PER_PULSE - self.remainder;
        let frame = divided_up(units, self.units_per_frame);
        Frame::new(u8::try_from(frame).ok()?).ok()
    }

    /// Returns the position at the first frame of a block that starts at `start`.
    #[must_use]
    pub const fn position(self, start: SongTime) -> SongPosition {
        start.position(self.remainder)
    }

    /// Returns the times of a control tick in a block that starts at `start`.
    #[must_use]
    pub const fn tick(self, start: SongTime, tick: TickIndex) -> TickTime {
        let frames = FRAMES_PER_TICK * (tick.number() as u32 + 1);
        let units = self.units_at(frames);
        TickTime {
            last_pulse: start.plus(self.units_at(frames - 1) / UNITS_PER_PULSE),
            end: start.plus(units / UNITS_PER_PULSE),
            remainder: units % UNITS_PER_PULSE,
            units_per_tick: self.units_per_frame * FRAMES_PER_TICK,
        }
    }

    const fn units_at(self, frame: u32) -> u32 {
        self.remainder + frame * self.units_per_frame
    }
}

/// The times of a control tick, a step of [`TICK_FRAMES`] frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickTime {
    last_pulse: SongTime,
    end: SongTime,
    remainder: u32,
    units_per_tick: u32,
}

impl TickTime {
    /// Returns the last pulse with a frame in the tick, or the latest one before
    /// the tick when it has none.
    #[must_use]
    pub const fn last_pulse(self) -> SongTime {
        self.last_pulse
    }

    /// Returns the position at the end of the tick.
    #[must_use]
    pub const fn position(self) -> SongPosition {
        self.end.position(self.remainder)
    }

    /// Returns the pulses from `start` to the end of the tick, with a fraction.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the part of a segment that has passed needs 24 bits"
    )]
    #[inline]
    pub(crate) const fn pulses_since(self, start: SongTime) -> f32 {
        self.end.pulses_since(start) as f32 + self.remainder as f32 / UNITS_PER_PULSE as f32
    }

    /// Returns the length of the tick in pulses.
    #[expect(
        clippy::cast_precision_loss,
        reason = "the part of a segment that a tick passes needs 24 bits"
    )]
    pub(crate) const fn length(self) -> f32 {
        self.units_per_tick as f32 / UNITS_PER_PULSE as f32
    }
}
