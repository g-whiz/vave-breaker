//! A state-variable filter, which computes a low-pass, a band-pass, and a
//! high-pass output of the second order at once.

use core::{f32::consts::PI, mem};

use crate::{SAMPLE_RATE, TICK_FRAMES, parameter::parameter, ramp::Ramps, tan};

parameter! {
    /// The frequency at which a filter starts to act, from 20 to 20,000 Hz.
    Cutoff as hertz from 20.0 to 20_000.0
}

parameter! {
    /// The quality factor Q of a filter, from 0.5 to 40, without a unit.
    ///
    /// At 0.5 the filter does not ring. A high value emphasizes the frequencies
    /// around the cutoff, where the low-pass and the high-pass gain is Q.
    Resonance as value from 0.5 to 40.0
}

/// The output that a filter gives.
#[expect(
    clippy::exhaustive_enums,
    reason = "the structure of the filter has exactly these outputs"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// The frequencies below the cutoff.
    Low,
    /// The frequencies around the cutoff, with a gain of 1 at the cutoff itself.
    Band,
    /// The frequencies above the cutoff.
    High,
}

/// A stereo filter of the second order, with 12 dB per octave on each side that
/// it attenuates.
///
/// It integrates with the trapezoidal rule. The gain at the cutoff is therefore
/// exact, and the frequencies above it are pressed together towards half the
/// [sample rate](SAMPLE_RATE), where the low-pass and the band-pass reach zero.
/// The filter stays stable while its parameters move, however fast.
///
/// # Examples
///
/// ```
/// use vave_dsp::filter::{Cutoff, Filter, Output, Resonance};
///
/// let (cutoff, resonance) = (Cutoff::new(1000.0)?, Resonance::new(0.7)?);
/// let mut filter = Filter::new(Output::Low, cutoff, resonance);
/// let (mut left, mut right) = ([1.0; 128], [0.0; 128]);
/// filter.process(&mut left, &mut right);
/// assert!(left[0] < 0.01 && left[127] > 0.95);
/// assert_eq!(right, [0.0; 128]);
/// # Ok::<(), vave_dsp::RangeError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Filter {
    /// The tangent of half the angle that the cutoff turns in one sample, and the
    /// damping 1/Q.
    shape: Ramps<2, TICK_FRAMES>,
    /// The shares of the input, the low-pass, and the band-pass in the output.
    mix: Ramps<3, TICK_FRAMES>,
    states: [[f32; 2]; 2],
}

impl Filter {
    /// Creates a filter at rest.
    #[must_use]
    pub fn new(output: Output, cutoff: Cutoff, resonance: Resonance) -> Self {
        Self {
            shape: Ramps::new(shape(cutoff, resonance)),
            mix: Ramps::new(mix(output)),
            states: [[0.0; 2]; 2],
        }
    }

    /// Changes the parameters and keeps the sound that is in the filter.
    ///
    /// The filter moves to them in a straight line over the next
    /// [`TICK_FRAMES`] frames, so that the change does not click. A change of the output
    /// fades from one to the other. The function is safe to call in the audio path.
    pub fn set(&mut self, output: Output, cutoff: Cutoff, resonance: Resonance) {
        self.shape.set_target(shape(cutoff, resonance));
        self.mix.set_target(mix(output));
    }

    /// Filters one slice of each channel in place.
    ///
    /// The slices have the same length, and the frames that only one of them has
    /// stay as they are. The samples have to be finite. The function is safe to
    /// call in the audio path.
    ///
    /// It costs one division for the whole slice at rest, and one for every 8 frames
    /// while the cutoff or the resonance moves.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(right.len());
        let (left, _) = left.split_at_mut(frames);
        let (right, _) = right.split_at_mut(frames);
        self.run(frames, [left, right]);
    }

    /// Filters a signal of one channel in place, at half the cost of
    /// [`process`](Self::process).
    ///
    /// The result is that of the left channel, whose sound the filter keeps. The
    /// samples have to be finite. The function is safe to call in the audio path.
    pub fn process_mono(&mut self, samples: &mut [f32]) {
        self.run(samples.len(), [samples]);
    }

    /// Filters one channel like a band-pass, whatever the output of the filter is. `put`
    /// gets each frame of `output` with the input and the band-pass, which saves a loop
    /// of its own.
    #[inline]
    pub(crate) fn process_band_into(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        mut put: impl FnMut(&mut f32, f32, f32),
    ) {
        let (mut input, mut output) = (input, output);
        while !input.is_empty() && !output.is_empty() {
            let wanted = input.len().min(output.len());
            let (count, values) = self.shape.advance_group(wanted);
            let (group, later_input) = input.split_at(count);
            let (target, later_output) = output.split_at_mut(count);
            let coefficients = Coefficients::new(values);
            let mut states = self.states[0];
            for (output, sample) in target.iter_mut().zip(group) {
                let [_, band] = coefficients.step(*sample, &mut states);
                put(output, *sample, band);
            }
            self.states[0] = states;
            (input, output) = (later_input, later_output);
        }
    }

    /// Filters `frames` frames of the first channels.
    fn run<const CHANNELS: usize>(&mut self, frames: usize, mut channels: [&mut [f32]; CHANNELS]) {
        let fading = self.mix.moving_frames(frames);
        if fading > 0 {
            let line = self.mix.line();
            self.run_with(fading, &mut channels, |frame| {
                let mut line = line.after(frame);
                move |input, low, band| {
                    let [input_share, low_share, band_share] = line.advance();
                    input_share * input + low_share * low + band_share * band
                }
            });
            self.mix.skip(fading);
        }
        let resting = frames - fading;
        match output_of(self.mix.values()) {
            Output::Low => self.run_with(resting, &mut channels, |_| |_, low, _| low),
            Output::Band => self.run_with(resting, &mut channels, |_| |_, _, band| band),
            Output::High => self.run_with(resting, &mut channels, |_| {
                |input, low, band| input - low - band
            }),
        }
    }

    /// Filters the next `frames` frames and takes them out of `channels`. `mix` makes,
    /// for the number of the first frame of a group, the function that turns the input,
    /// the low-pass, and the band-pass of each frame into the output.
    #[inline]
    fn run_with<const CHANNELS: usize, M: FnMut(f32, f32, f32) -> f32>(
        &mut self,
        frames: usize,
        channels: &mut [&mut [f32]; CHANNELS],
        mix: impl Fn(usize) -> M,
    ) {
        let mut done = 0;
        while done < frames {
            let (count, shape) = self.shape.advance_group(frames - done);
            let coefficients = Coefficients::new(shape);
            for (channel, states) in channels.iter_mut().zip(&mut self.states) {
                let (samples, rest) = mem::take(channel).split_at_mut(count);
                *channel = rest;
                coefficients.filter(samples, states, mix(done));
            }
            done += count;
        }
    }
}

struct Coefficients {
    angle: f32,
    damping: f32,
    first: f32,
    second: f32,
}

impl Coefficients {
    fn new([angle, damping]: [f32; 2]) -> Self {
        let first = 1.0 / (1.0 + angle * (angle + damping));
        Self {
            angle,
            damping,
            first,
            second: angle * first,
        }
    }

    /// Filters `samples` of one channel, whose states are those of the band-pass
    /// and of the low-pass. `mix` makes the output from the input, the low-pass, and
    /// the band-pass.
    #[inline]
    fn filter(
        &self,
        samples: &mut [f32],
        states: &mut [f32; 2],
        mut mix: impl FnMut(f32, f32, f32) -> f32,
    ) {
        let (groups, rest) = samples.as_chunks_mut::<4>();
        for [first, second, third, fourth] in groups {
            self.advance(first, states, &mut mix);
            self.advance(second, states, &mut mix);
            self.advance(third, states, &mut mix);
            self.advance(fourth, states, &mut mix);
        }
        for sample in rest {
            self.advance(sample, states, &mut mix);
        }
    }

    #[inline]
    fn advance(
        &self,
        sample: &mut f32,
        states: &mut [f32; 2],
        mut mix: impl FnMut(f32, f32, f32) -> f32,
    ) {
        let [low, band] = self.step(*sample, states);
        *sample = mix(*sample, low, band);
    }

    /// Moves the states by one frame and returns the low-pass and the band-pass.
    #[inline]
    fn step(&self, sample: f32, [band_state, low_state]: &mut [f32; 2]) -> [f32; 2] {
        let band = self.first * *band_state + self.second * (sample - *low_state);
        let low = *low_state + self.angle * band;
        *band_state = 2.0 * band - *band_state;
        *low_state = 2.0 * low - *low_state;
        [low, self.damping * band]
    }
}

fn shape(cutoff: Cutoff, resonance: Resonance) -> [f32; 2] {
    let angle = tan(PI * cutoff.hertz() / SAMPLE_RATE);
    [angle, 1.0 / resonance.value()]
}

/// Returns the shares that make `output`. The high-pass is the input without the
/// other two.
fn mix(output: Output) -> [f32; 3] {
    match output {
        Output::Low => [0.0, 1.0, 0.0],
        Output::Band => [0.0, 0.0, 1.0],
        Output::High => [1.0, -1.0, -1.0],
    }
}

/// Returns the output that the shares of [`mix`] make.
fn output_of([input, low, _]: [f32; 3]) -> Output {
    if input > 0.0 {
        Output::High
    } else if low > 0.0 {
        Output::Low
    } else {
        Output::Band
    }
}
