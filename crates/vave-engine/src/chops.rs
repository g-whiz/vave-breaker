//! The chops of a sampler, each of which is a part of a recording.

use core::num::NonZero;

use crate::{Recording, SampleFormat};

/// The reason why a chop was refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChopError {
    /// The number of the chop is not below [`Chops::COUNT`].
    Number,
    /// The place of the recording is not below [`Chop::MAX_RECORDINGS`].
    Recording,
    /// The end lies less than [`Chop::MIN_SAMPLES`] after the start, or before it.
    Length,
    /// The end lies after [`Chop::MAX_END`].
    End,
    /// The recording has 4 bits, which a sampler does not play.
    Format,
}

impl core::fmt::Display for ChopError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Number => "no such chop",
            Self::Recording => "no such recording",
            Self::Length => "chop too short",
            Self::End => "end of a chop out of range",
            Self::Format => "recording of 4 bits",
        })
    }
}

impl core::error::Error for ChopError {}

/// A part of a recording that a note plays.
///
/// Its start and its end are exact to a sample of the recording.
///
/// # Examples
///
/// ```
/// use vave_engine::chops::{Chop, ChopError};
///
/// let chop = Chop::new(2, 1000, 6000)?;
/// assert_eq!((chop.recording(), chop.start(), chop.end()), (2, 1000, 6000));
/// assert_eq!(Chop::new(2, 1000, 1255), Err(ChopError::Length));
/// # Ok::<(), ChopError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chop {
    start: u32,
    end: NonZero<u32>,
    recording: u8,
}

impl Chop {
    /// The number of recordings from which a chop can come.
    pub const MAX_RECORDINGS: u8 = 64;

    /// The shortest chop, in samples of the recording.
    pub const MIN_SAMPLES: u32 = 256;

    /// The largest end, which 24 bits hold.
    pub const MAX_END: u32 = 0xff_ffff;

    /// Creates the chop from sample `start` up to the one before `end`.
    ///
    /// `recording` is the place of the recording among those that the sampler gets, from
    /// 0 on. Whether it exists and how long it is shows only when a note plays the chop.
    ///
    /// # Errors
    ///
    /// Returns [`ChopError::Recording`], [`ChopError::Length`], or [`ChopError::End`] for the
    /// first value that is out of range.
    pub const fn new(recording: u8, start: u32, end: u32) -> Result<Self, ChopError> {
        if recording >= Self::MAX_RECORDINGS {
            return Err(ChopError::Recording);
        }
        if end > Self::MAX_END {
            return Err(ChopError::End);
        }
        match NonZero::new(end) {
            Some(end) if end.get().saturating_sub(start) >= Self::MIN_SAMPLES => Ok(Self {
                start,
                end,
                recording,
            }),
            _ => Err(ChopError::Length),
        }
    }

    /// Returns the place of the recording.
    #[must_use]
    pub const fn recording(self) -> u8 {
        self.recording
    }

    /// Returns the first sample.
    #[must_use]
    pub const fn start(self) -> u32 {
        self.start
    }

    /// Returns the sample after the last one.
    #[must_use]
    pub const fn end(self) -> u32 {
        self.end.get()
    }
}

/// The length of the chops into which [`Chops::divide`] cuts a recording.
#[expect(
    clippy::exhaustive_enums,
    reason = "the interface offers each of these lengths"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChopLength {
    /// A sixteenth note, so 16 chops hold one bar.
    Sixteenth,
    /// An eighth note, so 16 chops hold two bars.
    Eighth,
    /// A quarter note, so 16 chops hold four bars.
    Quarter,
}

impl ChopLength {
    const fn chops_per_bar(self) -> u32 {
        match self {
            Self::Sixteenth => 16,
            Self::Eighth => 8,
            Self::Quarter => 4,
        }
    }
}

/// The chops of a sampler. The number of a note selects one of them.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     Recording, SampleFormat,
///     chops::{Chop, ChopLength, Chops},
/// };
///
/// let data = [0; 192 * 8];
/// let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 4000, 1)?;
/// let mut chops = Chops::new();
/// chops.divide(5, &recording, ChopLength::Quarter)?;
/// assert_eq!(chops.get(1), Some(Chop::new(5, 1000, 2000)?));
/// assert_eq!(chops.get(4), None);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chops([Option<Chop>; Self::COUNT]);

const _: () = assert!(
    size_of::<Chops>() == 12 * Chops::COUNT,
    "a chop that is not set takes no memory of its own"
);

impl Chops {
    /// The number of chops.
    pub const COUNT: usize = 16;

    /// Creates a table in which no chop is set.
    #[must_use]
    pub const fn new() -> Self {
        Self([None; Self::COUNT])
    }

    /// Returns chop `number`, counted from 0, or `None` if it is not set or does not exist.
    #[must_use]
    pub fn get(&self, number: u8) -> Option<Chop> {
        self.0.get(usize::from(number)).copied().flatten()
    }

    /// Sets chop `number`, or empties it with `None`. The others stay as they are.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns [`ChopError::Number`] if there is no such chop.
    pub fn set(&mut self, number: u8, chop: Option<Chop>) -> Result<(), ChopError> {
        let place = self.0.get_mut(usize::from(number));
        *place.ok_or(ChopError::Number)? = chop;
        Ok(())
    }

    /// Fills the table with parts of equal length from the start of `source` on.
    ///
    /// `recording` is the place of `source` among the recordings of the sampler. If the
    /// recording has more parts than there are chops, its rest is in none of them. If it
    /// has fewer, the chops that are left over are not set. Each start is rounded down to a
    /// whole sample, so the parts join without a gap.
    ///
    /// # Errors
    ///
    /// The table stays as it is after an error.
    ///
    /// - [`ChopError::Format`] if the recording has 4 bits.
    /// - The errors of [`Chop::new`], such as [`ChopError::Length`] if a part is too short.
    pub fn divide(
        &mut self,
        recording: u8,
        source: &Recording<'_>,
        length: ChopLength,
    ) -> Result<(), ChopError> {
        if source.format() != SampleFormat::ThreeBit {
            return Err(ChopError::Format);
        }
        let count = length.chops_per_bar() * u32::from(source.bars());
        let place = |number| place_of_part(source.samples(), number, count);
        let mut chops = Self::new();
        for (number, chop) in (0..count).zip(&mut chops.0) {
            *chop = Some(Chop::new(recording, place(number), place(number + 1))?);
        }
        *self = chops;
        Ok(())
    }
}

impl Default for Chops {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns `samples` x `number` / `count`, rounded down, for a `number` up to `count`. The
/// product itself can exceed 32 bits. `count` is below 65,536.
pub(crate) const fn place_of_part(samples: u32, number: u32, count: u32) -> u32 {
    samples / count * number + samples % count * number / count
}
