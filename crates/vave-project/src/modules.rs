use vave_engine::{
    CHANNEL, COMPRESSOR, DISTORTION, EQ, FILTER, GATE, MIXER, RING_MODULATOR, SAMPLER,
    SAMPLER_TRACKS, SYNTHESIZER,
};
use vave_mod::ModuleDescriptor;
use vave_seq::{MELODIC_EFFECTS, TRACKS};

use crate::{Catalogue, Instrument, ModuleLists, counts::SHARED_PLACES};

/// The modules of `vave-engine` and `vave-seq`, which every program that saves or loads
/// projects uses.
///
/// A project stores the kind of a module and the numbers of its parameters, so an entry
/// never changes its kind, its place, or the meaning of a number.
///
/// # Examples
///
/// ```
/// use vave_project::CATALOGUE;
///
/// for instrument in CATALOGUE.lists().instruments() {
///     println!("{:?} on {} tracks", instrument.module().kind(), instrument.tracks());
/// }
/// ```
pub static CATALOGUE: Catalogue = {
    let lists = ModuleLists::new()
        .with_instruments(INSTRUMENTS)
        .with_inserts(INSERTS)
        .with_note_effects(NOTE_EFFECTS)
        .with_channels(CHANNELS)
        .with_shared(SHARED);
    match Catalogue::new(lists) {
        Ok(catalogue) => catalogue,
        Err(_) => panic!("the lists have a fault"),
    }
};

const INSTRUMENTS: &[Instrument] = &[
    Instrument::new(&SAMPLER, SAMPLER_TRACKS).with_chops(),
    Instrument::new(&SYNTHESIZER, TRACKS),
];
const INSERTS: &[&ModuleDescriptor] = &[
    &FILTER,
    &DISTORTION,
    &EQ,
    &COMPRESSOR,
    &GATE,
    &RING_MODULATOR,
];
const NOTE_EFFECTS: &[&ModuleDescriptor] = &[&MELODIC_EFFECTS];
const CHANNELS: &[&ModuleDescriptor] = &[&CHANNEL];
const SHARED: [&[&ModuleDescriptor]; SHARED_PLACES] =
    [&[&MIXER], &[], &[], &[], &[], &[], &[], &[]];
