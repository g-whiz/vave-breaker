use vave_dsp::{
    Frequency,
    drums::{Amount, FallTime, Hold, Shift, Sweep, clap, kick, metal, snare},
    exp2,
    fm::{Feedback, Index, Ratio},
};
use vave_mod::{Curve, ParameterIndex, Place, Sum, TrackModulation, VoiceIndex};

use crate::tables::{
    PITCH, SHARE,
    kit::{HIT_PARAMETERS, HITS, stored_value},
    models::{BURST_DECAY, HOLD, METAL_DECAY, SPACING, SWELL_TIME},
};

/// The numbers of the parameters of a hit. A drum model gives most of them another meaning.
pub(super) mod number {
    pub(in super::super) const SAMPLE: u8 = 0;
    pub(super) const SAMPLE_LEVEL: u8 = 1;
    pub(super) const SAMPLE_PITCH: u8 = 2;
    pub(super) const TONE_LEVEL: u8 = 3;
    pub(super) const TONE_FREQUENCY: u8 = 4;
    pub(super) const SWEEP: u8 = 5;
    pub(super) const SWEEP_TIME: u8 = 6;
    pub(super) const RATIO: u8 = 7;
    pub(super) const INDEX: u8 = 8;
    pub(super) const DECAY: u8 = 9;
    pub(in super::super) const LEVEL: u8 = 10;
    pub(in super::super) const PAN: u8 = 11;
    pub(super) const SAMPLE_DECAY: u8 = 12;
    pub(super) const FEEDBACK: u8 = 13;
    pub(in super::super) const CHOKE: u8 = 14;
}

/// Makes a parameter of a kernel from a value and the name of its getter. A value outside the
/// range counts as the nearer end, and one that is not a number as the lower end.
macro_rules! limited {
    ($name:ident, $getter:ident, $value:expr) => {{
        let value: f32 = $value;
        $name::new(value).unwrap_or(if value > $name::MAX.$getter() {
            $name::MAX
        } else {
            $name::MIN
        })
    }};
}

pub(super) use limited;

/// The place of `Pitch`, which follows the parameters of all hits.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a kit has at most 128 parameters"
)]
const PITCH_PLACE: u16 = (HITS * HIT_PARAMETERS) as u16;

/// The parameters of a kit in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Parameters<'a> {
    modulation: &'a TrackModulation,
    /// Those of all hits, in the order of the table of the kit.
    hits: &'a [[f32; HIT_PARAMETERS]; HITS],
    pitch: Option<ParameterIndex>,
}

const SILENT: [f32; HIT_PARAMETERS] = [0.0; HIT_PARAMETERS];

impl<'a> Parameters<'a> {
    pub(super) fn new(modulation: &'a TrackModulation) -> Self {
        let patch = modulation.patch();
        let first = patch.parameter(Place::Instrument, 0);
        let values =
            first.and_then(|first| modulation.track_values::<{ HITS * HIT_PARAMETERS }>(first));
        Self {
            modulation,
            hits: values
                .and_then(|values| values.as_chunks().0.first_chunk())
                .unwrap_or(&[SILENT; HITS]),
            pitch: first.and_then(|first| ParameterIndex::new(first.number() + PITCH_PLACE).ok()),
        }
    }

    /// Returns the parameters of the hit that `voice` plays.
    pub(super) fn of_hit(&self, hit: u8, voice: VoiceIndex) -> HitParameters<'a> {
        HitParameters {
            values: self.hits.get(usize::from(hit)).unwrap_or(&SILENT),
            pitch: self
                .pitch
                .map_or(0.0, |index| self.modulation.voice_value(index, voice)),
        }
    }
}

/// The parameters of a hit in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct HitParameters<'a> {
    values: &'a [f32; HIT_PARAMETERS],
    pitch: f32,
}

impl HitParameters<'_> {
    #[inline]
    pub(super) fn value(&self, number: u8) -> f32 {
        let value = self.values.get(usize::from(number));
        value.copied().unwrap_or_default()
    }

    /// Returns the entry of a list that a parameter selects.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a list has at most 128 names"
    )]
    pub(super) fn choice(&self, number: u8) -> u8 {
        self.value(number) as u8
    }

    /// Returns `Pitch` in semitones.
    pub(super) const fn pitch(&self) -> f32 {
        self.pitch
    }

    /// Returns the value that `curve` gives for the stored value of a parameter whose own
    /// curve is another one.
    fn through(&self, number: u8, curve: Curve) -> f32 {
        curve.apply(Sum::new(stored_value(number, self.value(number))))
    }

    fn amount(&self, number: u8) -> Amount {
        limited!(Amount, value, self.value(number))
    }

    fn share(&self, number: u8) -> Amount {
        limited!(Amount, value, self.through(number, SHARE))
    }

    fn fall(&self, number: u8) -> FallTime {
        limited!(FallTime, seconds, self.value(number))
    }

    fn metal_fall(&self, number: u8) -> FallTime {
        limited!(FallTime, seconds, METAL_DECAY * self.value(number))
    }

    /// Returns the place of a filter that `pitch` moves with everything else.
    fn tone(&self, pitch: f32) -> Shift {
        limited!(Shift, semitones, self.value(number::SAMPLE_PITCH) + pitch)
    }

    fn low_cut(&self, pitch: f32) -> Shift {
        let shift = self.through(number::TONE_FREQUENCY, PITCH);
        limited!(Shift, semitones, shift + pitch)
    }

    /// Returns `Tone freq`, moved by `semitones`.
    fn frequency(&self, semitones: f32) -> Frequency {
        let hertz = self.value(number::TONE_FREQUENCY) * exp2(semitones * (1.0 / 12.0));
        limited!(Frequency, hertz, hertz)
    }

    fn ratio(&self) -> Ratio {
        limited!(Ratio, value, self.value(number::RATIO))
    }

    pub(super) fn kick(&self, pitch: f32) -> kick::Settings {
        kick::Settings {
            level: self.amount(number::TONE_LEVEL),
            frequency: self.frequency(pitch),
            sweep: limited!(Sweep, semitones, self.value(number::SWEEP)),
            sweep_time: self.fall(number::SWEEP_TIME),
            hold: limited!(Hold, seconds, self.through(number::RATIO, HOLD)),
            decay: self.fall(number::DECAY),
            drive: self.amount(number::FEEDBACK),
            click: self.amount(number::SAMPLE_LEVEL),
            click_tone: self.tone(pitch),
            click_noise: self.share(number::INDEX),
            click_decay: self.fall(number::SAMPLE_DECAY),
        }
    }

    pub(super) fn snare(&self, pitch: f32) -> snare::Settings {
        snare::Settings {
            level: self.amount(number::TONE_LEVEL),
            frequency: self.frequency(pitch),
            ratio: self.ratio(),
            balance: self.share(number::INDEX),
            sweep: limited!(Sweep, semitones, self.value(number::SWEEP)),
            sweep_time: self.fall(number::SWEEP_TIME),
            decay: self.fall(number::DECAY),
            drive: self.amount(number::FEEDBACK),
            noise: self.amount(number::SAMPLE_LEVEL),
            noise_tone: self.tone(pitch),
            noise_decay: self.fall(number::SAMPLE_DECAY),
        }
    }

    pub(super) fn metal(&self, pitch: f32) -> metal::Settings {
        metal::Settings {
            level: self.amount(number::TONE_LEVEL),
            decay: self.metal_fall(number::DECAY),
            second: self.amount(number::SAMPLE_LEVEL),
            second_decay: self.metal_fall(number::SAMPLE_DECAY),
            tone: self.tone(pitch),
            low_cut: self.low_cut(pitch),
            bite: self.share(number::RATIO),
            attack: self.share(number::INDEX),
            attack_time: self.fall(number::SWEEP_TIME),
            swell: self.share(number::SWEEP),
            swell_time: limited!(
                FallTime,
                seconds,
                self.through(number::FEEDBACK, SWELL_TIME)
            ),
        }
    }

    pub(super) fn clap(&self, pitch: f32) -> clap::Settings {
        use clap::{BurstDecay, Spacing};

        clap::Settings {
            level: self.amount(number::TONE_LEVEL),
            spacing: limited!(Spacing, seconds, self.through(number::SWEEP, SPACING)),
            decay: limited!(BurstDecay, seconds, BURST_DECAY * self.value(number::DECAY)),
            tail: self.amount(number::SAMPLE_LEVEL),
            tail_decay: self.fall(number::SAMPLE_DECAY),
            tone: self.tone(pitch),
            low_cut: self.low_cut(pitch),
        }
    }

    pub(super) fn parts(&self, pitch: f32) -> PartValues {
        PartValues {
            levels: [number::TONE_LEVEL, number::SAMPLE_LEVEL].map(|number| self.value(number)),
            decays: [number::DECAY, number::SAMPLE_DECAY].map(|number| self.value(number)),
            sample_pitch: self.value(number::SAMPLE_PITCH) + pitch,
            frequency: self.value(number::TONE_FREQUENCY),
            pitch,
            sweep: self.value(number::SWEEP),
            sweep_time: self.value(number::SWEEP_TIME),
            ratio: self.ratio(),
            index: limited!(Index, radians, self.value(number::INDEX)),
            feedback: limited!(Feedback, radians, self.value(number::FEEDBACK)),
        }
    }
}

/// The parameters of a hit without a drum model. Each pair is for the tone and for the
/// recording or the noise.
#[derive(Clone, Copy, Debug)]
pub(super) struct PartValues {
    pub(super) levels: [f32; 2],
    pub(super) decays: [f32; 2],
    /// The interval of the recording, or the brightness of the noise, in semitones.
    pub(super) sample_pitch: f32,
    /// The frequency of the tone in hertz, at the end of its sweep and before `pitch`.
    pub(super) frequency: f32,
    pub(super) pitch: f32,
    pub(super) sweep: f32,
    pub(super) sweep_time: f32,
    pub(super) ratio: Ratio,
    pub(super) index: Index,
    pub(super) feedback: Feedback,
}
