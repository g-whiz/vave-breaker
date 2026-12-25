//! A gate, which turns quiet passages down, and its parameters.

use crate::{
    decibels_to_gain,
    dynamics::{Follower, GROUPS_PER_MILLISECOND, peak_of, rate},
    parameter::parameter,
};

parameter! {
    /// The level from which a gate opens, from -80 to 0 dBFS, which are decibels relative
    /// to full scale.
    Threshold as decibels from -80.0 to 0.0
}

parameter! {
    /// The gain of a closed gate, a factor from 0 to 1.
    ///
    /// At 0, the closed gate is silent. At 1, the gate changes nothing.
    Floor as value from 0.0 to 1.0
}

parameter! {
    /// The time constant with which a gate opens, from 1 to 200 ms.
    ///
    /// After this time, the gain has gone 63% of its way.
    Attack as milliseconds from 1.0 to 200.0
}

parameter! {
    /// The time for which a gate stays open after the last loud peak, from 0 to 500 ms.
    ///
    /// A time of at least half a period of the lowest tone keeps the gate open between
    /// two peaks of the tone.
    Hold as milliseconds from 0.0 to 500.0
}

parameter! {
    /// The time constant with which a gate closes, from 10 to 2,000 ms.
    ///
    /// After this time, the gain has gone 63% of its way.
    Release as milliseconds from 10.0 to 2_000.0
}

/// The level that keeps an open gate open, relative to the one that opens it. It is 6 dB
/// lower, so that a sound near the threshold does not make the gate flutter.
const CLOSING: f32 = 0.5;

/// The distance from its goal at which the gain takes the last step, 100 dB below full
/// scale. With slow times, a gain near 1 takes it earlier, about 70 dB below full scale at
/// most, because its steps become smaller than its last digit.
const LAST_STEP: f32 = 0.000_01;

/// A stereo gate.
///
/// It opens when a peak of the louder channel reaches the threshold and moves both channels
/// by the same gain, so the stereo image keeps its place. An open gate closes when no peak
/// has come within 6 dB of the threshold for the hold time. Every 8 frames it takes the
/// highest peak since the last time and moves to the next gain in a straight line over the
/// next 8 frames. A peak therefore acts up to 7 frames late, which adds up to 0.16 ms to
/// the attack.
///
/// # Examples
///
/// ```
/// use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};
///
/// let mut gate = Gate::new(
///     Threshold::new(-20.0)?,
///     Floor::new(0.0)?,
///     Attack::new(1.0)?,
///     Hold::new(0.0)?,
///     Release::new(10.0)?,
/// );
/// let (mut left, mut right) = ([0.05; 1024], [0.05; 1024]);
/// gate.process(&mut left, &mut right);
/// assert_eq!((left[1023], right[1023]), (0.0, 0.0));
///
/// let (mut left, mut right) = ([0.5; 1024], [0.05; 1024]);
/// gate.process(&mut left, &mut right);
/// assert_eq!((left[1023], right[1023]), (0.5, 0.05));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Gate {
    settings: Settings,
    is_open: bool,
    /// The number of groups for which the gate stays open without a loud peak.
    held: f32,
    gain: f32,
    follower: Follower,
}

#[derive(Clone, Copy, Debug)]
struct Settings {
    /// The peak that opens the gate.
    threshold: f32,
    floor: f32,
    attack: f32,
    /// The hold time in groups.
    hold: f32,
    release: f32,
}

impl Gate {
    /// Creates a closed gate that has heard only silence.
    #[must_use]
    pub fn new(
        threshold: Threshold,
        floor: Floor,
        attack: Attack,
        hold: Hold,
        release: Release,
    ) -> Self {
        Self {
            settings: Settings::new(threshold, floor, attack, hold, release),
            is_open: false,
            held: 0.0,
            gain: floor.value(),
            follower: Follower::new(floor.value()),
        }
    }

    /// Changes the parameters and goes on from the current gain.
    ///
    /// All changes act through the attack and the release, so none of them makes the gain
    /// jump. A new hold time counts from the next loud peak. The function is safe to call in
    /// the audio path. It costs one [`decibels_to_gain`] and two divisions.
    pub fn set(
        &mut self,
        threshold: Threshold,
        floor: Floor,
        attack: Attack,
        hold: Hold,
        release: Release,
    ) {
        self.settings = Settings::new(threshold, floor, attack, hold, release);
    }

    /// Starts anew, and open if the highest peak of these samples reaches the threshold.
    ///
    /// A gate that is switched on during a sound calls this with the first samples, because
    /// it would otherwise start closed and open with its attack. The function changes no
    /// sample and is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};
    ///
    /// let mut gate = Gate::new(
    ///     Threshold::new(-20.0)?,
    ///     Floor::new(0.0)?,
    ///     Attack::new(200.0)?,
    ///     Hold::new(0.0)?,
    ///     Release::new(10.0)?,
    /// );
    /// let (mut left, mut right) = ([0.5; 32], [0.5; 32]);
    /// gate.start_from(&left, &right);
    /// gate.process(&mut left, &mut right);
    /// assert_eq!((left, right), ([0.5; 32], [0.5; 32]));
    /// # Ok::<(), vave_dsp::RangeError>(())
    /// ```
    pub fn start_from(&mut self, left: &[f32], right: &[f32]) {
        self.is_open = peak_of(left, right) >= self.settings.threshold;
        (self.gain, self.held) = if self.is_open {
            (1.0, self.settings.hold)
        } else {
            (self.settings.floor, 0.0)
        };
        self.follower.restart(self.gain);
    }

    /// Sends one slice of each channel through the gate in place. Both have the same
    /// length.
    ///
    /// The function is safe to call in the audio path.
    #[expect(
        clippy::float_cmp,
        reason = "a step that is smaller than the last digit leaves every bit of the gain"
    )]
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let Self {
            settings,
            is_open,
            held,
            gain,
            follower,
        } = self;
        follower.process(left, right, |peak| {
            if peak >= settings.threshold || *is_open && peak >= CLOSING * settings.threshold {
                *is_open = true;
                *held = settings.hold;
            } else if *held > 0.0 {
                *held -= 1.0;
            } else {
                *is_open = false;
            }
            let (goal, rate) = if *is_open {
                (1.0, settings.attack)
            } else {
                (settings.floor, settings.release)
            };
            let way = goal - *gain;
            let next = *gain + rate * way;
            *gain = if way.abs() < LAST_STEP || next == *gain {
                goal
            } else {
                next
            };
            *gain
        });
    }
}

impl Settings {
    fn new(
        threshold: Threshold,
        floor: Floor,
        attack: Attack,
        hold: Hold,
        release: Release,
    ) -> Self {
        Self {
            threshold: decibels_to_gain(threshold.decibels()),
            floor: floor.value(),
            attack: rate(attack.milliseconds()),
            hold: hold.milliseconds() * GROUPS_PER_MILLISECOND,
            release: rate(release.milliseconds()),
        }
    }
}
