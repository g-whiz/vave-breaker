//! Claps: a few short bursts of noise, over a longer and darker noise.

use core::mem;

use super::{
    Amount, Changes, END, FallTime, Line, Segment, Shift, WORD, factor, ratio, shifted, smoothing,
};
use crate::{
    SAMPLE_RATE,
    filter::{Filter, Output, Resonance},
    noise::Random,
    parameter::parameter,
    unrolled::each,
};

parameter! {
    /// The time from one burst of a clap to the next, from 0.002 to 0.05 seconds.
    Spacing as seconds from 0.002 to 0.05
}

parameter! {
    /// The time in which a burst of a clap falls by 60 dB, from 0 to 0.5 seconds.
    ///
    /// Times below 2 ms sound like 2 ms. The last burst of each machine takes 5 to 6 times
    /// as long, so it can sound for up to 4 seconds before it is below -80 dB.
    BurstDecay as seconds from 0.0 to 0.5
}

/// The machine that the constants of a [`Clap`] belong to.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The clap of the TR-808.
    Clap808,
    /// The clap of the TR-909.
    Clap909,
}

/// The settings of a [`Clap`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller sets every value of a sound"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The level of the bursts.
    pub level: Amount,
    /// The time between the bursts.
    pub spacing: Spacing,
    /// The decay of each burst but the last one, whose decay is 5.92 times as long in the
    /// 808 and 5.09 times in the 909.
    pub decay: BurstDecay,
    /// The level of the noise behind the bursts, which stands for the room.
    pub tail: Amount,
    /// The decay of that noise.
    pub tail_decay: FallTime,
    /// The place of the band in which the clap sounds.
    pub tone: Shift,
    /// The place of the high-pass.
    pub low_cut: Shift,
}

const DECAY: u8 = 1 << 0;
const TAIL_DECAY: u8 = 1 << 1;
const TONE: u8 = 1 << 2;
const LOW_CUT: u8 = 1 << 3;

/// What the settings leave out, because it is the same for all sounds of a circuit.
#[derive(Clone, Copy, Debug)]
struct Constants {
    hertz: f32,
    resonance: f32,
    low_cut: f32,
    /// The decay of the last burst as a multiple of that of the others.
    last_decay: f32,
    /// The low-pass of the tail in hertz.
    tail_hertz: f32,
    level: f32,
}

/// The bursts of a clap in both machines.
const BURSTS: u8 = 4;

impl Kind {
    const fn constants(self) -> &'static Constants {
        match self {
            Self::Clap808 => &Constants {
                hertz: 1011.0,
                resonance: 2.33,
                low_cut: 1704.0,
                last_decay: 5.92,
                tail_hertz: 463.0,
                level: 6.75,
            },
            Self::Clap909 => &Constants {
                hertz: 888.0,
                resonance: 2.61,
                low_cut: 1954.0,
                last_decay: 5.09,
                tail_hertz: 173.0,
                level: 9.33,
            },
        }
    }
}

/// What follows from the settings and changes only with them, because it takes time to
/// compute.
#[derive(Clone, Copy, Debug)]
struct Rates {
    /// The factors per frame of an early burst, of the last one, and of the tail.
    factors: [f32; 3],
    /// The parts by which the low-pass of the tail and the high-pass move.
    smoothing: [f32; 2],
}

impl Rates {
    fn new(constants: &Constants, settings: &Settings) -> Self {
        let [burst, last_burst] = burst_factors(constants, settings.decay);
        Self {
            factors: [burst, last_burst, tail_factor(settings.tail_decay)],
            smoothing: [
                shift_smoothing(constants.tail_hertz, ratio(settings.tone.semitones())),
                shift_smoothing(constants.low_cut, ratio(settings.low_cut.semitones())),
            ],
        }
    }

    /// Moves to new settings, and computes only what has changed.
    fn follow(&mut self, changes: Changes, constants: &Constants, settings: &Settings) {
        let Self {
            factors: [burst, last_burst, tail],
            smoothing: [_, low_cut],
        } = self;
        if changes.contains(DECAY) {
            [*burst, *last_burst] = burst_factors(constants, settings.decay);
        }
        if changes.contains(TAIL_DECAY) {
            *tail = tail_factor(settings.tail_decay);
        }
        if changes.contains(LOW_CUT) {
            *low_cut = shift_smoothing(constants.low_cut, ratio(settings.low_cut.semitones()));
        }
    }
}

fn burst_factors(constants: &Constants, decay: BurstDecay) -> [f32; 2] {
    let decay = decay.seconds();
    [decay, decay * constants.last_decay].map(|seconds| factor(seconds, 1.0))
}

fn tail_factor(decay: FallTime) -> f32 {
    factor(decay.seconds(), 1.0)
}

/// Returns by how much a filter at `hertz` moves, for the [`ratio`] of its shift.
fn shift_smoothing(hertz: f32, ratio: f32) -> f32 {
    smoothing(shifted(hertz, ratio).hertz())
}

/// One clap.
///
/// # Examples
///
/// ```
/// use vave_dsp::drums::{
///     Amount, FallTime, Shift,
///     clap::{BurstDecay, Clap, Kind, Settings, Spacing},
/// };
///
/// let settings = Settings {
///     level: Amount::MAX,
///     spacing: Spacing::new(0.011)?,
///     decay: BurstDecay::new(0.02)?,
///     tail: Amount::new(0.3)?,
///     tail_decay: FallTime::new(0.8)?,
///     tone: Shift::new(0.0)?,
///     low_cut: Shift::new(0.0)?,
/// };
/// let mut clap = Clap::new(Kind::Clap808, 1, settings);
/// let mut block = [0.0; 128];
/// clap.render(&mut block);
/// assert!(block.iter().any(|sample| *sample != 0.0));
/// while !clap.is_finished() {
///     clap.render(&mut block);
/// }
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Clap {
    constants: &'static Constants,
    settings: Settings,
    changes: Changes,
    rates: Rates,
    segment: Segment,
    /// The bursts that follow the present one, and the frames to the next.
    bursts_left: u8,
    wait: u16,
    burst: f32,
    tail: f32,
    level: Line,
    tail_level: Line,
    tail_low: f32,
    filter: Filter,
    low: f32,
    random: Random,
}

impl Clap {
    /// Creates a clap at its start.
    ///
    /// `seed` selects the noise. The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub fn new(kind: Kind, seed: u32, settings: Settings) -> Self {
        let constants = kind.constants();
        Self {
            constants,
            settings,
            changes: Changes::NONE,
            rates: Rates::new(constants, &settings),
            segment: Segment::NEW,
            bursts_left: BURSTS - 1,
            wait: frames(settings.spacing),
            burst: 1.0,
            tail: 1.0,
            level: Line::new(constants.level * WORD * settings.level.value()),
            tail_level: Line::new(constants.level * WORD * settings.tail.value()),
            tail_low: 0.0,
            filter: Filter::new(
                Output::Band,
                shifted(constants.hertz, ratio(settings.tone.semitones())),
                resonance(constants),
            ),
            low: 0.0,
            random: Random::new(seed),
        }
    }

    /// Changes the settings from the next segment on, and the spacing from the next burst
    /// on.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    pub fn set(&mut self, settings: Settings) {
        let old = &self.settings;
        self.changes.0 |= Changes::of(DECAY, settings.decay != old.decay)
            | Changes::of(TAIL_DECAY, settings.tail_decay != old.tail_decay)
            | Changes::of(TONE, settings.tone != old.tone)
            | Changes::of(LOW_CUT, settings.low_cut != old.low_cut);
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
            self.render_noise(part);
            self.filter.process_mono(part);
            let ([_, smoothing], mut low) = (self.rates.smoothing, self.low);
            each(part, |output| {
                low += smoothing * (*output - low);
                *output -= low;
            });
            self.low = low;
            rest = later;
        }
    }

    /// Returns about the largest level that the next samples can reach. While a burst is
    /// still to come, this is the level of a burst.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn level(&self) -> f32 {
        let burst = if self.bursts_left > 0 {
            1.0
        } else {
            self.burst
        };
        let level = burst * self.level.value + self.tail * self.tail_level.value;
        level.max(0.0) * (1.0 / WORD)
    }

    /// Returns whether the last burst and the tail have fallen below -80 dB. A tail with a
    /// level of 0 counts as ended, so it holds no clap that is over.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.bursts_left == 0
            && self.burst == 0.0
            && (self.tail == 0.0 || self.tail_level.is_silent())
    }

    fn start_segment(&mut self) {
        let (settings, constants, rates) = (&self.settings, self.constants, &mut self.rates);
        let changes = mem::replace(&mut self.changes, Changes::NONE);
        rates.follow(changes, constants, settings);
        if changes.contains(TONE) {
            let ratio = ratio(settings.tone.semitones());
            rates.smoothing[0] = shift_smoothing(constants.tail_hertz, ratio);
            self.filter.set(
                Output::Band,
                shifted(constants.hertz, ratio),
                resonance(constants),
            );
        }
        for level in [&mut self.burst, &mut self.tail] {
            if *level < END {
                *level = 0.0;
            }
        }
        let scale = constants.level * WORD;
        self.level.start(scale * settings.level.value());
        self.tail_level.start(scale * settings.tail.value());
    }

    fn render_noise(&mut self, output: &mut [f32]) {
        let mut rest = output;
        while !rest.is_empty() {
            let count = if self.bursts_left > 0 {
                rest.len().min(self.wait.into())
            } else {
                rest.len()
            };
            let (part, later) = rest.split_at_mut(count);
            let factor = self.rates.factors[usize::from(self.bursts_left == 0)];
            let (mut burst, mut tail, mut low) = (self.burst, self.tail, self.tail_low);
            let (mut level, mut tail_level, mut random) =
                (self.level, self.tail_level, self.random);
            let ([smoothing, _], [.., tail_factor]) = (self.rates.smoothing, self.rates.factors);
            each(part, |output| {
                let noise = random.advance();
                low += smoothing * (tail * tail_level.advance() * noise - low);
                *output = burst * level.advance() * noise + low;
                burst *= factor;
                tail *= tail_factor;
            });
            (self.burst, self.tail, self.tail_low) = (burst, tail, low);
            (self.level, self.tail_level, self.random) = (level, tail_level, random);
            if self.bursts_left > 0 {
                self.wait = self
                    .wait
                    .saturating_sub(u16::try_from(count).unwrap_or(u16::MAX));
                if self.wait == 0 {
                    self.bursts_left -= 1;
                    self.wait = frames(self.settings.spacing);
                    self.burst = 1.0;
                }
            }
            rest = later;
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the spacing gives 88 to 2,206 frames"
)]
fn frames(spacing: Spacing) -> u16 {
    (spacing.seconds() * SAMPLE_RATE) as u16
}

fn resonance(constants: &Constants) -> Resonance {
    Resonance::new(constants.resonance).unwrap_or(Resonance::MIN)
}
