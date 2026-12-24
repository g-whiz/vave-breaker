//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::{
    array,
    f32::consts::{PI, SQRT_2},
};

use crate::{SAMPLE_RATE, TICK_FRAMES, decibels_to_gain, parameter::parameter, ramp::Ramps, tan};

parameter! {
    /// The frequency of a band, from 40 to 16,000 Hz.
    ///
    /// It is the centre of a peak. At the frequency of a shelf, the gain has half
    /// its decibels.
    BandFrequency as hertz from 40.0 to 16_000.0
}

parameter! {
    /// The gain of a band, from -18 to 18 dB.
    Gain as decibels from -18.0 to 18.0
}

parameter! {
    /// The quality factor Q of a peak, from 0.25 to 4, without a unit.
    ///
    /// A higher value makes the peak narrower.
    Quality as value from 0.25 to 4.0
}

/// The setting of a shelf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    frequency: BandFrequency,
    gain: Gain,
}

impl Shelf {
    /// Creates the setting from the frequency and the gain of the shelf.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain) -> Self {
        Self { frequency, gain }
    }

    /// Returns the frequency at which the gain has half its decibels.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain far beyond the frequency.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }
}

/// The setting of a peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    frequency: BandFrequency,
    gain: Gain,
    quality: Quality,
}

impl Peak {
    /// Creates the setting from the centre, the gain at the centre, and the
    /// quality factor of the peak.
    #[must_use]
    pub const fn new(frequency: BandFrequency, gain: Gain, quality: Quality) -> Self {
        Self {
            frequency,
            gain,
            quality,
        }
    }

    /// Returns the centre.
    #[must_use]
    pub const fn frequency(self) -> BandFrequency {
        self.frequency
    }

    /// Returns the gain at the centre.
    #[must_use]
    pub const fn gain(self) -> Gain {
        self.gain
    }

    /// Returns the quality factor.
    #[must_use]
    pub const fn quality(self) -> Quality {
        self.quality
    }
}

/// A stereo equalizer with a low shelf, two peaks, and a high shelf.
///
/// The four bands follow one another. Each is a biquad, which is a filter that
/// remembers two values per channel. The shelves are as steep as they can be
/// without a bump in their response.
///
/// # Examples
///
/// ```
/// use vave_dsp::eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf};
///
/// let flat = Peak::new(BandFrequency::new(1000.0)?, Gain::new(0.0)?, Quality::new(1.0)?);
/// let mut eq = Eq::new(
///     Shelf::new(BandFrequency::new(200.0)?, Gain::new(6.0206)?),
///     flat,
///     flat,
///     Shelf::new(BandFrequency::new(5000.0)?, Gain::new(-12.0)?),
/// );
/// let (mut left, mut right) = ([0.25; 4096], [0.0; 4096]);
/// eq.process(&mut left, &mut right);
/// assert!((left[4095] - 0.5).abs() < 0.001, "the low shelf doubles a constant");
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Eq {
    /// What the last change set, which saves the time to compute the same shape again.
    settings: (Shelf, Peak, Peak, Shelf),
    shape: Ramps<10, TICK_FRAMES>,
    states: [[State; 4]; 2],
}

/// Ten numbers from which the coefficients of the bands follow with one division
/// for each band. Any mixture of two shapes is a shape too, and its filters are
/// stable, because every number is above 0.
///
/// A shelf has its frequency and the square root of its gain. A peak has its
/// frequency, the width of its numerator, and that of its denominator.
type Shape = [f32; 10];

#[derive(Clone, Copy, Debug, Default)]
struct State {
    output: f32,
    slope: f32,
}

impl Eq {
    /// Creates an equalizer that has heard only silence.
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        Self {
            settings: (low, first, second, high),
            shape: Ramps::new(shape(low, first, second, high)),
            states: [[State::default(); 4]; 2],
        }
    }

    /// Changes all bands, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The function is safe to call in the audio path. It costs four calls each of
    /// [`tan`] and [`decibels_to_gain`]. The change also makes [`process`](Self::process)
    /// compute the coefficients of the bands five times. A call with the settings that are
    /// already there costs almost nothing.
    pub fn set(&mut self, low: Shelf, first: Peak, second: Peak, high: Shelf) {
        let settings = (low, first, second, high);
        if settings != self.settings {
            self.settings = settings;
            self.shape.set_target(shape(low, first, second, high));
        }
    }

    /// Filters one slice of each channel in place. Both have the same length.
    ///
    /// The function is safe to call in the audio path.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let moving = self.shape.moving_frames(left.len().min(right.len()));
        let (moving_left, left) = left.split_at_mut(moving);
        let (moving_right, right) = right.split_at_mut(moving);
        if moving > 0 {
            self.process_moving(moving_left, moving_right);
        }
        if !left.is_empty() {
            let bands = Bands::new(&self.shape.values());
            let [left_states, right_states] = &mut self.states;
            bands.process(left_states, left);
            bands.process(right_states, right);
        }
    }

    /// Filters frames in which the bands move.
    #[inline(never)]
    fn process_moving(&mut self, mut left: &mut [f32], mut right: &mut [f32]) {
        let mut last = Bands::new(&self.shape.values());
        while let ([first_left, ..], [first_right, ..]) = (&*left, &*right) {
            let starts_group = self.shape.starts_group();
            let (frames, shape) = self.shape.advance_group(left.len());
            let bands = Bands::new(&shape);
            if starts_group {
                let step = Step::new(&last, &bands);
                let [left_states, right_states] = &mut self.states;
                step.apply(left_states, *first_left);
                step.apply(right_states, *first_right);
            }
            let (left_group, left_rest) = left.split_at_mut(frames);
            let (right_group, right_rest) = right.split_at_mut(frames);
            for (samples, states) in [left_group, right_group].into_iter().zip(&mut self.states) {
                if let Ok(group) = samples.try_into() {
                    bands.process_group(states, group);
                } else {
                    bands.process(states, samples);
                }
            }
            (left, right) = (left_rest, right_rest);
            last = bands;
        }
    }
}

/// The number of frames that share their coefficients while the bands change.
const GROUP: usize = 8;

/// A filter of one band and one channel, which remembers two values.
trait Band {
    fn advance(&self, state: &mut State, sample: &mut f32);

    /// Filters a group without a jump, because each one takes as long as four
    /// multiplications.
    #[expect(
        clippy::inline_always,
        reason = "the group is computed in registers, which a call would save and load"
    )]
    #[inline(always)]
    fn process_group(&self, state: &mut State, group: &mut [f32; GROUP]) {
        let mut local = *state;
        let [a, b, c, d, e, f, g, h] = group;
        self.advance(&mut local, a);
        self.advance(&mut local, b);
        self.advance(&mut local, c);
        self.advance(&mut local, d);
        self.advance(&mut local, e);
        self.advance(&mut local, f);
        self.advance(&mut local, g);
        self.advance(&mut local, h);
        *state = local;
    }

    #[inline]
    fn process(&self, state: &mut State, samples: &mut [f32]) {
        let mut local = *state;
        let (groups, rest) = samples.as_chunks_mut();
        for group in groups {
            self.process_group(&mut local, group);
        }
        for sample in rest {
            self.advance(&mut local, sample);
        }
        *state = local;
    }
}

/// The filters of all bands.
///
/// Each is a biquad with the usual coefficients b0 to b2 and a1 and a2, which
/// follow from the bilinear transform with s = (1 - 1/z)/(1 + 1/z). At a low
/// frequency, these coefficients nearly cancel out in their sums, which are
/// b0 + b1 + b2 and 1 + a1 + a2, and rounding them to an `f32` would shift the
/// gain by more than 0.1 dB. So a filter takes these sums, which are small numbers
/// with all their digits, and adds up `slope` from them.
struct Bands {
    low: LowShelf,
    peaks: [PeakBand; 2],
    high: HighShelf,
}

/// The input and the output have their own sums.
struct LowShelf {
    direct: f32,
    input: f32,
    output: f32,
    input_sum: f32,
    output_sum: f32,
}

/// A peak changes neither the lowest nor the highest frequencies, so the filter
/// computes only the difference that it adds to its input.
struct PeakBand {
    direct: f32,
    added: f32,
    sum: f32,
}

/// A high shelf leaves the lowest frequencies as they are, so both sums are the
/// same.
struct HighShelf {
    direct: f32,
    input: f32,
    output: f32,
    sum: f32,
}

impl Bands {
    #[inline]
    fn new(shape: &Shape) -> Self {
        let [
            low,
            low_gain,
            first,
            first_boost,
            first_cut,
            second,
            second_boost,
            second_cut,
            high,
            high_gain,
        ] = *shape;
        Self {
            low: LowShelf::new(low, low * low_gain),
            peaks: [
                PeakBand::new(first, first_boost, first_cut),
                PeakBand::new(second, second_boost, second_cut),
            ],
            high: HighShelf::new(high, high_gain),
        }
    }

    fn process_group(&self, states: &mut [State; 4], group: &mut [f32; GROUP]) {
        let [low, first, second, high] = states;
        self.low.process_group(low, group);
        self.peaks[0].process_group(first, group);
        self.peaks[1].process_group(second, group);
        self.high.process_group(high, group);
    }

    fn process(&self, [low, peaks @ .., high]: &mut [State; 4], samples: &mut [f32]) {
        self.low.process(low, samples);
        for (band, state) in self.peaks.iter().zip(peaks) {
            band.process(state, samples);
        }
        self.high.process(high, samples);
    }
}

impl LowShelf {
    #[inline]
    fn new(frequency: f32, raised: f32) -> Self {
        let (width, square) = (SQRT_2 * frequency, frequency * frequency);
        let (raised_width, raised_square) = (SQRT_2 * raised, raised * raised);
        let scale = 1.0 / (1.0 + width + square);
        let direct = (1.0 + raised_width + raised_square) * scale;
        Self {
            direct,
            input: 2.0 * raised_width * scale - direct,
            output: 1.0 - 2.0 * width * scale,
            input_sum: 4.0 * raised_square * scale,
            output_sum: 4.0 * square * scale,
        }
    }
}

impl PeakBand {
    #[inline]
    fn new(frequency: f32, boost: f32, cut: f32) -> Self {
        let (width, square) = (frequency * cut, frequency * frequency);
        let scale = 1.0 / (1.0 + width + square);
        Self {
            direct: (boost - cut) * frequency * scale,
            added: 1.0 - 2.0 * width * scale,
            sum: 4.0 * square * scale,
        }
    }
}

impl HighShelf {
    #[inline]
    fn new(frequency: f32, gain: f32) -> Self {
        let (width, square) = (SQRT_2 * frequency, frequency * frequency);
        let (raised, raised_width) = (gain * gain, gain * width);
        let scale = 1.0 / (1.0 + width + square);
        let direct = (raised + raised_width + square) * scale;
        Self {
            direct,
            input: 2.0 * raised_width * scale - direct,
            output: 1.0 - 2.0 * width * scale,
            sum: 4.0 * square * scale,
        }
    }
}

impl Band for LowShelf {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let input = *sample;
        let output = self.direct * input + state.output;
        state.slope += self.input_sum * input - self.output_sum * output;
        state.output = self.input * input + self.output * output + state.slope;
        *sample = output;
    }
}

impl Band for PeakBand {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let direct = self.direct * *sample;
        let added = direct + state.output;
        state.slope -= self.sum * added;
        state.output = direct + self.added * added + state.slope;
        *sample += added;
    }
}

impl Band for HighShelf {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let input = *sample;
        let output = self.direct * input + state.output;
        state.slope += self.sum * (input - output);
        state.output = self.input * input + self.output * output + state.slope;
        *sample = output;
    }
}

/// The step from the filters of one group to those of the next.
///
/// The state of a filter holds a part of its output, so under new coefficients it no
/// longer fits the input. The step changes it to the one that a constant input and output
/// would leave, which a low tone nearly has. Without this, a small step of a gain clicks
/// more than 20 dB louder.
struct Step([BandStep; 4]);

struct BandStep {
    /// The coefficient `direct` of the last group.
    direct: f32,
    /// How far `direct` falls.
    fall: f32,
    /// What the input and the output of the filter add to its slope.
    input: f32,
    output: f32,
}

impl Step {
    #[inline]
    fn new(last: &Bands, next: &Bands) -> Self {
        let peak = |last: &PeakBand, next: &PeakBand| {
            let fall = last.direct - next.direct;
            BandStep {
                direct: last.direct,
                fall,
                input: 2.0 * fall,
                output: last.added - next.added,
            }
        };
        let shelf = |last: [f32; 3], next: [f32; 3]| {
            let [fall, input, output] = array::from_fn(|place| last[place] - next[place]);
            BandStep {
                direct: last[0],
                fall,
                input: fall + input,
                output,
            }
        };
        let low = |band: &LowShelf| [band.direct, band.input, band.output];
        let high = |band: &HighShelf| [band.direct, band.input, band.output];
        Self([
            shelf(low(&last.low), low(&next.low)),
            peak(&last.peaks[0], &next.peaks[0]),
            peak(&last.peaks[1], &next.peaks[1]),
            shelf(high(&last.high), high(&next.high)),
        ])
    }

    /// Changes the states of one channel. `sample` is the first input of the next group.
    #[inline]
    fn apply(&self, [low, first, second, high]: &mut [State; 4], sample: f32) {
        let [low_step, first_step, second_step, high_step] = &self.0;
        let sample = low_step.apply(low, sample);
        let sample = sample + first_step.apply(first, sample);
        let sample = sample + second_step.apply(second, sample);
        high_step.apply(high, sample);
    }
}

impl BandStep {
    /// Changes a state and returns the output that the last filter would give.
    #[inline]
    fn apply(&self, state: &mut State, input: f32) -> f32 {
        let output = self.direct * input + state.output;
        state.output += self.fall * input;
        state.slope += self.input * input + self.output * output;
        output
    }
}

fn shape(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Shape {
    let (low_root, high_root) = (fourth_root(low.gain), fourth_root(high.gain));
    let [first_boost, first_cut] = widths(first);
    let [second_boost, second_cut] = widths(second);
    [
        warped(low.frequency) / low_root,
        low_root * low_root,
        warped(first.frequency),
        first_boost,
        first_cut,
        warped(second.frequency),
        second_boost,
        second_cut,
        warped(high.frequency) * high_root,
        high_root * high_root,
    ]
}

/// Returns the frequency that the bilinear transform moves to `frequency`.
fn warped(frequency: BandFrequency) -> f32 {
    tan(PI / SAMPLE_RATE * frequency.hertz())
}

/// Returns the fourth root of `gain` as a factor.
fn fourth_root(gain: Gain) -> f32 {
    decibels_to_gain(0.25 * gain.decibels())
}

/// Returns the bandwidths of the numerator and of the denominator of a peak.
fn widths(peak: Peak) -> [f32; 2] {
    let root = fourth_root(peak.gain);
    let square = root * root;
    let cut = 1.0 / (peak.quality.value() * square);
    [cut * square * square, cut]
}
