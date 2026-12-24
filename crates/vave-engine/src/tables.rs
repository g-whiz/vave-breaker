mod channel;
mod inserts;
mod instruments;
pub(crate) mod kit;
mod mixer;
pub(crate) mod models;

use vave_mod::{Access, Curve, Descriptor, Norm, Unit};

pub use channel::CHANNEL;
pub use inserts::{COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR};
pub use instruments::{SAMPLER, SYNTHESIZER};
pub use kit::KIT;
pub use mixer::MIXER;

const LEVEL: Curve = Curve::Decibels {
    min: -60.0,
    max: 0.0,
};
const PAN: Curve = Curve::Linear {
    min: -1.0,
    max: 1.0,
};
pub(crate) const PITCH: Curve = Curve::Linear {
    min: -32.0,
    max: 32.0,
};
pub(crate) const SHARE: Curve = Curve::Linear { min: 0.0, max: 1.0 };
const CUTOFF: Curve = Curve::Exponential {
    min: 20.0,
    octaves: 9.965_784,
};
const RESONANCE: Curve = Curve::Exponential {
    min: 0.5,
    octaves: 6.321_928,
};
/// A resonance of 0.7.
const FLAT: Norm = Norm::saturating(2516);

const FILTER_TYPES: &[&str] = &["Low", "Band", "High"];
const ON_OFF: &[&str] = &["On", "Off"];

/// Describes a parameter that selects an entry of a list, which no modulator may move.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a list has at most 128 names, which the check of each table makes sure of"
)]
const fn choice(
    number: u8,
    name: &'static str,
    choices: &'static [&'static str],
    default: u8,
) -> Descriptor {
    let default = Norm::for_choice(default, choices.len() as u8);
    let curve = Curve::Choices(choices);
    Descriptor::new(number, name, Unit::None, curve, default).with_access(Access::AutomatedOnly)
}

const fn level(number: u8, name: &'static str, default: Norm) -> Descriptor {
    Descriptor::new(number, name, Unit::Decibels, LEVEL, default)
}

const fn pan(number: u8, name: &'static str) -> Descriptor {
    Descriptor::new(number, name, Unit::None, PAN, Norm::HALF)
}

const fn pitch(number: u8, name: &'static str) -> Descriptor {
    Descriptor::new(number, name, Unit::Semitones, PITCH, Norm::HALF)
}

/// Describes a time from 0 to `longest` seconds.
const fn time(number: u8, name: &'static str, longest: f32, default: Norm) -> Descriptor {
    let curve = Curve::Square { max: longest };
    Descriptor::new(number, name, Unit::Seconds, curve, default)
}
