//! What the kernels share that turn a signal down by its own level.

use crate::{Ramp, SAMPLE_RATE, TICK_FRAMES};

/// The number of frames that share one computation of the gain.
pub(crate) const GROUP_FRAMES: u16 = 8;

/// The number of groups in a control tick.
pub(crate) const TICK_GROUPS: u16 = TICK_FRAMES / GROUP_FRAMES;

const _: () = assert!(
    TICK_FRAMES.is_multiple_of(GROUP_FRAMES),
    "a control tick holds a whole number of groups"
);

/// A gain for both channels that follows the peaks of a signal.
///
/// Every 8 frames it takes the highest peak since the last time and moves to the gain that
/// its caller computes from it, in a straight line over the next 8 frames.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Follower {
    peak: f32,
    gain: Ramp,
}

impl Follower {
    /// Creates a gain that rests at `gain` and has heard only silence.
    pub(crate) const fn new(gain: f32) -> Self {
        Self {
            peak: 0.0,
            gain: Ramp::new(gain),
        }
    }

    /// Moves the gain to `gain` at once.
    pub(crate) const fn restart(&mut self, gain: f32) {
        *self = Self::new(gain);
    }

    /// Multiplies one slice of each channel by the gain, in place. Both have the same
    /// length.
    ///
    /// `next` returns the gain for the end of the next group from the highest peak since
    /// its last call.
    #[inline]
    pub(crate) fn process(
        &mut self,
        mut left: &mut [f32],
        mut right: &mut [f32],
        mut next: impl FnMut(f32) -> f32,
    ) {
        while self.gain.is_ramping()
            && let (Some(left), Some(right)) =
                (left.split_off_first_mut(), right.split_off_first_mut())
        {
            self.peak = louder(key(*left, *right), self.peak);
            amplify(&mut self.gain, left, right);
        }
        let (left_groups, left_rest) = left.as_chunks_mut::<{ GROUP_FRAMES as usize }>();
        let (right_groups, right_rest) = right.as_chunks_mut::<{ GROUP_FRAMES as usize }>();
        for ([first_left, left @ ..], [first_right, right @ ..]) in
            left_groups.iter_mut().zip(right_groups)
        {
            self.advance(first_left, first_right, &mut next);
            let (mut gain, mut peak) = (self.gain, self.peak);
            for (left, right) in left.iter_mut().zip(right) {
                peak = louder(key(*left, *right), peak);
                amplify(&mut gain, left, right);
            }
            (self.gain, self.peak) = (gain, peak);
        }
        for (left, right) in left_rest.iter_mut().zip(right_rest) {
            self.advance(left, right, &mut next);
        }
    }

    /// Processes one frame, which may be the first of a group.
    #[inline]
    fn advance(&mut self, left: &mut f32, right: &mut f32, next: &mut impl FnMut(f32) -> f32) {
        self.peak = louder(key(*left, *right), self.peak);
        if !self.gain.is_ramping() {
            let gain = next(self.peak);
            self.peak = 0.0;
            self.gain.set_target(gain, GROUP_FRAMES);
        }
        amplify(&mut self.gain, left, right);
    }
}

/// Returns the highest peak of both channels.
pub(crate) fn peak_of(left: &[f32], right: &[f32]) -> f32 {
    left.iter()
        .chain(right)
        .fold(0.0, |peak, sample| louder(sample.abs(), peak))
}

/// Returns the level of a frame.
#[inline]
fn key(left: f32, right: f32) -> f32 {
    louder(left.abs(), right.abs())
}

/// Returns the larger number, or `b` when `a` is a NaN.
#[inline]
fn louder(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
fn amplify(gain: &mut Ramp, left: &mut f32, right: &mut f32) {
    let gain = gain.advance();
    *left *= gain;
    *right *= gain;
}

/// The number of groups in a millisecond.
pub(crate) const GROUPS_PER_MILLISECOND: f32 = SAMPLE_RATE / (1000.0 * GROUP_FRAMES as f32);

/// Returns the share of the remaining way that a value moves in one group, for a time
/// constant in milliseconds.
///
/// With n groups in the time constant, the exact share is 1 - exp(-1/n). The
/// fraction 1/(n + 1/2) keeps the time constant within 0.3% from 1 ms up and
/// loses no digits when n is large.
pub(crate) fn rate(milliseconds: f32) -> f32 {
    1.0 / (milliseconds * GROUPS_PER_MILLISECOND + 0.5)
}
