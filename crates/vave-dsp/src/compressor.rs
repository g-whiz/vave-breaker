//! A compressor, which turns loud passages down, and its parameters.

use crate::{
    Ramp,
    decibels::gain_to_decibels,
    decibels_to_gain,
    dynamics::{Follower, TICK_GROUPS, peak_of, rate},
    parameter::parameter,
};

parameter! {
    /// The level above which a compressor turns the signal down, from -60 to 0
    /// dBFS, which are decibels relative to full scale.
    Threshold as decibels from -60.0 to 0.0
}

parameter! {
    /// The number of decibels by which the input rises above the threshold for
    /// each decibel at the output, from 1 to 20.
    ///
    /// At 1, the compressor changes nothing.
    Ratio as value from 1.0 to 20.0
}

parameter! {
    /// The width of the range around the threshold in which the ratio sets in
    /// gradually, from 0 to 24 dB.
    Knee as decibels from 0.0 to 24.0
}

parameter! {
    /// The time constant with which the gain falls, from 1 to 200 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Attack as milliseconds from 1.0 to 200.0
}

parameter! {
    /// The time constant with which the gain recovers, from 10 to 2,000 ms.
    ///
    /// After this time, 63% of a sudden change has taken effect.
    Release as milliseconds from 10.0 to 2_000.0
}

parameter! {
    /// The gain after the compression, from 0 to 24 dB.
    Makeup as decibels from 0.0 to 24.0
}

/// A stereo compressor.
///
/// It measures the level of the louder channel and turns both down by the same
/// amount, so the stereo image keeps its place. Every 8 frames it takes the highest
/// peak since the last time, computes the gain from it, and moves there in a
/// straight line over the next 8 frames. A peak therefore acts up to 7 frames
/// late, which adds up to 0.16 ms to the attack.
///
/// A low tone gets less reduction than a constant sound of the same peak, because the gain
/// recovers between its peaks. With a ratio of 4, an attack of 10 ms, and a release of
/// 100 ms, a sine of 41 Hz whose peaks lie 20 dB or more above the threshold gets 1.2 dB
/// less, and its new overtones have -39 dB relative to it.
///
/// # Examples
///
/// ```
/// use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};
///
/// let mut compressor = Compressor::new(
///     Threshold::new(-20.0)?,
///     Ratio::new(2.0)?,
///     Knee::new(0.0)?,
///     Attack::new(1.0)?,
///     Release::new(100.0)?,
///     Makeup::new(0.0)?,
/// );
/// let (mut left, mut right) = ([1.0; 1024], [0.5; 1024]);
/// compressor.process(&mut left, &mut right);
/// assert!((left[1023] - 0.316).abs() < 0.001, "10 dB less");
/// assert!((right[1023] - 0.158).abs() < 0.001, "10 dB less");
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Compressor {
    settings: Settings,
    makeup: Ramp,
    reduction: f32,
    follower: Follower,
}

#[derive(Clone, Copy, Debug)]
struct Settings {
    threshold: f32,
    slope: f32,
    knee: f32,
    attack: f32,
    release: f32,
}

impl Compressor {
    /// Creates a compressor that has heard only silence.
    #[must_use]
    pub fn new(
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
        makeup: Makeup,
    ) -> Self {
        Self {
            settings: Settings::new(threshold, ratio, knee, attack, release),
            makeup: Ramp::new(makeup.decibels()),
            reduction: 0.0,
            follower: Follower::new(decibels_to_gain(makeup.decibels())),
        }
    }

    /// Changes the parameters and goes on from the current gain.
    ///
    /// The makeup gain moves to its new value over [`TICK_FRAMES`](crate::TICK_FRAMES)
    /// frames. All other changes act through the attack and the release, so none of them
    /// makes the gain jump. The function is safe to call in the audio path. It costs four
    /// divisions and no other function.
    pub fn set(
        &mut self,
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
        makeup: Makeup,
    ) {
        self.settings = Settings::new(threshold, ratio, knee, attack, release);
        self.makeup.set_target(makeup.decibels(), TICK_GROUPS);
    }

    /// Starts anew with the reduction that a constant sound with the highest peak of these
    /// samples would have in the end.
    ///
    /// A compressor that is switched on during a sound calls this with the first samples,
    /// because it would otherwise raise them by the makeup gain without a reduction. The
    /// function changes no sample and is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};
    ///
    /// let mut compressor = Compressor::new(
    ///     Threshold::new(-40.0)?,
    ///     Ratio::new(4.0)?,
    ///     Knee::new(0.0)?,
    ///     Attack::new(200.0)?,
    ///     Release::new(100.0)?,
    ///     Makeup::new(24.0)?,
    /// );
    /// let (mut left, mut right) = ([1.0; 32], [1.0; 32]);
    /// compressor.start_from(&left, &right);
    /// compressor.process(&mut left, &mut right);
    /// assert!((left[0] - 0.501).abs() < 0.001, "30 dB less and 24 dB more");
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    pub fn start_from(&mut self, left: &[f32], right: &[f32]) {
        self.reduction = self
            .settings
            .reduction(gain_to_decibels(peak_of(left, right)));
        self.follower
            .restart(decibels_to_gain(self.makeup.value() - self.reduction));
    }

    /// Compresses one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let Self {
            settings,
            makeup,
            reduction,
            follower,
        } = self;
        follower.process(left, right, |peak| {
            let goal = settings.reduction(gain_to_decibels(peak));
            let rate = if goal > *reduction {
                settings.attack
            } else {
                settings.release
            };
            *reduction += rate * (goal - *reduction);
            decibels_to_gain(makeup.advance() - *reduction)
        });
    }
}

impl Settings {
    fn new(
        threshold: Threshold,
        ratio: Ratio,
        knee: Knee,
        attack: Attack,
        release: Release,
    ) -> Self {
        Self {
            threshold: threshold.decibels(),
            slope: 1.0 - 1.0 / ratio.value(),
            knee: knee.decibels(),
            attack: rate(attack.milliseconds()),
            release: rate(release.milliseconds()),
        }
    }

    /// Returns by how many decibels a constant `level` is turned down.
    fn reduction(&self, level: f32) -> f32 {
        let over = level - self.threshold;
        let inside = over + 0.5 * self.knee;
        if inside <= 0.0 {
            0.0
        } else if inside < self.knee {
            self.slope * inside * inside / (2.0 * self.knee)
        } else {
            self.slope * over
        }
    }
}
