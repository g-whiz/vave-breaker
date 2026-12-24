use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, NoteValue, Unit};

use super::{
    CUTOFF, FILTER_TYPES, FLAT, ON_OFF, RESONANCE, SHARE, choice, level, pan, pitch, time,
};
use crate::SYNTHESIZER_VOICES;

/// The sampler, which plays chops of recordings.
pub static SAMPLER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(1), &SAMPLER_PARAMETERS);

static SAMPLER_PARAMETERS: [Descriptor; 6] = [
    choice(0, "Speed", &["Keep pitch", "Follow tempo"], 0),
    pitch(1, "Pitch").with_note_value(NoteValue::Engine),
    time(2, "Attack", 0.1, Norm::saturating(3277)),
    time(3, "Release", 1.0, Norm::saturating(5676)),
    level(4, "Level", Norm::ONE).per_voice(),
    pan(5, "Pan").per_voice(),
];

/// The virtual analogue synthesizer, which filters the sum of two oscillators.
pub static SYNTHESIZER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(3), &SYNTHESIZER_PARAMETERS);

static SYNTHESIZER_PARAMETERS: [Descriptor; 24] = [
    choice(0, "Osc 1 shape", SHAPES, 0),
    share(1, "Osc 1 width", WIDTH),
    choice(2, "Osc 2 shape", SHAPES, 0),
    share(3, "Osc 2 width", WIDTH),
    Descriptor::new(4, "Interval", Unit::Semitones, INTERVAL, Norm::HALF).per_voice(),
    share(5, "Mix", SHARE),
    pitch(6, "Pitch").per_voice(),
    choice(7, "Filter", FILTER_TYPES, 0),
    Descriptor::new(8, "Cutoff", Unit::Hertz, CUTOFF, Norm::saturating(21_845))
        .with_note_value(NoteValue::Engine),
    Descriptor::new(9, "Resonance", Unit::None, RESONANCE, FLAT).per_voice(),
    time(10, "Attack", 10.0, Norm::saturating(733)),
    time(11, "Decay", 10.0, Norm::saturating(6554)),
    Descriptor::new(
        12,
        "Sustain",
        Unit::Percent,
        SHARE,
        Norm::saturating(22_938),
    ),
    time(13, "Release", 10.0, Norm::saturating(4634)),
    choice(14, "Voices", VOICE_COUNTS, 3),
    choice(15, "Retrigger", ON_OFF, 0),
    time(16, "Glide time", 5.0, Norm::ZERO),
    choice(17, "Glide curve", &["Even", "Settling"], 0),
    choice(18, "Glide when", &["Always", "Connected"], 0),
    level(19, "Level", Norm::saturating(26_214)).per_voice(),
    pan(20, "Pan").per_voice(),
    choice(21, "Unison", &["Off", "On"], 0),
    Descriptor::new(
        22,
        "Detune",
        Unit::Semitones,
        DETUNE,
        Norm::saturating(13_107),
    ),
    Descriptor::new(23, "Spread", Unit::Percent, SHARE, Norm::HALF),
];

const DETUNE: Curve = Curve::Square { max: 1.0 };
const SHAPES: &[&str] = &["Saw", "Pulse"];
const VOICE_COUNTS: &[&str] = &["1", "2", "3", "4"];
const WIDTH: Curve = Curve::Linear {
    min: 0.05,
    max: 0.95,
};
const INTERVAL: Curve = Curve::Linear {
    min: -24.0,
    max: 24.0,
};

const _: () = assert!(
    VOICE_COUNTS.len() == SYNTHESIZER_VOICES,
    "a synthesizer has a voice for each choice"
);

const fn share(number: u8, name: &'static str, curve: Curve) -> Descriptor {
    Descriptor::new(number, name, Unit::Percent, curve, Norm::HALF).per_voice()
}
