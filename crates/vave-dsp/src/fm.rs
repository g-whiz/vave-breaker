//! An FM pair, in which one sine, the modulator, moves the phase of another, the
//! carrier, and its parameters.
//!
//! [`Frequency`] sets the pitch of the carrier.

use core::f32::consts::TAU;

use crate::{
    Frequency, TICK_FRAMES, oscillator::increment, parameter::parameter, ramp::Ramps,
    unrolled::each_in_pairs,
};

parameter! {
    /// The frequency of the modulator divided by that of the carrier, from 0.125
    /// to 16.
    ///
    /// A whole number gives a harmonic sound.
    Ratio as value from 0.125 to 16.0
}

parameter! {
    /// The largest phase shift of the carrier, from 0 to 10 radians.
    ///
    /// A higher value gives a brighter sound, and at 0 the carrier is a pure sine.
    Index as radians from 0.0 to 10.0
}

parameter! {
    /// The largest phase shift of the modulator by its own output, from 0 to 1
    /// radian.
    Feedback as radians from 0.0 to 1.0
}

/// A source of two sines, of which only the carrier is heard.
///
/// The modulator adds pairs of tones around the carrier, at distances that are
/// multiples of its own frequency. The feedback gives the modulator overtones and
/// so makes the sound brighter. A tone above half the sample rate comes back as a
/// false one, so a high pitch needs a low [`Index`].
///
/// # Examples
///
/// ```
/// use vave_dsp::{Frequency, fm::{Feedback, FmPair, Index, Ratio}};
///
/// let (pitch, ratio) = (Frequency::new(220.0)?, Ratio::new(2.0)?);
/// let feedback = Feedback::new(0.0)?;
/// let mut pair = FmPair::new(pitch, ratio, Index::new(5.0)?, feedback);
/// let mut block = [0.0; 128];
/// pair.render(&mut block);
///
/// pair.set(pitch, ratio, Index::new(1.0)?, feedback);
/// pair.render(&mut block);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct FmPair {
    carrier: u32,
    carrier_increment: u32,
    modulator: u32,
    modulator_increment: u32,
    last: f32,
    /// The index and the feedback in steps of [`to_phase`].
    depths: Ramps<2, TICK_FRAMES>,
}

impl FmPair {
    /// Creates a pair whose sines both start at phase 0.
    ///
    /// The modulator runs at 20,000 Hz at most, also where `frequency` times
    /// `ratio` is higher.
    #[must_use]
    pub fn new(frequency: Frequency, ratio: Ratio, index: Index, feedback: Feedback) -> Self {
        Self {
            carrier: 0,
            carrier_increment: increment(frequency.hertz()),
            modulator: 0,
            modulator_increment: modulator_increment(frequency, ratio),
            last: 0.0,
            depths: Ramps::new(depths(index, feedback)),
        }
    }

    /// Changes the parameters from the next sample on and keeps both phases.
    ///
    /// The frequencies change at once. A new `index` or `feedback` is reached in a
    /// straight line over [`TICK_FRAMES`] frames, because a sudden phase shift would click.
    /// The function is safe to call in the audio path, also for each sample.
    pub fn set(&mut self, frequency: Frequency, ratio: Ratio, index: Index, feedback: Feedback) {
        self.carrier_increment = increment(frequency.hertz());
        self.modulator_increment = modulator_increment(frequency, ratio);
        self.depths.set_target(depths(index, feedback));
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, output: &mut [f32]) {
        let frames = output.len();
        let (moving, resting) = output.split_at_mut(self.depths.moving_frames(frames));
        let (mut index_line, mut feedback_line) = (self.depths.line(), self.depths.line());
        self.render_with(
            moving,
            || index_line.advance()[0],
            || feedback_line.advance()[1],
        );
        self.depths.skip(frames);
        let [index, feedback] = self.depths.values();
        self.render_with(resting, || index, || feedback);
    }

    /// Writes the modulator over `output`, and then the carrier over it. Each of the two
    /// loops holds its values in registers, which one loop for both could not.
    #[inline]
    fn render_with(
        &mut self,
        output: &mut [f32],
        mut index: impl FnMut() -> f32,
        mut feedback: impl FnMut() -> f32,
    ) {
        let mut pair = *self;
        each_in_pairs(output, |output| {
            *output = pair.advance_modulator(feedback());
        });
        each_in_pairs(output, |output| {
            *output = pair.advance_carrier(*output, index());
        });
        *self = pair;
    }

    /// Adds the next samples to `output`, which saves the memory for a second signal.
    ///
    /// The function is safe to call in the audio path.
    pub fn add(&mut self, output: &mut [f32]) {
        self.run(output, |output, sample| *output += sample);
    }

    #[inline]
    fn run(&mut self, output: &mut [f32], put: impl Fn(&mut f32, f32)) {
        let frames = output.len();
        let (moving, resting) = output.split_at_mut(self.depths.moving_frames(frames));
        let mut line = self.depths.line();
        self.run_with(moving, &put, || line.advance());
        self.depths.skip(frames);
        let depths = self.depths.values();
        self.run_with(resting, &put, || depths);
    }

    #[inline]
    fn run_with(
        &mut self,
        output: &mut [f32],
        put: impl Fn(&mut f32, f32),
        mut depths: impl FnMut() -> [f32; 2],
    ) {
        let (pairs, rest) = output.as_chunks_mut::<2>();
        for [first, second] in pairs {
            put(first, self.advance(depths()));
            put(second, self.advance(depths()));
        }
        for sample in rest {
            put(sample, self.advance(depths()));
        }
    }

    #[inline]
    fn advance(&mut self, [index, feedback]: [f32; 2]) -> f32 {
        let modulator = self.advance_modulator(feedback);
        self.advance_carrier(modulator, index)
    }

    #[inline]
    fn advance_modulator(&mut self, feedback: f32) -> f32 {
        self.last = short_sine(self.modulator.wrapping_add(to_phase(feedback * self.last)));
        self.modulator = self.modulator.wrapping_add(self.modulator_increment);
        self.last
    }

    #[inline]
    fn advance_carrier(&mut self, modulator: f32, index: f32) -> f32 {
        let sample = short_sine(self.carrier.wrapping_add(to_phase(index * modulator)));
        self.carrier = self.carrier.wrapping_add(self.carrier_increment);
        sample
    }
}

/// Returns the sine of `phase`, where 2 to the power of 32 is one turn.
///
/// An odd polynomial of degree 5 on a quarter turn, with the smallest largest error, stays
/// within `0.000_07`. [`sine`](crate::sine) is more exact and takes two operations more.
#[expect(
    clippy::cast_precision_loss,
    reason = "a phase rounded to 24 bits is far finer than the error of the polynomial"
)]
#[inline]
const fn short_sine(phase: u32) -> f32 {
    const QUARTER: u32 = 1 << 30;
    let from_peak = phase.wrapping_sub(QUARTER).cast_signed().unsigned_abs();
    let folded = QUARTER.wrapping_sub(from_peak).cast_signed();
    let x = folded as f32 * (1.0 / 1_073_741_824.0);
    let square = x * x;
    x * (1.570_32 + square * (-0.642_113_2 + square * 0.071_860_9))
}

fn modulator_increment(frequency: Frequency, ratio: Ratio) -> u32 {
    increment((frequency.hertz() * ratio.value()).min(Frequency::MAX.hertz()))
}

/// The number of steps of [`to_phase`] in one turn, 2 to the power of 21.
const TURN: f32 = 2_097_152.0;

const _: () = assert!(
    Index::MAX.radians() <= 2.0 * TAU && Feedback::MAX.radians() <= 2.0 * TAU,
    "a phase shift would leave the range of `to_phase`"
);

fn depths(index: Index, feedback: Feedback) -> [f32; 2] {
    [index.radians(), feedback.radians()].map(|radians| radians * (TURN / TAU))
}

/// Turns up to 2 turns in either direction, in steps of a turn divided by 2 to the
/// power of 21, into a phase.
///
/// The sum with 1.5 times 2 to the power of 23 has the whole steps in its lowest bits.
/// This takes one addition, where a conversion to an integer also checks the range.
#[inline]
fn to_phase(steps: f32) -> u32 {
    (steps + 12_582_912.0).to_bits() << 11
}
