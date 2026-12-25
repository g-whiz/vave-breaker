use core::array;

use crate::unrolled;

/// A parameter value that moves to its target in a straight line, one step
/// for each sample.
///
/// Each value is computed from the target and the number of samples left, so
/// rounding errors do not add up over a long ramp and the last value is exactly
/// the target. Every value given to a ramp must be finite.
///
/// # Examples
///
/// ```
/// use vave_dsp::Ramp;
///
/// let mut cutoff = Ramp::new(100.0);
/// cutoff.set_target(200.0, 2);
/// assert_eq!(cutoff.advance(), 150.0);
/// assert_eq!(cutoff.advance(), 200.0);
/// assert!(!cutoff.is_ramping());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    target: f32,
    step: f32,
    remaining: u16,
}

impl Ramp {
    /// Creates a ramp that rests at `value`.
    #[must_use]
    pub const fn new(value: f32) -> Self {
        Self {
            target: value,
            step: 0.0,
            remaining: 0,
        }
    }

    /// Starts a ramp from the current value that reaches `target` after
    /// `samples` calls to [`advance`](Self::advance).
    ///
    /// A ramp that is still moving turns towards the new target from where it
    /// is. With `samples` 0, the value changes to `target` at once.
    #[inline]
    pub fn set_target(&mut self, target: f32, samples: u16) {
        self.step = if samples == 0 {
            0.0
        } else {
            (target - self.value()) / f32::from(samples)
        };
        self.target = target;
        self.remaining = samples;
    }

    /// Moves one sample ahead and returns the new value.
    #[inline]
    pub fn advance(&mut self) -> f32 {
        self.remaining = self.remaining.saturating_sub(1);
        self.value()
    }

    /// Returns the current value.
    #[inline]
    #[must_use]
    pub fn value(&self) -> f32 {
        self.target - self.step * f32::from(self.remaining)
    }

    /// Moves each sample of `output` towards that of `other`, by a share that is the next
    /// value of the ramp.
    ///
    /// The slices have the same length. The result is the same as with one call of
    /// [`advance`](Self::advance) for each sample, and the function is faster.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::Ramp;
    ///
    /// let mut share = Ramp::new(0.0);
    /// share.set_target(1.0, 2);
    /// let mut output = [0.0; 3];
    /// share.blend(&mut output, &[8.0; 3]);
    /// assert_eq!(output, [4.0, 8.0, 8.0]);
    /// ```
    pub fn blend(&mut self, output: &mut [f32], other: &[f32]) {
        let moving = output.len().min(self.remaining.into());
        let (first, rest) = output.split_at_mut(moving);
        let (other_first, other_rest) = other.split_at(moving.min(other.len()));
        let (target, step) = (self.target, self.step);
        let mut remaining = f32::from(self.remaining);
        blend(first, other_first, || {
            remaining -= 1.0;
            target - step * remaining
        });
        self.remaining -= u16::try_from(moving).unwrap_or(self.remaining);
        blend(rest, other_rest, || target);
    }

    /// Returns whether the value has yet to reach its target.
    #[must_use]
    pub const fn is_ramping(&self) -> bool {
        self.remaining > 0
    }
}

#[inline]
fn blend(output: &mut [f32], other: &[f32], mut share: impl FnMut() -> f32) {
    let (groups, rest) = output.as_chunks_mut::<4>();
    let (other_groups, other_rest) = other.as_chunks::<4>();
    for ([a, b, c, d], [e, f, g, h]) in groups.iter_mut().zip(other_groups) {
        *a += share() * (e - *a);
        *b += share() * (f - *b);
        *c += share() * (g - *c);
        *d += share() * (h - *d);
    }
    for (sample, other) in rest.iter_mut().zip(other_rest) {
        *sample += share() * (other - *sample);
    }
}

/// The number of frames that share their values in
/// [`advance_group`](Ramps::advance_group).
const GROUP_FRAMES: u16 = 8;

/// Several values that move to their targets together, in straight lines over
/// `FRAMES` frames.
///
/// As in a [`Ramp`], the last values are exactly the targets.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ramps<const COUNT: usize, const FRAMES: u16, const GROUP: u16 = GROUP_FRAMES> {
    target: [f32; COUNT],
    step: [f32; COUNT],
    remaining: u16,
}

impl<const COUNT: usize, const FRAMES: u16, const GROUP: u16> Ramps<COUNT, FRAMES, GROUP> {
    /// Creates ramps that rest at `values`.
    pub(crate) const fn new(values: [f32; COUNT]) -> Self {
        const {
            assert!(FRAMES > 0, "a ramp needs at least one frame");
            assert!(GROUP > 0, "a group needs at least one frame");
        }
        Self {
            target: values,
            step: [0.0; COUNT],
            remaining: 0,
        }
    }

    /// Starts ramps from the current values to `target`.
    ///
    /// The targets that are already set change nothing, so ramps towards them go
    /// on and values at rest stay at rest.
    #[expect(
        clippy::float_cmp,
        reason = "a target that differs at all needs a new ramp"
    )]
    pub(crate) fn set_target(&mut self, target: [f32; COUNT]) {
        if target == self.target {
            return;
        }
        let current = self.values();
        self.step =
            array::from_fn(|place| (target[place] - current[place]) * (1.0 / f32::from(FRAMES)));
        self.target = target;
        self.remaining = FRAMES;
    }

    /// Multiplies the current values and the targets, so moving values keep their time.
    pub(crate) fn scale(&mut self, factor: f32) {
        self.target = self.target.map(|target| target * factor);
        self.step = self.step.map(|step| step * factor);
    }

    /// Calls `put` with both samples of each frame and the values of the frame, and moves
    /// as many frames ahead. The shorter channel sets their number.
    #[inline]
    pub(crate) fn each_frame(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut put: impl FnMut(&mut f32, &mut f32, [f32; COUNT]),
    ) {
        let frames = left.len().min(right.len());
        let moving = self.moving_frames(frames);
        let (moving_left, left) = left[..frames].split_at_mut(moving);
        let (moving_right, right) = right[..frames].split_at_mut(moving);
        let mut line = self.line();
        unrolled::each_frame(moving_left, moving_right, |left, right| {
            put(left, right, line.advance());
        });
        self.skip(frames);
        let values = self.values();
        unrolled::each_frame(left, right, |left, right| put(left, right, values));
    }

    /// Returns the current values.
    #[inline]
    pub(crate) fn values(&self) -> [f32; COUNT] {
        self.values_before_end(self.remaining)
    }

    /// Returns how many of the next `limit` frames move. Those after them rest.
    #[inline]
    pub(crate) fn moving_frames(&self, limit: usize) -> usize {
        limit.min(self.remaining.into())
    }

    /// Returns the values for each of the next frames, of which no more may be used
    /// than [`moving_frames`](Self::moving_frames) allows.
    ///
    /// The ramps themselves stay where they are.
    #[inline]
    pub(crate) fn line(&self) -> Line<COUNT> {
        Line {
            target: self.target,
            step: self.step,
            remaining: self.remaining.into(),
        }
    }

    /// Moves `frames` ahead.
    #[inline]
    pub(crate) fn skip(&mut self, frames: usize) {
        self.remaining = self
            .remaining
            .saturating_sub(u16::try_from(frames).unwrap_or(u16::MAX));
    }

    /// Returns the values at the start of the current group of
    /// [`advance_group`](Self::advance_group).
    #[inline]
    pub(crate) fn group_start(&self) -> [f32; COUNT] {
        const {
            assert!(
                FRAMES.is_multiple_of(GROUP),
                "the first group starts with the ramp"
            );
        }
        self.values_before_end(self.remaining.next_multiple_of(GROUP))
    }

    /// Returns how many frames of a group are left when only a part of it has passed, or 0
    /// at its end.
    #[inline]
    pub(crate) const fn frames_left_in_group(&self) -> u16 {
        self.remaining % GROUP
    }

    /// Moves to the end of the current group of `GROUP` frames, but at most `limit`
    /// frames ahead. Returns the number of frames and the values for them, which
    /// are those at the end of the group.
    ///
    /// The groups count from the end of the ramps, so a frame has the same values
    /// for every `limit`. Ramps at rest always move by `limit` frames.
    #[inline]
    pub(crate) fn advance_group(&mut self, limit: usize) -> (usize, [f32; COUNT]) {
        if self.remaining == 0 {
            return (limit, self.target);
        }
        let end = (self.remaining - 1) / GROUP * GROUP;
        let values = self.values_before_end(end);
        let frames = u16::try_from(limit)
            .unwrap_or(u16::MAX)
            .min(self.remaining - end);
        self.remaining -= frames;
        (usize::from(frames), values)
    }

    #[inline]
    fn values_before_end(&self, frames: u16) -> [f32; COUNT] {
        let frames = f32::from(frames);
        array::from_fn(|place| self.target[place] - self.step[place] * frames)
    }
}

/// The values of moving [`Ramps`], frame by frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line<const COUNT: usize> {
    target: [f32; COUNT],
    step: [f32; COUNT],
    remaining: f32,
}

impl<const COUNT: usize> Line<COUNT> {
    /// Returns the line `frames` ahead.
    #[inline]
    #[expect(
        clippy::cast_precision_loss,
        reason = "a ramp has at most 65,535 frames, which an f32 holds exactly"
    )]
    pub(crate) const fn after(mut self, frames: usize) -> Self {
        self.remaining -= frames as f32;
        self
    }

    /// Moves one frame ahead and returns the new values.
    #[inline]
    pub(crate) fn advance(&mut self) -> [f32; COUNT] {
        self.remaining -= 1.0;
        array::from_fn(|place| self.target[place] - self.step[place] * self.remaining)
    }
}
