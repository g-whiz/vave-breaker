use vave_mod::{
    Access, Curve, Descriptor, MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, Norm, Unit,
};
use vave_project::{Catalogue, Instrument, ModuleLists};
use vave_seq::MELODIC_EFFECTS;

const PERCENT: Curve = Curve::Linear { min: 0.0, max: 1.0 };
const SHAPES: Curve = Curve::Choices(&["Sine", "Triangle", "Saw", "Square", "Noise"]);

/// Describes `N` parameters with numbers from `FIRST` on, `STEP` apart. Every
/// fourth one is a list, and the last one of eight is fixed.
const fn parameters<const N: usize, const STEP: u8>() -> [Descriptor; N] {
    let mut table = [Descriptor::new(0, "Value", Unit::Percent, PERCENT, Norm::HALF); N];
    let mut place = 0;
    while place < N {
        let number = place.to_le_bytes()[0] * STEP;
        table[place] = match place % 8 {
            3 => Descriptor::new(number, "Shape", Unit::None, SHAPES, Norm::for_choice(2, 5)),
            7 => Descriptor::new(number, "Size", Unit::None, SHAPES, Norm::ZERO)
                .with_access(Access::Fixed),
            _ => Descriptor::new(number, "Value", Unit::Percent, PERCENT, Norm::HALF).per_voice(),
        };
        place += 1;
    }
    table
}

const SAMPLES: Curve = Curve::Choices(&["Sample"; 66]);

/// Describes 121 parameters with numbers up to 126, which leaves 6 gaps. Each hit has
/// a list with 66 entries.
const fn kit() -> [Descriptor; 121] {
    let mut table = parameters::<121, 1>();
    let mut place = 0;
    while place < table.len() {
        let [byte, ..] = place.to_le_bytes();
        let number = byte + byte / 20;
        table[place] = match place % 8 {
            0 => Descriptor::new(number, "Sample", Unit::None, SAMPLES, Norm::ZERO),
            _ => Descriptor::new(number, "Value", Unit::Percent, PERCENT, Norm::HALF).per_voice(),
        };
        place += 1;
    }
    table
}

const fn channel() -> [Descriptor; 8] {
    let mut table = parameters::<8, 1>();
    let mut place = 0;
    while place < MACRO_PARAMETERS.len() {
        table[place] = MACRO_PARAMETERS[place];
        place += 1;
    }
    table
}

static FULL_PARAMETERS: [Descriptor; 128] = parameters::<128, 1>();
static GAP_PARAMETERS: [Descriptor; 16] = parameters::<16, 3>();
static KIT_PARAMETERS: [Descriptor; 121] = kit();
static INSERT_PARAMETERS: [Descriptor; 12] = parameters::<12, 1>();
static NOTE_PARAMETERS: [Descriptor; 36] = parameters::<36, 1>();
static CHANNEL_PARAMETERS: [Descriptor; 8] = channel();

const fn module(kind: u8, table: &'static [Descriptor]) -> ModuleDescriptor {
    ModuleDescriptor::declare(ModuleKind::new(kind), table)
}

/// An instrument for every track, with as many parameters as the place holds.
pub(crate) static SYNTHESIZER: ModuleDescriptor = module(0, &FULL_PARAMETERS);
/// An instrument with chops for one track, whose numbers have gaps.
pub(crate) static SAMPLER: ModuleDescriptor = module(1, &GAP_PARAMETERS);
/// An instrument for two tracks, whose record is longer than 255 bytes.
pub(crate) static KIT: ModuleDescriptor = module(7, &KIT_PARAMETERS);
/// An effect with as many parameters as the place holds.
pub(crate) static FILTER: ModuleDescriptor = module(3, &INSERT_PARAMETERS);
/// An effect without parameters.
pub(crate) static MUTE: ModuleDescriptor = module(4, &[]);
/// Note effects with as many parameters as the place holds.
pub(crate) static RHYTHM: ModuleDescriptor = module(1, &NOTE_PARAMETERS);
/// The channel of a track.
pub(crate) static CHANNEL: ModuleDescriptor = module(0, &CHANNEL_PARAMETERS);
/// A module that all tracks share.
pub(crate) static MIXER: ModuleDescriptor = module(9, &INSERT_PARAMETERS);

const INSTRUMENTS: &[Instrument] = &[
    Instrument::new(&SYNTHESIZER, 4),
    Instrument::new(&SAMPLER, 1).with_chops(),
    Instrument::new(&KIT, 2),
];
const INSERTS: &[&ModuleDescriptor] = &[&FILTER, &MUTE];
const NOTE_EFFECTS: &[&ModuleDescriptor] = &[&MELODIC_EFFECTS, &RHYTHM];
const CHANNELS: &[&ModuleDescriptor] = &[&CHANNEL];
const SHARED: &[&ModuleDescriptor] = &[&MIXER, &MUTE];

pub(crate) const LISTS: ModuleLists = ModuleLists::new()
    .with_instruments(INSTRUMENTS)
    .with_inserts(INSERTS)
    .with_note_effects(NOTE_EFFECTS)
    .with_channels(CHANNELS)
    .with_shared([SHARED; 8]);

pub(crate) static CATALOGUE: Catalogue = match Catalogue::new(LISTS) {
    Ok(catalogue) => catalogue,
    Err(_) => panic!("the lists have a fault"),
};
