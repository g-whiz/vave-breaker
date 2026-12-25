//! Noise for drum sounds, and its parameter.

use core::f32::consts::PI;

use crate::{
    SAMPLE_RATE, TICK_FRAMES, exp2,
    filter::{Cutoff, Filter, Output, Resonance},
    parameter::parameter,
    ramp::Ramps,
    tan,
};

parameter! {
    /// The interval from 3,000 Hz to the centre of a noise, from -32 to 32 semitones.
    ///
    /// It sets how bright the noise sounds. The centre lies between 472 and 19,049 Hz.
    Brightness as semitones from -32.0 to 32.0
}

/// The centre of the noise at a brightness of 0, in hertz.
const CENTRE: f32 = 3000.0;

/// The quality factor Q of the filter.
const RESONANCE: f32 = 0.7;

/// The root mean square of the noise, which is -12 dBFS.
const LEVEL: f32 = 0.251_188_64;

/// A source of random samples around one frequency, for snares, hi-hats, and other
/// drum sounds.
///
/// A band-pass filter shapes white noise, which has equal energy at all frequencies.
/// The filter takes away the more, the further a frequency lies from the centre, and
/// removes the DC offset. The root mean square is -12 dBFS at every [`Brightness`], and
/// single samples reach up to 3 dB above the full scale.
///
/// The same seed gives the same samples, and every other seed gives different ones.
/// Every seed is allowed, and nearby seeds sound no more alike than distant ones.
///
/// # Examples
///
/// ```
/// use vave_dsp::noise::{Brightness, Noise};
///
/// let mut noise = Noise::new(1, Brightness::new(0.0)?);
/// let mut block = [0.0; 128];
/// noise.render(&mut block);
///
/// noise.set(Brightness::new(12.0)?);
/// noise.render(&mut block);
/// assert!(block.iter().any(|sample| *sample != 0.0));
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Noise {
    random: Random,
    brightness: Brightness,
    /// The tangent of half the angle that the centre turns in one sample. It moves in
    /// the same groups of frames as the one in the filter.
    angle: Ramps<1, TICK_FRAMES>,
    /// The factor from a random word to a sample ahead of the filter, for `angle`.
    gain: f32,
    filter: Filter,
}

impl Noise {
    /// Creates a noise at the start of the samples that belong to `seed`.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn new(seed: u32, brightness: Brightness) -> Self {
        let centre = centre(brightness);
        let angle = angle(centre);
        Self {
            random: Random::new(seed),
            brightness,
            angle: Ramps::new([angle]),
            gain: gain(angle),
            filter: Filter::new(Output::Band, centre, resonance()),
        }
    }

    /// Changes the brightness and goes on with the random samples.
    ///
    /// The filter moves there over the next [`TICK_FRAMES`] frames, so that the change
    /// does not click. A large step down raises the level for about 1 ms, by up to 6 dB.
    /// The function is safe to call in the audio path.
    pub fn set(&mut self, brightness: Brightness) {
        if brightness == self.brightness {
            return;
        }
        self.brightness = brightness;
        let centre = centre(brightness);
        self.angle.set_target([angle(centre)]);
        self.filter.set(Output::Band, centre, resonance());
    }

    /// Writes the next samples over `output`.
    ///
    /// The function is safe to call in the audio path.
    pub fn render(&mut self, output: &mut [f32]) {
        let (moving, resting) = output.split_at_mut(self.angle.moving_frames(output.len()));
        let mut rest = moving;
        while !rest.is_empty() {
            let (frames, [angle]) = self.angle.advance_group(rest.len());
            self.gain = gain(angle);
            let (group, others) = rest.split_at_mut(frames);
            self.random.fill(group, self.gain);
            rest = others;
        }
        self.random.fill(resting, self.gain);
        self.filter.process_mono(output);
    }
}

fn centre(brightness: Brightness) -> Cutoff {
    Cutoff::new(CENTRE * exp2(brightness.semitones() * (1.0 / 12.0))).unwrap_or(Cutoff::MAX)
}

fn resonance() -> Resonance {
    Resonance::new(RESONANCE).unwrap_or(Resonance::MIN)
}

/// Returns the tangent of half the angle that `centre` turns in one sample.
fn angle(centre: Cutoff) -> f32 {
    tan(PI * centre.hertz() / SAMPLE_RATE)
}

/// Returns the factor that gives a random word the root mean square [`LEVEL`] after the
/// filter.
///
/// The band-pass filter keeps the part 1 / (1 + Q (a + 1 / a)) of the power of white
/// noise, where a is `angle`. The mean square of numbers that are spread evenly from -1
/// to 1 is 1/3.
fn gain(angle: f32) -> f32 {
    const ROOT_OF_3: f32 = 1.732_050_8;
    const WORD: f32 = 1.0 / 2_147_483_648.0;
    let loss = 1.0 + RESONANCE * (angle + 1.0 / angle);
    WORD * LEVEL * ROOT_OF_3 * square_root(loss)
}

/// Returns the square root of `x`, a normal number above 0.
///
/// Half the exponent gives a first value that is off by at most 6.1%. Two steps of the
/// method of Newton bring the error below `0.000_002`, at less cost than a logarithm.
fn square_root(x: f32) -> f32 {
    const HALF_OF_ONE: u32 = 1.0_f32.to_bits() / 2;
    let first = f32::from_bits(x.to_bits() / 2 + HALF_OF_ONE);
    let twice_the_second = first + x / first;
    0.25 * twice_the_second + x / twice_the_second
}

/// A linear congruential generator, which visits all 2 to the power of 32 words before
/// it repeats, after 27 hours.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Random(u32);

impl Random {
    /// Starts at a place that is mixed from `seed`, because the first samples of nearby
    /// places are alike. The mixing gives each seed a place of its own.
    pub(crate) const fn new(seed: u32) -> Self {
        let word = (seed ^ seed >> 16).wrapping_mul(0x85eb_ca6b);
        let word = (word ^ word >> 13).wrapping_mul(0xc2b2_ae35);
        Self(word ^ word >> 16)
    }

    /// Fills `output` with random words, each multiplied by `gain`.
    #[inline]
    pub(crate) fn fill(&mut self, output: &mut [f32], gain: f32) {
        let mut random = *self;
        let mut sample = || random.advance() * gain;
        let (groups, rest) = output.as_chunks_mut::<4>();
        for [first, second, third, fourth] in groups {
            *first = sample();
            *second = sample();
            *third = sample();
            *fourth = sample();
        }
        for output in rest {
            *output = sample();
        }
        *self = random;
    }

    /// Moves to the next word and returns a number from 0 to below `limit`, or 0 for a
    /// limit of 0.
    pub(crate) fn below(&mut self, limit: u16) -> usize {
        self.advance();
        ((self.0 >> 16) as usize)
            .checked_rem(limit.into())
            .unwrap_or(0)
    }

    /// Moves to the next word and returns it as a number from -2,147,483,648 to
    /// 2,147,483,648.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a word rounded to 24 bits is as fine as the output"
    )]
    #[inline]
    pub(crate) fn advance(&mut self) -> f32 {
        self.skip();
        self.0.cast_signed() as f32
    }

    /// Leaves out the next sample.
    #[inline]
    pub(crate) const fn skip(&mut self) {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    }
}
