use vave_engine::{
    CHANNEL, DISTORTION, FILTER, Fault, KIT, Recording, SAMPLER, SYNTHESIZER, Track, TrackAudio,
    TrackInput, chops::Chops,
};
use vave_mod::{
    Curve, Descriptor, InsertIndex, MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, Norm,
    ParameterIndex, PatchChange, Place, Unit,
};
use vave_seq::BlockOutput;

use crate::song::{BLOCK, Material, Stage, track};

const FAULTS: [Fault; 5] = [
    Fault::DroppedNote,
    Fault::RefusedChange,
    Fault::UnknownModule,
    Fault::SilentRecording,
    Fault::BrokenBlock,
];

fn counts(track: &Track) -> [u32; 5] {
    FAULTS.map(|fault| track.report().count(fault))
}

fn next(stage: &mut Stage<'_>, track: &mut Track) {
    stage.next_block();
    track.render(&stage.input(0));
    stage.finish_block();
}

fn is_silent(audio: &TrackAudio) -> bool {
    let samples = audio.channels();
    samples.into_iter().flatten().all(|sample| *sample == 0.0)
}

#[test]
fn a_track_counts_each_note_that_finds_no_voice() {
    let mut material = Material::new();
    let material = material.lend();
    for (instrument, notes, expected) in [
        (&KIT, [0, 1, 2, 3, 4], 1),
        (&KIT, [0, 8, 9, 1, 2], 2),
        (&SAMPLER, [0, 1, 2, 3, 4], 4),
        (&SAMPLER, [0, 16, 17, 18, 19], 4),
        (&SYNTHESIZER, [50, 51, 52, 53, 54], 1),
    ] {
        let mut stage = Stage::new(&material);
        stage.equip(0, instrument);
        stage.load(0);
        for (key, note) in (0..).zip(notes) {
            stage.press(0, 3, key, (note, 128));
        }
        let mut track = Track::new();
        next(&mut stage, &mut track);
        next(&mut stage, &mut track);
        assert_eq!(counts(&track), [expected, 0, 0, 0, 0], "{notes:?}");
    }
}

#[test]
fn a_track_counts_no_note_that_asks_for_silence() {
    let mut material = Material::new();
    let material = material.lend();
    for instrument in [None, Some(&SAMPLER)] {
        let mut stage = Stage::new(&material);
        stage.chops[0] = Chops::new();
        if let Some(instrument) = instrument {
            stage.equip(0, instrument);
        }
        stage.press(0, 3, 0, (5, 128));
        let mut track = Track::new();
        next(&mut stage, &mut track);
        next(&mut stage, &mut track);
        assert_eq!(counts(&track), [0; 5]);
        assert!(is_silent(track.audio()));
    }
}

#[test]
fn a_refused_change_is_counted_and_the_others_apply() {
    let mut patch = vave_mod::Patch::new();
    patch
        .apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))
        .unwrap();
    let level = patch.parameter(Place::Channel, 4).unwrap();
    let unknown = ParameterIndex::new(0).unwrap();
    let changes = [
        PatchChange::Base(unknown, Norm::ONE),
        PatchChange::Base(level, Norm::ONE),
        PatchChange::Base(unknown, Norm::ONE),
    ];
    let (events, shown) = (BlockOutput::new(), [level]);
    let input = TrackInput::new(track(0), &events, &[]).with_shown(&shown);
    let mut track = Track::new();
    track.render(&input.with_patch(&patch).with_changes(&changes));
    assert_eq!(counts(&track), [0, 2, 0, 0, 0]);
    assert_eq!(track.report().shown(), [1.0]);
}

static UNKNOWN: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(200), &[]);
static OTHER: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(201), &[]);

#[test]
fn an_unknown_module_is_counted_once_and_makes_no_sound() {
    let mut material = Material::new();
    let material = material.lend();
    let mut stage = Stage::new(&material);
    stage.equip(0, &SYNTHESIZER);
    stage.press(0, 0, 0, (50, 128));
    let mut track = Track::new();
    for _ in 0..10 {
        next(&mut stage, &mut track);
    }
    assert!(!is_silent(track.audio()));

    let module = |place, module| PatchChange::Module(place, Some(module));
    stage.change(0, module(Place::Instrument, &UNKNOWN));
    for _ in 0..3 {
        next(&mut stage, &mut track);
        assert!(is_silent(track.audio()));
    }
    assert_eq!(counts(&track), [0, 0, 1, 0, 0]);
    stage.change(0, module(Place::Instrument, &OTHER));
    next(&mut stage, &mut track);
    assert_eq!(counts(&track), [0, 0, 2, 0, 0]);
    let slot = Place::Insert(InsertIndex::new(2).unwrap());
    stage.change(0, module(slot, &UNKNOWN));
    next(&mut stage, &mut track);
    next(&mut stage, &mut track);
    assert_eq!(counts(&track), [0, 0, 3, 0, 0]);
}

#[test]
fn a_hit_without_its_recording_is_counted() {
    let mut material = Material::new();
    let (_, loops) = material.lend();
    let mut stage = Stage::new(&(vec![constant()], loops));
    stage.equip(0, &KIT);
    stage.select(0, 0, 9);
    stage.load(0);
    stage.press(0, 0, 0, (0, 128));
    let mut track = Track::new();
    next(&mut stage, &mut track);
    next(&mut stage, &mut track);
    assert_eq!(counts(&track), [0, 0, 0, 1, 0]);
}

fn constant() -> Recording<'static> {
    static DATA: [u8; 192 * 32] = [0; 192 * 32];
    Recording::new(
        vave_engine::SampleFormat::ThreeBit,
        &DATA,
        22_050.0,
        32 * 505,
        1,
    )
    .unwrap()
}

/// A channel whose level can be far too high, so that a loud sound exceeds the largest number.
static BROKEN: ModuleDescriptor = ModuleDescriptor::declare(CHANNEL.kind(), &BROKEN_PARAMETERS);

static BROKEN_PARAMETERS: [Descriptor; 5] = {
    let [first, second, third, fourth] = MACRO_PARAMETERS;
    let curve = Curve::Linear {
        min: 1.0,
        max: f32::MAX,
    };
    [
        first,
        second,
        third,
        fourth,
        Descriptor::new(4, "Level", Unit::None, curve, Norm::ZERO),
    ]
};

#[test]
fn a_broken_block_is_silent_and_the_track_starts_anew() {
    let mut material = Material::new();
    let material = material.lend();
    let [first, slot] = [0, 1].map(|index| Place::Insert(InsertIndex::new(index).unwrap()));
    for (instrument, number) in [(&SYNTHESIZER, 40), (&KIT, 1), (&SAMPLER, 2)] {
        let mut stage = Stage::new(&material);
        stage.equip(0, instrument);
        stage.change(0, PatchChange::Module(Place::Channel, Some(&BROKEN)));
        stage.change(0, PatchChange::Module(first, Some(&DISTORTION)));
        stage.set(0, first, 1, Norm::ONE);
        stage.change(0, PatchChange::Module(slot, Some(&FILTER)));
        stage.set(0, slot, 2, Norm::saturating(20_000));
        stage.set(0, slot, 3, Norm::ONE);
        let last = Place::Insert(InsertIndex::new(2).unwrap());
        stage.change(0, PatchChange::Module(last, Some(&UNKNOWN)));
        if instrument == &SYNTHESIZER {
            stage.set(0, Place::Instrument, 19, Norm::ONE);
        }
        stage.load(0);
        for key in 0..4 {
            stage.press(
                0,
                0,
                key,
                (number + if number == 40 { key } else { 0 }, 128),
            );
        }
        let mut track = Track::new();
        let mut block = 0;
        while track.report().peaks()[0] <= 1.1 && block < 200 {
            next(&mut stage, &mut track);
            block += 1;
        }
        assert!(track.report().peaks()[0] > 1.1, "{number}");
        assert_eq!(track.report().count(Fault::BrokenBlock), 0);

        stage.set(0, Place::Channel, 4, Norm::ONE);
        next(&mut stage, &mut track);
        assert_eq!(track.report().count(Fault::BrokenBlock), 1, "{number}");
        assert!(is_silent(track.audio()));
        assert_eq!(track.report().peaks(), [0.0; 2]);

        stage.set(0, Place::Channel, 4, Norm::ZERO);
        for _ in 0..10 {
            next(&mut stage, &mut track);
            assert!(is_silent(track.audio()), "the notes and the filter ended");
        }
        stage.press(0, (block + 11) * BLOCK, 9, (number, 128));
        next(&mut stage, &mut track);
        next(&mut stage, &mut track);
        assert!(!is_silent(track.audio()), "{number} plays again");
        assert_eq!(track.report().count(Fault::BrokenBlock), 1);
        assert_eq!(track.report().count(Fault::UnknownModule), 1);
    }
}
