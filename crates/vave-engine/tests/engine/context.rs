use vave_engine::{
    CHANNEL, KIT, Recording, SAMPLER, SYNTHESIZER, SampleFormat,
    context::{ParameterTable, TickContext, table_size},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Descriptor, ModuleDescriptor, Norm, NoteValues,
    PatchChange, Place, SongPosition, Source, TrackModulation, VoiceIndex,
};

fn modulation(place: Place, module: &'static ModuleDescriptor) -> TrackModulation {
    let mut modulation = TrackModulation::new();
    let change = PatchChange::Module(place, Some(module));
    modulation.apply(&change).unwrap();
    modulation
}

#[test]
fn a_context_lends_what_it_was_given() {
    let data = [0; 256];
    let recordings = [Recording::new(SampleFormat::FourBit, &data, 44_100.0, 505, 1).unwrap(); 2];
    let modulation = modulation(Place::Instrument, &SAMPLER);
    let context = TickContext::new(&modulation, &recordings, 0.25);
    assert!(core::ptr::eq(context.modulation(), &raw const modulation));
    assert_eq!(context.recordings().len(), 2);
    assert_eq!(context.quarter_notes_per_frame(), 0.25);
}

#[test]
fn a_table_finds_exactly_the_declared_numbers() {
    let modules = [
        (Place::Instrument, &SAMPLER),
        (Place::Instrument, &KIT),
        (Place::Instrument, &SYNTHESIZER),
        (Place::Channel, &CHANNEL),
    ];
    for (place, module) in modules {
        let modulation = modulation(place, module);
        let table = ParameterTable::<128>::new(modulation.patch(), place);
        for number in 0..=u8::MAX {
            let expected = modulation.patch().parameter(place, number);
            assert_eq!(table.get(number), expected, "{number}");
        }
    }
}

#[test]
fn the_size_of_a_table_leaves_no_parameter_out() {
    const SIZES: [usize; 4] = [
        table_size(&SAMPLER),
        table_size(&KIT),
        table_size(&SYNTHESIZER),
        table_size(&CHANNEL),
    ];
    for (size, module) in SIZES
        .into_iter()
        .zip([&SAMPLER, &KIT, &SYNTHESIZER, &CHANNEL])
    {
        let numbers = module.parameters().iter().map(Descriptor::number);
        assert_eq!(
            numbers.max().map(|number| usize::from(number) + 1),
            Some(size)
        );
    }
    assert_eq!(SIZES[1], 127);
}

#[test]
fn a_table_ignores_numbers_that_it_has_no_place_for() {
    let modulation = modulation(Place::Instrument, &KIT);
    let table = ParameterTable::<16>::new(modulation.patch(), Place::Instrument);
    assert!(table.get(15).is_some());
    assert_eq!(table.get(16), None);
    assert_eq!(ParameterTable::<16>::EMPTY.get(0), None);
    assert_eq!(size_of::<ParameterTable<128>>(), 256);
}

#[test]
fn a_table_reads_the_values_of_the_track_and_of_a_voice() {
    const LEVEL: u8 = 19;
    let mut modulation = modulation(Place::Instrument, &SYNTHESIZER);
    let table =
        ParameterTable::<{ table_size(&SYNTHESIZER) }>::new(modulation.patch(), Place::Instrument);
    let level = table.get(LEVEL).unwrap();
    let connection = Connection::new(Source::NoteLevel, level, Amount::new(-8192).unwrap());
    let change = PatchChange::Connection(ConnectionIndex::new(0).unwrap(), Some(connection));
    modulation.apply(&change).unwrap();
    let voices = [0, 1].map(|voice| VoiceIndex::new(voice).unwrap());
    modulation.note_on(voices[0], &NoteValues::new(0, 60.0, Norm::ONE));
    modulation.note_on(voices[1], &NoteValues::new(0, 60.0, Norm::ZERO));
    modulation.tick(SongPosition::START);

    let values = voices.map(|voice| table.voice_value(&modulation, LEVEL, voice));
    let expected = voices.map(|voice| modulation.voice_value(level, voice));
    assert_eq!(values, expected);
    assert!(values[0] < values[1]);
    let of_track = table.track_value(&modulation, LEVEL);
    assert_eq!(of_track, modulation.track_value(level));
    assert!(of_track > 0.0);
    assert_eq!(table.track_value(&modulation, 90), 0.0);
    assert_eq!(table.voice_value(&modulation, 90, voices[0]), 0.0);
}
