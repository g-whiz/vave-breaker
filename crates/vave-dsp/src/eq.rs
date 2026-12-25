//! An equalizer with a low shelf, two peaks, and a high shelf, and its
//! parameters.
//!
//! A shelf changes the level of everything below or above its frequency, and a
//! peak that of a band around its frequency.

use core::{
    f32::consts::{FRAC_1_SQRT_2, PI, SQRT_2},
    marker::PhantomData,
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
/// The four bands follow one another. Each is a [state-variable filter](crate::filter),
/// which remembers two values per channel. It stays stable while its parameters move,
/// however fast. The shelves are as steep as they can be without a bump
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
    shape: Ramps<10, TICK_FRAMES, GROUP>,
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
    /// compute the coefficients of the bands three times. A call with the settings that are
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
            bands.process(left_states, left, &[AtRest; 4], 0);
            bands.process(right_states, right, &[AtRest; 4], 0);
        }
        self.recover();
        self.fall_silent();
    }

    /// Filters frames in which the bands move.
    #[inline(never)]
    fn process_moving(&mut self, mut left: &mut [f32], mut right: &mut [f32]) {
        let mut last = Bands::new(&self.shape.group_start());
        while !left.is_empty() && !right.is_empty() {
            let (frames, shape) = self.shape.advance_group(left.len());
            let bands = Bands::new(&shape);
            let steps = bands.steps_from(&last);
            self.turn(&bands);
            let (left_group, left_rest) = left.split_at_mut(frames);
            let (right_group, right_rest) = right.split_at_mut(frames);
            for (samples, states) in [left_group, right_group].into_iter().zip(&mut self.states) {
                bands.process(states, samples, &steps, self.shape.frames_left_in_group());
            }
            (left, right) = (left_rest, right_rest);
            last = bands;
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

    /// Ends the decay of the bands that nobody can hear any more.
    #[inline]
    fn fall_silent(&mut self) {
        for state in self.states.as_flattened_mut() {
            if state.band.abs() + state.low.abs() < SILENT {
                *state = State::default();
            }
        }
    }
}

/// The number of frames that share the coefficients of the states while the bands change.
const GROUP: u16 = 16;
const GROUP_LENGTH: f32 = GROUP as f32;

/// The states below which a band falls silent, 400 dB below full scale. A decay would
/// otherwise reach the subnormal numbers, with which many processors are slow.
const SILENT: f32 = 1e-20;

/// The change of the output of a filter within a group.
trait Motion {
    /// Returns the shares for the first frame of a group from those for its last one.
    fn start(&self, end: Shares) -> Shares;

    /// Returns the shares for the next frame.
    fn next(&self, shares: Shares) -> Shares;
}

/// The motion of a filter whose band keeps its settings.
#[derive(Clone, Copy)]
struct AtRest;

impl Motion for AtRest {
    #[inline]
    fn start(&self, end: Shares) -> Shares {
        end
    }

    #[inline]
    fn next(&self, shares: Shares) -> Shares {
        shares
    }
}

/// The parts of a filter that its output adds to its input.
#[derive(Clone, Copy)]
struct Shares {
    /// The share of twice the band-pass, which has the angle as a factor.
    band: f32,
    /// The share of what the [`Side`] of the band adds.
    side: f32,
}

/// The change of the shares in each frame of a group. The shares move with every frame,
/// because stairs would add a tone to the change of a gain.
#[derive(Clone, Copy)]
struct Steps(Shares);

impl Motion for Steps {
    #[inline]
    fn start(&self, end: Shares) -> Shares {
        Shares {
            band: end.band - (GROUP_LENGTH - 1.0) * self.0.band,
            side: end.side - (GROUP_LENGTH - 1.0) * self.0.side,
        }
    }

    #[inline]
    fn next(&self, shares: Shares) -> Shares {
        Shares {
            band: shares.band + self.0.band,
            side: shares.side + self.0.side,
        }
    }
}

/// What a band raises beside the frequencies around its own.
trait Side {
    /// Returns `sample` with this part, from the state of the low-pass and from the input
    /// less this state.
    fn raise(sample: f32, share: f32, low: f32, rise: f32) -> f32;
}

/// A low shelf also raises the low-pass.
struct Below;

/// A peak raises nothing else.
struct Neither;

/// A high shelf also raises the high-pass.
struct Above;

impl Side for Below {
    #[inline]
    fn raise(sample: f32, share: f32, low: f32, _: f32) -> f32 {
        sample + share * low
    }
}

impl Side for Neither {
    #[inline]
    fn raise(sample: f32, _: f32, _: f32, _: f32) -> f32 {
        sample
    }
}

impl Side for Above {
    #[inline]
    fn raise(sample: f32, share: f32, _: f32, rise: f32) -> f32 {
        sample + share * rise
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
    low: Filter<Below>,
    peaks: [Filter<Neither>; 2],
    high: Filter<Above>,
}

struct Filter<S> {
    /// The tangent of half the angle that the frequency turns in one sample.
    angle: f32,
    inverse: f32,
    /// The shares of the state and of the input in twice the band-pass, which has the angle
    /// as a factor too.
    kept: f32,
    taken: f32,
    shares: Shares,
    side: PhantomData<S>,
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
            low: Filter::low_shelf(low, low_gain),
            peaks: [
                Filter::peak(first, first_boost, first_cut),
                Filter::peak(second, second_boost, second_cut),
            ],
            high: Filter::high_shelf(high, high_gain),
        }
    }

    const fn angles(&self) -> [f32; 4] {
        let [first, second] = &self.peaks;
        [self.low.angle, first.angle, second.angle, self.high.angle]
    }

    const fn inverses(&self) -> [f32; 4] {
        let [first, second] = &self.peaks;
        [
            self.low.inverse,
            first.inverse,
            second.inverse,
            self.high.inverse,
        ]
    }

    /// Returns the steps of a group that begins with the shares of `last`.
    #[inline]
    fn steps_from(&self, last: &Self) -> [Steps; 4] {
        let ([first, second], [last_first, last_second]) = (&self.peaks, &last.peaks);
        [
            self.low.steps_from(&last.low),
            first.steps_from(last_first),
            second.steps_from(last_second),
            self.high.steps_from(&last.high),
        ]
    }

    /// Filters samples that end `later` frames before the end of their group.
    fn process<M: Motion>(
        &self,
        [low, first, second, high]: &mut [State; 4],
        samples: &mut [f32],
        [low_motion, first_motion, second_motion, high_motion]: &[M; 4],
        later: u16,
    ) {
        self.low.process(low, samples, low_motion, later);
        self.peaks[0].process(first, samples, first_motion, later);
        self.peaks[1].process(second, samples, second_motion, later);
        self.high.process(high, samples, high_motion, later);
    }
}

impl Filter<Below> {
    /// `gain` is the root of the gain far below the frequency.
    #[inline]
    fn low_shelf(angle: f32, gain: f32) -> Self {
        let side = gain * gain - 1.0;
        Self::new(angle, SQRT_2, |inverse| Shares {
            band: FRAC_1_SQRT_2 * (gain - 1.0) * inverse + 0.5 * side,
            side,
        })
    }
}

impl Filter<Neither> {
    #[inline]
    fn peak(angle: f32, boost: f32, cut: f32) -> Self {
        Self::new(angle, cut, |inverse| Shares {
            band: 0.5 * (boost - cut) * inverse,
            side: 0.0,
        })
    }
}

impl Filter<Above> {
    /// `gain` is the root of the gain far above the frequency.
    #[inline]
    fn high_shelf(angle: f32, gain: f32) -> Self {
        let side = gain * gain - 1.0;
        Self::new(angle, SQRT_2, |inverse| Shares {
            band: FRAC_1_SQRT_2 * gain * (1.0 - gain) * inverse - 0.5 * side,
            side,
        })
    }
}

impl<S: Side> Filter<S> {
    /// `shares` gets the inverse of the angle.
    #[inline]
    fn new(angle: f32, damping: f32, shares: impl FnOnce(f32) -> Shares) -> Self {
        let sum = 1.0 + angle * (angle + damping);
        let scale = 1.0 / (angle * sum);
        let (inverse, kept) = (sum * scale, 2.0 * angle * scale);
        Self {
            angle,
            inverse,
            kept,
            taken: angle * angle * kept,
            shares: shares(inverse),
            side: PhantomData,
        }
    }

    /// Returns the steps from the shares of `last`. Their band-pass had another angle as
    /// its factor.
    #[inline]
    fn steps_from(&self, last: &Self) -> Steps {
        const SHARE: f32 = 1.0 / GROUP_LENGTH;
        let band = last.shares.band * last.angle * self.inverse;
        Steps(Shares {
            band: SHARE * (self.shares.band - band),
            side: SHARE * (self.shares.side - last.shares.side),
        })
    }

    #[inline]
    fn advance(&self, state: &mut State, sample: &mut f32, shares: Shares) {
        let low = state.low;
        let rise = *sample - low;
        let band = self.kept * state.band + self.taken * rise;
        state.band = band - state.band;
        state.low = low + band;
        *sample = S::raise(*sample, shares.side, low, rise) + shares.band * band;
    }

    /// Filters 8 frames without a jump, because each one takes as long as four
    /// multiplications. Returns the shares for the next frame.
    #[expect(
        clippy::inline_always,
        reason = "the frames are computed in registers, which a call would save and load"
    )]
    #[inline(always)]
    fn process_eight(
        &self,
        state: &mut State,
        samples: &mut [f32; 8],
        mut shares: Shares,
        motion: &impl Motion,
    ) -> Shares {
        let mut advance = |sample| {
            self.advance(state, sample, shares);
            shares = motion.next(shares);
        };
        let [first, second, third, fourth, fifth, sixth, seventh, eighth] = samples;
        advance(first);
        advance(second);
        advance(third);
        advance(fourth);
        advance(fifth);
        advance(sixth);
        advance(seventh);
        advance(eighth);
        shares
    }

    #[inline]
    fn process(&self, state: &mut State, samples: &mut [f32], motion: &impl Motion, later: u16) {
        let mut local = *state;
        let mut shares = motion.start(self.shares);
        for _ in samples.len() + usize::from(later)..GROUP.into() {
            shares = motion.next(shares);
        }
        let (eights, rest) = samples.as_chunks_mut();
        for eight in eights {
            shares = self.process_eight(&mut local, eight, shares, motion);
        }
        for sample in rest {
            self.advance(&mut local, sample, shares);
            shares = motion.next(shares);
        }
        *state = local;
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
