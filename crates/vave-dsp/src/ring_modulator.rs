//! A ring modulator, which multiplies a signal by a sine, and its parameter.
//!
//! [`Frequency`] sets the pitch of the sine.

use crate::{
    Frequency, TICK_FRAMES, oscillator::increment, parameter::parameter, ramp::Ramps, sine,
};

parameter! {
    /// The share of the multiplied signal in the output, from 0 to 1.
    ///
    /// At 0, the signal stays as it is.
    Mix as value from 0.0 to 1.0
}

/// A stereo ring modulator.
///
/// The product of a tone and the sine holds the sum and the difference of both frequencies
/// in place of the tone. With a sine of a few hertz, the level of the sound swings instead.
/// A sum above half the sample rate comes back as an alias, which is a tone that does not fit
/// the note.
///
/// # Examples
///
/// ```
/// use vave_dsp::{Frequency, ring_modulator::{Mix, RingModulator}};
///
/// let mut modulator = RingModulator::new(Frequency::new(1000.0)?, Mix::new(1.0)?);
/// let (mut left, mut right) = ([1.0; 1024], [0.0; 1024]);
/// modulator.process(&mut left, &mut right);
/// assert!(left.iter().sum::<f32>().abs() < 20.0, "a constant becomes a sine");
/// assert_eq!(right, [0.0; 1024]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct RingModulator {
    phase: u32,
    increment: u32,
    mix: Ramps<1, TICK_FRAMES>,
}

impl RingModulator {
    /// Creates a ring modulator whose sine starts at 0.
    #[must_use]
    pub fn new(frequency: Frequency, mix: Mix) -> Self {
        Self {
            phase: 0,
            increment: increment(frequency.hertz()),
            mix: Ramps::new([mix.value()]),
        }
    }

    /// Changes both parameters.
    ///
    /// The sine takes its new pitch with the next frame and goes on from its phase, so it
    /// does not jump. The mix moves to its new value over the next [`TICK_FRAMES`] frames.
    /// The function is safe to call in the audio path.
    pub fn set(&mut self, frequency: Frequency, mix: Mix) {
        self.increment = increment(frequency.hertz());
        self.mix.set_target([mix.value()]);
    }

    /// Modulates one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let moving = self.mix.moving_frames(frames);
        let (moving_left, left) = left[..frames].split_at_mut(moving);
        let (moving_right, right) = right[..frames].split_at_mut(moving);
        let mut line = self.mix.line();
        self.multiply(moving_left, moving_right, || line.advance());
        self.mix.skip(frames);
        let mix = self.mix.values();
        self.multiply(left, right, || mix);
    }

    #[inline]
    fn multiply(&mut self, left: &mut [f32], right: &mut [f32], mut mix: impl FnMut() -> [f32; 1]) {
        let (mut phase, increment) = (self.phase, self.increment);
        for (left, right) in left.iter_mut().zip(right) {
            phase = phase.wrapping_add(increment);
            let [mix] = mix();
            let gain = 1.0 + mix * (sine(phase) - 1.0);
            *left *= gain;
            *right *= gain;
        }
        self.phase = phase;
    }
}
