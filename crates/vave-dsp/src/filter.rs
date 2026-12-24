//! A state-variable filter, which computes a low-pass, a band-pass, and a
//! high-pass output of the second order at once.

use core::{f32::consts::PI, mem};

use crate::{
    SAMPLE_RATE, TICK_FRAMES,
    gain::{FADE_SHAPE, POINT_FRAMES},
    parameter::parameter,
    ramp::Ramps,
    tan,
};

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
    output: OutputFade,
    states: [[f32; 2]; 2],
}

impl Filter {
    /// Creates a filter at rest.
    #[must_use]
    pub fn new(output: Output, cutoff: Cutoff, resonance: Resonance) -> Self {
        Self {
            shape: Ramps::new(shape(cutoff, resonance)),
            output: OutputFade::new(output),
            states: [[0.0; 2]; 2],
        }
    }

    /// Changes the parameters and keeps the sound that is in the filter.
    ///
    /// The cutoff and the resonance move in a straight line over the next
    /// [`TICK_FRAMES`] frames. A change of the output fades from one to the other over
    /// [`Crossfade::FRAMES`](crate::Crossfade::FRAMES) frames. Another change during this
    /// time waits until it is over, and then only the newest one counts. None of this
    /// clicks. The function is safe to call in the audio path.
    pub fn set(&mut self, output: Output, cutoff: Cutoff, resonance: Resonance) {
        self.shape.set_target(shape(cutoff, resonance));
        self.output.wanted = output;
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

    /// Filters `frames` frames of the first channels.
    fn run<const CHANNELS: usize>(&mut self, frames: usize, mut channels: [&mut [f32]; CHANNELS]) {
        let mut resting = frames;
        loop {
            let fading = self.output.moving_frames(resting);
            if fading == 0 {
                break;
            }
            let line = self.output.old_share.line();
            let (new, old) = (self.output.new, self.output.old);
            self.run_with(fading, &mut channels, |frame| {
                let mut line = line.after(frame);
                move |input, low, band| {
                    let [old_share] = line.advance();
                    let new = pick(new, input, low, band);
                    new + old_share * (pick(old, input, low, band) - new)
                }
            });
            self.output.old_share.skip(fading);
            resting -= fading;
        }
        match self.output.new {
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

/// A [`Filter`] for one channel and one use, which takes half the memory.
#[derive(Clone, Debug)]
pub(crate) struct Mono {
    shape: Ramps<2, TICK_FRAMES>,
    states: [f32; 2],
}

impl Mono {
    /// Creates a filter at rest.
    pub(crate) fn new(cutoff: Cutoff, resonance: Resonance) -> Self {
        Self {
            shape: Ramps::new(shape(cutoff, resonance)),
            states: [0.0; 2],
        }
    }

    /// Moves to the state in which the filter rests while the input stays at `level`.
    ///
    /// A signal that starts at this level then gives no step at its first sample.
    pub(crate) const fn settle(&mut self, level: f32) {
        self.states = [0.0, level];
    }

    /// Changes the parameters as [`Filter::set`] does.
    pub(crate) fn set(&mut self, cutoff: Cutoff, resonance: Resonance) {
        self.shape.set_target(shape(cutoff, resonance));
    }

    /// Calls `put` for each frame of `output` with the input and the band-pass, which saves
    /// a loop of its own.
    #[inline]
    pub(crate) fn band_into(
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
            let mut states = self.states;
            for (output, sample) in target.iter_mut().zip(group) {
                let [_, band] = coefficients.step(*sample, &mut states);
                put(output, *sample, band);
            }
            self.states = states;
            (input, output) = (later_input, later_output);
        }
    }

    /// Replaces `samples` by their high-pass.
    pub(crate) fn high(&mut self, samples: &mut [f32]) {
        let mut rest = samples;
        while !rest.is_empty() {
            let (count, values) = self.shape.advance_group(rest.len());
            let (group, later) = rest.split_at_mut(count);
            let high = |input, low, band| input - low - band;
            Coefficients::new(values).filter(group, &mut self.states, high);
            rest = later;
        }
    }
}

/// The output of a filter, and the change to it from another one.
#[derive(Clone, Debug)]
struct OutputFade {
    old: Output,
    new: Output,
    /// The output that follows when the change is over.
    wanted: Output,
    /// The number of points of [`FADE_SHAPE`] that have begun.
    points: usize,
    old_share: Ramps<1, POINT_FRAMES>,
}

impl OutputFade {
    const fn new(output: Output) -> Self {
        Self {
            old: output,
            new: output,
            wanted: output,
            points: FADE_SHAPE.len(),
            old_share: Ramps::new([0.0]),
        }
    }

    /// Returns how many of the next `limit` frames belong to one straight part of a change,
    /// or 0 without a change. It starts the next part or the next change if one is due.
    fn moving_frames(&mut self, limit: usize) -> usize {
        let moving = self.old_share.moving_frames(limit);
        if moving > 0 || limit == 0 {
            return moving;
        }
        if self.points >= FADE_SHAPE.len() {
            if self.wanted == self.new {
                return 0;
            }
            *self = Self {
                old: self.new,
                new: self.wanted,
                wanted: self.wanted,
                points: 0,
                old_share: Ramps::new([1.0]),
            };
        }
        if let Some(share) = FADE_SHAPE.get(self.points) {
            self.old_share.set_target([*share]);
            self.points += 1;
        }
        self.old_share.moving_frames(limit)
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

/// Returns the sample of `output`. The high-pass is the input without the other two.
#[inline]
fn pick(output: Output, input: f32, low: f32, band: f32) -> f32 {
    match output {
        Output::Low => low,
        Output::Band => band,
        Output::High => input - low - band,
    }
}
