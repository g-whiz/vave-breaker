//! Settings that make each model sound like one recording of a machine.
//!
//! This project found the settings with an optimizer, which compared the sound of the
//! models with recordings of a TR-808 and a TR-909. They hold no part of a recording.
//! Each preset peaks near full scale.

use super::{Amount, FallTime, Hold, Shift, Sweep, clap, kick, metal, snare};
use crate::{Frequency, fm::Ratio};

/// One sound with a name of at most 12 characters.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    /// The name, which starts with the number of the machine.
    pub name: &'static str,
    /// The model with its settings.
    pub sound: Sound,
}

/// A model of [`drums`](super) with its kind and its settings.
#[non_exhaustive]
#[derive(Clone, Copy, Debug)]
pub enum Sound {
    /// A [`Kick`](kick::Kick).
    Kick(kick::Kind, kick::Settings),
    /// A [`Snare`](snare::Snare).
    Snare(snare::Kind, snare::Settings),
    /// A [`Metal`](metal::Metal).
    Metal(metal::Kind, metal::Settings),
    /// A [`Clap`](clap::Clap).
    Clap(clap::Kind, clap::Settings),
}

/// Every preset, first those of the TR-808.
pub const ALL: &[Preset] = &[
    KICK_808,
    SHORT_KICK_808,
    LOW_TOM_808,
    MIDDLE_TOM_808,
    HIGH_TOM_808,
    LOW_CONGA_808,
    MIDDLE_CONGA_808,
    HIGH_CONGA_808,
    SNARE_808,
    BRIGHT_SNARE_808,
    RIM_808,
    CLAVES_808,
    CLOSED_HAT_808,
    OPEN_HAT_808,
    CYMBAL_808,
    COWBELL_808,
    CLAP_808,
    KICK_909,
    SHORT_KICK_909,
    SOFT_KICK_909,
    SNARE_909,
    BRIGHT_SNARE_909,
    DARK_SNARE_909,
    LOW_TOM_909,
    HIGH_TOM_909,
    RIM_909,
    CLAP_909,
];

/// The bass drum of the TR-808.
pub const KICK_808: Preset = Preset {
    name: "808 Kick",
    sound: Sound::Kick(
        kick::Kind::Kick808,
        kick::Settings {
            level: Amount(0.912),
            frequency: frequency(50.37),
            sweep: Sweep(32.9),
            sweep_time: FallTime(0.016_2),
            hold: Hold(0.005_07),
            decay: FallTime(1.48),
            drive: Amount(0.129),
            click: Amount(0.775),
            click_tone: Shift(8.71),
            click_noise: Amount(0.851),
            click_decay: FallTime(0.012_2),
        },
    ),
};

/// The bass drum with the shortest decay and a bright click of the TR-808.
pub const SHORT_KICK_808: Preset = Preset {
    name: "808 Kick S",
    sound: Sound::Kick(
        kick::Kind::Kick808,
        kick::Settings {
            level: Amount(0.95),
            frequency: frequency(50.37),
            sweep: Sweep(32.9),
            sweep_time: FallTime(0.016_2),
            hold: Hold(0.005_07),
            decay: FallTime(0.106),
            drive: Amount(0.129),
            click: Amount(0.541),
            click_tone: Shift(-4.31),
            click_noise: Amount(0.001_07),
            click_decay: FallTime(0.012_2),
        },
    ),
};

/// The low tom of the TR-808.
pub const LOW_TOM_808: Preset = Preset {
    name: "808 Tom L",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.702),
            frequency: frequency(89.15),
            sweep: Sweep(31.6),
            sweep_time: FallTime(0.004_41),
            hold: Hold(0.014_2),
            decay: FallTime(0.585),
            drive: Amount(0.437),
            click: Amount(0.568),
            click_tone: Shift(-12.4),
            click_noise: Amount::MIN,
            click_decay: FallTime(0.006_4),
        },
    ),
};

/// The middle tom of the TR-808.
pub const MIDDLE_TOM_808: Preset = Preset {
    name: "808 Tom M",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.709),
            frequency: frequency(136.3),
            sweep: Sweep(27.4),
            sweep_time: FallTime(0.003_61),
            hold: Hold(0.009_87),
            decay: FallTime(0.381),
            drive: Amount(0.402),
            click: Amount(0.433),
            click_tone: Shift(5.07),
            click_noise: Amount::MIN,
            click_decay: FallTime(0.003_9),
        },
    ),
};

/// The high tom of the TR-808.
pub const HIGH_TOM_808: Preset = Preset {
    name: "808 Tom H",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.738),
            frequency: frequency(188.7),
            sweep: Sweep(18.7),
            sweep_time: FallTime(0.005_41),
            hold: Hold(0.006_95),
            decay: FallTime(0.284),
            drive: Amount(0.359),
            click: Amount(0.451),
            click_tone: Shift(6.27),
            click_noise: Amount::MIN,
            click_decay: FallTime(0.007_45),
        },
    ),
};

/// The low conga of the TR-808.
pub const LOW_CONGA_808: Preset = Preset {
    name: "808 Conga L",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.936),
            frequency: frequency(200.7),
            sweep: Sweep(19.5),
            sweep_time: FallTime(0.003_78),
            hold: Hold(0.006_7),
            decay: FallTime(0.529),
            drive: Amount(0.075_8),
            click: Amount(0.076_3),
            click_tone: Shift(-13.6),
            click_noise: Amount(0.612),
            click_decay: FallTime(0.004_15),
        },
    ),
};

/// The middle conga of the TR-808.
pub const MIDDLE_CONGA_808: Preset = Preset {
    name: "808 Conga M",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.829),
            frequency: frequency(281.6),
            sweep: Sweep(16.7),
            sweep_time: FallTime(0.002_93),
            hold: Hold(0.005_99),
            decay: FallTime(0.266),
            drive: Amount(0.031_1),
            click: Amount(0.206),
            click_tone: Shift(5.94),
            click_noise: Amount::MIN,
            click_decay: FallTime(0.004_49),
        },
    ),
};

/// The high conga of the TR-808.
pub const HIGH_CONGA_808: Preset = Preset {
    name: "808 Conga H",
    sound: Sound::Kick(
        kick::Kind::Tom808,
        kick::Settings {
            level: Amount(0.914),
            frequency: frequency(413.2),
            sweep: Sweep(11.8),
            sweep_time: FallTime(0.002_15),
            hold: Hold(0.004_85),
            decay: FallTime(0.236),
            drive: Amount(0.017_6),
            click: Amount(0.055_8),
            click_tone: Shift(8.54),
            click_noise: Amount::MIN,
            click_decay: FallTime(0.002_36),
        },
    ),
};

/// The snare of the TR-808.
pub const SNARE_808: Preset = Preset {
    name: "808 Snare",
    sound: Sound::Snare(
        snare::Kind::Snare808,
        snare::Settings {
            level: Amount(0.625),
            frequency: frequency(172.2),
            ratio: ratio(1.976),
            balance: Amount(0.633),
            sweep: Sweep(8.03),
            sweep_time: FallTime(0.005),
            decay: FallTime(0.196),
            drive: Amount(0.462),
            noise: Amount(0.377),
            noise_tone: Shift(0.0),
            noise_decay: FallTime(0.211),
        },
    ),
};

/// The snare with more of its upper sine and of its noise of the TR-808.
pub const BRIGHT_SNARE_808: Preset = Preset {
    name: "808 Snare Br",
    sound: Sound::Snare(
        snare::Kind::Snare808,
        snare::Settings {
            level: Amount(0.297),
            frequency: frequency(172.2),
            ratio: ratio(1.976),
            balance: Amount(0.816),
            sweep: Sweep(8.03),
            sweep_time: FallTime(0.005),
            decay: FallTime(0.196),
            drive: Amount(0.462),
            noise: Amount(0.633),
            noise_tone: Shift(0.0),
            noise_decay: FallTime(0.211),
        },
    ),
};

/// The rim shot of the TR-808.
pub const RIM_808: Preset = Preset {
    name: "808 Rim",
    sound: Sound::Snare(
        snare::Kind::Rim808,
        snare::Settings {
            level: Amount(0.454),
            frequency: frequency(477.0),
            ratio: ratio(3.589),
            balance: Amount(0.76),
            sweep: Sweep(0.009_12),
            sweep_time: FallTime(0.015),
            decay: FallTime(0.023_4),
            drive: Amount::MAX,
            noise: Amount(0.666),
            noise_tone: Shift(0.0),
            noise_decay: FallTime(0.016_6),
        },
    ),
};

/// The claves of the TR-808.
pub const CLAVES_808: Preset = Preset {
    name: "808 Claves",
    sound: Sound::Snare(
        snare::Kind::Claves808,
        snare::Settings {
            level: Amount(0.951),
            frequency: frequency(2201.0),
            ratio: ratio(1.704),
            balance: Amount(0.229),
            sweep: Sweep(1.77),
            sweep_time: FallTime(1.0),
            decay: FallTime(0.059_9),
            drive: Amount(0.588),
            noise: Amount(0.014_5),
            noise_tone: Shift(0.0),
            noise_decay: FallTime(0.005_85),
        },
    ),
};

/// The closed hi-hat of the TR-808.
pub const CLOSED_HAT_808: Preset = Preset {
    name: "808 Hat Cl",
    sound: Sound::Metal(
        metal::Kind::ClosedHat,
        metal::Settings {
            level: Amount::MAX,
            decay: FallTime(0.125),
            second: Amount::MIN,
            second_decay: FallTime::MIN,
            tone: Shift(0.0),
            low_cut: Shift(0.0),
            bite: Amount(0.325),
            attack: Amount::MIN,
            attack_time: FallTime(0.25),
            swell: Amount::MIN,
            swell_time: FallTime(0.25),
        },
    ),
};

/// The open hi-hat of the TR-808.
pub const OPEN_HAT_808: Preset = Preset {
    name: "808 Hat Op",
    sound: Sound::Metal(
        metal::Kind::OpenHat,
        metal::Settings {
            level: Amount::MAX,
            decay: FallTime(3.61),
            second: Amount::MIN,
            second_decay: FallTime::MIN,
            tone: Shift(0.0),
            low_cut: Shift(0.0),
            bite: Amount(0.128),
            attack: Amount::MIN,
            attack_time: FallTime(0.25),
            swell: Amount::MIN,
            swell_time: FallTime(0.25),
        },
    ),
};

/// The cymbal of the TR-808.
pub const CYMBAL_808: Preset = Preset {
    name: "808 Cymbal",
    sound: Sound::Metal(
        metal::Kind::Cymbal,
        metal::Settings {
            level: Amount::MAX,
            decay: FallTime(2.835),
            second: Amount(0.7),
            second_decay: FallTime(5.836),
            tone: Shift(0.0),
            low_cut: Shift(0.0),
            bite: Amount(0.155_7),
            attack: Amount(0.333_5),
            attack_time: FallTime(0.25),
            swell: Amount(0.8),
            swell_time: FallTime(0.311),
        },
    ),
};

/// The cowbell of the TR-808.
pub const COWBELL_808: Preset = Preset {
    name: "808 Cowbell",
    sound: Sound::Metal(
        metal::Kind::Cowbell,
        metal::Settings {
            level: Amount::MAX,
            decay: FallTime(0.062_7),
            second: Amount(0.7),
            second_decay: FallTime(0.736),
            tone: Shift(0.0),
            low_cut: Shift(0.0),
            bite: Amount(0.001_28),
            attack: Amount::MIN,
            attack_time: FallTime(0.25),
            swell: Amount::MIN,
            swell_time: FallTime(0.25),
        },
    ),
};

/// The clap of the TR-808.
pub const CLAP_808: Preset = Preset {
    name: "808 Clap",
    sound: Sound::Clap(
        clap::Kind::Clap808,
        clap::Settings {
            level: Amount::MAX,
            spacing: spacing(0.011_2),
            decay: burst_decay(0.019_7),
            tail: Amount(0.256),
            tail_decay: FallTime(1.05),
            tone: Shift(0.0),
            low_cut: Shift(0.0),
        },
    ),
};

/// The bass drum of the TR-909.
pub const KICK_909: Preset = Preset {
    name: "909 Kick",
    sound: Sound::Kick(
        kick::Kind::Kick909,
        kick::Settings {
            level: Amount(0.851),
            frequency: frequency(52.89),
            sweep: Sweep(28.5),
            sweep_time: FallTime(0.204),
            hold: Hold(0.056_4),
            decay: FallTime(0.702),
            drive: Amount(0.48),
            click: Amount(0.671),
            click_tone: Shift(2.1),
            click_noise: Amount(0.729),
            click_decay: FallTime(0.21),
        },
    ),
};

/// The bass drum with the shortest decay and a bright click of the TR-909.
pub const SHORT_KICK_909: Preset = Preset {
    name: "909 Kick S",
    sound: Sound::Kick(
        kick::Kind::Kick909,
        kick::Settings {
            level: Amount(0.9),
            frequency: frequency(52.51),
            sweep: Sweep(29.2),
            sweep_time: FallTime(0.091_6),
            hold: Hold(0.058_3),
            decay: FallTime(0.309),
            drive: Amount(0.487),
            click: Amount(0.65),
            click_tone: Shift(3.19),
            click_noise: Amount(0.444),
            click_decay: FallTime(0.11),
        },
    ),
};

/// The bass drum with a soft click of the TR-909.
pub const SOFT_KICK_909: Preset = Preset {
    name: "909 Kick Sf",
    sound: Sound::Kick(
        kick::Kind::Kick909,
        kick::Settings {
            level: Amount(0.851),
            frequency: frequency(52.58),
            sweep: Sweep(29.3),
            sweep_time: FallTime(0.090_6),
            hold: Hold(0.057_6),
            decay: FallTime(0.702),
            drive: Amount(0.478),
            click: Amount::MAX,
            click_tone: Shift(1.48),
            click_noise: Amount(0.535),
            click_decay: FallTime(0.083_9),
        },
    ),
};

/// The snare of the TR-909.
pub const SNARE_909: Preset = Preset {
    name: "909 Snare",
    sound: Sound::Snare(
        snare::Kind::Snare909,
        snare::Settings {
            level: Amount(0.708),
            frequency: frequency(164.0),
            ratio: ratio(1.5),
            balance: Amount(0.187),
            sweep: Sweep(13.4),
            sweep_time: FallTime(0.048_8),
            decay: FallTime(0.201),
            drive: Amount(0.64),
            noise: Amount(0.394),
            noise_tone: Shift(1.73),
            noise_decay: FallTime(1.52),
        },
    ),
};

/// The snare with more of its upper sine and of its noise of the TR-909.
pub const BRIGHT_SNARE_909: Preset = Preset {
    name: "909 Snare Br",
    sound: Sound::Snare(
        snare::Kind::Snare909,
        snare::Settings {
            level: Amount(0.517),
            frequency: frequency(219.3),
            ratio: ratio(1.5),
            balance: Amount(0.35),
            sweep: Sweep(11.4),
            sweep_time: FallTime(0.043_8),
            decay: FallTime(0.179),
            drive: Amount(0.712),
            noise: Amount(0.507),
            noise_tone: Shift(2.04),
            noise_decay: FallTime(1.87),
        },
    ),
};

/// The snare with little noise of the TR-909.
pub const DARK_SNARE_909: Preset = Preset {
    name: "909 Snare Dk",
    sound: Sound::Snare(
        snare::Kind::Snare909,
        snare::Settings {
            level: Amount::MAX,
            frequency: frequency(163.5),
            ratio: ratio(1.5),
            balance: Amount(0.26),
            sweep: Sweep(12.7),
            sweep_time: FallTime(0.043_8),
            decay: FallTime(0.19),
            drive: Amount(0.565),
            noise: Amount(0.098),
            noise_tone: Shift(1.92),
            noise_decay: FallTime(1.37),
        },
    ),
};

/// The low tom of the TR-909.
pub const LOW_TOM_909: Preset = Preset {
    name: "909 Tom L",
    sound: Sound::Snare(
        snare::Kind::Tom909,
        snare::Settings {
            level: Amount::MAX,
            frequency: frequency(72.0),
            ratio: ratio(2.95),
            balance: Amount(0.077_3),
            sweep: Sweep(3.66),
            sweep_time: FallTime(0.482),
            decay: FallTime(0.462),
            drive: Amount(0.663),
            noise: Amount(0.149),
            noise_tone: Shift(2.48),
            noise_decay: FallTime(0.114),
        },
    ),
};

/// The high tom of the TR-909.
pub const HIGH_TOM_909: Preset = Preset {
    name: "909 Tom H",
    sound: Sound::Snare(
        snare::Kind::Tom909,
        snare::Settings {
            level: Amount(0.608),
            frequency: frequency(122.5),
            ratio: ratio(1.325),
            balance: Amount(0.682),
            sweep: Sweep(2.69),
            sweep_time: FallTime(0.44),
            decay: FallTime(0.459),
            drive: Amount(0.786),
            noise: Amount(0.657),
            noise_tone: Shift(-21.6),
            noise_decay: FallTime(0.095_6),
        },
    ),
};

/// The rim shot of the TR-909.
pub const RIM_909: Preset = Preset {
    name: "909 Rim",
    sound: Sound::Snare(
        snare::Kind::Rim909,
        snare::Settings {
            level: Amount(0.618),
            frequency: frequency(223.9),
            ratio: ratio(1.905),
            balance: Amount(0.539),
            sweep: Sweep(6.63),
            sweep_time: FallTime(0.023),
            decay: FallTime(0.052_3),
            drive: Amount::MAX,
            noise: Amount(0.469),
            noise_tone: Shift(0.0),
            noise_decay: FallTime(0.021_9),
        },
    ),
};

/// The clap of the TR-909.
pub const CLAP_909: Preset = Preset {
    name: "909 Clap",
    sound: Sound::Clap(
        clap::Kind::Clap909,
        clap::Settings {
            level: Amount::MAX,
            spacing: spacing(0.010_1),
            decay: burst_decay(0.018_8),
            tail: Amount(0.88),
            tail_decay: FallTime(0.563),
            tone: Shift(0.0),
            low_cut: Shift(0.0),
        },
    ),
};

const fn frequency(hertz: f32) -> Frequency {
    match Frequency::new(hertz) {
        Ok(frequency) => frequency,
        Err(_) => Frequency::MIN,
    }
}

const fn ratio(value: f32) -> Ratio {
    match Ratio::new(value) {
        Ok(ratio) => ratio,
        Err(_) => Ratio::MIN,
    }
}

const fn spacing(seconds: f32) -> clap::Spacing {
    match clap::Spacing::new(seconds) {
        Ok(spacing) => spacing,
        Err(_) => clap::Spacing::MIN,
    }
}

const fn burst_decay(seconds: f32) -> clap::BurstDecay {
    match clap::BurstDecay::new(seconds) {
        Ok(decay) => decay,
        Err(_) => clap::BurstDecay::MIN,
    }
}
