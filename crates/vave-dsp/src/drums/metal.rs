//! The hi-hats, the cymbal, and the cowbell of the TR-808: square waves through filters.
//!
//! In the machine, six oscillators run all the time and feed every one of these sounds.
//! [`Loops`] holds their sum in advance, [`Oscillators`] plays it once for a whole kit,
//! and each [`Metal`] is one hit that shapes it.

use core::f32::consts::FRAC_2_PI;

use super::{Amount, Fall, FallTime, Line, Segment, Shift, WORD, cut_off, segment_factor, shifted};
use crate::{
    filter::{Mono, Resonance},
    noise::Random,
    sine,
};

const TICK: usize = crate::TICK_FRAMES as usize;

/// The number of samples that [`Loops`] take.
pub const LOOP_SAMPLES: usize = 2 * SET_SAMPLES;

/// The number of samples of the loops for one width.
const SET_SAMPLES: usize = LOOPS[0].samples() + LOOPS[1].samples() + LOOPS[2].samples();

/// The parts of each cycle in which a square is high, as phases: 18% for the hi-hats and
/// the cowbell, and 46% for the cymbal.
const WIDTHS: [u32; 2] = [0x2e14_7ae1, 0x75c2_8f5c];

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

/// The sum of the six oscillators, in three loops of different lengths, once with narrow
/// and once with wide squares.
///
/// The squares hold no harmonic above half the [sample rate](crate::SAMPLE_RATE), so
/// they have no aliases. The caller lends the memory, 14,784 bytes, and one copy serves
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
        for (set, width) in memory
            .as_chunks_mut::<SET_SAMPLES>()
            .0
            .iter_mut()
            .zip(WIDTHS)
        {
            fill(set, width);
        }
        Self(memory)
    }

    /// Returns the three loops with narrow squares.
    fn narrow(self) -> [&'a [i16]; 3] {
        Self::split(self.0.split_at(SET_SAMPLES).0)
    }

    /// Returns the three loops with wide squares.
    fn wide(self) -> [&'a [i16]; 3] {
        Self::split(self.0.split_at(SET_SAMPLES).1)
    }

    fn split(set: &[i16]) -> [&[i16]; 3] {
        let (first, rest) = set.split_at(LOOPS[0].samples());
        let (second, third) = rest.split_at(LOOPS[1].samples());
        [first, second, third]
    }
}

/// Computes the three loops for one width, one after another.
fn fill(set: &mut [i16], width: u32) {
    let mut rest = set;
    for (number, Loop { frames, cycles }) in (0_u32..).zip(&LOOPS) {
        let (samples, later) = rest.split_at_mut(usize::from(*frames));
        for (place, sample) in (0_u32..).zip(samples) {
            let [first, second] = [0, 1].map(|which: usize| {
                let start = 0x4f5c_28f6_u32.wrapping_mul(number + u32::from(which == 1));
                square(place, (*frames).into(), cycles[which], start, width)
            });
            *sample = to_sample(first + second);
        }
        rest = later;
    }
}

/// Returns the sample at `place` of a square from 0 to 1 without its offset, which has
/// `cycles` cycles in `frames` frames and is high for `width` of each.
fn square(place: u32, frames: u32, cycles: u32, start: u32, width: u32) -> f32 {
    const QUARTER: u32 = 1 << 30;
    let step = u32::MAX / frames;
    let mut sum = 0.0;
    let mut number = 0.0;
    for harmonic in 1..frames.div_ceil(2 * cycles) {
        number += 1.0;
        let level = sine((width / 2).wrapping_mul(harmonic)) / number;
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
    /// `all`, with the narrow squares.
    ///
    /// The frames that only one of the slices has stay as they are. The function is safe
    /// to call in the audio path.
    pub fn render(&mut self, loops: Loops<'_>, pair: &mut [f32], all: &mut [f32]) {
        let frames = pair.len().min(all.len());
        let (pair, all) = (&mut pair[..frames], &mut all[..frames]);
        let ([first, second, third], [one, two, three]) = (loops.narrow(), &mut self.places);
        play(first, one, pair, |output, sample| *output = sample);
        all.copy_from_slice(pair);
        play(second, two, all, |output, sample| *output += sample);
        play(third, three, all, |output, sample| *output += sample);
    }

    /// Writes the sum of all six oscillators over `all`, with the wide squares.
    ///
    /// It moves the oscillators as [`render`](Self::render) does. A caller that needs both
    /// for the same frames calls one of them on a clone. The function is safe to call in
    /// the audio path.
    pub fn render_wide(&mut self, loops: Loops<'_>, all: &mut [f32]) {
        let ([first, second, third], [one, two, three]) = (loops.wide(), &mut self.places);
        play(first, one, all, |output, sample| *output = sample);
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
    /// How much louder the hit starts. At 1, it starts at twice its level.
    pub attack: Amount,
    /// The time in which [`attack`](Self::attack) goes away, by 60 dB. It holds for the
    /// first 12% of it.
    pub attack_time: FallTime,
    /// How much of the second band is missing at the start and swells in.
    pub swell: Amount,
    /// The time in which [`swell`](Self::swell) falls by 60 dB.
    pub swell_time: FallTime,
}

/// What the settings leave out, because it is the same for all sounds of a circuit.
#[derive(Clone, Copy, Debug)]
struct Constants {
    /// The centres of the bands in hertz, their Q, and their full levels. A band without
    /// a level does not exist.
    hertz: [f32; 2],
    resonances: [f32; 2],
    levels: [f32; 2],
    /// The share of the first band that falls [`FAST`] times as fast as the rest.
    fast: f32,
    /// How strongly the bite acts on each band.
    bites: [f32; 2],
    /// The share of the squares that passes beside the bands.
    open: f32,
    /// The high-pass of both bands, or of the first one if the second has its own.
    low_cut: f32,
    second_low_cut: Option<f32>,
    /// See [`cut_off`].
    cuts: [f32; 2],
    dirt: Option<Dirt>,
}

/// What the circuit adds to the squares ahead of the bands, which fills the gaps between
/// their harmonics.
#[derive(Clone, Copy, Debug)]
struct Dirt {
    /// The share of the square of the signal, which adds sums and differences.
    square: f32,
    /// The largest sample of a noise.
    noise: f32,
}

impl Constants {
    /// Returns the cutoffs of both high-passes. Without a second one, both are the same.
    fn low_cuts(&self) -> [f32; 2] {
        [self.low_cut, self.second_low_cut.unwrap_or(self.low_cut)]
    }

    /// What the hi-hats have in common with the cowbell.
    const PLAIN: Self = Self {
        hertz: [0.0; 2],
        resonances: [0.0; 2],
        levels: [0.0; 2],
        fast: 0.0,
        bites: [1.0; 2],
        open: 0.0,
        low_cut: 0.0,
        second_low_cut: None,
        cuts: [0.0; 2],
        dirt: None,
    };
}

/// The length of the fast fall of [`Constants::fast`] as a part of the slow one.
const FAST: f32 = 0.211_5;

/// The start of the fall of the attack, which counts as 1 above 1, so it holds first.
const ATTACK_START: f32 = 2.291;

impl Kind {
    const fn constants(self) -> &'static Constants {
        match self {
            Self::ClosedHat => &Constants {
                hertz: [6731.0, 6731.0],
                resonances: [2.59; 2],
                levels: [3.58, 0.0],
                low_cut: 10_987.0,
                cuts: [0.007_5; 2],
                ..Constants::PLAIN
            },
            Self::OpenHat => &Constants {
                hertz: [6695.0, 6695.0],
                resonances: [3.32; 2],
                levels: [2.83, 0.0],
                low_cut: 8857.0,
                cuts: [0.49; 2],
                ..Constants::PLAIN
            },
            Self::Cymbal => &Constants {
                hertz: [6711.8, 3214.7],
                resonances: [6.145, 3.909],
                levels: [17.7, 0.167_7],
                fast: 0.831_6,
                bites: [0.096_6, 1.0],
                low_cut: 16_056.0,
                second_low_cut: Some(1582.7),
                cuts: [0.063_85, 0.066_27],
                dirt: Some(Dirt {
                    square: 0.230_5,
                    noise: 0.356_4,
                }),
                ..Constants::PLAIN
            },
            Self::Cowbell => &Constants {
                hertz: [874.0, 874.0],
                resonances: [15.4; 2],
                levels: [4.64, 1.36],
                open: 0.033_1,
                low_cut: 80.1,
                ..Constants::PLAIN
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
    fast: f32,
    attack: f32,
    swell: f32,
}

impl Rates {
    fn new(settings: &Settings) -> Self {
        Self {
            falls: [settings.decay, settings.second_decay]
                .map(|time| segment_factor(time.seconds())),
            fast: segment_factor(FAST * settings.decay.seconds()),
            attack: segment_factor(settings.attack_time.seconds()),
            swell: segment_factor(settings.swell_time.seconds()),
        }
    }
}

/// How far each part of a hit has fallen.
#[derive(Clone, Copy, Debug)]
struct Falls {
    bands: [Fall; 2],
    fast: Fall,
    attack: Fall,
    swell: Fall,
}

impl Falls {
    const START: Self = Self {
        bands: [Fall(1.0); 2],
        fast: Fall(1.0),
        attack: Fall(ATTACK_START),
        swell: Fall(1.0),
    };

    fn advance(&mut self, rates: &Rates) {
        for (fall, factor) in self.bands.iter_mut().zip(rates.falls) {
            fall.advance(factor);
        }
        self.fast.advance(rates.fast);
        self.attack.advance(rates.attack);
        self.swell.advance(rates.swell);
    }

    /// Returns the levels of both bands.
    fn levels(&self, settings: &Settings, constants: &Constants) -> [f32; 2] {
        let [first, second] = [0, 1].map(|band| {
            let fallen: Fall = self.bands[band];
            cut_off(fallen.0, constants.cuts[band])
        });
        let first = (1.0 - constants.fast) * first + constants.fast * self.fast.0;
        let second = second * (1.0 - settings.swell.value() * self.swell.0);
        let attack = 1.0 + settings.attack.value() * self.attack.0.min(1.0);
        let [full, second_full] = constants.levels;
        [
            full * settings.level.value() * first * attack,
            second_full * settings.second.value() * second * attack,
        ]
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
///     attack: Amount::MIN,
///     attack_time: FallTime::MIN,
///     swell: Amount::MIN,
///     swell_time: FallTime::MIN,
/// };
/// let mut hat = Metal::new(Kind::ClosedHat, 1, settings);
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
    falls: Falls,
    bands: [Band; 2],
    high_passes: [Mono; 2],
    noise: Random,
    /// Whether no sample has passed yet.
    is_new: bool,
}

#[derive(Clone, Debug)]
struct Band {
    level: Line,
    bite: Line,
    filter: Mono,
}

impl Metal {
    /// Creates a hit at its start, whose noise `seed` selects. Only the
    /// [cymbal](Kind::Cymbal) has one.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn new(kind: Kind, seed: u32, settings: Settings) -> Self {
        let constants = kind.constants();
        let levels = Falls::START.levels(&settings, constants);
        Self {
            constants,
            settings,
            has_changed: false,
            rates: Rates::new(&settings),
            segment: Segment::NEW,
            falls: Falls::START,
            bands: [0, 1].map(|band| Band {
                level: Line::new(levels[band]),
                bite: Line::new(constants.bites[band] * FULL_BITE * settings.bite.value()),
                filter: Mono::new(
                    shifted(constants.hertz[band], settings.tone),
                    resonance(constants.resonances[band]),
                ),
            }),
            high_passes: constants
                .low_cuts()
                .map(|hertz| Mono::new(shifted(hertz, settings.low_cut), resonance(FLAT))),
            noise: Random::new(seed),
            is_new: true,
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
    /// `squares` is `pair` of [`Oscillators::render`] for a [cowbell](Kind::Cowbell), `all`
    /// of [`Oscillators::render_wide`] for a [cymbal](Kind::Cymbal), and `all` of
    /// [`Oscillators::render`] for the hi-hats. The frames that only one of the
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
        let level = |band: &Band| band.level.value.max(0.0) * (1.0 + band.bite.value);
        level(first) + level(second)
    }

    /// Returns whether the decays of all bands have ended.
    ///
    /// The levels of the settings have no effect, because they can rise again.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        let Constants { levels, cuts, .. } = self.constants;
        let mut bands = self
            .bands
            .iter()
            .zip(self.falls.bands)
            .zip(levels.iter().zip(cuts));
        bands.all(|((band, fall), (level, cut))| {
            *level == 0.0 || cut_off(fall.0, *cut) == 0.0 && band.level.is_silent()
        })
    }

    /// Moves the filters to the settings.
    fn tune(&mut self) {
        let (settings, constants) = (&self.settings, self.constants);
        let shapes = constants.hertz.into_iter().zip(constants.resonances);
        for (band, (hertz, quality)) in self.bands.iter_mut().zip(shapes) {
            band.filter
                .set(shifted(hertz, settings.tone), resonance(quality));
        }
        let used = 1 + usize::from(constants.second_low_cut.is_some());
        let high_passes = self.high_passes.iter_mut().zip(constants.low_cuts());
        for (filter, hertz) in high_passes.take(used) {
            filter.set(shifted(hertz, settings.low_cut), resonance(FLAT));
        }
    }

    fn start_segment(&mut self) {
        if self.has_changed {
            self.has_changed = false;
            self.rates = Rates::new(&self.settings);
            self.tune();
        }
        self.falls.advance(&self.rates);
        let levels = self.falls.levels(&self.settings, self.constants);
        let bite = FULL_BITE * self.settings.bite.value();
        let strengths = self.constants.bites;
        for (band, (level, strength)) in
            self.bands.iter_mut().zip(levels.into_iter().zip(strengths))
        {
            band.level.start(level);
            band.bite.start(strength * bite);
        }
    }

    /// Renders a part of a segment.
    fn render_part(&mut self, squares: &[f32], output: &mut [f32]) {
        output.fill(0.0);
        let mut memory;
        let squares = match self.constants.dirt {
            Some(dirt) => {
                memory = [0.0; TICK];
                self.shape(dirt, squares, &mut memory)
            }
            None => squares,
        };
        let constants = self.constants;
        let [first, second] = &mut self.bands;
        let [high_pass, second_high_pass] = &mut self.high_passes;
        first.render(squares, output, constants.open);
        if constants.second_low_cut.is_some() {
            high_pass.high(output);
            let mut memory = [0.0; TICK];
            let (part, _) = memory.split_at_mut(output.len().min(TICK));
            second.render(squares, part, 0.0);
            second_high_pass.high(part);
            for (output, sample) in output.iter_mut().zip(part) {
                *output += *sample;
            }
        } else {
            second.render(squares, output, constants.open);
            high_pass.high(output);
        }
    }

    /// Writes `squares` with `dirt` to `memory`, and returns the part that it wrote.
    ///
    /// The oscillators run on, so a hit starts in the middle of their squares. The bands
    /// start as if the first value had lasted for long, because the step would click by
    /// chance, once louder and once softer.
    fn shape<'a>(&mut self, dirt: Dirt, squares: &[f32], memory: &'a mut [f32; TICK]) -> &'a [f32] {
        let (part, _) = memory.split_at_mut(squares.len().min(TICK));
        self.noise.fill(part, WORD * dirt.noise);
        for (output, sample) in part.iter_mut().zip(squares) {
            *output += sample + dirt.square * sample * sample;
        }
        if self.is_new
            && let Some(first) = part.first()
        {
            self.is_new = false;
            for band in &mut self.bands {
                band.filter.settle(*first);
            }
        }
        part
    }
}

impl Band {
    /// Adds the band of `squares` to `output`, with its level and its bite.
    #[inline]
    fn render(&mut self, squares: &[f32], output: &mut [f32], open: f32) {
        if self.level.is_silent() {
            return;
        }
        let (mut level, mut bite) = (self.level, self.bite);
        self.filter
            .band_into(squares, output, |output, square, sample| {
                let sample = sample + open * square;
                *output += level.advance() * (sample + bite.advance() * sample.abs());
            });
        (self.level, self.bite) = (level, bite);
    }
}

/// The highest Q of a high-pass without a peak.
const FLAT: f32 = 0.707;

fn resonance(value: f32) -> Resonance {
    Resonance::new(value).unwrap_or(Resonance::MIN)
}
