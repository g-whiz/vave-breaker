//! The mixer, which adds the tracks, runs the shared delay and reverb, and limits the output.
//!
//! Its four parts [`Sum`], [`DelaySend`], [`ReverbSend`], and [`Master`] run in this order,
//! and the two in the middle in any order or at the same time. [`Mixer::mix`] runs all of
//! them, and [`Mixer::split`] lends them to a caller that spreads them over two cores.

mod level;
mod master;
mod sends;
mod sum;
mod values;

use vave_dsp::reverb::Reverb;
use vave_mod::Norm;
use vave_seq::{BlockOutput, TRACKS, TrackIndex};

use crate::{StereoBlock, TrackAudio};

pub use master::Master;
pub use sends::{DelaySend, ReverbSend};
pub use sum::Sum;

/// The number of samples in the line of the delay: one for each frame of the longest time,
/// and eight more.
pub const DELAY_SAMPLES: usize = 44_108;

/// The most memory that the mixer may take.
const MIXER_BYTES: usize = 6144;

const _: () = assert!(
    size_of::<Mixer>() <= MIXER_BYTES,
    "the mixer needs more memory than planned"
);

/// The reason why a change of the mixer was refused.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerError {
    /// No parameter of [`MIXER`](crate::MIXER) has the number.
    UnknownParameter,
}

impl core::fmt::Display for MixerError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::UnknownParameter => "unknown parameter of the mixer",
        })
    }
}

impl core::error::Error for MixerError {}

/// A new value for a parameter of the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixerChange {
    number: u8,
    value: Norm,
}

impl MixerChange {
    /// Creates a change of the parameter that has `number` in [`MIXER`](crate::MIXER).
    #[must_use]
    pub const fn new(number: u8, value: Norm) -> Self {
        Self { number, value }
    }
}

/// What a performer does with the tracks for the moment, which no project stores.
///
/// # Examples
///
/// ```
/// use vave_engine::mixer::Performance;
/// use vave_seq::TrackIndex;
///
/// let drums = TrackIndex::new(1)?;
/// let performance = Performance::NONE.with_solo(drums, true).with_reverb_throw(drums, true);
/// assert_ne!(performance, Performance::NONE);
/// assert_eq!(performance.with_solo(drums, false).with_reverb_throw(drums, false), Performance::NONE);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Performance {
    solo: [bool; TRACKS],
    /// The throws of each track to the delay and to the reverb.
    throws: [[bool; 2]; TRACKS],
}

impl Performance {
    /// No solo and no throw.
    pub const NONE: Self = Self {
        solo: [false; TRACKS],
        throws: [[false; 2]; TRACKS],
    };

    /// Sets whether a track is solo. While any track is, those that are not are silent.
    #[must_use]
    pub fn with_solo(mut self, track: TrackIndex, is_solo: bool) -> Self {
        if let Some(solo) = self.solo.get_mut(usize::from(track.number())) {
            *solo = is_solo;
        }
        self
    }

    /// Sets whether a track goes to the delay at full level, whatever its send is.
    #[must_use]
    pub fn with_delay_throw(mut self, track: TrackIndex, is_thrown: bool) -> Self {
        if let Some([delay, _]) = self.throws.get_mut(usize::from(track.number())) {
            *delay = is_thrown;
        }
        self
    }

    /// Sets whether a track goes to the reverb at full level, whatever its send is.
    #[must_use]
    pub fn with_reverb_throw(mut self, track: TrackIndex, is_thrown: bool) -> Self {
        if let Some([_, reverb]) = self.throws.get_mut(usize::from(track.number())) {
            *reverb = is_thrown;
        }
        self
    }

    fn is_heard(&self, track: usize) -> bool {
        self.solo.get(track) == Some(&true) || !self.solo.contains(&true)
    }
}

/// The memory of the shared delay and of the shared reverb.
///
/// The caller fills it with zeros before the first block and then lends the same memory each
/// time.
#[derive(Debug)]
pub struct Lines<'a> {
    delay: &'a mut [i16; DELAY_SAMPLES],
    reverb: &'a mut [i16; Reverb::LINE_SAMPLES],
}

impl<'a> Lines<'a> {
    /// Creates the pair from the memory of each effect.
    pub const fn new(
        delay: &'a mut [i16; DELAY_SAMPLES],
        reverb: &'a mut [i16; Reverb::LINE_SAMPLES],
    ) -> Self {
        Self { delay, reverb }
    }
}

/// What all tracks share: their sum, the delay, the reverb, and the end of the output.
///
/// # Examples
///
/// ```
/// use vave_dsp::reverb::Reverb;
/// use vave_engine::{
///     StereoBlock, TrackAudio,
///     mixer::{DELAY_SAMPLES, Lines, Mixer, MixerChange, Performance},
/// };
/// use vave_mod::Norm;
/// use vave_seq::BlockOutput;
///
/// let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
/// let mut lines = Lines::new(
///     delay.as_mut_slice().try_into()?,
///     reverb.as_mut_slice().try_into()?,
/// );
/// let mut mixer = Mixer::new();
/// mixer.apply(MixerChange::new(6, Norm::HALF))?;
///
/// let tracks = [&TrackAudio::SILENT; 4];
/// let (events, mut output) = (BlockOutput::new(), StereoBlock::SILENT);
/// mixer.mix(tracks, &Performance::NONE, &events, &mut lines, &mut output);
/// assert!(output.left().iter().all(|sample| *sample == 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Mixer {
    sum: Sum,
    delay: DelaySend,
    reverb: ReverbSend,
    master: Master,
}

impl Mixer {
    /// Creates a mixer whose parameters have their defaults.
    ///
    /// Its output starts silent and rises over 4,096 frames.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            sum: Sum::new(),
            delay: DelaySend::new(),
            reverb: ReverbSend::new(),
            master: Master::new(),
        }
    }

    /// Changes a parameter from the next block on.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns [`MixerError::UnknownParameter`] for a number that [`MIXER`](crate::MIXER)
    /// does not declare, and then changes nothing.
    pub fn apply(&mut self, change: MixerChange) -> Result<(), MixerError> {
        let MixerChange { number, value } = change;
        let is_known = self.sum.mutes.set(number, value)
            || self.delay.values.set(number, value)
            || self.reverb.values.set(number, value)
            || self.master.values.set(number, value);
        if is_known {
            Ok(())
        } else {
            Err(MixerError::UnknownParameter)
        }
    }

    /// Lends the parts to a caller that decides which core runs each.
    pub const fn split(&mut self) -> (&mut Sum, &mut DelaySend, &mut ReverbSend, &mut Master) {
        (
            &mut self.sum,
            &mut self.delay,
            &mut self.reverb,
            &mut self.master,
        )
    }

    /// Writes the mix of a block over `output`.
    ///
    /// `events` belongs to the same block and gives the tempo. The function is safe to call
    /// in the audio path.
    pub fn mix(
        &mut self,
        tracks: [&TrackAudio; TRACKS],
        performance: &Performance,
        events: &BlockOutput,
        lines: &mut Lines<'_>,
        output: &mut StereoBlock,
    ) {
        self.sum.run(tracks, performance);
        self.delay.run(self.sum.delay(), events, lines.delay);
        self.reverb.run(self.sum.reverb(), lines.reverb);
        self.master.run(
            self.sum.dry(),
            self.delay.output(),
            self.reverb.output(),
            output,
        );
    }
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}
