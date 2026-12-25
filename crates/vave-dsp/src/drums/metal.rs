//! The hi-hats, the cymbal, and the cowbell of the TR-808: square waves through filters.
//!
//! In the machine, six oscillators run all the time and feed every one of these sounds.
//! [`Loops`] holds their sum in advance, [`Oscillators`] plays it once for a whole kit,
//! and each [`Metal`] is one hit that shapes it.

use core::{f32::consts::FRAC_2_PI, mem};

use super::{
    Amount, Changes, Fall, FallTime, Line, Segment, Shift, cut_off, ratio, segment_factor, shifted,
};
use crate::{
    filter::{Filter, Output, Resonance},
    noise::Random,
    sine,
    unrolled::each_with,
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
        let mut done = 0;
        while done < frames {
            let [first, second, third] = [
                rest_of_loop(first, one),
                rest_of_loop(second, two),
                rest_of_loop(third, three),
            ];
            let count = first.len().min(second.len()).min(third.len());
            let count = count.min(frames - done);
            let part = done..done + count;
            add_up(
                [&first[..count], &second[..count], &third[..count]],
                &mut pair[part.clone()],
                &mut all[part],
            );
            for place in [&mut *one, &mut *two, &mut *three] {
                *place += count;
            }
            done += count;
        }
    }
}

/// Returns the samples from `place` to the end of a loop. At the end, `place` goes back to
/// the start.
fn rest_of_loop<'a>(samples: &'a [i16], place: &mut usize) -> &'a [i16] {
    if let Some(rest @ [_, ..]) = samples.get(*place..) {
        rest
    } else {
        *place = 0;
        samples
    }
}

/// Writes the samples of the first loop over `pair` and the sums of all over `all`. All
/// slices have the same length.
#[inline]
fn add_up([first, second, third]: [&[i16]; 3], pair: &mut [f32], all: &mut [f32]) {
    let put = |pair: &mut f32, all: &mut f32, samples: [i16; 3]| {
        let [first, second, third] = samples.map(|sample| f32::from(sample) * (1.0 / FULL_SCALE));
        *pair = first;
        *all = first + second + third;
    };
    let (firsts, first) = first.as_chunks::<4>();
    let (seconds, second) = second.as_chunks::<4>();
    let (thirds, third) = third.as_chunks::<4>();
    let (pairs, pair) = pair.as_chunks_mut::<4>();
    let (sums, all) = all.as_chunks_mut::<4>();
    let samples = firsts.iter().zip(seconds).zip(thirds);
    for ((pair, all), ((first, second), third)) in pairs.iter_mut().zip(sums).zip(samples) {
        for place in 0..4 {
            put(
                &mut pair[place],
                &mut all[place],
                [first[place], second[place], third[place]],
            );
        }
    }
    let samples = first.iter().zip(second).zip(third);
    for ((pair, all), ((first, second), third)) in pair.iter_mut().zip(all).zip(samples) {
        put(pair, all, [*first, *second, *third]);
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

const DECAY: u8 = 1 << 0;
const SECOND_DECAY: u8 = 1 << 1;
const TONE: u8 = 1 << 2;
const LOW_CUT: u8 = 1 << 3;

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
    changes: Changes,
    segment: Segment,
    bands: [Band; 2],
    bite: Line,
    high_pass: Filter,
}

#[derive(Clone, Debug)]
struct Band {
    fall: Fall,
    /// The factor of `fall` for each segment.
    factor: f32,
    level: Line,
    filter: Filter,
}

impl Metal {
    /// Creates a hit at its start.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub fn new(kind: Kind, settings: Settings) -> Self {
        let constants = kind.constants();
        let levels = [settings.level, settings.second];
        let decays = [settings.decay, settings.second_decay];
        let band_ratio = ratio(settings.tone.semitones());
        Self {
            constants,
            settings,
            changes: Changes::NONE,
            segment: Segment::NEW,
            bands: [0, 1].map(|band| Band {
                fall: Fall(1.0),
                factor: segment_factor(decays[band].seconds()),
                level: Line::new(constants.levels[band] * levels[band].value()),
                filter: Filter::new(
                    Output::Band,
                    shifted(constants.hertz[band], band_ratio),
                    resonance(constants.resonance),
                ),
            }),
            bite: Line::new(FULL_BITE * settings.bite.value()),
            high_pass: Filter::new(
                Output::High,
                shifted(constants.low_cut, ratio(settings.low_cut.semitones())),
                resonance(FLAT),
            ),
        }
    }

    /// Changes the settings from the next segment on.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    pub fn set(&mut self, settings: Settings) {
        let old = &self.settings;
        self.changes.0 |= Changes::of(DECAY, settings.decay != old.decay)
            | Changes::of(SECOND_DECAY, settings.second_decay != old.second_decay)
            | Changes::of(TONE, settings.tone != old.tone)
            | Changes::of(LOW_CUT, settings.low_cut != old.low_cut);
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

    /// Moves the filters and the falls to the settings, and computes only what has changed.
    ///
    /// A band without a level does not exist, so its filter and its fall stay as they are.
    fn follow_settings(&mut self) {
        let changes = mem::replace(&mut self.changes, Changes::NONE);
        let (settings, constants) = (&self.settings, self.constants);
        let decays = [
            (DECAY, settings.decay),
            (SECOND_DECAY, settings.second_decay),
        ];
        let tone = changes
            .contains(TONE)
            .then(|| ratio(settings.tone.semitones()));
        for (number, (band, (change, decay))) in self.bands.iter_mut().zip(decays).enumerate() {
            if constants.levels[number] == 0.0 {
                continue;
            }
            if changes.contains(change) {
                band.factor = segment_factor(decay.seconds());
            }
            if let Some(ratio) = tone {
                band.filter.set(
                    Output::Band,
                    shifted(constants.hertz[number], ratio),
                    resonance(constants.resonance),
                );
            }
        }
        if changes.contains(LOW_CUT) {
            self.high_pass.set(
                Output::High,
                shifted(constants.low_cut, ratio(settings.low_cut.semitones())),
                resonance(FLAT),
            );
        }
    }

    fn start_segment(&mut self) {
        self.follow_settings();
        let (settings, constants) = (&self.settings, self.constants);
        let levels = [settings.level, settings.second];
        for (number, (band, level)) in self.bands.iter_mut().zip(levels).enumerate() {
            let level = constants.levels[number] * level.value();
            let fall = band.fall.advance(band.factor);
            band.level.start(level * cut_off(fall, constants.cut));
        }
        self.bite.start(FULL_BITE * settings.bite.value());
    }

    fn render_part(&mut self, squares: &[f32], output: &mut [f32]) {
        let [first, second] = &mut self.bands;
        let (open, bite) = (self.constants.open, self.bite);
        if first.level.is_silent() {
            output.fill(0.0);
        } else {
            self.bite = first.render(squares, output, open, bite, |output, sample| {
                *output = sample;
            });
        }
        if !second.level.is_silent() {
            self.bite = second.render(squares, output, open, bite, |output, sample| {
                *output += sample;
            });
        }
        self.high_pass.process_mono(output);
    }
}

impl Band {
    /// Filters `squares` and gives `put` the result, bent by `bite`. Returns the state of
    /// `bite` after these frames.
    #[inline]
    fn render(
        &mut self,
        squares: &[f32],
        output: &mut [f32],
        open: f32,
        mut bite: Line,
        put: impl Fn(&mut f32, f32),
    ) -> Line {
        let mut level = self.level;
        let mut put = |output: &mut f32, sample: f32| {
            put(
                output,
                level.advance() * (sample + bite.advance() * sample.abs()),
            );
        };
        self.filter.for_band_groups(output.len(), |frames, band| {
            let (squares, output) = (&squares[frames.clone()], &mut output[frames]);
            if open == 0.0 {
                each_with(output, squares, |output, square| {
                    put(output, band.advance(square));
                });
            } else {
                each_with(output, squares, |output, square| {
                    put(output, band.advance(square) + open * square);
                });
            }
        });
        self.level = level;
        bite
    }
}

/// The highest Q of a high-pass without a peak.
const FLAT: f32 = 0.707;

fn resonance(value: f32) -> Resonance {
    Resonance::new(value).unwrap_or(Resonance::MIN)
}
