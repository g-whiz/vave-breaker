use vave_mod::{
    Amount, ClipTime, Connection, Curve, Descriptor, Interpolation, Keyframe, Lane, ModulatorKind,
    Norm, NoteValues, ParameterIndex, Patch, PatchChange, Place, SLOTS, Scope, Segment, SlotIndex,
    SongPosition, Source, StepIndex, Sum, TICK_SECONDS, Unit, VOICES, VoiceIndex,
};

use crate::{
    random::Random,
    setup::{
        ENGINE, FIRST_VOICE_PARAMETER, LEVEL, PAN, Track, assert_close, lane_index, leaked,
        macro_source, slot, voice_index,
    },
};

const KINDS: [ModulatorKind; 4] = [
    ModulatorKind::Lfo,
    ModulatorKind::Envelope,
    ModulatorKind::Steps,
    ModulatorKind::Random,
];

fn norm(steps: u16) -> Norm {
    Norm::new(steps).unwrap()
}

fn amount(steps: i16) -> Amount {
    Amount::new(steps).unwrap()
}

fn constant(value: Norm) -> Segment {
    Segment::new(value, value, Interpolation::Hold, 0, 0)
}

#[test]
fn a_value_follows_its_base_without_a_tick() {
    let mut track = Track::new();
    let sound = track.instrument(3);
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
    track.apply(PatchChange::Base(sound, norm(8192)));
    assert_close(track.modulation.track_value(sound), 0.25, 0.0);
}

#[test]
fn a_lane_replaces_the_base_value() {
    let mut track = Track::new();
    let [replaced, other] = [0, 1].map(|number| track.instrument(number));
    for parameter in [replaced, other] {
        track.apply(PatchChange::Base(parameter, norm(8192)));
    }
    track.automate(0, replaced);
    track.automate(1, other);
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.25, 0.0);

    for lane in 0..2 {
        let segment = Some(constant(norm(24_576)));
        track.modulation.set_segment(lane_index(lane), segment);
    }
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.75, 1e-6);
    assert_close(track.modulation.track_value(other), 0.75, 1e-6);

    track.apply(PatchChange::Base(replaced, Norm::ONE));
    track.tick();
    assert_close(track.modulation.track_value(replaced), 0.75, 1e-6);
    track.modulation.set_segment(lane_index(0), None);
    track.apply(PatchChange::Lane(lane_index(1), None));
    track.tick();
    assert_close(track.modulation.track_value(replaced), 1.0, 0.0);
    assert_close(track.modulation.track_value(other), 0.25, 0.0);
}

#[test]
fn a_lane_on_a_choice_holds_its_value() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    let shape = track.parameter(place, 0);
    track.automate(0, shape);
    let segment = Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Linear, 0, 1 << 30);
    track.modulation.set_segment(lane_index(0), Some(segment));
    for _ in 0..5 {
        track.tick();
        assert_close(track.modulation.track_value(shape), 0.0, 0.0);
    }
}

#[test]
fn a_segment_without_a_lane_is_ignored() {
    let mut track = Track::new();
    let segment = Some(constant(Norm::ONE));
    track.modulation.set_segment(lane_index(0), segment);
    let sound = track.instrument(0);
    track.automate(0, sound);
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);

    track.modulation.set_segment(lane_index(0), segment);
    let module = track.modulation.patch().module(Place::Instrument);
    track.apply(PatchChange::Module(Place::Instrument, module));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
}

#[test]
fn an_automated_macro_moves_its_targets() {
    let mut track = Track::new();
    let sound = track.instrument(0);
    track.apply(PatchChange::Base(sound, Norm::ZERO));
    track.connect(Connection::new(macro_source(2), sound, Amount::ONE));
    let number = track.parameter(Place::Channel, 2);
    track.apply(PatchChange::Base(number, norm(8192)));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.25, 1e-6);
    track.automate(0, number);
    let segment = Some(constant(norm(24_576)));
    track.modulation.set_segment(lane_index(0), segment);
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.75, 1e-6);
}

#[test]
fn the_values_of_a_note_need_no_connection() {
    let mut track = Track::new();
    let [level, pan, engine] = [LEVEL, PAN, ENGINE].map(|number| track.instrument(number));
    track.apply(PatchChange::Base(level, Norm::ONE));
    let quiet = NoteValues::new(0, 60.0, norm(8192))
        .with_pan(amount(-4096))
        .with_engine_value(amount(8192));
    track.modulation.note_on(voice_index(0), &quiet);
    track.note_on(1, 1);
    track.tick();
    let value = |parameter, voice| track.modulation.voice_value(parameter, voice_index(voice));
    assert_close(value(level, 0), 0.25, 1e-6);
    assert_close(value(pan, 0), 0.25, 1e-6);
    assert_close(value(engine, 0), 1.0, 1e-6);
    assert_close(value(level, 1), 1.0, 1e-6);
    assert_close(value(pan, 1), 0.5, 1e-6);
    assert_close(value(engine, 1), 0.5, 1e-6);
}

#[test]
fn a_parameter_that_only_a_note_moves_follows_its_base_its_lane_and_the_next_note() {
    let mut track = Track::new();
    let pan = track.instrument(PAN);
    let start = |track: &mut Track, voice, steps| {
        let note = NoteValues::new(0, 60.0, Norm::ONE).with_pan(amount(steps));
        track.modulation.note_on(voice_index(voice), &note);
    };
    let check = |track: &mut Track, expected: [f32; 2]| {
        for _ in 0..2 {
            track.tick();
            for (voice, expected) in [3, 1].into_iter().zip(expected) {
                let value = track.modulation.voice_value(pan, voice_index(voice));
                assert_close(value, expected, 1e-6);
            }
        }
    };
    start(&mut track, 3, 4096);
    start(&mut track, 1, -4096);
    check(&mut track, [0.75, 0.25]);
    track.apply(PatchChange::Base(pan, norm(8192)));
    check(&mut track, [0.5, 0.0]);
    track.automate(0, pan);
    let segment = Some(constant(norm(24_576)));
    track.modulation.set_segment(lane_index(0), segment);
    check(&mut track, [1.0, 0.5]);
    track.apply(PatchChange::Lane(lane_index(0), None));
    check(&mut track, [0.5, 0.0]);
    start(&mut track, 1, 8192);
    check(&mut track, [0.5, 0.75]);
    let level = track.instrument(LEVEL);
    track.connect(Connection::new(macro_source(0), level, Amount::ONE));
    check(&mut track, [0.5, 0.75]);
}

#[test]
fn a_voice_keeps_its_values_when_others_start_and_end() {
    let mut track = Track::new();
    let pan = track.instrument(PAN);
    let random = track.probe(Source::NoteRandom, FIRST_VOICE_PARAMETER);
    track.note_on(2, 7);
    track.tick();
    let kept = track.modulation.voice_value(random, voice_index(2));
    let note = NoteValues::new(2, 60.0, Norm::ONE).with_pan(amount(4096));
    let check = |track: &Track| {
        let value = |parameter| track.modulation.voice_value(parameter, voice_index(2));
        assert_close(value(random), kept, 0.0);
        assert_close(value(pan), 0.5, 1e-6);
    };
    for voice in [0, 3] {
        track.modulation.note_on(voice_index(voice), &note);
        check(&track);
        track.tick();
        check(&track);
    }
    for voice in [3, 0] {
        track.modulation.end_voice(voice_index(voice));
        check(&track);
        track.tick();
        check(&track);
    }
}

#[test]
fn a_modulator_follows_each_change_of_its_parameters() {
    for scope in [Scope::Track, Scope::Voice] {
        let mut track = Track::new();
        let place = track.set_slot(0, ModulatorKind::Envelope, scope);
        for number in [0, 2] {
            track.set(place, number, Norm::ZERO);
        }
        let sustain = track.parameter(place, 3);
        let output = track.probe(slot(0), FIRST_VOICE_PARAMETER);
        track.note_on(0, 0);
        let check = |track: &mut Track, expected| {
            for _ in 0..2 {
                track.tick();
                assert_close(track.voice_probe(output, 0), expected, 1e-6);
            }
        };
        check(&mut track, 0.5);
        track.apply(PatchChange::Base(sustain, norm(8192)));
        check(&mut track, 0.25);
        track.automate(0, sustain);
        let segment = Some(constant(norm(24_576)));
        track.modulation.set_segment(lane_index(0), segment);
        check(&mut track, 0.75);
        track.apply(PatchChange::Lane(lane_index(0), None));
        check(&mut track, 0.25);
        let connection = Connection::new(macro_source(0), sustain, Amount::ONE);
        let index = track.connect(connection);
        let number = track.parameter(Place::Channel, 0);
        track.apply(PatchChange::Base(number, norm(16_384)));
        check(&mut track, 0.75);
        track.apply(PatchChange::Connection(index, None));
        check(&mut track, 0.25);
    }
}

#[test]
fn a_target_of_the_track_follows_the_last_voice_and_keeps_its_value() {
    let mut track = Track::new();
    let level = track.probe(Source::NoteLevel, 0);
    let place = track.set_slot(0, ModulatorKind::Envelope, Scope::Voice);
    track.set(place, 0, Norm::ZERO);
    track.set(place, 3, Norm::ONE);
    let output = track.probe(slot(0), 1);
    for (voice, steps) in [(3, 32_768), (1, 16_384)] {
        let note = NoteValues::new(0, 60.0, norm(steps));
        track.modulation.note_on(voice_index(voice), &note);
        track.tick();
        assert_close(track.track_probe(level), norm(steps).to_f32(), 1e-6);
        assert_close(track.track_probe(output), 1.0, 1e-6);
    }
    track.modulation.end_voice(voice_index(1));
    track.modulation.note_off(voice_index(3));
    track.run(2.0);
    assert_close(track.track_probe(level), 0.5, 1e-6);
    assert_close(track.track_probe(output), 1.0, 1e-6);
}

#[test]
fn a_slot_reads_lower_slots_in_the_same_tick() {
    let mut track = Track::new();
    let steps = track.set_slot(0, ModulatorKind::Steps, Scope::Track);
    let change = |value| {
        let step = StepIndex::new(0).unwrap();
        PatchChange::Step(SlotIndex::new(0).unwrap(), step, value)
    };
    track.apply(change(Amount::ONE));
    track.set(steps, 0, Norm::ZERO);
    let envelope = track.set_slot(1, ModulatorKind::Envelope, Scope::Voice);
    for number in [0, 2] {
        track.set(envelope, number, Norm::ZERO);
    }
    let sustain = track.parameter(envelope, 3);
    track.connect(Connection::new(slot(0), sustain, Amount::ONE));
    let output = track.probe(slot(1), FIRST_VOICE_PARAMETER);
    track.note_on(0, 0);
    track.tick();
    assert_close(track.voice_probe(output, 0), 1.0, 1e-6);
    track.apply(change(amount(-8192)));
    track.tick();
    assert_close(track.voice_probe(output, 0), 0.0, 1e-6);
}

#[test]
fn every_entry_can_be_in_use_at_once() {
    let mut track = Track::new();
    for number in 0..4 {
        track.set(Place::Channel, number, Norm::ONE);
    }
    let quarter = amount(4096);
    for number in 0..16 {
        let target = track.instrument(number);
        track.connect(Connection::new(macro_source(0), target, quarter));
        let target = track.instrument(FIRST_VOICE_PARAMETER + number);
        track.connect(Connection::new(Source::NoteLevel, target, quarter));
    }
    for lane in 0..8 {
        let target = track.instrument(30 + lane);
        track.automate(lane, target);
        let segment = Some(constant(norm(24_576)));
        track.modulation.set_segment(lane_index(lane), segment);
    }
    let note = NoteValues::new(0, 60.0, Norm::ONE)
        .with_pan(quarter)
        .with_engine_value(quarter);
    for voice in 0..4 {
        track.modulation.note_on(voice_index(voice), &note);
    }
    track.tick();
    for number in (0..16).chain(30..38) {
        let value = track.modulation.track_value(track.instrument(number));
        assert_close(value, 0.75, 1e-6);
    }
    let moved = (0..16).map(|number| FIRST_VOICE_PARAMETER + number);
    for number in moved.chain([PAN, ENGINE]) {
        for voice in 0..4 {
            let parameter = track.instrument(number);
            let value = track.modulation.voice_value(parameter, voice_index(voice));
            assert_close(value, 0.75, 1e-6);
        }
    }
    let idle = track.instrument(20);
    assert_close(track.modulation.track_value(idle), 0.5, 0.0);
}

#[test]
fn a_voice_plays_on_when_an_earlier_one_ends() {
    let play = |others: bool| {
        let mut track = Track::new();
        for (index, kind) in (0..).zip(KINDS) {
            let place = track.set_slot(index, kind, Scope::Voice);
            track.probe(slot(index), FIRST_VOICE_PARAMETER + index);
            if kind != ModulatorKind::Envelope {
                let division = if kind == ModulatorKind::Lfo || kind == ModulatorKind::Steps {
                    2
                } else {
                    1
                };
                track.set(place, division, Norm::for_choice(3, 13));
            }
        }
        let step = |step, steps| {
            let slot = SlotIndex::new(2).unwrap();
            PatchChange::Step(slot, StepIndex::new(step).unwrap(), amount(steps))
        };
        for index in 0..16 {
            track.apply(step(index, 1000 * i16::from(index)));
        }
        track.probe(Source::NoteRandom, FIRST_VOICE_PARAMETER + 4);
        if others {
            track.note_on(2, 1);
        }
        track.run(0.1);
        let note = NoteValues::new(9, 72.0, Norm::HALF).with_pan(amount(4096));
        track.modulation.note_on(voice_index(3), &note);
        track.run(0.05);
        let mut values = Vec::new();
        for tick in 0..300 {
            if others && tick == 3 {
                track.modulation.end_voice(voice_index(2));
            }
            for number in FIRST_VOICE_PARAMETER..=ENGINE {
                let parameter = track.instrument(number);
                values.push(
                    track
                        .modulation
                        .voice_value(parameter, voice_index(3))
                        .to_bits(),
                );
            }
            track.tick();
        }
        values
    };
    assert_eq!(play(true), play(false));
}

#[test]
fn a_new_base_of_a_macro_moves_its_targets_without_another_change() {
    let mut track = Track::new();
    let target = track.probe(macro_source(0), 3);
    track.tick();
    track.tick();
    let number = track.parameter(Place::Channel, 0);
    track.apply(PatchChange::Base(number, Norm::HALF));
    track.tick();
    assert_close(track.track_probe(target), 0.5, 1e-6);
}

#[test]
fn a_new_seed_changes_the_random_values_of_a_slot_that_runs() {
    let play = |early: bool| {
        let mut track = Track::new();
        let seed = PatchChange::Seed {
            project: 77,
            track: 1,
        };
        if early {
            track.apply(seed);
        }
        track.set_slot(0, ModulatorKind::Random, Scope::Track);
        let target = track.probe(slot(0), 3);
        track.tick();
        track.tick();
        track.apply(seed);
        track.tick();
        track.track_probe(target)
    };
    assert_close(play(false), play(true), 0.0);
}

#[test]
fn a_voice_that_starts_later_reads_a_macro_that_has_not_moved() {
    let mut track = Track::new();
    let target = track.instrument(FIRST_VOICE_PARAMETER);
    let level = Connection::new(Source::NoteLevel, target, amount(8192));
    track.connect(level.scaled_by(macro_source(0)));
    track.set(Place::Channel, 0, Norm::ONE);
    track.note_on(1, 1);
    track.tick();
    track.tick();
    track.note_on(3, 2);
    track.tick();
    assert_close(track.voice_probe(target, 3), 1.0, 1e-6);
}

#[test]
fn a_note_that_ends_before_the_next_tick_leaves_the_targets_of_the_track_alone() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Envelope, Scope::Voice);
    track.set(place, 0, Norm::ZERO);
    track.set(place, 3, Norm::ONE);
    let output = track.probe(slot(0), 1);
    track.note_on(1, 1);
    track.tick();
    assert_close(track.track_probe(output), 1.0, 1e-6);
    track.note_on(3, 2);
    track.modulation.end_voice(voice_index(3));
    for _ in 0..2 {
        track.tick();
        assert_close(track.track_probe(output), 1.0, 1e-6);
    }
}

/// Fills a track with random modulators, values, connections, and lanes.
fn random_track(random: &mut Random) -> Track {
    let mut track = Track::new();
    fill(&mut track, random);
    track
}

fn fill(track: &mut Track, random: &mut Random) {
    track.apply(PatchChange::Seed {
        project: random.word(),
        track: random.byte_below(4),
    });
    for slot in SlotIndex::all() {
        let index = slot.number();
        let scope = if random.below(2) == 0 {
            Scope::Track
        } else {
            Scope::Voice
        };
        let place = track.set_slot(index, KINDS[usize::from(random.byte_below(4))], scope);
        for descriptor in place_parameters(track.modulation.patch(), place) {
            track.set(place, descriptor, random.norm());
        }
        for step in StepIndex::all() {
            let change = PatchChange::Step(slot, step, random.amount());
            track.modulation.apply(&change).unwrap_or_default();
        }
    }
    for number in 0..128 {
        track.set(Place::Instrument, number, random.norm());
    }
    for number in 0..4 {
        track.set(Place::Channel, number, random.norm());
    }
    for _ in 0..200 {
        let Some(index) = track.modulation.patch().vacant_connection() else {
            break;
        };
        let source = |random: &mut Random| match random.below(8) {
            0 => macro_source(random.byte_below(4)),
            1 => Source::NoteLevel,
            2 => Source::KeyTracking,
            3 => Source::NoteRandom,
            _ => slot(random.byte_below(SLOTS)),
        };
        let place = if random.below(2) == 0 {
            Place::Instrument
        } else {
            Place::Slot(SlotIndex::new(random.byte_below(SLOTS)).unwrap())
        };
        let Some(target) = track
            .modulation
            .patch()
            .parameter(place, random.byte_below(128))
        else {
            continue;
        };
        let mut connection = Connection::new(source(random), target, random.amount());
        if random.below(2) == 0 {
            connection = connection.scaled_by(source(random));
        }
        let change = PatchChange::Connection(index, Some(connection));
        track.modulation.apply(&change).unwrap_or_default();
    }
    for lane in 0..8 {
        let parameter = track.instrument(lane * 16 + random.byte_below(16));
        track.automate(lane, parameter);
        let segment = Segment::new(
            random.norm(),
            random.norm(),
            Interpolation::Smooth,
            random.word(),
            random.below(1 << 24),
        );
        track
            .modulation
            .set_segment(lane_index(lane), Some(segment));
    }
}

fn place_parameters(patch: &Patch, place: Place) -> Vec<u8> {
    patch
        .module(place)
        .unwrap()
        .parameters()
        .iter()
        .map(Descriptor::number)
        .collect()
}

/// Plays random notes, in which note `n` takes the voice `voices[n % 4]`, and
/// returns the bits of every value by note.
fn play(track: &mut Track, random: &mut Random, voices: [u8; VOICES]) -> Vec<u32> {
    let mut bits = Vec::new();
    for tick in 0..400_u32 {
        if tick % 25 == 0 {
            let count = tick / 25;
            let voice = voice_index(voices[count as usize % VOICES]);
            let note = NoteValues::new(
                count,
                40.0 + f32::from(random.byte_below(50)),
                random.norm(),
            )
            .with_pan(random.amount())
            .with_engine_value(random.amount());
            track.modulation.end_voice(voice);
            track.modulation.note_on(voice, &note);
        }
        if tick % 60 == 59 {
            let voice = voices[usize::from(random.byte_below(VOICES))];
            track.modulation.note_off(voice_index(voice));
        }
        if tick == 200 {
            track.modulation.start_clip(track.position);
        }
        track.tick();
        for number in 0..128 {
            let parameter = track.instrument(number);
            bits.push(track.modulation.track_value(parameter).to_bits());
            for voice in voices.into_iter().take(tick as usize / 25 + 1) {
                let value = track.modulation.voice_value(parameter, voice_index(voice));
                assert!((0.0..=1.0).contains(&value), "{value} in tick {tick}");
                bits.push(value.to_bits());
            }
        }
        for index in SlotIndex::all() {
            for number in place_parameters(track.modulation.patch(), Place::Slot(index)) {
                let parameter = track.parameter(Place::Slot(index), number);
                let value = track.modulation.track_value(parameter);
                assert!(value.is_finite(), "{value} in tick {tick}");
            }
        }
    }
    bits
}

#[test]
fn random_patches_give_the_same_bits_for_any_voice_allocation() {
    for seed in 0..12 {
        let run = |voices| {
            let mut random = Random::new(0xbb67_ae85 ^ (seed << 8));
            let mut track = random_track(&mut random);
            play(&mut track, &mut random, voices)
        };
        let first = run([0, 1, 2, 3]);
        assert!(first == run([0, 1, 2, 3]), "seed {seed}");
        assert!(first == run([2, 0, 3, 1]), "seed {seed}");
    }
}

#[test]
fn a_loaded_patch_plays_like_the_same_patch_on_a_new_track() {
    for (seed, was_loaded) in (0..12).flat_map(|seed| [(seed, false), (seed, true)]) {
        let random = || Random::new(0x510e_527f ^ (seed << 8));
        let mut old = if was_loaded {
            random()
        } else {
            Random::new(0x3c6e_f372 ^ (seed << 8))
        };
        let mut used = random_track(&mut old);
        play(&mut used, &mut old, [0, 1, 2, 3]);
        let origin = SongPosition::new(1, 1 << 30);
        used.modulation.start_clip(origin);

        let mut new = Track::new();
        new.position = used.position;
        new.modulation.set_position(new.position);
        new.modulation.start_clip(origin);
        fill(&mut new, &mut random());
        for lane in 0..8 {
            new.modulation.set_segment(lane_index(lane), None);
        }

        let patch = new.modulation.patch().clone();
        used.modulation.load(&patch);
        assert_eq!(used.modulation.patch(), &patch);
        for (descriptor, parameter) in patch.parameters(Place::Instrument) {
            let base = descriptor.curve().apply(Sum::from(patch.base(parameter)));
            assert_close(used.modulation.track_value(parameter), base, 0.0);
            assert_close(
                used.modulation.voice_value(parameter, voice_index(1)),
                base,
                0.0,
            );
            assert_close(used.modulation.modulation(parameter), 0.0, 0.0);
        }
        for tick in 0..40 {
            used.tick();
            new.tick();
            assert!(all_values(&used) == all_values(&new), "seed {seed}, {tick}");
        }
        let [used, new] =
            [used, new].map(|mut track| play(&mut track, &mut random(), [2, 0, 3, 1]));
        assert!(used == new, "seed {seed}");
    }
}

/// Returns the bits of every value of every parameter, also of silent voices.
fn all_values(track: &Track) -> Vec<u32> {
    let modulation = &track.modulation;
    ParameterIndex::all()
        .flat_map(|parameter| {
            let shared = [
                modulation.track_value(parameter),
                modulation.modulation(parameter),
            ];
            let voices =
                VoiceIndex::all().map(move |voice| modulation.voice_value(parameter, voice));
            shared.into_iter().chain(voices)
        })
        .map(f32::to_bits)
        .collect()
}

#[test]
fn a_voice_that_starts_again_has_forgotten_its_last_note() {
    for kind in KINDS {
        for voice in 0..4 {
            let mut track = Track::new();
            track.set_slot(0, kind, Scope::Voice);
            let sound = track.probe(slot(0), FIRST_VOICE_PARAMETER);
            let start = |track: &mut Track| {
                track.note_on(voice, 0);
                [(); 20].map(|()| {
                    track.tick();
                    track.voice_probe(sound, voice).to_bits()
                })
            };
            let first = start(&mut track);
            (0..4)
                .filter(|other| *other != voice)
                .for_each(|other| track.note_on(other, 1));
            track.run(0.3);
            track.modulation.end_voice(voice_index(voice));
            assert_eq!(start(&mut track), first, "{kind:?}, voice {voice}");
        }
    }
}

#[test]
fn random_connections_match_a_sum_in_f64() {
    let mut random = Random::new(0xa54f_f53a);
    for _ in 0..200 {
        let mut track = Track::new();
        let macros = [(); 4].map(|()| random.norm());
        for (number, value) in (0..).zip(macros) {
            track.set(Place::Channel, number, value);
        }
        let (level, pitch) = (random.norm(), f32::from(random.byte_below(120)));
        let sources = |index: u8| match index {
            0..4 => (
                macro_source(index),
                f64::from(macros[usize::from(index)].to_f32()),
            ),
            4 => (Source::NoteLevel, f64::from(level.to_f32())),
            _ => (Source::KeyTracking, (f64::from(pitch) - 60.0) / 60.0),
        };
        let parameter = track.instrument(PAN);
        let (base, lane, pan) = (random.norm(), random.norm(), random.amount());
        track.apply(PatchChange::Base(parameter, base));
        track.automate(0, parameter);
        track
            .modulation
            .set_segment(lane_index(0), Some(constant(lane)));
        let mut exact = f64::from(lane.to_f32()) + f64::from(pan.to_f32());
        for number in 0..32 {
            let (source, value) = sources(random.byte_below(if number < 16 { 4 } else { 6 }));
            let (scaling, factor) = sources(random.byte_below(4));
            let amount = random.amount();
            let connection = Connection::new(source, parameter, amount).scaled_by(scaling);
            track.connect(connection);
            exact += f64::from(amount.to_f32()) * value * factor;
        }
        let note = NoteValues::new(0, pitch, level).with_pan(pan);
        track.modulation.note_on(voice_index(2), &note);
        track.modulation.tick(SongPosition::START);
        let value = f64::from(track.modulation.voice_value(parameter, voice_index(2)));
        let error = (value - exact.clamp(0.0, 1.0)).abs();
        assert!(error <= 1e-4, "the error is {error}");
    }
}

#[test]
fn a_connection_ends_with_its_source() {
    let mut track = Track::new();
    let place = track.set_slot(0, ModulatorKind::Lfo, Scope::Track);
    track.set(place, 0, Norm::ONE);
    let sound = track.probe(slot(0), 0);
    track.tick();
    assert_close(track.modulation.track_value(sound), 1.0, 1e-6);
    track.apply(PatchChange::Slot(SlotIndex::new(0).unwrap(), None));
    track.tick();
    assert_close(track.modulation.track_value(sound), 0.5, 0.0);
}

#[test]
fn a_keyframe_inside_a_tick_takes_effect_in_that_tick() {
    const KEYFRAME: u32 = 10 * 32 + 11;
    let keyframes = [
        Keyframe::new(0, norm(8192)),
        Keyframe::new(KEYFRAME, norm(24_576)),
    ];
    let segment = |interpolation, position, is_in_clip| {
        if is_in_clip {
            let time = ClipTime::new(1600, position, 32.0);
            return Segment::in_clip(&keyframes, interpolation, time).unwrap();
        }
        let (from, to, start, length) = if position < KEYFRAME {
            (norm(8192), norm(24_576), 0, KEYFRAME)
        } else {
            (norm(24_576), norm(8192), KEYFRAME, 1600 - KEYFRAME)
        };
        let [phase, increment] = [position - start, 32]
            .map(|frames| u32::try_from((u64::from(frames) << 32) / u64::from(length)).unwrap());
        Segment::new(from, to, interpolation, phase, increment)
    };
    for interpolation in [Interpolation::Hold, Interpolation::Linear] {
        for is_in_clip in [true, false] {
            let mut track = Track::new();
            let sound = track.instrument(FIRST_VOICE_PARAMETER);
            track.automate(0, sound);
            for tick in 0..50_u16 {
                let end = f32::from((tick + 1) * 32);
                if tick == 0 || tick == 10 {
                    let segment = segment(interpolation, u32::from(tick + 1) * 32, is_in_clip);
                    track.modulation.set_segment(lane_index(0), Some(segment));
                    track.note_on(0, 0);
                }
                track.tick();
                let expected = match (interpolation, tick < 10) {
                    (Interpolation::Hold, true) => 0.25,
                    (Interpolation::Hold, false) => 0.75,
                    (_, true) => 0.25 + 0.5 * end / 331.0,
                    (_, false) => 0.75 - 0.5 * (end - 331.0) / 1269.0,
                };
                let value = track.modulation.voice_value(sound, voice_index(0));
                assert_close(value, expected, 1e-5);
            }
        }
    }
}

/// How a caller sends a segment again after a change of tempo.
#[derive(Clone, Copy, Debug)]
enum Resent {
    WithBothKeyframes,
    FromThePresentValue,
}

#[test]
fn a_change_of_tempo_keeps_a_lane_smooth_and_on_time() {
    const QUARTER: f32 = 1_048_576.0;
    const LENGTH: f32 = 2.0;
    let quarters_per_tick = |tempo: f32| tempo / 60.0 * TICK_SECONDS;
    for (first, second) in [(120.0, 180.0), (180.0, 120.0), (40.0, 240.0)] {
        for resent in [Resent::WithBothKeyframes, Resent::FromThePresentValue] {
            let mut track = Track::new();
            let sound = track.instrument(0);
            track.automate(0, sound);
            let segment = |from: Norm, start: f32, position: f32, step: f32| {
                let scale = 4_294_967_296.0 / (LENGTH - start);
                let [phase, increment] = [position - start, step].map(|part| units(part * scale));
                Segment::new(from, Norm::ONE, Interpolation::Linear, phase, increment)
            };
            let step = quarters_per_tick(first);
            let mut position = step;
            let start = segment(Norm::ZERO, 0.0, position, step);
            track.modulation.set_segment(lane_index(0), Some(start));
            track.tick();
            while position < 0.9 {
                position += step;
                track.tick();
            }
            let mut previous = track.modulation.track_value(sound);
            assert_close(previous, position / LENGTH, 1e-4);

            let step = quarters_per_tick(second);
            let next = match resent {
                Resent::WithBothKeyframes => {
                    let keyframes = [
                        Keyframe::new(0, Norm::ZERO),
                        Keyframe::new(units(LENGTH * QUARTER), Norm::ONE),
                    ];
                    let end = units((position + step) * QUARTER);
                    let time = ClipTime::new(units(4.0 * QUARTER), end, step * QUARTER);
                    Segment::in_clip(&keyframes, Interpolation::Linear, time).unwrap()
                }
                Resent::FromThePresentValue => {
                    let present = Norm::new(u16::try_from(units(previous * 32_768.0)).unwrap());
                    segment(present.unwrap(), position, position + step, step)
                }
            };
            track.modulation.set_segment(lane_index(0), Some(next));
            while position < LENGTH {
                position += step;
                track.tick();
                let value = track.modulation.track_value(sound);
                assert_close(value, (position / LENGTH).min(1.0), 1e-4);
                let movement = value - previous;
                assert!(
                    (0.0..=step / LENGTH + 1e-4).contains(&movement),
                    "{resent:?} moves by {movement}"
                );
                previous = value;
            }
            assert_close(previous, 1.0, 1e-6);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the tests pass positive numbers in the range of a u32"
)]
fn units(value: f32) -> u32 {
    value as u32
}

#[test]
fn the_sum_of_the_modulation_leaves_out_the_base_value_and_the_lane() {
    let mut track = Track::new();
    track.apply(PatchChange::Module(
        Place::NoteEffects,
        Some(leaked(&EFFECT)),
    ));
    let effect = track.parameter(Place::NoteEffects, 0);
    assert_close(track.modulation.modulation(effect), 0.0, 0.0);
    for number in 0..2 {
        track.set(Place::Channel, number, Norm::ONE);
        track.connect(Connection::new(macro_source(number), effect, Amount::ONE));
    }
    let quarter = Connection::new(Source::NoteLevel, effect, amount(-4096));
    track.connect(quarter);
    track.set(Place::NoteEffects, 0, norm(8192));
    track.tick();
    assert_close(track.modulation.modulation(effect), 2.0, 1e-6);
    track.automate(0, effect);
    let lane = Some(constant(Norm::HALF));
    track.modulation.set_segment(lane_index(0), lane);
    track.note_on(3, 0);
    track.tick();
    assert_close(track.modulation.modulation(effect), 1.75, 1e-6);

    let sound = track.instrument(FIRST_VOICE_PARAMETER);
    track.connect(Connection::new(Source::NoteLevel, sound, Amount::ONE));
    track.connect(Connection::new(macro_source(0), sound, amount(4096)));
    track.tick();
    assert_close(track.modulation.modulation(sound), 0.25, 1e-6);
}

#[test]
fn a_value_is_its_base_value_with_the_sum_of_the_modulation() {
    let mut random = Random::new(0x0dd5_ea11);
    for _ in 0..20 {
        let mut track = random_track(&mut random);
        for lane in 0..8 {
            track.apply(PatchChange::Lane(lane_index(lane), None));
        }
        for voice in 0..3 {
            track.note_on(voice, 0);
        }
        track.run(0.05);
        for number in 0..128 {
            let parameter = track.instrument(number);
            let base = track.modulation.patch().base(parameter).to_f32();
            let sum = Sum::new(base).offset(track.modulation.modulation(parameter));
            assert_close(track.modulation.track_value(parameter), sum.limited(), 1e-5);
        }
    }
}

static EFFECT: [Descriptor; 1] = [Descriptor::new(
    0,
    "P",
    Unit::None,
    Curve::Linear { min: 0.0, max: 1.0 },
    Norm::HALF,
)];

/// What a lane does between its last keyframe and the end of the clip.
#[derive(Clone, Copy, Debug)]
enum ClipEnd {
    Wrap,
    Hold,
    Reach(Norm),
}

#[test]
fn a_segment_expresses_every_end_of_a_clip() {
    const CLIP: u32 = 1605;
    const FIRST: u32 = 107;
    const LAST: u32 = 1201;
    let [first, last, own] = [8192, 24_576, 32_768].map(norm);
    for end in [ClipEnd::Wrap, ClipEnd::Hold, ClipEnd::Reach(own)] {
        let segment = |start: u32, stop: u32, from: Norm, to: Norm, position: u32| {
            let length = u64::from(stop - start);
            let [phase, increment] = [position - start, 32]
                .map(|frames| u32::try_from((u64::from(frames) << 32) / length).unwrap());
            let segment = Segment::new(from, to, Interpolation::Linear, phase, increment);
            (start, stop, segment)
        };
        let mut track = Track::new();
        let sound = track.instrument(0);
        track.automate(0, sound);
        let mut sent = None;
        for tick in 1..160 {
            let position = CLIP + tick * 32;
            let pass = position / CLIP * CLIP;
            let (start, stop, next) = match (position - pass, end) {
                (0..FIRST, ClipEnd::Wrap) => {
                    segment(pass - CLIP + LAST, pass + FIRST, last, first, position)
                }
                (0..FIRST, _) => segment(pass, pass + FIRST, first, first, position),
                (FIRST..LAST, _) => segment(pass + FIRST, pass + LAST, first, last, position),
                (_, ClipEnd::Wrap) => {
                    let stop = pass + CLIP + FIRST;
                    segment(pass + LAST, stop, last, first, position)
                }
                (_, ClipEnd::Hold) => segment(pass + LAST, pass + CLIP, last, last, position),
                (_, ClipEnd::Reach(own)) => segment(pass + LAST, pass + CLIP, last, own, position),
            };
            if sent != Some((start, stop)) {
                track.modulation.set_segment(lane_index(0), Some(next));
                sent = Some((start, stop));
            }
            track.tick();

            let place = f32::from(u16::try_from(position - pass).unwrap());
            let expected = match (position - pass, end) {
                (0..FIRST, ClipEnd::Wrap) => 0.75 - (place + 404.0) / 1022.0,
                (0..FIRST, _) => 0.25,
                (FIRST..LAST, _) => 0.25 + 0.5 * (place - 107.0) / 1094.0,
                (_, ClipEnd::Wrap) => 0.75 - 0.5 * (place - 1201.0) / 511.0,
                (_, ClipEnd::Hold) => 0.75,
                (_, ClipEnd::Reach(_)) => 0.75 + 0.25 * (place - 1201.0) / 404.0,
            };
            let value = track.modulation.track_value(sound);
            assert_close(value, expected, 1e-5);
        }
        let (_, _, mut reached) = segment(LAST, CLIP, last, own, LAST);
        for _ in 0..13 {
            reached.advance();
        }
        assert_close(reached.value(), 1.0, 0.0);
    }
}

#[test]
fn new_lanes_give_the_values_of_a_track_that_prepares_everything_again() {
    let mut random = Random::new(0x1a9e_5e75);
    for _ in 0..40 {
        let mut track = random_track(&mut random);
        for voice in 0..3 {
            track.note_on(voice, 0);
        }
        track.run(0.02);
        let module = track.modulation.patch().module(Place::NoteEffects);
        let everything = PatchChange::Module(Place::NoteEffects, module);
        for _ in 0..4 {
            let mut prepared = track.modulation.clone();
            let mut changes = Vec::new();
            for lane in 0..8 {
                if random.below(3) > 0 {
                    changes.push((lane, None));
                }
            }
            for lane in 0..8 {
                let place = match random.below(4) {
                    0 => Place::Channel,
                    1 => Place::Slot(SlotIndex::new(random.byte_below(SLOTS)).unwrap()),
                    _ => Place::Instrument,
                };
                let number = random.byte_below(if place == Place::Channel { 4 } else { 128 });
                let patch = track.modulation.patch();
                changes.push((lane, patch.parameter(place, number).map(Lane::new)));
            }
            for (lane, change) in changes {
                let segment = Some(constant(random.norm()));
                let change = PatchChange::Lane(lane_index(lane), change);
                for modulation in [&mut track.modulation, &mut prepared] {
                    modulation.apply(&change).unwrap_or_default();
                    modulation.set_segment(lane_index(lane), segment);
                }
            }
            prepared.apply(&everything).unwrap();
            for _ in 0..2 {
                track.tick();
                prepared.tick(track.position);
                for parameter in ParameterIndex::all() {
                    let [actual, expected] = [&track.modulation, &prepared].map(|track| {
                        [0, 1, 2]
                            .map(|voice| track.voice_value(parameter, voice_index(voice)).to_bits())
                    });
                    assert_eq!(actual, expected, "{parameter:?}");
                    let [actual, expected] = [&track.modulation, &prepared]
                        .map(|track| track.track_value(parameter).to_bits());
                    assert_eq!(actual, expected, "{parameter:?}");
                }
            }
        }
    }
}

#[test]
fn a_parameter_counts_as_moved_by_modulators_lanes_and_the_first_tick_of_a_note() {
    let [none, some] = [0, -3].map(amount);
    let notes = [Source::NoteLevel, Source::KeyTracking, Source::NoteRandom];
    for (source, scaling, amount, in_first_tick, later) in [
        (slot(0), None, some, true, true),
        (slot(3), None, some, true, true),
        (slot(0), None, none, false, false),
        (macro_source(0), None, some, false, false),
        (macro_source(3), Some(slot(1)), some, true, true),
        (macro_source(3), Some(macro_source(1)), some, false, false),
        (macro_source(3), Some(Source::NoteLevel), some, true, false),
        (notes[0], None, some, true, false),
        (notes[1], None, some, true, false),
        (notes[2], None, some, true, false),
        (notes[0], None, none, false, false),
    ] {
        for is_second_link in [false, true] {
            let mut track = Track::new();
            for index in 0..4 {
                track.set_slot(index, ModulatorKind::Lfo, Scope::Track);
            }
            let (target, other) = (track.instrument(3), track.instrument(4));
            if is_second_link {
                track.connect(Connection::new(macro_source(2), target, Amount::ONE));
            }
            let connection = Connection::new(source, target, amount);
            track.connect(match scaling {
                Some(scaling) => connection.scaled_by(scaling),
                None => connection,
            });
            assert!(!track.modulation.is_moved(target));
            track.tick();
            let is_modulated = in_first_tick && later;
            assert_eq!(track.modulation.is_moved(target), is_modulated);
            track.note_on(0, 1);
            assert_eq!(track.modulation.is_moved(target), is_modulated);
            for expected in [in_first_tick, later, later] {
                track.tick();
                let is_moved = track.modulation.is_moved(target);
                assert_eq!(is_moved, expected, "{source:?}, {scaling:?}");
                assert!(!track.modulation.is_moved(other));
            }
        }
    }
    for lane in 0..8 {
        let mut track = Track::new();
        let (target, other) = (track.instrument(3), track.instrument(4));
        track.automate(lane, target);
        track.tick();
        assert!(!track.modulation.is_moved(target));
        let segment = Some(constant(Norm::HALF));
        track.modulation.set_segment(lane_index(lane), segment);
        assert!(track.modulation.is_moved(target));
        assert!(!track.modulation.is_moved(other));
        track.modulation.set_segment(lane_index(lane), None);
        assert!(!track.modulation.is_moved(target));
    }
}

#[test]
fn a_parameter_counts_as_moved_by_a_macro_only_while_a_lane_moves_the_macro() {
    let [none, some] = [0, -3].map(amount);
    let [automated, turned] = [0, 1].map(macro_source);
    for (source, scaling, amount, expected) in [
        (automated, None, some, true),
        (automated, None, none, false),
        (turned, None, some, false),
        (automated, Some(turned), some, true),
        (turned, Some(automated), some, true),
        (turned, Some(automated), none, false),
    ] {
        let mut track = Track::new();
        let (target, other) = (track.instrument(3), track.instrument(4));
        let connection = Connection::new(source, target, amount);
        track.connect(match scaling {
            Some(scaling) => connection.scaled_by(scaling),
            None => connection,
        });
        track.connect(Connection::new(turned, other, Amount::ONE));
        let number = track.parameter(Place::Channel, 0);
        track.automate(5, number);
        track.tick();
        assert!(!track.modulation.is_moved(target));
        let segment = Some(constant(Norm::HALF));
        track.modulation.set_segment(lane_index(5), segment);
        for _ in 0..2 {
            let is_moved = track.modulation.is_moved(target);
            assert_eq!(is_moved, expected, "{source:?}, {scaling:?}");
            assert!(!track.modulation.is_moved(other));
            track.tick();
        }
        track.modulation.set_segment(lane_index(5), None);
        assert!(!track.modulation.is_moved(target));
    }
}
