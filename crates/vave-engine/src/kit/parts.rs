use core::mem;

use vave_dsp::{
    Frequency, SAMPLE_RATE, StereoGain, TICK_FRAMES, decoder,
    decoder::Speed,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    exp2,
    fm::FmPair,
    noise::{Brightness, Noise},
    three_bit,
};

use super::settings::PartValues;
use crate::{
    Recording, RecordingError, SampleFormat, TickBuffer, overload::costs::VoiceKind,
    tables::kit::NOISE,
};

const TICK: usize = TICK_FRAMES as usize;

/// A hit without a drum model: a tone, and a recording or noise.
#[derive(Clone, Debug)]
pub(super) struct Parts {
    tone: FmPair,
    /// The part of the sweep that is left, from 1 to 0.
    sweep: f32,
    /// The octaves that this part falls in a frame.
    sweep_rate: f32,
    sample: Sample,
    /// The envelopes of the tone and of the sample.
    envelopes: [Envelope; 2],
    /// The levels of both, of which the tone takes the left one.
    gains: StereoGain,
    /// The distance of the tone from its frequency in the last tick, in semitones.
    semitones: f32,
    /// The parameters of the last tick that had some.
    values: PartValues,
}

/// What a hit plays besides its tone.
#[derive(Clone, Debug)]
enum Sample {
    Nothing,
    Noise(Noise),
    /// A decoder, and the sample rate of its recording from which its speed comes.
    ThreeBit(three_bit::Decoder, f32),
    FourBit(decoder::Decoder, f32),
}

/// Finds the recording of an entry of `Sample`.
fn recording<'a>(recordings: &'a [Recording<'a>], entry: u8) -> Option<&'a Recording<'a>> {
    recordings.get(usize::from(entry.checked_sub(1)?))
}

fn speed(sample_rate: f32, semitones: f32) -> Speed {
    let factor = exp2(semitones * (1.0 / 12.0));
    Speed::limited(sample_rate / SAMPLE_RATE * factor)
}

/// Returns the speed for `recording` if the interval or the sample rate has changed, and
/// stores the new rate.
#[expect(
    clippy::float_cmp,
    reason = "a value that differs at all needs a conversion"
)]
fn new_speed(
    sample_rate: &mut f32,
    recording: Option<&Recording<'_>>,
    semitones: f32,
    has_moved: bool,
) -> Option<Speed> {
    let new_rate = recording?.sample_rate();
    let old_rate = mem::replace(sample_rate, new_rate);
    (has_moved || new_rate != old_rate).then(|| speed(new_rate, semitones))
}

fn brightness(semitones: f32) -> Brightness {
    Brightness::limited(semitones)
}

/// Returns an envelope that starts at 1, because a scale that is not finite ends its attack.
fn falling(seconds: f32) -> Envelope {
    let decay = Decay::limited(seconds);
    let mut envelope = Envelope::new(Attack::MIN, decay, Sustain::MIN, Release::MIN);
    envelope.start();
    envelope.scale(f32::INFINITY);
    envelope
}

/// Returns the octaves that a fall by 60 dB in `seconds` takes in a frame. Times below that of
/// the shortest decay count as that one.
fn rate(seconds: f32) -> f32 {
    const OCTAVES: f32 = 9.965_784;
    OCTAVES / (seconds.max(Decay::MIN.seconds()) * SAMPLE_RATE)
}

impl Parts {
    /// Starts a hit with an entry of `Sample` that is no drum model. `seed` belongs to the
    /// noise.
    pub(super) fn new(
        entry: u8,
        seed: u32,
        values: &PartValues,
        recordings: &[Recording<'_>],
    ) -> Self {
        let sample = if entry == NOISE {
            Sample::Noise(Noise::new(seed, brightness(values.sample_pitch)))
        } else if let Some(recording) = recording(recordings, entry) {
            let sample_rate = recording.sample_rate();
            let start_speed = speed(sample_rate, values.sample_pitch);
            match recording.format() {
                SampleFormat::ThreeBit => {
                    Sample::ThreeBit(three_bit::Decoder::new(start_speed), sample_rate)
                }
                SampleFormat::FourBit => {
                    Sample::FourBit(decoder::Decoder::new(start_speed), sample_rate)
                }
            }
        } else {
            Sample::Nothing
        };
        let [tone_level, sample_level] = values.levels;
        let semitones = semitones(values, 1.0);
        let frequency = frequency(values, semitones);
        Self {
            tone: FmPair::new(frequency, values.ratio, values.index, values.feedback),
            sweep: 1.0,
            sweep_rate: rate(values.sweep_time),
            sample,
            envelopes: values.decays.map(falling),
            gains: StereoGain::new(tone_level, sample_level),
            semitones,
            values: *values,
        }
    }

    /// Moves to the parameters of a tick.
    #[expect(
        clippy::float_cmp,
        reason = "a value that differs at all needs a conversion"
    )]
    pub(super) fn set(&mut self, entry: u8, values: &PartValues, recordings: &[Recording<'_>]) {
        let old = mem::replace(&mut self.values, *values);
        self.semitones = semitones(values, self.sweep);
        self.tune();
        if values.sweep_time != old.sweep_time {
            self.sweep_rate = rate(values.sweep_time);
        }
        for (envelope, seconds) in self.envelopes.iter_mut().zip(values.decays) {
            let decay = Decay::limited(seconds);
            envelope.set(Attack::MIN, decay, Sustain::MIN, Release::MIN);
        }
        let [tone_level, sample_level] = values.levels;
        self.gains.set(tone_level, sample_level);
        let semitones = values.sample_pitch;
        let has_moved = semitones != old.sample_pitch;
        match &mut self.sample {
            Sample::Nothing => {}
            Sample::Noise(noise) => {
                if has_moved {
                    noise.set(brightness(semitones));
                }
            }
            Sample::ThreeBit(decoder, sample_rate) => {
                let recording = recording(recordings, entry);
                if let Some(speed) = new_speed(sample_rate, recording, semitones, has_moved) {
                    decoder.set(speed);
                }
            }
            Sample::FourBit(decoder, sample_rate) => {
                let recording = recording(recordings, entry);
                if let Some(speed) = new_speed(sample_rate, recording, semitones, has_moved) {
                    decoder.set(speed);
                }
            }
        }
    }

    /// Moves the tone along its sweep in a tick without new parameters.
    #[expect(
        clippy::float_cmp,
        reason = "a value that differs at all needs a conversion"
    )]
    pub(super) fn go_on(&mut self) {
        let semitones = semitones(&self.values, self.sweep);
        if semitones != self.semitones {
            self.semitones = semitones;
            self.tune();
        }
    }

    fn tune(&mut self) {
        let values = &self.values;
        let frequency = frequency(values, self.semitones);
        self.tone
            .set(frequency, values.ratio, values.index, values.feedback);
    }

    /// Writes the next frames over `output`, which has at most those of a tick. `memory` may
    /// hold anything before and after.
    ///
    /// # Errors
    ///
    /// The recording cannot be played, and the hit goes on without it.
    pub(super) fn render(
        &mut self,
        entry: u8,
        recordings: &[Recording<'_>],
        memory: &mut TickBuffer,
        output: &mut [f32],
    ) -> Result<(), RecordingError> {
        let (samples, _) = memory.split_at_mut(output.len().min(TICK));
        let result = self.render_sample(entry, recordings, samples);
        if result.is_err() {
            self.sample = Sample::Nothing;
        }
        let [tone_envelope, sample_envelope] = &mut self.envelopes;
        if tone_envelope.is_finished() {
            output.fill(0.0);
        } else {
            self.tone.render(output);
            tone_envelope.process(output);
        }
        sample_envelope.process(samples);
        self.gains.mix(output, samples);
        self.sweep *= exp2(-self.sweep_rate * frames(output.len()));
        result
    }

    fn render_sample(
        &mut self,
        entry: u8,
        recordings: &[Recording<'_>],
        output: &mut [f32],
    ) -> Result<(), RecordingError> {
        let recording = recording(recordings, entry).ok_or(RecordingError::Format);
        let has_played = match &mut self.sample {
            Sample::Nothing => {
                output.fill(0.0);
                false
            }
            Sample::Noise(noise) => {
                noise.render(output);
                false
            }
            Sample::ThreeBit(decoder, _) => {
                let recording = recording?;
                recording.render_three_bit(decoder, output)?;
                recording.has_played(decoder)
            }
            Sample::FourBit(decoder, _) => {
                let recording = recording?;
                recording.render_four_bit(decoder, output)?;
                recording.has_played_four_bit(decoder)
            }
        };
        if has_played {
            self.sample = Sample::Nothing;
        }
        Ok(())
    }

    const fn plays_a_sample(&self) -> bool {
        !matches!(self.sample, Sample::Nothing)
    }

    /// Returns whether the hit lacks the recording that `entry` names.
    pub(super) const fn lacks_recording(&self, entry: u8) -> bool {
        entry != 0 && !self.plays_a_sample()
    }

    /// Returns what the hit plays now. A recording that is over or missing leaves its tone.
    pub(super) const fn kind(&self) -> VoiceKind {
        match self.sample {
            Sample::Nothing => VoiceKind::Tone,
            Sample::Noise(_) => VoiceKind::Noise,
            Sample::ThreeBit(_, _) => VoiceKind::Recording,
            Sample::FourBit(_, _) => VoiceKind::LargeRecording,
        }
    }

    /// Returns the sum of what the envelopes and the levels give to both parts.
    pub(super) fn level(&self) -> f32 {
        let [tone, sample] = &self.envelopes;
        let [tone_level, sample_level] = self.values.levels;
        let sample = if self.plays_a_sample() {
            sample.level() * sample_level
        } else {
            0.0
        };
        tone.level() * tone_level + sample
    }

    pub(super) const fn is_finished(&self) -> bool {
        let [tone, sample] = &self.envelopes;
        tone.is_finished() && (sample.is_finished() || !self.plays_a_sample())
    }
}

/// Returns the distance of the tone from its frequency where `sweep` is left of its sweep.
fn semitones(values: &PartValues, sweep: f32) -> f32 {
    values.sweep * sweep + values.pitch
}

fn frequency(values: &PartValues, semitones: f32) -> Frequency {
    let hertz = values.frequency * exp2(semitones * (1.0 / 12.0));
    Frequency::limited(hertz)
}

#[expect(clippy::cast_precision_loss, reason = "a tick has few frames")]
const fn frames(count: usize) -> f32 {
    count as f32
}
