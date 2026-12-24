//! The hi-hats, the cymbal, and the cowbell of the TR-808: square waves through filters.
//!
//! In the machine, six oscillators run all the time and feed every one of these sounds.
//! [`Loops`] holds their sum in advance, [`Oscillators`] plays it once for a whole kit,
//! and each [`Metal`] is one hit that shapes it.

use core::f32::consts::FRAC_2_PI;

use super::{Amount, Fall, FallTime, Line, Segment, Shift, cut_off, segment_factor, shifted};
use crate::{
    filter::{Filter, Output, Resonance},
    noise::Random,
    sine,
};

/// The number of samples that [`Loops`] take.
pub const LOOP_SAMPLES: usize = LOOPS[0].samples() + LOOPS[1].samples() + LOOPS[2].samples();

/// The part of each cycle in which a square is high, as a phase.
const WIDTH: u32 = 0x2e14_7ae1;

/// The value of a stored sample for one square that goes from 0 to 1.
const FULL_SCALE: f32 = 10_000.0;

/// Two squares in a loop that holds a whole number of cycles of each.
struct Loop {
    frames: u16,
    cycles: [u32; 2],
}

impl Loop {
    const fn samples(&self) -> usize {
        self.frames as usize
    }
}

/// The loops keep the frequencies 558.5, 823.9, 345.4, 486.2, 630.6, and 852.0 Hz, which
/// the lines in the spectrum of a recording show, within 5 cents.
const LOOPS: [Loop; 3] = [
    Loop {
        frames: 1660,
        cycles: [21, 31],
    },
    Loop {
        frames: 637,
        cycles: [5, 7],
    },
    Loop {
        frames: 1399,
        cycles: [20, 27],
    },
];

/// The sum of the six oscillators, in three loops of different lengths.
///
/// The squares hold no harmonic above half the [sample rate](crate::SAMPLE_RATE), so
/// they have no aliases. The caller lends the memory, 7,392 bytes, and one copy serves
/// all kits.
///
/// # Examples
///
/// ```
/// use vave_dsp::drums::metal::{LOOP_SAMPLES, Loops};
///
/// let mut memory = [0; LOOP_SAMPLES];
/// let loops = Loops::new(&mut memory);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Loops<'a>(&'a [i16; LOOP_SAMPLES]);

impl<'a> Loops<'a> {
    /// Computes the loops into `memory`, whose content has no effect.
    ///
    /// This takes too long for the audio path. A program calls it once when it starts.
    #[must_use]
    pub fn new(memory: &'a mut [i16; LOOP_SAMPLES]) -> Self {
        let mut rest = &mut memory[..];
        for (number, Loop { frames, cycles }) in (0_u32..).zip(&LOOPS) {
            let (samples, later) = rest.split_at_mut(usize::from(*frames));
            for (place, sample) in (0_u32..).zip(samples) {
                let [first, second] = [0, 1].map(|which: usize| {
                    let start = 0x4f5c_28f6_u32.wrapping_mul(number + u32::from(which == 1));
                    square(place, (*frames).into(), cycles[which], start)
                });
                *sample = to_sample(first + second);
            }
            rest = later;
        }
        Self(memory)
    }

    fn all(self) -> [&'a [i16]; 3] {
        let (first, rest) = self.0.split_at(LOOPS[0].samples());
        let (second, third) = rest.split_at(LOOPS[1].samples());
        [first, second, third]
    }
}

/// Returns the sample at `place` of a square from 0 to 1 without its offset, which has
/// `cycles` cycles in `frames` frames.
fn square(place: u32, frames: u32, cycles: u32, start: u32) -> f32 {
    const QUARTER: u32 = 1 << 30;
    let step = u32::MAX / frames;
    let mut sum = 0.0;
    let mut number = 0.0;
    for harmonic in 1..frames.div_ceil(2 * cycles) {
        number += 1.0;
        let level = sine((WIDTH / 2).wrapping_mul(harmonic)) / number;
        let phase = (harmonic * cycles * place % frames) * step;
        sum += level
            * sine(
                phase
                    .wrapping_add(start.wrapping_mul(harmonic))
                    .wrapping_add(QUARTER),
            );
    }
    FRAC_2_PI * sum
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "two squares without offset stay within 2.5, so the sample is at most 25,000"
)]
fn to_sample(squares: f32) -> i16 {
    (squares * FULL_SCALE) as i16
}

/// The six oscillators of a kit, which run on while the kit sounds.
///
/// # Examples
///
/// ```
/// use vave_dsp::drums::metal::{LOOP_SAMPLES, Loops, Oscillators};
///
/// let mut memory = [0; LOOP_SAMPLES];
/// let loops = Loops::new(&mut memory);
/// let mut oscillators = Oscillators::new(1);
/// let (mut pair, mut all) = ([0.0; 32], [0.0; 32]);
/// oscillators.render(loops, &mut pair, &mut all);
/// assert_ne!(pair, all);
/// ```
#[derive(Clone, Debug)]
pub struct Oscillators {
    places: [usize; 3],
}

impl Oscillators {
    /// Creates oscillators at places in their cycles that `seed` selects.
    #[must_use]
    pub fn new(seed: u32) -> Self {
        let mut random = Random::new(seed);
        Self {
            places: LOOPS.map(|Loop { frames, .. }| random.below(frames)),
        }
    }

    /// Writes the sum of the first two oscillators over `pair` and that of all six over
    /// `all`.
    ///
    /// The frames that only one of the slices has stay as they are. The function is safe
    /// to call in the audio path.
    pub fn render(&mut self, loops: Loops<'_>, pair: &mut [f32], all: &mut [f32]) {
        let frames = pair.len().min(all.len());
        let (pair, all) = (&mut pair[..frames], &mut all[..frames]);
        let ([first, second, third], [one, two, three]) = (loops.all(), &mut self.places);
        play(first, one, pair, |output, sample| *output = sample);
        all.copy_from_slice(pair);
        play(second, two, all, |output, sample| *output += sample);
        play(third, three, all, |output, sample| *output += sample);
    }
}

#[inline]
fn play(samples: &[i16], place: &mut usize, output: &mut [f32], put: impl Fn(&mut f32, f32)) {
    let mut rest = output;
    while !rest.is_empty() {
        let later = samples.get(*place..).unwrap_or_default();
        let frames = later.len().min(rest.len());
        if frames == 0 {
            *place = 0;
            continue;
        }
        let (part, others) = rest.split_at_mut(frames);
        for (output, sample) in part.iter_mut().zip(later) {
            put(output, f32::from(*sample) * (1.0 / FULL_SCALE));
        }
        *place += frames;
        rest = others;
    }
}

/// The sound that the constants of a [`Metal`] belong to.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The closed hi-hat.
    ClosedHat,
    /// The open hi-hat, whose amplifier ends each hit sooner after a slower decay.
    OpenHat,
    /// The cymbal, which has two bands with decays of their own.
    Cymbal,
    /// The cowbell, which takes the first two oscillators only.
    Cowbell,
}

/// The settings of a [`Metal`].
#[expect(
    clippy::exhaustive_structs,
    reason = "a caller sets every value of a sound"
)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The level of the first band.
    pub level: Amount,
    /// The decay of the first band.
    pub decay: FallTime,
    /// The level of the second band. The hi-hats have none.
    pub second: Amount,
    /// The decay of the second band.
    pub second_decay: FallTime,
    /// The place of both bands.
    pub tone: Shift,
    /// The place of the high-pass.
    pub low_cut: Shift,
    /// How strongly the amplifier favours one side of the wave, which adds the sums and
    /// differences of the oscillators.
    pub bite: Amount,
}

/// What the settings leave out, because it is the same for all sounds of a circuit.
#[derive(Clone, Copy, Debug)]
struct Constants {
    /// The centres of the bands in hertz, their Q, and their full levels. A band without
    /// a level does not exist.
    hertz: [f32; 2],
    resonance: f32,
    levels: [f32; 2],
    /// The share of the squares that passes beside the bands.
    open: f32,
    low_cut: f32,
    /// See [`cut_off`].
    cut: f32,
}

impl Kind {
    const fn constants(self) -> &'static Constants {
        match self {
            Self::ClosedHat => &Constants {
                hertz: [6731.0, 6731.0],
                resonance: 2.59,
                levels: [3.58, 0.0],
                open: 0.0,
                low_cut: 10_987.0,
                cut: 0.007_5,
            },
            Self::OpenHat => &Constants {
                hertz: [6695.0, 6695.0],
                resonance: 3.32,
                levels: [2.83, 0.0],
                open: 0.0,
                low_cut: 8857.0,
                cut: 0.49,
            },
            Self::Cymbal => &Constants {
                hertz: [6399.0, 1540.0],
                resonance: 2.92,
                levels: [1.12, 0.55],
                open: 0.0,
                low_cut: 5644.0,
                cut: 0.075_5,
            },
            Self::Cowbell => &Constants {
                hertz: [874.0, 874.0],
                resonance: 15.4,
                levels: [4.64, 1.36],
                open: 0.033_1,
                low_cut: 80.1,
                cut: 0.0,
            },
        }
    }
}

/// How much of the magnitude of a sample a full [`Settings::bite`] adds to it.
const FULL_BITE: f32 = 3.0;

/// What follows from the settings and changes only with them, because it takes time to
/// compute.
#[derive(Clone, Copy, Debug)]
struct Rates {
    falls: [f32; 2],
}

impl Rates {
    fn new(settings: &Settings) -> Self {
        Self {
            falls: [settings.decay, settings.second_decay]
                .map(|time| segment_factor(time.seconds())),
        }
    }
}

/// One hit of a hi-hat, a cymbal, or a cowbell.
///
/// # Examples
///
/// ```
/// use vave_dsp::drums::{
///     Amount, FallTime, Shift,
///     metal::{Kind, LOOP_SAMPLES, Loops, Metal, Oscillators, Settings},
/// };
///
/// let mut memory = [0; LOOP_SAMPLES];
/// let loops = Loops::new(&mut memory);
/// let mut oscillators = Oscillators::new(1);
/// let settings = Settings {
///     level: Amount::MAX,
///     decay: FallTime::new(0.1)?,
///     second: Amount::MIN,
///     second_decay: FallTime::MIN,
///     tone: Shift::new(0.0)?,
///     low_cut: Shift::new(0.0)?,
///     bite: Amount::new(0.3)?,
/// };
/// let mut hat = Metal::new(Kind::ClosedHat, settings);
/// let (mut pair, mut all, mut output) = ([0.0; 32], [0.0; 32], [0.0; 32]);
/// while !hat.is_finished() {
///     oscillators.render(loops, &mut pair, &mut all);
///     hat.render(&all, &mut output);
/// }
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Metal {
    constants: &'static Constants,
    settings: Settings,
    /// Whether `rates` still belong to earlier settings.
    has_changed: bool,
    rates: Rates,
    segment: Segment,
    bands: [Band; 2],
    bite: Line,
    high_pass: Filter,
}

#[derive(Clone, Debug)]
struct Band {
    fall: Fall,
    level: Line,
    filter: Filter,
}

impl Metal {
    /// Creates a hit at its start.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn new(kind: Kind, settings: Settings) -> Self {
        let constants = kind.constants();
        let levels = [settings.level, settings.second];
        Self {
            constants,
            settings,
            has_changed: false,
            rates: Rates::new(&settings),
            segment: Segment::NEW,
            bands: [0, 1].map(|band| Band {
                fall: Fall(1.0),
                level: Line::new(constants.levels[band] * levels[band].value()),
                filter: Filter::new(
                    Output::Band,
                    shifted(constants.hertz[band], settings.tone),
                    resonance(constants.resonance),
                ),
            }),
            bite: Line::new(FULL_BITE * settings.bite.value()),
            high_pass: Filter::new(
                Output::High,
                shifted(constants.low_cut, settings.low_cut),
                resonance(FLAT),
            ),
        }
    }

    /// Changes the settings from the next segment on.
    ///
    /// The function is safe to call in the audio path.
    pub fn set(&mut self, settings: Settings) {
        self.has_changed |= settings != self.settings;
        self.settings = settings;
    }

    /// Writes the next samples over `output`, made from `squares`.
    ///
    /// `squares` comes from [`Oscillators::render`]. It is `pair` for a
    /// [cowbell](Kind::Cowbell) and `all` for the others. The frames that only one of the
    /// slices has stay as they are. The function is safe to call in the audio path.
    ///
    /// All `squares` are finite, because one that is not stays in the filters.
    pub fn render(&mut self, squares: &[f32], output: &mut [f32]) {
        let mut done = 0;
        while let (Some(squares @ [_, ..]), Some(rest @ [_, ..])) =
            (squares.get(done..), output.get_mut(done..))
        {
            let (frames, starts) = self.segment.advance(squares.len().min(rest.len()));
            if starts {
                self.start_segment();
            }
            self.render_part(&squares[..frames], &mut rest[..frames]);
            done += frames;
        }
    }

    /// Returns about the largest level that the next samples can reach.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn level(&self) -> f32 {
        let [first, second] = &self.bands;
        let levels = first.level.value.max(0.0) + second.level.value.max(0.0);
        levels * (1.0 + self.bite.value)
    }

    /// Returns whether the decays of all bands have ended.
    ///
    /// The levels of the settings have no effect, because they can rise again.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        let Constants { levels, cut, .. } = self.constants;
        let mut bands = self.bands.iter().zip(levels);
        bands.all(|(band, level)| {
            *level == 0.0 || cut_off(band.fall.0, *cut) == 0.0 && band.level.is_silent()
        })
    }

    /// Moves the filters to the settings.
    fn tune(&mut self) {
        let (settings, constants) = (&self.settings, self.constants);
        for (band, hertz) in self.bands.iter_mut().zip(constants.hertz) {
            band.filter.set(
                Output::Band,
                shifted(hertz, settings.tone),
                resonance(constants.resonance),
            );
        }
        self.high_pass.set(
            Output::High,
            shifted(constants.low_cut, settings.low_cut),
            resonance(FLAT),
        );
    }

    fn start_segment(&mut self) {
        if self.has_changed {
            self.has_changed = false;
            self.rates = Rates::new(&self.settings);
            self.tune();
        }
        let (settings, constants) = (&self.settings, self.constants);
        let levels = [settings.level, settings.second];
        for (number, (band, level)) in self.bands.iter_mut().zip(levels).enumerate() {
            let level = constants.levels[number] * level.value();
            let fall = band.fall.advance(self.rates.falls[number]);
            band.level.start(level * cut_off(fall, constants.cut));
        }
        self.bite.start(FULL_BITE * settings.bite.value());
    }

    fn render_part(&mut self, squares: &[f32], output: &mut [f32]) {
        output.fill(0.0);
        let mut last_bite = self.bite;
        for band in &mut self.bands {
            if band.level.is_silent() {
                continue;
            }
            let (mut level, mut bite) = (band.level, self.bite);
            let open = self.constants.open;
            band.filter
                .process_band_into(squares, output, |output, square, sample| {
                    let sample = sample + open * square;
                    *output += level.advance() * (sample + bite.advance() * sample.abs());
                });
            (band.level, last_bite) = (level, bite);
        }
        self.bite = last_bite;
        self.high_pass.process_mono(output);
    }
}

/// The highest Q of a high-pass without a peak.
const FLAT: f32 = 0.707;

fn resonance(value: f32) -> Resonance {
    Resonance::new(value).unwrap_or(Resonance::MIN)
}
