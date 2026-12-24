//! Snares, the toms of the TR-909, rim shots, and claves: two sines with a noise.

use super::{
    Amount, Drive, END, Fall, FallTime, Line, Segment, Shift, Sweep, WORD, bend, cut_off,
    limited_increment, segment_factor, shifted, smoothing, sweep_distance,
};
use crate::{
    Frequency, TICK_FRAMES,
    filter::{Filter, Output, Resonance},
    fm::Ratio,
    noise::Random,
    sine,
};

/// The machine and the sound that the constants of a [`Snare`] belong to.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The snare of the TR-808.
    Snare808,
    /// The rim shot of the TR-808, which is almost only distortion.
    Rim808,
    /// The claves of the TR-808.
    Claves808,
    /// The snare of the TR-909.
    Snare909,
    /// The toms of the TR-909.
    Tom909,
    /// The rim shot of the TR-909.
    Rim909,
}

/// The settings of a [`Snare`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller sets every value of a sound"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The level of both sines together.
    pub level: Amount,
    /// The pitch of the first sine at the end of the sweep.
    pub frequency: Frequency,
    /// The pitch of the second sine as a multiple of the first.
    pub ratio: Ratio,
    /// The share of the second sine.
    pub balance: Amount,
    /// The interval from the end of the sweep up to its start, for both sines.
    pub sweep: Sweep,
    /// The time in which the distance to the end falls by 60 dB. It falls evenly in
    /// hertz, not in semitones, as in the circuits.
    pub sweep_time: FallTime,
    /// The decay of the first sine. The second one follows it.
    pub decay: FallTime,
    /// How strongly the sines are bent towards squares.
    pub drive: Amount,
    /// The level of the noise.
    pub noise: Amount,
    /// The brightness of the noise.
    pub noise_tone: Shift,
    /// The decay of the noise.
    pub noise_decay: FallTime,
}

/// What the settings leave out, because it is the same for all sounds of a circuit.
#[derive(Clone, Copy, Debug)]
struct Constants {
    /// The decay of the second sine as a part of that of the first.
    second_decay: f32,
    /// What the sines lose below 0 before the bend, from 0 for nothing to 1 for all.
    lean: f32,
    /// The high-pass after the bend, which removes the offset that `lean` leaves.
    low_cut: f32,
    /// The level of the noise at full [`Settings::noise`].
    noise: f32,
    noise_hertz: f32,
    noise_resonance: f32,
    /// The high-pass of the noise.
    noise_low_cut: f32,
    /// See [`cut_off`].
    noise_cut: f32,
}

impl Kind {
    const fn constants(self) -> &'static Constants {
        match self {
            Self::Snare808 => &Constants {
                second_decay: 0.28,
                lean: 0.0,
                low_cut: 0.0,
                noise: 2.0,
                noise_hertz: 2748.0,
                noise_resonance: 0.853,
                noise_low_cut: 2168.0,
                noise_cut: 0.0,
            },
            Self::Snare909 => &Constants {
                second_decay: 0.74,
                lean: 0.271,
                low_cut: 200.0,
                noise: 1.0,
                noise_hertz: 4755.0,
                noise_resonance: 0.82,
                noise_low_cut: 181.0,
                noise_cut: 0.366,
            },
            Self::Tom909 => &Constants {
                second_decay: 0.929,
                lean: 0.282,
                low_cut: 200.0,
                noise: 5.5,
                noise_hertz: 574.0,
                noise_resonance: 1.76,
                noise_low_cut: 322.0,
                noise_cut: 0.0,
            },
            Self::Rim808 => &Constants {
                second_decay: 0.546,
                lean: 0.549,
                low_cut: 200.0,
                noise: 8.0,
                noise_hertz: 1167.0,
                noise_resonance: 1.72,
                noise_low_cut: 3675.0,
                noise_cut: 0.0,
            },
            Self::Rim909 => &Constants {
                second_decay: 0.7,
                lean: 0.022_9,
                low_cut: 200.0,
                noise: 0.5,
                noise_hertz: 2245.0,
                noise_resonance: 0.819,
                noise_low_cut: 8413.0,
                noise_cut: 0.0,
            },
            Self::Claves808 => &Constants {
                second_decay: 0.039_8,
                lean: 0.0,
                low_cut: 0.0,
                noise: 0.5,
                noise_hertz: 1375.0,
                noise_resonance: 1.07,
                noise_low_cut: 185.0,
                noise_cut: 0.0,
            },
        }
    }
}

/// What follows from the settings and changes only with them, because it takes time to
/// compute.
#[derive(Clone, Copy, Debug)]
struct Rates {
    /// The highest distance to the end of the sweep, in hertz.
    sweep: f32,
    sweep_fall: f32,
    falls: [f32; 2],
    noise_fall: f32,
    /// The parts by which the filters after the bend and after the noise move.
    smoothing: [f32; 2],
}

impl Rates {
    fn new(constants: &Constants, settings: &Settings) -> Self {
        let decay = settings.decay.seconds();
        let noise_low_cut = shifted(constants.noise_low_cut, settings.noise_tone);
        Self {
            sweep: sweep_distance(settings.frequency.hertz(), settings.sweep),
            sweep_fall: segment_factor(settings.sweep_time.seconds()),
            falls: [decay, decay * constants.second_decay].map(segment_factor),
            noise_fall: segment_factor(settings.noise_decay.seconds()),
            smoothing: [constants.low_cut, noise_low_cut.hertz()].map(smoothing),
        }
    }
}

/// One hit of a snare, a tom, a rim shot, or claves.
///
/// # Examples
///
/// ```
/// use vave_dsp::{
///     Frequency,
///     drums::{
///         Amount, FallTime, Shift, Sweep,
///         snare::{Kind, Settings, Snare},
///     },
///     fm::Ratio,
/// };
///
/// let settings = Settings {
///     level: Amount::new(0.5)?,
///     frequency: Frequency::new(170.0)?,
///     ratio: Ratio::new(2.0)?,
///     balance: Amount::new(0.6)?,
///     sweep: Sweep::MIN,
///     sweep_time: FallTime::MIN,
///     decay: FallTime::new(0.2)?,
///     drive: Amount::new(0.4)?,
///     noise: Amount::new(0.5)?,
///     noise_tone: Shift::new(0.0)?,
///     noise_decay: FallTime::new(0.2)?,
/// };
/// let mut snare = Snare::new(Kind::Snare808, 1, settings);
/// let mut block = [0.0; 128];
/// snare.render(&mut block);
/// assert!(block.iter().any(|sample| sample.abs() > 0.2));
/// while !snare.is_finished() {
///     snare.render(&mut block);
/// }
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Snare {
    constants: &'static Constants,
    settings: Settings,
    /// Whether `rates` still belong to earlier settings.
    has_changed: bool,
    rates: Rates,
    segment: Segment,
    phases: [u32; 2],
    increments: [u32; 2],
    sweep: f32,
    falls: [Fall; 2],
    drive: Drive,
    /// The levels of both sines before the bend.
    levels: [Line; 2],
    after: Line,
    offset: f32,
    noise_fall: Fall,
    noise_level: Line,
    noise_filter: Filter,
    noise_low: f32,
    random: Random,
}

impl Snare {
    /// Creates a hit at its start.
    ///
    /// `seed` selects the noise. The function is safe to call in the audio path.
    #[must_use]
    pub fn new(kind: Kind, seed: u32, settings: Settings) -> Self {
        let constants = kind.constants();
        let drive = Drive::new(settings.drive);
        let ([first, second], after) = sine_levels(&settings, drive.gains);
        Self {
            constants,
            settings,
            has_changed: false,
            rates: Rates::new(constants, &settings),
            segment: Segment::NEW,
            phases: [0; 2],
            increments: [0; 2],
            sweep: 1.0,
            falls: [Fall(1.0); 2],
            drive,
            levels: [Line::new(first), Line::new(second)],
            after: Line::new(after),
            offset: 0.0,
            noise_fall: Fall(1.0),
            noise_level: Line::new(constants.noise * settings.noise.value()),
            noise_filter: Filter::new(
                Output::Band,
                shifted(constants.noise_hertz, settings.noise_tone),
                resonance(constants),
            ),
            noise_low: 0.0,
            random: Random::new(seed),
        }
    }

    /// Changes the settings from the next segment on.
    ///
    /// The function is safe to call in the audio path.
    pub fn set(&mut self, settings: Settings) {
        self.has_changed |= settings != self.settings;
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
            self.render_sines(part);
            if !self.noise_level.is_silent() {
                self.add_noise(part);
            }
            rest = later;
        }
    }

    /// Returns about the largest level that the next samples can reach.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn level(&self) -> f32 {
        let [first, second] = &self.levels;
        self.level_of(first.value + second.value)
    }

    /// Returns about the largest level that the next samples can reach after any change of
    /// the [balance](Settings::balance), because the sine that has none can still ring.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn level_at_any_balance(&self) -> f32 {
        let [before, _] = self.drive.gains;
        let [first, second] = &self.falls;
        let present = self.levels[0].value + self.levels[1].value;
        self.level_of(present.max(before * first.0.max(second.0)))
    }

    /// Returns the level for a sum of both sines before the bend.
    fn level_of(&self, sines: f32) -> f32 {
        (self.after.value * bend(sines)).max(0.0) + self.noise_level.value.max(0.0)
    }

    /// Returns whether the decays of the sines and of the noise have ended.
    ///
    /// The levels of the settings have no effect, because they can rise again.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        let noise = cut_off(self.noise_fall.0, self.constants.noise_cut);
        self.falls.iter().all(|fall| fall.0 == 0.0)
            && self.levels.iter().all(Line::is_silent)
            && noise == 0.0
            && self.noise_level.is_silent()
            && self.offset.abs() <= END
    }

    fn start_segment(&mut self) {
        if self.has_changed {
            self.has_changed = false;
            self.rates = Rates::new(self.constants, &self.settings);
            self.noise_filter.set(
                Output::Band,
                shifted(self.constants.noise_hertz, self.settings.noise_tone),
                resonance(self.constants),
            );
        }
        let (settings, constants, rates) = (&self.settings, self.constants, &self.rates);
        self.sweep *= rates.sweep_fall;
        let hertz = settings.frequency.hertz() + self.sweep * rates.sweep;
        self.increments = [hertz, hertz * settings.ratio.value()].map(limited_increment);

        let ([first, second], after) = sine_levels(settings, self.drive.advance(settings.drive));
        self.levels[0].start(first * self.falls[0].advance(rates.falls[0]));
        self.levels[1].start(second * self.falls[1].advance(rates.falls[1]));
        self.after.start(after);

        if self.noise_fall.0 == 0.0 {
            self.noise_level.start(0.0);
            return;
        }
        let fall = self.noise_fall.advance(rates.noise_fall);
        let level = constants.noise * settings.noise.value();
        self.noise_level
            .start(level * cut_off(fall, constants.noise_cut));
    }

    fn render_sines(&mut self, output: &mut [f32]) {
        let [smoothing, _] = self.rates.smoothing;
        let lean = self.constants.lean;
        let ([mut first, mut second], mut after) = (self.levels, self.after);
        let ([mut phase, mut other_phase], mut offset) = (self.phases, self.offset);
        for output in output {
            let sines = first.advance() * sine(phase) + second.advance() * sine(other_phase);
            let bent = after.advance() * bend(sines - lean * sines.min(0.0));
            offset += smoothing * (bent - offset);
            *output = bent - offset;
            phase = phase.wrapping_add(self.increments[0]);
            other_phase = other_phase.wrapping_add(self.increments[1]);
        }
        (self.levels, self.after) = ([first, second], after);
        (self.phases, self.offset) = ([phase, other_phase], offset);
    }

    fn add_noise(&mut self, output: &mut [f32]) {
        let mut noise = [0.0; TICK_FRAMES as usize];
        let (noise, _) = noise.split_at_mut(output.len());
        self.random.fill(noise, WORD);
        let [_, smoothing] = self.rates.smoothing;
        let (mut level, mut low) = (self.noise_level, self.noise_low);
        self.noise_filter
            .process_band_into(noise, output, |output, _, sample| {
                low += smoothing * (sample - low);
                *output += level.advance() * (sample - low);
            });
        (self.noise_level, self.noise_low) = (level, low);
    }
}

/// Returns the levels of both sines before the bend, and the level after it, for the
/// gains of a [`Drive`].
fn sine_levels(settings: &Settings, [before, after]: [f32; 2]) -> ([f32; 2], f32) {
    let second = settings.balance.value();
    (
        [before * (1.0 - second), before * second],
        settings.level.value() * after,
    )
}

fn resonance(constants: &Constants) -> Resonance {
    Resonance::new(constants.noise_resonance).unwrap_or(Resonance::MIN)
}
