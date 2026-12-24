use vave_mod::{Curve, Interpolation, LaneIndex, Norm, Patch, PatchChange, Place};
use vave_seq::{
    BLOCK_FRAMES, BuiltInTuning, ClipId, ClipSettings, ClipStep, ClipSwing, Command, Degree, Edit,
    FineOffset, Frames, Key, LaneSettings, Launch, LaunchQuantization, Level, LiveNote,
    MELODIC_EFFECTS, Mode, Note, NoteLength, NoteNumber, NoteSource, NoteStart, PhantomStep, Pitch,
    SceneIndex, StepCount, StepLength, Swing, SwingGrid, Tempo, Tuning, TuningOffset,
    UserTuningIndex,
};

use crate::stage::{Stage, clip, note, track};

const KEY: u8 = 0;
const MODE: u8 = 1;
const RULE: u8 = 2;
const TUNING: u8 = 3;

/// Two choices of the tuning.
const OFF: u8 = 0;
const RAST: u8 = 1;

fn choose(patch: &mut Patch, number: u8, entry: u8, count: u8) {
    let parameter = patch.parameter(Place::NoteEffects, number).unwrap();
    let value = Norm::for_choice(entry, count);
    patch.apply(&PatchChange::Base(parameter, value)).unwrap();
}

/// Plays a pitch on track 0 and returns it in tenths of a cent, or `None` when
/// no note starts.
fn play(stage: &mut Stage, pitch: Pitch) -> Option<i32> {
    Some(play_start(stage, pitch)?.pitch().tenths())
}

fn play_start(stage: &mut Stage, pitch: Pitch) -> Option<NoteStart> {
    let source = NoteSource::Key(1);
    let live = LiveNote::new(source, pitch, Level::FULL);
    let arrival = Frames::new(stage.arrival(0).number());
    stage.sequencer.note_on(track(0), live, arrival).unwrap();
    let [played, ..] = stage.block();
    Some(played.starts.first()?.1)
}

/// Returns the number of a note and its pitch in tenths of a cent.
fn number_and_pitch(start: NoteStart) -> (u8, i32) {
    (start.number().number(), start.pitch().tenths())
}

fn remove_effects(stage: &mut Stage) {
    let empty = PatchChange::Module(Place::NoteEffects, None);
    stage.patches[0].apply(&empty).unwrap();
}

fn degree(number: i8) -> Pitch {
    Pitch::Degree(Degree::new(number).unwrap())
}

fn fixed(number: u8) -> Pitch {
    Pitch::Note(NoteNumber::new(number).unwrap())
}

#[test]
fn degrees_count_from_the_key_above_middle_c_and_fold_into_the_range() {
    let g = Key::new(7).unwrap();
    let cases = [
        (Mode::Major, Key::C, 0, 60),
        (Mode::Major, g, 0, 67),
        (Mode::Major, g, 7, 79),
        (Mode::Major, Key::C, -1, 59),
        (Mode::Major, Key::C, -7, 48),
        (Mode::MinorPentatonic, Key::C, 4, 70),
        (Mode::Chromatic, Key::C, 63, 123),
        (Mode::Chromatic, g, 63, 118),
        (Mode::Chromatic, Key::C, -64, 8),
        (Mode::MajorPentatonic, Key::C, -64, 2),
        (Mode::MajorPentatonic, Key::C, 63, 127),
    ];
    for (mode, key, number, expected) in cases {
        let note = mode.note(Degree::new(number).unwrap(), key);
        assert_eq!(note.number(), expected, "{mode:?} {key:?} {number}");
    }
}

#[test]
fn every_degree_of_every_mode_is_a_note_of_the_mode() {
    for mode in Mode::ALL {
        for key in (0..12).map(|key| Key::new(key).unwrap()) {
            for number in -64..=63 {
                let note = mode.note(Degree::new(number).unwrap(), key).number();
                let semitone = (note + 12 - key.semitones()) % 12;
                assert!(mode.semitones().contains(&semitone));
            }
        }
    }
}

#[test]
fn the_track_overrides_the_key_and_the_mode_of_the_project() {
    let mut stage = Stage::new();
    let d = Key::new(2).unwrap();
    stage.sequencer.command(Command::Mode(d, Mode::Major));
    assert_eq!(play(&mut stage, degree(2)), Some(66_000));
    choose(&mut stage.patches[0], MODE, 3, 19);
    assert_eq!(play(&mut stage, degree(2)), Some(65_000));
    choose(&mut stage.patches[0], KEY, 1, 13);
    assert_eq!(play(&mut stage, degree(2)), Some(63_000));
}

#[test]
fn the_rule_decides_about_notes_outside_the_mode() {
    let mut stage = Stage::new();
    stage
        .sequencer
        .command(Command::Mode(Key::C, Mode::MajorPentatonic));
    let rules = [
        (0, [Some(60_000), Some(60_000), Some(64_000), Some(127_000)]),
        (1, [Some(60_000), Some(62_000), Some(67_000), Some(127_000)]),
        (2, [Some(60_000), None, None, Some(127_000)]),
    ];
    for (rule, expected) in rules {
        choose(&mut stage.patches[0], RULE, rule, 3);
        let played = [60, 61, 65, 127].map(|number| play(&mut stage, fixed(number)));
        assert_eq!(played, expected);
    }
    choose(&mut stage.patches[0], RULE, 1, 3);
    let sharp = Key::new(1).unwrap();
    stage
        .sequencer
        .command(Command::Mode(sharp, Mode::MajorPentatonic));
    assert_eq!(play(&mut stage, fixed(126)), Some(116_000));
    assert_eq!(play(&mut stage, fixed(0)), Some(1_000));
}

#[test]
fn the_tuning_comes_last_and_counts_from_the_key() {
    let mut stage = Stage::new();
    let g = Key::new(7).unwrap();
    stage.sequencer.command(Command::Mode(g, Mode::Rast));
    let tunings = [
        Tuning::EQUAL,
        BuiltInTuning::Rast.into(),
        BuiltInTuning::Bayati.into(),
        BuiltInTuning::Sikah.into(),
        BuiltInTuning::Huzam.into(),
        BuiltInTuning::Saba.into(),
    ];
    for (entry, tuning) in (0..).zip(tunings) {
        choose(&mut stage.patches[0], TUNING, entry, 10);
        for number in 0..7 {
            let note = Mode::Rast.note(Degree::new(number).unwrap(), g);
            let expected = tuning.pitch(note, FineOffset::ZERO, g);
            assert_eq!(play(&mut stage, degree(number)), Some(expected.tenths()));
        }
    }
    let mut offsets = [TuningOffset::ZERO; 12];
    offsets[0] = TuningOffset::new(-137).unwrap();
    let last = UserTuningIndex::new(3).unwrap();
    stage.edit(Edit::Tuning(last, Tuning::new(offsets)));
    choose(&mut stage.patches[0], TUNING, 9, 10);
    assert_eq!(play(&mut stage, degree(0)), Some(66_863));
}

#[test]
fn a_track_without_melodic_effects_ignores_the_mode() {
    let mut stage = Stage::new();
    remove_effects(&mut stage);
    let d = Key::new(2).unwrap();
    stage
        .sequencer
        .command(Command::Mode(d, Mode::MajorPentatonic));
    assert_eq!(play(&mut stage, fixed(61)), Some(61_000));
    assert_eq!(play(&mut stage, degree(1)), Some(61_000));
}

#[test]
fn the_values_of_a_stored_note_reach_its_start() {
    let mut stage = Stage::new();
    let mut bytes = note(0, 100, 60).to_bytes();
    bytes[4] = 25_i8.to_le_bytes()[0];
    bytes[6..9].copy_from_slice(&[77, 20, 30]);
    let stored = Note::from_bytes(bytes).unwrap();
    stage.add_notes(0, 0, [stored]);
    stage.play(1);
    let start = stage.block()[0].starts[0].1;
    assert_eq!(start.pitch().tenths(), 60_250);
    assert_eq!(start.level(), stored.level());
    assert_eq!(start.pan(), stored.pan());
    assert_eq!(start.engine_value(), stored.engine_value());
}

#[test]
fn the_rule_drop_also_applies_to_the_notes_of_a_clip() {
    let mut stage = Stage::new();
    let pentatonic = Command::Mode(Key::C, Mode::MajorPentatonic);
    stage.sequencer.command(pentatonic);
    choose(&mut stage.patches[0], RULE, 2, 3);
    stage.add_notes(0, 0, [60, 61, 64].map(|number| note(0, 100, number)));
    stage.play(1);
    assert_eq!(stage.block()[0].numbers(), [60, 64]);
}

#[test]
fn hits_of_equal_pitch_keep_their_own_numbers() {
    let mut stage = Stage::new();
    remove_effects(&mut stage);
    let sharp = note(0, 100, 5).with_fine_offset(FineOffset::new(100).unwrap());
    stage.add_notes(0, 0, [sharp, note(0, 100, 6)]);
    stage.play(1);
    let starts = &stage.block()[0].starts;
    let mut played: Vec<_> = starts
        .iter()
        .map(|(_, start)| number_and_pitch(*start))
        .collect();
    played.sort_unstable();
    assert_eq!(played, [(5, 6_000), (6, 6_000)]);
}

#[test]
fn a_live_hit_keeps_its_number_whatever_the_mode_of_the_project() {
    let mut stage = Stage::new();
    remove_effects(&mut stage);
    let pentatonic = Command::Mode(Key::C, Mode::MajorPentatonic);
    stage.sequencer.command(pentatonic);
    let start = play_start(&mut stage, fixed(5)).unwrap();
    assert_eq!(number_and_pitch(start), (5, 5_000));
}

#[test]
fn the_number_follows_the_mode_and_not_the_tuning() {
    let major = Command::Mode(Key::C, Mode::Major);
    let cases = [
        (fixed(64), RAST, (64, 63_500)),
        (fixed(61), OFF, (62, 62_000)),
        (degree(2), OFF, (64, 64_000)),
    ];
    for (pitch, tuning, expected) in cases {
        let mut stage = Stage::new();
        stage.sequencer.command(major);
        choose(&mut stage.patches[0], RULE, 1, 3);
        choose(&mut stage.patches[0], TUNING, tuning, 10);
        let start = play_start(&mut stage, pitch).unwrap();
        assert_eq!(number_and_pitch(start), expected, "{pitch:?}");
    }
}

#[test]
fn a_lane_of_the_tuning_moves_the_pitch_and_not_the_number() {
    let mut stage = Stage::new();
    let id = ClipId::new(track(0), clip(0));
    let lane = LaneIndex::new(0).unwrap();
    let tuning = stage.patches[0].parameter(Place::NoteEffects, TUNING);
    let settings = LaneSettings::new(tuning.unwrap(), Interpolation::Hold, PhantomStep::Wrap);
    stage.edit(Edit::Lane(id, lane, Some(settings)));
    for (step, entry) in [(0, OFF), (1, RAST)] {
        let step = ClipStep::new(step).unwrap();
        let value = Some(Norm::for_choice(entry, 10));
        stage.edit(Edit::Value(id, lane, step, value));
    }
    stage.add_notes(0, 0, [note(0, 100, 64), note(1, 100, 64)]);
    stage.play(1);
    let [played, ..] = stage.blocks(100);
    let played: Vec<_> = played
        .starts
        .iter()
        .map(|(_, start)| number_and_pitch(*start))
        .collect();
    assert_eq!(played, [(64, 64_000), (64, 63_500)]);
}

/// Projects store the index of a choice, so a name that moves changes their sound.
#[test]
fn the_choices_keep_their_order() {
    let choices: [(&str, &[&str]); 4] = [
        (
            "Key",
            &[
                "Project", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
            ],
        ),
        (
            "Mode",
            &[
                "Project",
                "Chromatic",
                "Major",
                "Natural minor",
                "Harmonic minor",
                "Melodic minor",
                "Dorian",
                "Phrygian",
                "Lydian",
                "Mixolydian",
                "Locrian",
                "Major pentatonic",
                "Minor pentatonic",
                "Blues",
                "Rast",
                "Bayati",
                "Sikah",
                "Huzam",
                "Saba",
            ],
        ),
        ("Out of mode", &["Nearest", "Up", "Drop"]),
        (
            "Tuning",
            &[
                "Off", "Rast", "Bayati", "Sikah", "Huzam", "Saba", "User 1", "User 2", "User 3",
                "User 4",
            ],
        ),
    ];
    let found = MELODIC_EFFECTS.parameters();
    assert_eq!(found.len(), choices.len());
    for ((number, descriptor), (name, names)) in (0..).zip(found).zip(choices) {
        assert_eq!((descriptor.number(), descriptor.name()), (number, name));
        assert_eq!(descriptor.curve(), Curve::Choices(names));
    }
}

/// Locks the key of steps of a clip on track 0, by the entry in the choice of keys.
fn lock_keys(stage: &mut Stage, on: u8, keys: &[(u8, u8)]) {
    let key = stage.patches[0].parameter(Place::NoteEffects, KEY).unwrap();
    let lane = LaneIndex::new(0).unwrap();
    let id = ClipId::new(track(0), clip(on));
    let settings = LaneSettings::new(key, Interpolation::Hold, PhantomStep::Wrap);
    stage.edit(Edit::Lane(id, lane, Some(settings)));
    for (step, entry) in keys {
        let value = Norm::for_choice(*entry, 13);
        let step = ClipStep::new(*step).unwrap();
        stage.edit(Edit::Value(id, lane, step, Some(value)));
    }
}

/// Plays the third degree of the mode as a live note before and after the second
/// sixteenth of the song, in the same block, and returns both numbers.
fn around_the_second_step(stage: &mut Stage) -> Vec<i32> {
    stage.blocks(43 - stage.frame / u32::from(BLOCK_FRAMES));
    for (key, frame) in [(1, 0), (2, 120)] {
        let live = LiveNote::new(NoteSource::Key(key), degree(2), Level::FULL);
        let arrival = stage.arrival(frame);
        stage.sequencer.note_on(track(0), live, arrival).unwrap();
    }
    let [played, ..] = stage.block();
    played.numbers()
}

#[test]
fn a_change_within_a_block_applies_to_the_notes_after_it() {
    let start = || {
        let mut stage = Stage::new();
        stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
        let sixteenth = Command::Quantization(LaunchQuantization::Sixteenth);
        stage.sequencer.command(sixteenth);
        stage
    };

    let mut locked = start();
    lock_keys(&mut locked, 0, &[(0, 1), (1, 6)]);
    locked.play(1);
    assert_eq!(around_the_second_step(&mut locked), [64, 69]);

    let mut stopped = start();
    lock_keys(&mut stopped, 0, &[(0, 6)]);
    stopped.play(1);
    stopped.block();
    let stop = Command::Launch(track(0), Launch::Stop);
    stopped.sequencer.command(stop);
    assert_eq!(around_the_second_step(&mut stopped), [69, 64]);

    let f = Key::new(5).unwrap();
    for (mode, expected) in [
        ((f, Mode::Major), [64, 69]),
        ((Key::C, Mode::NaturalMinor), [64, 63]),
    ] {
        let mut stage = start();
        let scene = SceneIndex::new(0).unwrap();
        stage.edit(Edit::SceneMode(scene, Some(mode)));
        stage.sequencer.command(Command::Start);
        stage.block();
        let scene = Command::Scene(scene, *stage.song.scene(scene));
        stage.sequencer.command(scene);
        assert_eq!(around_the_second_step(&mut stage), expected);
    }
}

#[test]
fn a_stop_ends_the_values_that_the_lanes_gave() {
    let mut stage = Stage::new();
    stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
    lock_keys(&mut stage, 0, &[(0, 6)]);
    stage.play(1);
    stage.block();
    assert_eq!(play(&mut stage, degree(2)), Some(69_000));
    stage.sequencer.command(Command::Stop);
    assert_eq!(play(&mut stage, degree(2)), Some(64_000));
}

#[test]
fn an_edit_of_a_lane_applies_to_the_next_note_of_the_same_step() {
    let mut stage = Stage::new();
    lock_keys(&mut stage, 0, &[(0, 1), (1, 1)]);
    let early = |number: i8, timing| {
        let step = ClipStep::new(1).unwrap();
        let length = NoteLength::new(10).unwrap();
        Note::new(step, length, degree(number)).with_micro_timing(timing)
    };
    stage.add_notes(0, 0, [early(0, -100), early(1, -20)]);
    stage.play(1);
    let [first, ..] = stage.blocks(35);
    assert_eq!(first.numbers(), [60]);
    lock_keys(&mut stage, 0, &[(1, 6)]);
    let [second, ..] = stage.blocks(10);
    assert_eq!(second.numbers(), [66]);
}

#[test]
fn an_early_note_of_a_new_clip_takes_no_key_of_the_old_one() {
    let settings = |steps| {
        let steps = StepCount::new(steps).unwrap();
        ClipSettings::new(steps, StepLength::ThirtySecondTriplet, ClipSwing::Follows)
    };
    let first = |timing| {
        let (step, length) = (ClipStep::new(0).unwrap(), NoteLength::new(1).unwrap());
        Note::new(step, length, degree(0)).with_micro_timing(timing)
    };
    let mut close = 0;
    for offset in 1..60 {
        let mut stage = Stage::new();
        for (on, steps, key, timing) in [(0, 1, 1, 100), (1, 2, 6, -100)] {
            let id = ClipId::new(track(0), clip(on));
            stage.edit(Edit::Settings(id, settings(steps)));
            lock_keys(&mut stage, on, &[(0, key)]);
            stage.add_notes(0, on, [first(timing)]);
        }
        let swing = Swing::new(SwingGrid::Eighth, 53).unwrap();
        for command in [
            Command::Swing(swing),
            Command::Tempo(Tempo::MAX),
            Command::Quantization(LaunchQuantization::Off),
            Command::Start,
        ] {
            stage.sequencer.command(command);
        }
        stage.blocks(offset);
        stage.launch(0, 0);
        stage.blocks(20);
        let sixteenth = Command::Quantization(LaunchQuantization::Sixteenth);
        stage.sequencer.command(sixteenth);
        stage.launch(0, 1);
        let mut before = Vec::new();
        while stage.sequencer.waiting(track(0)) != Launch::Keep {
            let [played, ..] = stage.block();
            before = played.numbers();
        }
        assert_eq!(before.pop(), Some(65), "offset {offset}");
        close += before.len();
    }
    assert!(close > 0);
}
