use vave_seq::{BLOCK_FRAMES, TICKS, TickIndex};

use crate::{Fault, TickBuffer, TrackReport};

const BLOCK: usize = BLOCK_FRAMES as usize;
const TICK: usize = vave_dsp::TICK_FRAMES as usize;

/// A block of stereo sound.
#[derive(Clone, Debug)]
pub struct StereoBlock {
    pub(crate) left: [f32; BLOCK],
    pub(crate) right: [f32; BLOCK],
}

impl StereoBlock {
    /// A silent block.
    pub const SILENT: Self = Self {
        left: [0.0; BLOCK],
        right: [0.0; BLOCK],
    };

    /// Returns the samples of the left channel.
    #[must_use]
    pub const fn left(&self) -> &[f32; BLOCK] {
        &self.left
    }

    /// Returns the samples of the right channel.
    #[must_use]
    pub const fn right(&self) -> &[f32; BLOCK] {
        &self.right
    }
}

/// A control tick of a [`TrackAudio`], which the track fills.
#[derive(Debug)]
pub struct TickAudio<'a> {
    pub(crate) left: &'a mut TickBuffer,
    pub(crate) right: &'a mut TickBuffer,
    pub(crate) sends: &'a mut [f32; 2],
}

impl TickAudio<'_> {
    /// Returns the samples of the left and of the right channel.
    pub const fn channels(&mut self) -> [&mut TickBuffer; 2] {
        [self.left, self.right]
    }

    /// Sets the gains with which the track goes to the delay and to the reverb at the end of
    /// the tick. They are finite and lie between 0 and 1.
    pub const fn set_sends(&mut self, sends: [f32; 2]) {
        *self.sends = sends;
    }
}

/// What a track gives to the mixer: a block of sound after its channel, and how much of it
/// goes to the shared effects.
///
/// It holds only plain numbers, so a copy of it can go to another core.
///
/// # Examples
///
/// ```
/// use vave_engine::{TrackAudio, TrackReport};
///
/// let mut audio = TrackAudio::SILENT;
/// for (_, mut tick) in audio.ticks_mut() {
///     tick.channels()[0].fill(-0.5);
/// }
/// let mut report = TrackReport::new();
/// assert!(audio.finish(&mut report));
/// assert_eq!(report.peaks(), [0.5, 0.0]);
/// ```
#[derive(Clone, Debug)]
pub struct TrackAudio {
    pub(crate) left: [TickBuffer; TICKS],
    pub(crate) right: [TickBuffer; TICKS],
    pub(crate) sends: [[f32; 2]; TICKS],
}

impl TrackAudio {
    /// A silent block that goes to no effect.
    pub const SILENT: Self = Self {
        left: [[0.0; TICK]; TICKS],
        right: [[0.0; TICK]; TICKS],
        sends: [[0.0; 2]; TICKS],
    };

    /// Returns the ticks of the block in their order.
    pub fn ticks_mut(&mut self) -> impl Iterator<Item = (TickIndex, TickAudio<'_>)> {
        let channels = self.left.iter_mut().zip(&mut self.right);
        let ticks = channels.zip(&mut self.sends);
        TickIndex::all().zip(ticks.map(|((left, right), sends)| TickAudio { left, right, sends }))
    }

    /// Returns the samples of the left and of the right channel.
    #[must_use]
    pub const fn channels(&self) -> [&[f32]; 2] {
        [self.left.as_flattened(), self.right.as_flattened()]
    }

    /// Stores the peaks of the finished block in `report` and checks it.
    ///
    /// If a sample is not finite, the whole block becomes silent, so that the fault does not
    /// go round in the shared effects. The function then counts a [`Fault::BrokenBlock`] and
    /// returns `false`. The caller calls it once for each block, after all ticks. It is safe
    /// to call in the audio path.
    #[must_use]
    pub fn finish(&mut self, report: &mut TrackReport) -> bool {
        let peaks = self.channels().map(peak);
        let is_sound = peaks.iter().all(|peak| peak.is_finite());
        if is_sound {
            report.set_peaks(peaks);
        } else {
            *self = Self::SILENT;
            report.set_peaks([0.0; 2]);
            report.record(Fault::BrokenBlock);
        }
        is_sound
    }
}

/// Returns the largest absolute value, or one that is not finite if any sample is not. A value
/// below the smallest normal number counts as 0.
///
/// The bits of absolute values have the order of the values, and those of infinity and of a
/// value that is not a number come last.
fn peak(samples: &[f32]) -> f32 {
    let size = |sample: f32| sample.abs().to_bits();
    let mut largest = 0;
    let (groups, rest) = samples.as_chunks::<4>();
    for [a, b, c, d] in groups {
        largest = largest.max(size(*a)).max(size(*b));
        largest = largest.max(size(*c)).max(size(*d));
    }
    for sample in rest {
        largest = largest.max(size(*sample));
    }
    let largest = f32::from_bits(largest);
    if largest < f32::MIN_POSITIVE {
        0.0
    } else {
        largest
    }
}
