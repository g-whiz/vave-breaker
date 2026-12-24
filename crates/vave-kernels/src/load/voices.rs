use core::hint::black_box;

use vave_dsp::{
    FadeOut, Frequency, StereoGain,
    decoder::{Decoder, Speed},
    filter::{Cutoff, Filter, Output, Resonance},
    fm::{Feedback, FmPair, Index, Ratio},
    oscillator::{Oscillator, Shape, Width},
};

use super::{TICK_FRAMES, busy::Reading};
use crate::dsp::SAMPLES;

/// The values that a control tick gives to each voice.
#[derive(Clone, Copy, Debug)]
pub(super) struct VoiceValues {
    /// Three frequencies from 20 to 20,000 Hz.
    pub(super) frequencies: [f32; 3],
    /// Three values from -1 to 1. The last one is the pan.
    pub(super) positions: [f32; 3],
    /// A gain from 0 to 1.
    pub(super) level: f32,
}

/// One control tick of one channel.
pub(super) type Slice = [f32; TICK_FRAMES];

/// A source of one channel.
pub(super) trait Voice {
    /// The factor between the samples of the voice and its level.
    const GAIN: f32;

    /// Starts a note.
    fn start(&mut self);

    fn set(&mut self, values: &VoiceValues);

    /// Writes the next frames over `output`.
    fn render(&mut self, output: &mut Slice);
}

/// A voice with its gains in both channels.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mixed<V> {
    voice: V,
    gain: StereoGain,
}

impl<V: Voice> Mixed<V> {
    pub(super) const fn new(voice: V) -> Self {
        Self {
            voice,
            gain: StereoGain::new(0.0, 0.0),
        }
    }

    pub(super) fn start(&mut self) {
        self.voice.start();
    }

    /// Returns the voice as it is, to fade out from its present gains.
    pub(super) fn fading(&self) -> Fading<V>
    where
        V: Clone,
    {
        Fading {
            voice: self.voice.clone(),
            fade: self.gain.fade_out(),
        }
    }

    /// Returns the gains that the voice had in its last frame.
    pub(super) const fn gain(&self) -> &StereoGain {
        &self.gain
    }

    /// Writes the next frames over `output`, and returns the gains with which they go
    /// to both channels.
    pub(super) fn render(&mut self, values: &VoiceValues, output: &mut Slice) -> &mut StereoGain {
        self.voice.set(values);
        self.voice.render(output);
        let [_, _, pan] = values.positions;
        let level = 0.5 * V::GAIN * values.level;
        self.gain.set(level * (1.0 - pan), level * (1.0 + pan));
        &mut self.gain
    }
}

/// A voice that fades out and keeps the parameters that it had.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fading<V> {
    voice: V,
    fade: FadeOut,
}

impl<V: Voice> Fading<V> {
    /// Adds the next frames to both channels. `samples` holds the signal of the
    /// voice afterwards.
    pub(super) fn add_to(&mut self, samples: &mut Slice, left: &mut Slice, right: &mut Slice) {
        self.voice.render(samples);
        self.fade.add(samples, left, right);
    }

    pub(super) const fn is_over(&self) -> bool {
        self.fade.is_over()
    }
}

/// Writes silence for an error, or rather NaN, so that it changes the results.
fn decode(decoder: &mut Decoder, output: &mut Slice) {
    if decoder.render(black_box(&SAMPLES), output).is_err() {
        output.fill(f32::NAN);
    }
}

/// A voice of the sampler.
#[derive(Clone, Debug)]
pub(super) struct Break {
    decoder: Decoder,
    reading: Reading,
}

impl Break {
    pub(super) fn new(reading: Reading) -> Self {
        Self {
            decoder: Decoder::new(Speed::MAX),
            reading,
        }
    }
}

impl Voice for Break {
    const GAIN: f32 = 1.0;

    fn start(&mut self) {
        self.decoder.start_at(black_box(self.reading.start));
    }

    fn set(&mut self, values: &VoiceValues) {
        let speed = self.reading.speed + 0.1 * values.positions[0];
        self.decoder.set(Speed::new(speed).unwrap_or(Speed::MAX));
    }

    fn render(&mut self, output: &mut Slice) {
        decode(&mut self.decoder, output);
    }
}

/// A hit of the drum kit: a sample at its original speed, and a tone.
#[derive(Clone, Debug)]
pub(super) struct Hit {
    transient: Decoder,
    tone: FmPair,
    pitch: f32,
}

impl Hit {
    /// Creates a hit whose tone is `pitch` times as high as its parameter says.
    pub(super) fn new(pitch: f32) -> Self {
        let frequency = Frequency::MIN;
        Self {
            transient: Decoder::new(Speed::MIN),
            tone: FmPair::new(frequency, Ratio::MIN, Index::MIN, Feedback::MIN),
            pitch,
        }
    }
}

impl Voice for Hit {
    const GAIN: f32 = 1.0;

    fn start(&mut self) {
        self.transient.start_at(black_box(0));
    }

    fn set(&mut self, values: &VoiceValues) {
        let speed = 1.0 + 0.1 * values.positions[0];
        self.transient.set(Speed::new(speed).unwrap_or(Speed::MIN));
        self.tone.set(
            Frequency::new(self.pitch * values.frequencies[0]).unwrap_or(Frequency::MIN),
            Ratio::new(2.0 + values.positions[0]).unwrap_or(Ratio::MIN),
            Index::new(1.0 + values.positions[1]).unwrap_or(Index::MIN),
            Feedback::MIN,
        );
    }

    fn render(&mut self, output: &mut Slice) {
        decode(&mut self.transient, output);
        self.tone.add(output);
    }
}

/// A voice of the synthesizer: a saw and a pulse into a low-pass.
#[derive(Clone, Debug)]
pub(super) struct Synth {
    oscillators: [Oscillator; 2],
    width: Width,
    filter: Filter,
}

impl Synth {
    pub(super) fn new() -> Self {
        Self {
            oscillators: [Oscillator::new(Frequency::MIN); 2],
            width: Width::MIN,
            filter: Filter::new(Output::Low, Cutoff::MIN, Resonance::MIN),
        }
    }
}

impl Voice for Synth {
    const GAIN: f32 = 0.5;

    fn start(&mut self) {}

    fn set(&mut self, values: &VoiceValues) {
        let [cutoff, pitches @ ..] = values.frequencies;
        for (oscillator, pitch) in self.oscillators.iter_mut().zip(pitches) {
            oscillator.set(Frequency::new(pitch).unwrap_or(Frequency::MIN));
        }
        self.width = Width::new(0.5 + 0.4 * values.positions[0]).unwrap_or(Width::MIN);
        self.filter.set(
            Output::Low,
            Cutoff::new(cutoff).unwrap_or(Cutoff::MIN),
            Resonance::new(5.0 + 4.0 * values.positions[1]).unwrap_or(Resonance::MIN),
        );
    }

    fn render(&mut self, output: &mut Slice) {
        let [saw, pulse] = &mut self.oscillators;
        saw.render(Shape::Saw, output);
        pulse.add(Shape::Pulse(self.width), output);
        self.filter.process_mono(output);
    }
}
