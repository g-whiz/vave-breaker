use core::f32::consts::PI;

/// Returns the sine of `phase`, where 2 to the power of 32 is one turn.
///
/// An odd polynomial of degree 7 on a quarter turn gives an error below
/// `0.000_001`. The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::sine;
///
/// assert_eq!(sine(0), 0.0);
/// assert!((sine(1 << 30) - 1.0).abs() < 0.000_001);
/// ```
#[expect(
    clippy::cast_precision_loss,
    reason = "a phase rounded to 24 bits is far finer than the error of the polynomial"
)]
#[inline]
#[must_use]
pub const fn sine(phase: u32) -> f32 {
    const QUARTER: u32 = 1 << 30;
    let from_peak = phase.wrapping_sub(QUARTER).cast_signed().unsigned_abs();
    let folded = QUARTER.wrapping_sub(from_peak).cast_signed();
    let x = folded as f32 * (PI / 2_147_483_648.0);
    let square = x * x;
    x * (0.999_996_6
        + square * (-0.166_648_28 + square * (0.008_306_325 + square * -0.000_183_636_54)))
}

/// A sine of a steady pitch, which costs less for each sample than [`sine`].
///
/// Each sample comes from the last one and a step. Rounding adds up, so a caller starts a new
/// one from the phase after a few samples. For the 32 frames of a control tick, the samples
/// stay within `0.000_02` of those of [`sine`] up to 1,000 Hz, within `0.000_05` up to
/// 10,000 Hz, and within `0.000_3` up to 20,000 Hz.
///
/// # Examples
///
/// ```
/// use vave_dsp::{SteadySine, sine};
///
/// let (phase, increment) = (1 << 28, 1 << 24);
/// let mut steady = SteadySine::new(phase, increment);
/// assert_eq!(steady.advance(), sine(phase));
/// assert!((steady.advance() - sine(phase + increment)).abs() < 0.000_002);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct SteadySine {
    sample: f32,
    step: f32,
    pull: f32,
}

impl SteadySine {
    /// Starts at `phase`, which grows by `increment` in each sample. In both, 2 to the power
    /// of 32 is one turn.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub const fn new(phase: u32, increment: u32) -> Self {
        const QUARTER: u32 = 1 << 30;
        let half = increment >> 1;
        let side = 2.0 * sine(half);
        Self {
            sample: sine(phase),
            step: side * sine(phase.wrapping_add(half).wrapping_add(QUARTER)),
            pull: side * side,
        }
    }

    /// Returns the next sample.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    pub fn advance(&mut self) -> f32 {
        let sample = self.sample;
        self.sample += self.step;
        self.step -= self.pull * self.sample;
        sample
    }
}
