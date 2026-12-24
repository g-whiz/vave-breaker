use vave_dsp::log2;
use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, NoteValue, Unit};

use super::{SHARE, choice, level, models::LONGEST_DECAY, pan, pitch, time};

/// The drum kit, which has 15 parameters for each of its 8 hits and a pitch for all.
///
/// The parameters of the hit h, counted from 0, have the numbers from 16 h on.
pub static KIT: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(2), &PARAMETERS);

/// The number of hits of a kit.
pub(crate) const HITS: usize = 8;

/// The number of parameters of a hit, which follow each other in the table.
pub(crate) const HIT_PARAMETERS: usize = 15;

macro_rules! hit {
    ($hit:literal, $name:literal) => {
        [
            choice(16 * $hit, concat!($name, " Sample"), SOUNDS, 0),
            level(16 * $hit + 1, concat!($name, " Smp level"), Norm::ONE),
            pitch(16 * $hit + 2, concat!($name, " Smp pitch")),
            level(16 * $hit + 3, concat!($name, " Tone level"), Norm::ONE),
            tone_frequency(16 * $hit + 4, concat!($name, " Tone freq"), TONE),
            sweep(16 * $hit + 5, concat!($name, " Sweep"), Norm::HALF),
            time(
                16 * $hit + 6,
                concat!($name, " Sweep time"),
                1.0,
                SWEEP_TIME,
            ),
            ratio(16 * $hit + 7, concat!($name, " FM ratio"), EVEN),
            radians(16 * $hit + 8, concat!($name, " FM index"), INDEX),
            time(
                16 * $hit + 9,
                concat!($name, " Decay"),
                LONGEST_DECAY,
                DECAY,
            ),
            level(16 * $hit + 10, concat!($name, " Level"), Norm::ONE),
            pan(16 * $hit + 11, concat!($name, " Pan")),
            time(
                16 * $hit + 12,
                concat!($name, " Smp decay"),
                LONGEST_DECAY,
                DECAY,
            ),
            radians(16 * $hit + 13, concat!($name, " Feedback"), SHARE),
            choice(16 * $hit + 14, concat!($name, " Choke"), CHOKE_GROUPS, 0),
        ]
    };
}

static PARAMETERS: [Descriptor; HITS * HIT_PARAMETERS + 1] = {
    const HIT_TABLES: [[Descriptor; HIT_PARAMETERS]; HITS] = [
        hit!(0, "1"),
        hit!(1, "2"),
        hit!(2, "3"),
        hit!(3, "4"),
        hit!(4, "5"),
        hit!(5, "6"),
        hit!(6, "7"),
        hit!(7, "8"),
    ];
    let mut parameters =
        [pitch(15, "Pitch").with_note_value(NoteValue::Engine); HITS * HIT_PARAMETERS + 1];
    let mut place = 0;
    while place < HITS * HIT_PARAMETERS {
        parameters[place] = HIT_TABLES[place / HIT_PARAMETERS][place % HIT_PARAMETERS];
        place += 1;
    }
    parameters
};

/// 50 ms.
const SWEEP_TIME: Norm = Norm::saturating(7327);

/// 0.4 s.
const DECAY: Norm = Norm::saturating(10_362);

const CHOKE_GROUPS: &[&str] = &["Off", "1", "2", "3", "4"];

/// What a hit plays besides its tone.
const SOUNDS: &[&str] = &[
    "Off",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "10",
    "11",
    "12",
    "13",
    "14",
    "15",
    "16",
    "17",
    "18",
    "19",
    "20",
    "21",
    "22",
    "23",
    "24",
    "25",
    "26",
    "27",
    "28",
    "29",
    "30",
    "31",
    "32",
    "33",
    "34",
    "35",
    "36",
    "37",
    "38",
    "39",
    "40",
    "41",
    "42",
    "43",
    "44",
    "45",
    "46",
    "47",
    "48",
    "49",
    "50",
    "51",
    "52",
    "53",
    "54",
    "55",
    "56",
    "57",
    "58",
    "59",
    "60",
    "61",
    "62",
    "63",
    "64",
    "Noise",
    "808 kick",
    "909 kick",
    "808 tom",
    "909 tom",
    "808 snare",
    "909 snare",
    "808 rim",
    "909 rim",
    "808 claves",
    "808 hat cl",
    "808 hat op",
    "808 cymbal",
    "808 cowbell",
    "808 clap",
    "909 clap",
];

/// The place of the noise in [`SOUNDS`]. The recordings come before it, each at its number.
pub(crate) const NOISE: u8 = 65;

/// 60 Hz.
const TONE: Norm = Norm::saturating(6492);

/// A ratio of 1.
const EVEN: Norm = Norm::saturating(14_043);

const TONE_FREQUENCY: Curve = Curve::Exponential {
    min: 20.0,
    octaves: 8.0,
};
const SWEEP: Curve = Curve::Linear {
    min: 0.0,
    max: 48.0,
};
const RATIO: Curve = Curve::Exponential {
    min: 0.125,
    octaves: 7.0,
};
const INDEX: Curve = Curve::Linear {
    min: 0.0,
    max: 10.0,
};

pub(super) const fn tone_frequency(number: u8, name: &'static str, default: Norm) -> Descriptor {
    Descriptor::new(number, name, Unit::Hertz, TONE_FREQUENCY, default)
}

pub(super) const fn sweep(number: u8, name: &'static str, default: Norm) -> Descriptor {
    Descriptor::new(number, name, Unit::Semitones, SWEEP, default)
}

pub(super) const fn ratio(number: u8, name: &'static str, default: Norm) -> Descriptor {
    Descriptor::new(number, name, Unit::None, RATIO, default)
}

/// Describes an angle by which one oscillator moves the phase of another.
const fn radians(number: u8, name: &'static str, curve: Curve) -> Descriptor {
    Descriptor::new(number, name, Unit::None, curve, Norm::ZERO)
}

/// Returns the stored value from 0 to 1 that gives `value` for the number `number` of a hit,
/// for the numbers whose curve another one takes the place of in a drum model.
///
/// It is about 0 for any other number, and it lies outside the range where `value` does.
pub(crate) fn stored_value(number: u8, value: f32) -> f32 {
    let curve = match number {
        4 => TONE_FREQUENCY,
        5 => SWEEP,
        7 => RATIO,
        8 => INDEX,
        13 => SHARE,
        _ => return 0.0,
    };
    match curve {
        Curve::Linear { min, max } => (value - min) / (max - min),
        Curve::Exponential { min, octaves } => log2(value / min) / octaves,
        _ => 0.0,
    }
}
