use vave_mod::{Curve, Descriptor, MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, Norm, Unit};
use vave_project::{Catalogue, CatalogueError, Instrument, ModuleLists};

use crate::modules::{CATALOGUE, CHANNEL, FILTER, KIT, LISTS, MUTE, SAMPLER, SYNTHESIZER};

const fn descriptor(number: u8) -> Descriptor {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    Descriptor::new(number, "Value", Unit::Percent, curve, Norm::ZERO)
}

static LAST_NUMBER: [Descriptor; 1] = [descriptor(254)];
static NO_NUMBER: [Descriptor; 1] = [descriptor(255)];

const fn module(kind: u8, table: &'static [Descriptor]) -> ModuleDescriptor {
    ModuleDescriptor::declare(ModuleKind::new(kind), table)
}

type Modules = &'static [&'static ModuleDescriptor];

static SPARSE: ModuleDescriptor = module(20, &LAST_NUMBER);
static UNCOUNTABLE: ModuleDescriptor = module(21, &NO_NUMBER);
static MACROS: ModuleDescriptor = module(0, &MACRO_PARAMETERS);

fn modules<const N: usize>(modules: [&'static ModuleDescriptor; N]) -> Modules {
    Vec::from(modules).leak()
}

fn error(lists: ModuleLists) -> CatalogueError {
    Catalogue::new(lists).unwrap_err()
}

#[test]
fn the_largest_body_counts_every_list_at_its_limit() {
    assert_eq!(CATALOGUE.largest_body(), 14_010);
}

#[test]
fn the_real_modules_leave_room_in_a_flash_place() {
    assert_eq!(vave_project::CATALOGUE.largest_body(), 12_637);
}

#[test]
fn an_instrument_counts_only_on_the_tracks_that_may_use_it() {
    let empty = Catalogue::new(ModuleLists::new()).unwrap().largest_body();
    let size = |instruments: &[Instrument]| {
        let instruments = instruments.to_vec().leak();
        let lists = ModuleLists::new().with_instruments(instruments);
        Catalogue::new(lists).unwrap().largest_body() - empty
    };
    let [sampler, kit, synthesizer] = [3 + 46 * 2, 3 + 127 * 2, 3 + 128 * 2];
    assert_eq!(size(&[Instrument::new(&SAMPLER, 1)]), sampler);
    let with_chops = Instrument::new(&SAMPLER, 1).with_chops();
    assert_eq!(size(&[with_chops]), sampler + 4 + 16 * 8);
    let two = [
        Instrument::new(&SAMPLER, 2).with_chops(),
        Instrument::new(&KIT, 3),
    ];
    assert_eq!(size(&two), 3 * kit + sampler + 4 + 16 * 8);
    assert_eq!(size(&[Instrument::new(&KIT, 9)]), 4 * kit);
    assert_eq!(
        size(&[Instrument::new(&KIT, 2), Instrument::new(&SAMPLER, 1)]),
        sampler + 2 * kit
    );
    assert_eq!(
        size(&[
            Instrument::new(&KIT, 1),
            Instrument::new(&SYNTHESIZER, 2),
            Instrument::new(&SAMPLER, 1),
        ]),
        2 * synthesizer + sampler + kit
    );
}

#[test]
fn lists_with_a_fault_are_refused() {
    let twice = vec![Instrument::new(&KIT, 1); 2].leak();
    let shared = |modules| {
        let mut lists: [Modules; 8] = [&[]; 8];
        lists[7] = modules;
        ModuleLists::new().with_shared(lists)
    };
    let cases = [
        (LISTS.with_instruments(twice), CatalogueError::DuplicateKind),
        (
            LISTS.with_inserts(modules([&FILTER, &MUTE, &FILTER])),
            CatalogueError::DuplicateKind,
        ),
        (
            shared(modules([&MUTE, &MUTE])),
            CatalogueError::DuplicateKind,
        ),
        (
            shared(modules([&UNCOUNTABLE])),
            CatalogueError::ParameterNumber,
        ),
        (
            LISTS.with_note_effects(modules([&UNCOUNTABLE])),
            CatalogueError::ParameterNumber,
        ),
        (
            LISTS.with_inserts(modules([&SYNTHESIZER])),
            CatalogueError::ModuleTooLarge,
        ),
        (
            LISTS.with_channels(modules([&FILTER])),
            CatalogueError::ModuleTooLarge,
        ),
        (
            shared(modules([&SYNTHESIZER])),
            CatalogueError::ModuleTooLarge,
        ),
        (
            LISTS.with_inserts(modules([&SPARSE])),
            CatalogueError::ProjectTooLarge,
        ),
    ];
    for (lists, expected) in cases {
        assert_eq!(error(lists), expected);
    }
    assert!(Catalogue::new(ModuleLists::new().with_channels(modules([&MACROS, &SPARSE]))).is_ok());
    assert!(Catalogue::new(LISTS.with_channels(modules([&CHANNEL]))).is_ok());
}
