//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::f32::consts::{PI, SQRT_2};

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
/// The four bands follow one another. Each is a state-variable filter with the
/// trapezoidal rule, which remembers two values per channel. It stays stable while its
/// parameters move, however fast. The shelves are as steep as they can be without a bump
/// in their response.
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
    /// The inverse of the angle of each band to which `states` belong.
    inverses: [f32; 4],
    states: [[State; 4]; 2],
}

/// Ten numbers from which the coefficients of the bands follow with one division
/// for each band. Any mixture of two shapes is a shape too, because every number is
/// above 0.
///
/// A shelf has its frequency and the square root of its gain. A peak has its
/// frequency, the width of its numerator, and that of its denominator.
type Shape = [f32; 10];

#[derive(Clone, Copy, Debug, Default)]
struct State {
    /// The state of the band-pass, multiplied by the angle of the band.
    band: f32,
    /// The state of the low-pass.
    low: f32,
}

impl Eq {
    /// Creates an equalizer that has heard only silence.
    #[must_use]
    pub fn new(low: Shelf, first: Peak, second: Peak, high: Shelf) -> Self {
        let shape = shape(low, first, second, high);
        Self {
            settings: (low, first, second, high),
            shape: Ramps::new(shape),
            inverses: Bands::new(&shape).inverses(),
            states: [[State::default(); 4]; 2],
        }
    }

    /// Changes all bands, which takes effect gradually over the next [`TICK_FRAMES`] frames.
    ///
    /// The function is safe to call in the audio path. It costs four calls each of
    /// [`tan`] and [`decibels_to_gain`]. The change also makes [`process`](Self::process)
    /// compute the coefficients of the bands four times. A call with the settings that are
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
    /// A sample that is infinite or not a number spoils the output up to the end of the
    /// slices. The equalizer then starts again at rest. The function is safe to call in the
    /// audio path.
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
        self.recover();
    }

    /// Filters frames in which the bands move.
    #[inline(never)]
    fn process_moving(&mut self, mut left: &mut [f32], mut right: &mut [f32]) {
        while !left.is_empty() && !right.is_empty() {
            let (frames, shape) = self.shape.advance_group(left.len());
            let bands = Bands::new(&shape);
            self.turn(&bands);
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
        }
    }

    /// Makes the states belong to the angles of `bands`.
    #[inline]
    #[expect(
        clippy::float_cmp,
        reason = "an angle that stays the same leaves every bit of the states"
    )]
    fn turn(&mut self, bands: &Bands) {
        let inverses = bands.inverses();
        let [left, right] = &mut self.states;
        let states = left.iter_mut().zip(right);
        let angles = bands.angles().into_iter().zip(&mut self.inverses);
        for ((angle, last), (inverse, (left, right))) in
            angles.zip(inverses.into_iter().zip(states))
        {
            if inverse != *last {
                let ratio = angle * *last;
                left.band *= ratio;
                right.band *= ratio;
                *last = inverse;
            }
        }
    }

    /// Starts again at rest if a state is not finite. Such a value reaches the last band
    /// with the next frame, so the others need no check.
    #[inline]
    fn recover(&mut self) {
        let [[.., left], [.., right]] = &self.states;
        if !(left.low + right.low).is_finite() {
            self.states = [[State::default(); 4]; 2];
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
/// Each is a state-variable filter with the trapezoidal rule, which adds a share of its
/// band-pass, and for a shelf also of its low-pass or high-pass, to its input. The sum of
/// the squares of its two states cannot grow without an input, whatever the angle and the
/// damping do from one frame to the next, so the filter is stable while they move. A tone
/// far below the frequency of a band leaves nearly the same states at every setting, so a
/// change does not click.
///
/// The state of the band-pass is stored with the angle as a factor. This saves a
/// multiplication for each sample, and a new angle has to change the state.
struct Bands {
    low: LowShelf,
    peaks: [PeakBand; 2],
    high: HighShelf,
}

/// What each filter needs to move its states.
struct Core {
    /// The tangent of half the angle that the frequency turns in one sample.
    angle: f32,
    inverse: f32,
    /// The shares of the state and of the input in twice the band-pass, which has the angle
    /// as a factor too.
    kept: f32,
    taken: f32,
}

struct LowShelf {
    core: Core,
    band: f32,
    low: f32,
}

struct PeakBand {
    core: Core,
    band: f32,
}

struct HighShelf {
    core: Core,
    band: f32,
    high: f32,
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
            low: LowShelf::new(low, low_gain),
            peaks: [
                PeakBand::new(first, first_boost, first_cut),
                PeakBand::new(second, second_boost, second_cut),
            ],
            high: HighShelf::new(high, high_gain),
        }
    }

    const fn cores(&self) -> [&Core; 4] {
        let [first, second] = &self.peaks;
        [&self.low.core, &first.core, &second.core, &self.high.core]
    }

    fn angles(&self) -> [f32; 4] {
        self.cores().map(|core| core.angle)
    }

    fn inverses(&self) -> [f32; 4] {
        self.cores().map(|core| core.inverse)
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

impl Core {
    #[inline]
    fn new(angle: f32, damping: f32) -> Self {
        let sum = 1.0 + angle * (angle + damping);
        let scale = 1.0 / (angle * sum);
        let kept = 2.0 * angle * scale;
        Self {
            angle,
            inverse: sum * scale,
            kept,
            taken: angle * angle * kept,
        }
    }

    /// Moves the states by one frame. `rise` is the input less the state of the low-pass.
    /// Returns twice the band-pass, multiplied by the angle.
    #[inline]
    fn advance(&self, state: &mut State, rise: f32) -> f32 {
        let band = self.kept * state.band + self.taken * rise;
        state.band = band - state.band;
        state.low += band;
        band
    }
}

impl LowShelf {
    /// `gain` is the root of the gain far below the frequency.
    #[inline]
    fn new(angle: f32, gain: f32) -> Self {
        let core = Core::new(angle, SQRT_2);
        let low = gain * gain - 1.0;
        Self {
            band: 0.5 * (SQRT_2 * (gain - 1.0) * core.inverse + low),
            low,
            core,
        }
    }
}

impl PeakBand {
    #[inline]
    fn new(angle: f32, boost: f32, cut: f32) -> Self {
        let core = Core::new(angle, cut);
        Self {
            band: 0.5 * (boost - cut) * core.inverse,
            core,
        }
    }
}

impl HighShelf {
    /// `gain` is the root of the gain far above the frequency.
    #[inline]
    fn new(angle: f32, gain: f32) -> Self {
        let core = Core::new(angle, SQRT_2);
        let high = gain * gain - 1.0;
        Self {
            band: 0.5 * (SQRT_2 * gain * (1.0 - gain) * core.inverse - high),
            high,
            core,
        }
    }
}

impl Band for LowShelf {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let low = state.low;
        let band = self.core.advance(state, *sample - low);
        *sample += self.low * low + self.band * band;
    }
}

impl Band for PeakBand {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let band = self.core.advance(state, *sample - state.low);
        *sample += self.band * band;
    }
}

impl Band for HighShelf {
    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32) {
        let rise = *sample - state.low;
        let band = self.core.advance(state, rise);
        *sample += self.high * rise + self.band * band;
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
