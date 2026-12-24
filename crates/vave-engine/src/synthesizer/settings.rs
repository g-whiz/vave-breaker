use vave_dsp::{
    SAMPLE_RATE,
    envelope::{Attack, Decay, Release, Sustain},
    filter::{Cutoff, Output, Resonance},
    oscillator::Width,
};
use vave_mod::{TrackModulation, VoiceIndex};

use super::Table;

/// The numbers of the parameters.
pub(super) mod number {
    pub(in super::super) const VOICES: u8 = 14;
    pub(super) const SHAPES: [u8; 2] = [0, 2];
    pub(super) const WIDTHS: [u8; 2] = [1, 3];
    pub(super) const INTERVAL: u8 = 4;
    pub(super) const MIX: u8 = 5;
    pub(super) const PITCH: u8 = 6;
    pub(super) const FILTER: u8 = 7;
    pub(super) const CUTOFF: u8 = 8;
    pub(super) const RESONANCE: u8 = 9;
    pub(super) const ATTACK: u8 = 10;
    pub(super) const DECAY: u8 = 11;
    pub(super) const SUSTAIN: u8 = 12;
    pub(super) const RELEASE: u8 = 13;
    pub(in super::super) const UNISON: u8 = 21;
    pub(super) const RETRIGGER: u8 = 15;
    pub(super) const GLIDE_TIME: u8 = 16;
    pub(super) const GLIDE_CURVE: u8 = 17;
    pub(super) const GLIDE_WHEN: u8 = 18;
    pub(super) const LEVEL: u8 = 19;
    pub(super) const PAN: u8 = 20;
    pub(super) const DETUNE: u8 = 22;
    pub(super) const SPREAD: u8 = 23;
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

/// The course of a glide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GlideCurve {
    Even,
    Settling,
}

/// The parameters that all voices share in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    pub(super) has_pulse: [bool; 2],
    pub(super) output: Output,
    pub(super) attack: Attack,
    pub(super) decay: Decay,
    pub(super) sustain: Sustain,
    pub(super) release: Release,
    pub(super) is_legato: bool,
    /// The part of a glide that passes in a frame, which is infinite for a time of 0.
    pub(super) glide_rate: f32,
    pub(super) glide_curve: GlideCurve,
    pub(super) glides_after_rest: bool,
    /// The distance of the outer voices of a note from its pitch, in semitones.
    pub(super) detune: f32,
    /// The distance of the outer voices of a note from its place, in the unit of the pan.
    pub(super) spread: f32,
}

impl Settings {
    pub(super) fn read(table: &Table, modulation: &TrackModulation) -> Self {
        let value = |number| table.track_value(modulation, number);
        let is_first = |number| value(number) < 0.5;
        Self {
            has_pulse: number::SHAPES.map(|number| !is_first(number)),
            output: if is_first(number::FILTER) {
                Output::Low
            } else if value(number::FILTER) < 1.5 {
                Output::Band
            } else {
                Output::High
            },
            attack: limited!(Attack, seconds, value(number::ATTACK)),
            decay: limited!(Decay, seconds, value(number::DECAY)),
            sustain: limited!(Sustain, value, value(number::SUSTAIN)),
            release: limited!(Release, seconds, value(number::RELEASE)),
            is_legato: !is_first(number::RETRIGGER),
            glide_rate: 1.0 / (value(number::GLIDE_TIME) * SAMPLE_RATE),
            glide_curve: if is_first(number::GLIDE_CURVE) {
                GlideCurve::Even
            } else {
                GlideCurve::Settling
            },
            glides_after_rest: is_first(number::GLIDE_WHEN),
            detune: value(number::DETUNE),
            spread: value(number::SPREAD),
        }
    }
}

/// The parameters of one voice in a tick.
#[derive(Clone, Copy, Debug)]
pub(super) struct Values {
    pub(super) widths: [Width; 2],
    /// The distances of the oscillators from the pitch of the note, in semitones.
    pub(super) intervals: [f32; 2],
    pub(super) mix: f32,
    pub(super) cutoff: Cutoff,
    pub(super) resonance: Resonance,
    pub(super) level: f32,
    pub(super) pan: f32,
}

impl Values {
    pub(super) fn read(table: &Table, modulation: &TrackModulation, voice: VoiceIndex) -> Self {
        let value = |number| table.voice_value(modulation, number, voice);
        let pitch = value(number::PITCH);
        Self {
            widths: number::WIDTHS.map(|number| limited!(Width, value, value(number))),
            intervals: [pitch, pitch + value(number::INTERVAL)],
            mix: value(number::MIX),
            cutoff: limited!(Cutoff, hertz, value(number::CUTOFF)),
            resonance: limited!(Resonance, value, value(number::RESONANCE)),
            level: value(number::LEVEL),
            pan: value(number::PAN),
        }
    }
}
