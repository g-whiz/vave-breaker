use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};

use super::{CUTOFF, FILTER_TYPES, FLAT, ON_OFF, RESONANCE, SHARE, choice, level, time};

/// The filter as an insert effect.
pub static FILTER: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(1), &FILTER_PARAMETERS);

static FILTER_PARAMETERS: [Descriptor; 4] = [
    choice(0, "On", ON_OFF, 0),
    choice(1, "Type", FILTER_TYPES, 0),
    Descriptor::new(2, "Cutoff", Unit::Hertz, CUTOFF, Norm::ONE),
    Descriptor::new(3, "Resonance", Unit::None, RESONANCE, FLAT),
];

/// The distortion as an insert effect.
pub static DISTORTION: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(2), &DISTORTION_PARAMETERS);

static DISTORTION_PARAMETERS: [Descriptor; 3] = [
    choice(0, "On", ON_OFF, 0),
    decibels(1, "Drive", 0.0, 36.0, Norm::ZERO),
    level(2, "Level", Norm::ONE),
];

/// The equalizer as an insert effect: a low shelf, two peaks, and a high shelf.
pub static EQ: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(3), &EQ_PARAMETERS);

static EQ_PARAMETERS: [Descriptor; 11] = [
    choice(0, "On", ON_OFF, 0),
    band_frequency(1, "Low freq", Norm::saturating(5_011)),
    band_gain(2, "Low gain"),
    band_frequency(3, "Mid 1 freq", Norm::saturating(13_813)),
    band_gain(4, "Mid 1 gain"),
    quality(5, "Mid 1 Q"),
    band_frequency(6, "Mid 2 freq", Norm::saturating(22_616)),
    band_gain(7, "Mid 2 gain"),
    quality(8, "Mid 2 Q"),
    band_frequency(9, "High freq", Norm::saturating(28_977)),
    band_gain(10, "High gain"),
];

const fn band_frequency(number: u8, name: &'static str, default: Norm) -> Descriptor {
    let curve = Curve::Exponential {
        min: 40.0,
        octaves: 8.643_856,
    };
    Descriptor::new(number, name, Unit::Hertz, curve, default)
}

const fn band_gain(number: u8, name: &'static str) -> Descriptor {
    decibels(number, name, -18.0, 18.0, Norm::HALF)
}

const fn quality(number: u8, name: &'static str) -> Descriptor {
    let curve = Curve::Exponential {
        min: 0.25,
        octaves: 4.0,
    };
    Descriptor::new(number, name, Unit::None, curve, Norm::HALF)
}

/// The compressor as an insert effect.
///
/// Number 7 is kept for the track whose level it follows.
pub static COMPRESSOR: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(4), &COMPRESSOR_PARAMETERS);

static COMPRESSOR_PARAMETERS: [Descriptor; 7] = [
    choice(0, "On", ON_OFF, 0),
    decibels(1, "Threshold", -60.0, 0.0, Norm::ONE),
    Descriptor::new(2, "Ratio", Unit::None, RATIO, Norm::saturating(15_164)),
    decibels(3, "Knee", 0.0, 24.0, Norm::saturating(8_192)),
    attack(4, Norm::saturating(14_241)),
    release(5, Norm::saturating(14_241)),
    decibels(6, "Makeup", 0.0, 24.0, Norm::ZERO),
];

const RATIO: Curve = Curve::Exponential {
    min: 1.0,
    octaves: 4.321_928,
};

/// The gate as an insert effect.
///
/// Number 6 is kept for the track whose level it follows.
pub static GATE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(5), &GATE_PARAMETERS);

static GATE_PARAMETERS: [Descriptor; 6] = [
    choice(0, "On", ON_OFF, 0),
    decibels(1, "Threshold", -80.0, 0.0, Norm::ZERO),
    level(2, "Floor", Norm::ZERO),
    attack(3, Norm::ZERO),
    time(4, "Hold", 0.5, Norm::saturating(10_362)),
    release(5, Norm::saturating(14_241)),
];

/// The ring modulator as an insert effect.
pub static RING_MODULATOR: ModuleDescriptor =
    ModuleDescriptor::declare(ModuleKind::new(6), &RING_MODULATOR_PARAMETERS);

static RING_MODULATOR_PARAMETERS: [Descriptor; 3] = [
    choice(0, "On", ON_OFF, 0),
    Descriptor::new(
        1,
        "Frequency",
        Unit::Hertz,
        CARRIER,
        Norm::saturating(17_873),
    ),
    Descriptor::new(2, "Mix", Unit::Percent, SHARE, Norm::ZERO),
];

const CARRIER: Curve = Curve::Exponential {
    min: 4.0,
    octaves: 11.0,
};

/// Describes a value in decibels, and not the factor that a curve for a level gives.
const fn decibels(number: u8, name: &'static str, min: f32, max: f32, default: Norm) -> Descriptor {
    Descriptor::new(
        number,
        name,
        Unit::None,
        Curve::Linear { min, max },
        default,
    )
}

/// Describes a time constant from 1 to 200 ms.
const fn attack(number: u8, default: Norm) -> Descriptor {
    constant(number, "Attack", 0.001, default)
}

/// Describes a time constant from 10 to 2,000 ms.
const fn release(number: u8, default: Norm) -> Descriptor {
    constant(number, "Release", 0.01, default)
}

/// Describes a time constant from `min` seconds to 200 times as many.
const fn constant(number: u8, name: &'static str, min: f32, default: Norm) -> Descriptor {
    let curve = Curve::Exponential {
        min,
        octaves: 7.643_856,
    };
    Descriptor::new(number, name, Unit::Seconds, curve, default)
}
