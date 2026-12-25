use core::ops::Range;

use super::{Cutoff, Resonance, shape};
use crate::{TICK_FRAMES, ramp::Ramps, unrolled::each};

/// A band-pass for one channel.
///
/// See [`FixedFilter`].
pub type BandPass = FixedFilter<false>;

/// A high-pass for one channel.
///
/// See [`FixedFilter`].
pub type HighPass = FixedFilter<true>;

/// A filter for one channel that always gives the same output, the high-pass if `HIGH` is
/// true and the band-pass otherwise.
///
/// It has the response of [`Filter`](super::Filter), also while the cutoff and the resonance
/// move, and takes fewer operations, because it computes only one output. The two differ by
/// rounding, which grows with a lower cutoff and a higher resonance. The difference is about
/// -80 dB at 874 Hz with a resonance of 15.4, and -40 dB at 55 Hz, where the peak lies a few
/// hundredths of a semitone beside its place.
///
/// # Examples
///
/// ```
/// use vave_dsp::filter::{Cutoff, HighPass, Resonance};
///
/// let mut filter = HighPass::new(Cutoff::new(1000.0)?, Resonance::new(0.7)?);
/// let mut samples = [1.0; 128];
/// filter.process(&mut samples);
/// assert!(samples[0] > 0.9 && samples[127].abs() < 0.05);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct FixedFilter<const HIGH: bool> {
    shape: Ramps<2, TICK_FRAMES>,
    /// The shape to which `section` belongs.
    current: [f32; 2],
    section: Section<HIGH>,
}

impl<const HIGH: bool> FixedFilter<HIGH> {
    /// Creates a filter at rest.
    #[must_use]
    pub fn new(cutoff: Cutoff, resonance: Resonance) -> Self {
        let current = shape(cutoff, resonance);
        Self {
            shape: Ramps::new(current),
            current,
            section: Section::new(current, [0.0; 2]),
        }
    }

    /// Moves to the state in which the filter rests while the input stays at `level`.
    ///
    /// A signal that starts at this level then gives no step at its first sample.
    pub(crate) fn settle(&mut self, level: f32) {
        self.section = Section::new(self.current, [0.0, level]);
    }

    /// Changes the parameters and keeps the sound that is in the filter.
    ///
    /// They move in a straight line over the next [`TICK_FRAMES`] frames. The function is
    /// safe to call in the audio path.
    pub fn set(&mut self, cutoff: Cutoff, resonance: Resonance) {
        self.shape.set_target(shape(cutoff, resonance));
    }

    /// Filters `samples` in place, which have to be finite.
    ///
    /// It costs two divisions for every 8 frames while the cutoff or the resonance moves,
    /// and none at rest. The function is safe to call in the audio path.
    pub fn process(&mut self, samples: &mut [f32]) {
        self.for_groups(samples.len(), |frames, section| {
            each(&mut samples[frames], |sample| {
                *sample = section.advance(*sample);
            });
        });
    }

    /// Filters `frames` frames. `run` gets each range of frames with the section that filters
    /// them, which saves a loop of its own.
    #[inline]
    pub(crate) fn for_groups(
        &mut self,
        frames: usize,
        mut run: impl FnMut(Range<usize>, &mut Section<HIGH>),
    ) {
        let mut done = 0;
        while done < frames {
            let (count, shape) = self.shape.advance_group(frames - done);
            if shape.map(f32::to_bits) != self.current.map(f32::to_bits) {
                self.section = Section::new(shape, self.section.states(self.current));
                self.current = shape;
            }
            let mut section = self.section;
            run(done..done + count, &mut section);
            self.section = section;
            done += count;
        }
    }
}

/// The filter with a shape that rests, in the transposed direct form 2.
///
/// Its memory and the states of [`Filter`](super::Filter), which are those of the band-pass
/// and of the low-pass, can be turned into each other. Only those states keep their meaning
/// when the shape changes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Section<const HIGH: bool> {
    gain: f32,
    poles: [f32; 2],
    /// The second value of a band-pass has the opposite sign, which saves a negation.
    memory: [f32; 2],
}

impl<const HIGH: bool> Section<HIGH> {
    #[inline]
    fn new([angle, damping]: [f32; 2], [band, low]: [f32; 2]) -> Self {
        let (square, product) = (angle * angle, angle * damping);
        let first = 1.0 / (1.0 + square + product);
        let poles = [
            2.0 * first * (1.0 - square),
            first * (1.0 + square - product),
        ];
        let (gain, memory) = if HIGH {
            let memory = [
                -first * (low + (angle + damping) * band),
                first * (low + (damping - angle) * band),
            ];
            (first, memory)
        } else {
            let factor = damping * first;
            let memory = [factor * (band - angle * low), factor * (band + angle * low)];
            (angle * factor, memory)
        };
        Self {
            gain,
            poles,
            memory,
        }
    }

    /// Returns the states for another shape, where the present one is `[angle, damping]`.
    #[inline]
    fn states(&self, [angle, damping]: [f32; 2]) -> [f32; 2] {
        let [first, second] = self.memory;
        if HIGH {
            let scale = 1.0 / self.gain;
            let band = -(first + second) * scale * (0.5 / angle);
            [band, second * scale - (damping - angle) * band]
        } else {
            let scale = 0.5 / self.gain;
            [(first + second) * scale * angle, (second - first) * scale]
        }
    }

    /// Filters one sample.
    #[inline]
    pub(crate) fn advance(&mut self, sample: f32) -> f32 {
        let ([first, second], input) = (self.memory, self.gain * sample);
        let [near, far] = self.poles;
        let output = input + first;
        self.memory = if HIGH {
            [
                second - (input + input) + near * output,
                input - far * output,
            ]
        } else {
            [near * output - second, input + far * output]
        };
        output
    }
}
