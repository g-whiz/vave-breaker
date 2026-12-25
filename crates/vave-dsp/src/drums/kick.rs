//! Bass drums, toms, and congas: a sine whose pitch falls, with a click.

use core::mem;

use super::{
    Amount, Changes, Drive, END, Fall, FallTime, Hold, Line, PER_FRAME, Segment, Shift, Sweep,
    WORD, bend, cut_off, factor, limited_increment, ratio, segment_factor, shifted, smoothing,
    sweep_rise,
};
use crate::{
    Frequency, TICK_FRAMES,
    noise::Random,
    sine,
    unrolled::{each, each_in_pairs},
};

/// The machine and the sound that the constants of a [`Kick`] belong to.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The bass drum of the TR-808, whose click is the pulse that starts the circuit.
    Kick808,
    /// The toms and congas of the TR-808.
    Tom808,
    /// The bass drum of the TR-909, whose click is a step and a noise.
    Kick909,
}

/// The settings of a [`Kick`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller sets every value of a sound"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The level of the sine.
    pub level: Amount,
    /// The pitch at the end of the sweep.
    pub frequency: Frequency,
    /// The interval from the end of the sweep up to its start.
    pub sweep: Sweep,
    /// The time in which the distance to the end falls by 60 dB. It falls evenly in
    /// hertz, not in semitones, as in the circuits.
    pub sweep_time: FallTime,
    /// The time before the level starts to fall.
    pub hold: Hold,
    /// The decay of the sine.
    pub decay: FallTime,
    /// How strongly the sine is bent towards a square.
    pub drive: Amount,
    /// The level of the click.
    pub click: Amount,
    /// The brightness of the click.
    pub click_tone: Shift,
    /// The share of noise in the click, where the rest is a pulse.
    pub click_noise: Amount,
    /// The decay of the noise in the click.
    pub click_decay: FallTime,
}

const SWEEP: u8 = 1 << 0;
const SWEEP_TIME: u8 = 1 << 1;
const DECAY: u8 = 1 << 2;
const CLICK_DECAY: u8 = 1 << 3;
const CLICK_TONE: u8 = 1 << 4;

/// What the settings leave out, because it is the same for all sounds of a circuit.
#[derive(Clone, Copy, Debug)]
struct Constants {
    /// The part of the sweep that falls 4 times as slowly.
    slow: f32,
    /// See [`cut_off`].
    cut: f32,
    /// The phase at which the sine starts. Away from 0, it starts with a step.
    phase: u32,
    /// The part of that step in each frame.
    rise: f32,
    /// The level, the decay in seconds, and the cutoff in hertz of the pulse.
    pulse: [f32; 3],
    /// The level and the cutoff in hertz of the noise.
    noise: [f32; 2],
}

impl Kind {
    const fn constants(self) -> &'static Constants {
        match self {
            Self::Kick808 => &Constants {
                slow: 0.125,
                cut: 0.001_98,
                phase: 0x7ae1_0000,
                rise: 0.276,
                pulse: [2.0, 0.000_81, 1495.0],
                noise: [1.0, 256.0],
            },
            Self::Tom808 => &Constants {
                slow: 0.03,
                cut: 0.0,
                phase: 0,
                rise: 1.0,
                pulse: [1.5, 0.001_4, 900.0],
                noise: [0.5, 900.0],
            },
            Self::Kick909 => &Constants {
                slow: 0.015_2,
                cut: 0.017,
                phase: 0x633a_0000,
                rise: 0.306,
                pulse: [-0.5, 0.004_16, 2774.0],
                noise: [1.5, 382.0],
            },
        }
    }
}

/// What follows from the settings and changes only with them, because it takes time to
/// compute.
#[derive(Clone, Copy, Debug)]
struct Rates {
    /// The highest distance to the end of the sweep, as a multiple of the frequency.
    sweep: f32,
    /// The factors per segment of the fast and the slow part of the sweep.
    sweeps: [f32; 2],
    fall: f32,
    noise_fall: f32,
    /// The parts by which the low-pass filters of the pulse and of the noise move.
    smoothing: [f32; 2],
}

impl Rates {
    fn new(constants: &Constants, settings: &Settings) -> Self {
        Self {
            sweep: sweep_rise(settings.sweep),
            sweeps: sweep_factors(settings.sweep_time),
            fall: segment_factor(settings.decay.seconds()),
            noise_fall: segment_factor(settings.click_decay.seconds()),
            smoothing: click_smoothing(constants, settings.click_tone),
        }
    }

    /// Moves to new settings, and computes only what has changed.
    fn follow(&mut self, changes: Changes, constants: &Constants, settings: &Settings) {
        if changes.contains(SWEEP) {
            self.sweep = sweep_rise(settings.sweep);
        }
        if changes.contains(SWEEP_TIME) {
            self.sweeps = sweep_factors(settings.sweep_time);
        }
        if changes.contains(DECAY) {
            self.fall = segment_factor(settings.decay.seconds());
        }
        if changes.contains(CLICK_DECAY) {
            self.noise_fall = segment_factor(settings.click_decay.seconds());
        }
        if changes.contains(CLICK_TONE) {
            self.smoothing = click_smoothing(constants, settings.click_tone);
        }
    }
}

fn sweep_factors(time: FallTime) -> [f32; 2] {
    let time = time.seconds();
    [time, 4.0 * time].map(segment_factor)
}

fn click_smoothing(constants: &Constants, tone: Shift) -> [f32; 2] {
    let ratio = ratio(tone.semitones());
    [constants.pulse[2], constants.noise[1]].map(|hertz| smoothing(shifted(hertz, ratio).hertz()))
}

/// One hit of a bass drum, a tom, or a conga.
///
/// # Examples
///
/// ```
/// use vave_dsp::{
///     Frequency,
///     drums::{
///         Amount, FallTime, Hold, Shift, Sweep,
///         kick::{Kick, Kind, Settings},
///     },
/// };
///
/// let settings = Settings {
///     level: Amount::MAX,
///     frequency: Frequency::new(50.0)?,
///     sweep: Sweep::new(24.0)?,
///     sweep_time: FallTime::new(0.05)?,
///     hold: Hold::MIN,
///     decay: FallTime::new(0.5)?,
///     drive: Amount::new(0.5)?,
///     click: Amount::new(0.5)?,
///     click_tone: Shift::new(0.0)?,
///     click_noise: Amount::MIN,
///     click_decay: FallTime::MIN,
/// };
/// let mut kick = Kick::new(Kind::Kick808, 1, settings);
/// let mut block = [0.0; 128];
/// kick.render(&mut block);
/// assert!(block.iter().any(|sample| sample.abs() > 0.5));
/// while !kick.is_finished() {
///     kick.render(&mut block);
/// }
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Kick {
    constants: &'static Constants,
    settings: Settings,
    changes: Changes,
    rates: Rates,
    segment: Segment,
    phase: u32,
    increment: u32,
    increment_step: i32,
    /// The parts of the sweep that are left, the fast one and the slow one.
    sweeps: [f32; 2],
    held: f32,
    fall: Fall,
    drive: Drive,
    /// The levels of the sine before and after the bend.
    levels: [Line; 2],
    risen: f32,
    clicks: bool,
    pulse_fall: f32,
    pulse_factor: f32,
    pulse_level: Line,
    pulse_low: f32,
    noise_fall: Fall,
    noise_level: Line,
    noise_lows: [f32; 2],
    random: Random,
}

impl Kick {
    /// Creates a hit at its start.
    ///
    /// `seed` selects the noise of the click. The function is safe to call in the audio
    /// path.
    #[inline]
    #[must_use]
    pub fn new(kind: Kind, seed: u32, settings: Settings) -> Self {
        let constants = kind.constants();
        let hertz = settings.frequency.hertz();
        let drive = Drive::new(settings.drive);
        let [before, after] = drive.gains;
        let [pulse, noise] = click_levels(constants, &settings);
        let rates = Rates::new(constants, &settings);
        Self {
            constants,
            settings,
            changes: Changes::NONE,
            rates,
            segment: Segment::NEW,
            phase: constants.phase,
            increment: limited_increment(hertz + hertz * rates.sweep),
            increment_step: 0,
            sweeps: [1.0 - constants.slow, constants.slow],
            held: settings.hold.seconds(),
            fall: Fall(1.0),
            drive,
            levels: [Line::new(before), Line::new(settings.level.value() * after)],
            risen: 0.0,
            clicks: true,
            pulse_fall: 1.0,
            pulse_factor: factor(constants.pulse[1], 1.0),
            pulse_level: Line::new(pulse),
            pulse_low: 0.0,
            noise_fall: Fall(1.0),
            noise_level: Line::new(noise),
            noise_lows: [0.0; 2],
            random: Random::new(seed),
        }
    }

    /// Changes the settings from the next segment on.
    ///
    /// A new [`hold`](Settings::hold) has no effect on a hit that has started. The
    /// function is safe to call in the audio path.
    #[inline]
    pub fn set(&mut self, settings: Settings) {
        let old = &self.settings;
        self.changes.0 |= Changes::of(SWEEP, settings.sweep != old.sweep)
            | Changes::of(SWEEP_TIME, settings.sweep_time != old.sweep_time)
            | Changes::of(DECAY, settings.decay != old.decay)
            | Changes::of(CLICK_DECAY, settings.click_decay != old.click_decay)
            | Changes::of(CLICK_TONE, settings.click_tone != old.click_tone);
        self.settings = settings;
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, output: &mut [f32]) {
        let mut rest = output;
        while !rest.is_empty() {
            let (frames, starts) = self.segment.advance(rest.len());
            if starts {
                self.start_segment();
            }
            let (part, later) = rest.split_at_mut(frames);
            self.render_sine(part);
            if self.clicks {
                self.add_click(part);
            }
            rest = later;
        }
    }

    /// Returns about the largest level that the next samples can reach.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn level(&self) -> f32 {
        let [before, after] = &self.levels;
        let sine = (after.value * bend(before.value)).max(0.0);
        if !self.clicks {
            return sine;
        }
        let pulse = (self.pulse_level.value * self.pulse_fall).abs();
        let noise = self.noise_level.value * (1.0 / WORD);
        let [_, low] = self.noise_lows;
        sine + pulse.max(self.pulse_low.abs()) + noise.max(low.abs())
    }

    /// Returns whether the decays of the sine and of the click have ended.
    ///
    /// The levels of the settings have no effect, because they can rise again.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.levels[0].is_silent() && !self.clicks && self.noise_fall.0 == 0.0
    }

    fn start_segment(&mut self) {
        let (settings, rates) = (&self.settings, &mut self.rates);
        let changes = mem::replace(&mut self.changes, Changes::NONE);
        rates.follow(changes, self.constants, settings);
        self.sweeps[0] *= rates.sweeps[0];
        self.sweeps[1] *= rates.sweeps[1];
        let left = self.sweeps[0] + self.sweeps[1];
        let end = settings.frequency.hertz();
        let target = limited_increment(end + left * (end * rates.sweep));
        self.increment_step =
            target.wrapping_sub(self.increment).cast_signed() / i32::from(TICK_FRAMES);

        let fall = if self.held > 0.0 {
            self.held -= f32::from(TICK_FRAMES) * PER_FRAME;
            self.fall.0
        } else {
            self.fall.advance(rates.fall)
        };
        let [before, after] = self.drive.advance(settings.drive);
        self.levels[0].start(before * cut_off(fall, self.constants.cut));
        self.levels[1].start(settings.level.value() * after);

        if !self.clicks && self.noise_fall.0 == 0.0 {
            return;
        }
        let [pulse, noise] = click_levels(self.constants, settings);
        self.pulse_level.start(pulse);
        let fall = self.noise_fall.advance(rates.noise_fall);
        self.noise_level.start(noise * fall);
        let lows = [self.pulse_low, self.noise_lows[0], self.noise_lows[1]];
        self.clicks = !self.noise_level.is_silent()
            || self.pulse_fall > END
            || lows.iter().any(|low| low.abs() > END);
    }

    /// Each of the first two loops holds all its values in registers, which one loop for both
    /// could not.
    fn render_sine(&mut self, output: &mut [f32]) {
        let [mut before, mut after] = self.levels;
        let (mut phase, mut increment) = (self.phase, self.increment);
        let step = self.increment_step;
        each_in_pairs(output, |output| {
            *output = before.advance() * sine(phase);
            phase = phase.wrapping_add(increment);
            increment = increment.wrapping_add_signed(step);
        });
        each(output, |output| *output = after.advance() * bend(*output));
        (self.phase, self.increment) = (phase, increment);
        self.levels = [before, after];
        if self.risen < 1.0 {
            for output in output {
                self.risen = (self.risen + self.constants.rise).min(1.0);
                *output *= self.risen;
            }
        }
    }

    fn add_click(&mut self, output: &mut [f32]) {
        let [smoothing, noise_smoothing] = self.rates.smoothing;
        let (factor, mut level) = (self.pulse_factor, self.pulse_level);
        let (mut fall, mut low, mut random) = (self.pulse_fall, self.pulse_low, self.random);
        let mut pulse = || {
            low += smoothing * (level.advance() * fall - low);
            fall *= factor;
            low
        };
        let (mut noise_level, [mut first, mut second]) = (self.noise_level, self.noise_lows);
        if noise_level.is_silent() && first == 0.0 && second == 0.0 {
            each(output, |output| {
                random.skip();
                *output += pulse();
            });
        } else {
            each(output, |output| {
                first += noise_smoothing * (noise_level.advance() * random.advance() - first);
                second += noise_smoothing * (first - second);
                *output += pulse() + second;
            });
            (self.noise_level, self.noise_lows) = (noise_level, [first, second]);
        }
        (self.pulse_level, self.pulse_fall, self.pulse_low) = (level, fall, low);
        self.random = random;
    }
}

/// Returns the level of the pulse and the factor from a random word to the noise.
fn click_levels(constants: &Constants, settings: &Settings) -> [f32; 2] {
    let (click, noise) = (settings.click.value(), settings.click_noise.value());
    [
        constants.pulse[0] * click * (1.0 - noise),
        constants.noise[0] * WORD * click * noise,
    ]
}
