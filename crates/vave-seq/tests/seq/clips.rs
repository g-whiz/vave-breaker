use vave_seq::{
    BLOCK_FRAMES, ClipId, ClipSettings, ClipStep, Command, Condition, Degree, Edit, Key, Launch,
    LaunchQuantization, Mode, Note, NoteLength, NoteSource, PassCycle, Pitch, SceneIndex,
    StepCount, StepLength, Swing, Tempo,
};

use crate::stage::{Stage, clip, note, track};

const SIXTEENTH: u32 = 240;
const BAR: u32 = 3_840;

/// Returns the first frame at or after a pulse at 120 BPM.
fn frame(pulse: u32) -> u32 {
    let (units, per_frame) = (u64::from(pulse) * 4_687_500, 17 * 12_000);
    u32::try_from(units.div_ceil(per_frame)).unwrap()
}

fn blocks_until(pulse: u32) -> u32 {
    frame(pulse).div_ceil(BLOCK_FRAMES.into())
}

fn settings(steps: u8, length: StepLength) -> ClipSettings {
    ClipSettings::new(StepCount::new(steps).unwrap(), length)
}

#[test]
fn a_clip_plays_each_step_once_in_every_pass() {
    let mut stage = Stage::new();
    stage.edit(Edit::Settings(
        ClipId::new(track(0), clip(0)),
        settings(3, StepLength::Sixteenth),
    ));
    stage.add_notes(0, 0, [note(0, 100, 60), note(2, 100, 62), note(3, 100, 63)]);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(15 * SIXTEENTH));
    let expected: Vec<(u32, i32)> = (0..5)
        .flat_map(|pass| [(pass * 3, 60), (pass * 3 + 2, 62)])
        .map(|(step, number)| (frame(step * SIXTEENTH), number))
        .collect();
    assert_eq!(played.notes()[..expected.len()], expected);
    let ends = expected.iter().map(|(start, _)| *start);
    for (end, start) in played.end_frames().iter().zip(ends) {
        assert!((end - start).abs_diff(frame(100)) <= 1);
    }
}

#[test]
fn the_number_of_blocks_does_not_shift_a_step_on_a_block_edge() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, (0..16).map(|step| note(step, 1, step)));
    stage.play(1);
    let bars = 24;
    let [played, ..] = stage.blocks(blocks_until(bars * BAR));
    let expected: Vec<u32> = (0..bars * 16).map(|step| frame(step * SIXTEENTH)).collect();
    let frames: Vec<u32> = played.notes().iter().map(|(frame, _)| *frame).collect();
    assert_eq!(frames[..expected.len()], expected);
    assert!(expected.iter().any(|frame| frame % 128 == 0 && *frame > 0));
    assert!(expected.iter().any(|frame| frame % 128 == 127));
}

#[test]
fn a_stopped_song_and_a_song_without_clips_play_nothing() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 100, 60)]);
    stage.launch(0, 0);
    assert_eq!(stage.blocks(10)[0].starts, []);
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 100, 60)]);
    stage.sequencer.command(Command::Start);
    assert_eq!(stage.blocks(10)[0].starts, []);
}

#[test]
fn a_launch_waits_for_the_next_multiple_of_the_quantization() {
    let quantizations = [
        (LaunchQuantization::Off, 0),
        (LaunchQuantization::Sixteenth, 240),
        (LaunchQuantization::Quarter, 960),
        (LaunchQuantization::Bar, BAR),
        (LaunchQuantization::TwoBars, 2 * BAR),
        (LaunchQuantization::FourBars, 4 * BAR),
    ];
    for (quantization, pulses) in quantizations {
        let mut stage = Stage::new();
        stage.add_notes(0, 0, [note(0, 50, 40)]);
        stage.add_notes(1, 2, [note(0, 50, 60)]);
        stage.play(1);
        stage.sequencer.command(Command::Quantization(quantization));
        stage.blocks(blocks_until(BAR + 10));
        stage.launch(1, 2);
        assert_eq!(stage.sequencer.waiting(track(1)), Launch::Start(clip(2)));
        let now = stage.frame;
        let [_, played, ..] = stage.blocks(blocks_until(4 * BAR));
        let (start, clip_start) = (played.notes()[0].0, played.clip_starts[0]);
        let launched = if pulses == 0 {
            assert!(start >= now && start < now + 128);
            None
        } else {
            Some((BAR + 10).next_multiple_of(pulses))
        };
        if let Some(launched) = launched {
            assert_eq!(start, frame(launched));
            assert_eq!(clip_start.origin().quarter_notes(), launched / 960);
        }
        assert_eq!(u32::from(clip_start.frame().number()), start % 128);
        assert_eq!(stage.sequencer.clip(track(1)), Some(clip(2)));
        assert_eq!(stage.sequencer.waiting(track(1)), Launch::Keep);
    }
}

#[test]
fn a_launch_on_the_multiple_itself_waits_for_nothing_until_it_has_played() {
    let mut stage = Stage::new();
    stage.add_notes(0, 1, [note(0, 50, 60)]);
    stage.sequencer.command(Command::Start);
    stage.launch(0, 1);
    assert_eq!(stage.block()[0].notes(), [(0, 60)]);

    let mut stage = Stage::new();
    stage.add_notes(0, 1, [note(0, 50, 60)]);
    stage.sequencer.command(Command::Start);
    stage.blocks(1);
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(blocks_until(BAR) + 1);
    assert_eq!(played.notes(), [(frame(BAR), 60)]);
}

#[test]
fn a_new_clip_ends_the_notes_of_the_old_one_and_no_held_key() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(8, 3_000, 40), note(0, 100, 41)]);
    stage.add_notes(0, 1, [note(0, 100, 60)]);
    stage.play(1);
    stage.press(0, NoteSource::Key(1), 80, 9).unwrap();
    stage.blocks(blocks_until(9 * SIXTEENTH));
    stage.launch(0, 0);
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(blocks_until(8 * SIXTEENTH));
    assert_eq!(played.notes(), [(frame(BAR), 60)]);
    assert_eq!(played.end_frames()[0], frame(BAR));
    assert_eq!(played.ends.len(), 2);
    assert_eq!(stage.sounding_count(), 1);
}

#[test]
fn a_scene_starts_stops_and_leaves_clips_and_sets_the_mode() {
    let mut stage = Stage::new();
    let scene = SceneIndex::new(2).unwrap();
    for on in 0..4 {
        stage.add_notes(on, 0, [note(0, 50, 40)]);
    }
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let degree = Note::new(note(0, 1, 0).step(), NoteLength::new(50).unwrap(), third);
    stage.add_notes(2, 3, [degree]);
    stage.edit(Edit::Launch(scene, track(1), Launch::Stop));
    stage.edit(Edit::Launch(scene, track(2), Launch::Start(clip(3))));
    let key = Key::new(2).unwrap();
    stage.edit(Edit::SceneMode(scene, Some((key, Mode::NaturalMinor))));
    stage.play(4);
    stage.blocks(100);
    let command = Command::Scene(scene, *stage.song.scene(scene));
    stage.sequencer.command(command);
    let [first, second, third, ..] = stage.blocks(blocks_until(BAR));
    assert_eq!(first.notes(), [(frame(BAR), 40)]);
    assert_eq!(second.starts, []);
    assert_eq!(stage.sequencer.clip(track(1)), None);
    assert_eq!(third.notes(), [(frame(BAR), 65)]);
}

#[test]
fn a_start_plays_from_the_beginning_with_the_waiting_launches() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 2_000, 40)]);
    stage.add_notes(1, 0, [note(0, 2_000, 41)]);
    stage.add_notes(1, 1, [note(0, 2_000, 42)]);
    stage.play(2);
    let [_, played, ..] = stage.blocks(100);
    assert_eq!(played.numbers(), [41]);
    assert_eq!(played.jumps.len(), 1);
    stage.launch(1, 1);
    stage.sequencer.command(Command::Stop);
    let [first, second, ..] = stage.blocks(10);
    assert_eq!((first.ends.len(), second.ends.len()), (1, 1));
    assert_eq!((first.starts.len(), second.starts.len()), (0, 0));
    stage.sequencer.command(Command::Start);
    let now = stage.frame;
    let [first, second, ..] = stage.blocks(1);
    assert_eq!(first.notes(), [(now, 40)]);
    assert_eq!(second.notes(), [(now, 42)]);
    assert_eq!((first.jumps.len(), first.clip_starts.len()), (1, 1));
}

#[test]
fn a_restart_during_playback_ends_and_starts_a_note_in_one_frame() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 3_840, 40)]);
    stage.play(1);
    stage.blocks(7);
    stage.sequencer.command(Command::Start);
    let [played, ..] = stage.block();
    assert_eq!(played.notes(), [(7 * 128, 40)]);
    assert_eq!(played.end_frames(), [7 * 128]);
}

#[test]
fn a_note_as_long_as_the_clip_ends_where_it_starts_again() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 61_440, 40)]);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(2 * BAR));
    assert_eq!(played.end_frames()[0], frame(BAR));
    assert_eq!(played.notes()[1].0, frame(BAR));
}

#[test]
fn a_note_lasts_at_most_as_long_as_its_clip() {
    let mut stage = Stage::new();
    let clip = ClipId::new(track(0), clip(0));
    stage.edit(Edit::Settings(clip, settings(2, StepLength::Sixteenth)));
    let long = note(0, 5 * 240, 60).with_condition(Condition::FirstPass);
    stage.add_notes(0, 0, [long]);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(BAR));
    assert_eq!(played.end_frames(), [frame(2 * SIXTEENTH)]);
}

#[test]
fn shared_notes_of_two_triads_on_a_step_start_once() {
    let mut stage = Stage::new();
    stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
    let step = note(0, 1, 0).step();
    let length = NoteLength::new(100).unwrap();
    let degrees = [2, 4, 6].map(|degree| {
        let degree = Pitch::Degree(Degree::new(degree).unwrap());
        Note::new(step, length, degree)
    });
    stage.add_notes(0, 0, [60, 64, 67].map(|number| note(0, 200, number)));
    stage.add_notes(0, 0, degrees);
    stage.play(1);
    let [played, ..] = stage.blocks(100);
    let mut numbers = played.numbers();
    numbers.sort_unstable();
    assert_eq!(numbers, [60, 64, 67, 71]);
    assert_eq!(played.ends.len(), 4);
    assert_eq!(stage.sounding_count(), 0);
}

/// A save sorts the notes, so a loaded song has them in another order.
#[test]
fn the_order_in_which_notes_were_added_changes_nothing() {
    let notes = [67, 60, 72, 64].map(|number| note(0, 1, number));
    let degree = Pitch::Degree(Degree::new(4).unwrap());
    let degree = Note::new(notes[0].step(), NoteLength::new(100).unwrap(), degree);
    let play = |notes: &[Note]| {
        let mut stage = Stage::new();
        stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
        stage.add_notes(0, 0, notes.iter().copied());
        stage.play(1);
        let [played, ..] = stage.block();
        played
    };
    let [first, second, third, fourth] = notes;
    let expected = play(&[second, fourth, first, third, degree]);
    assert_eq!(expected.numbers(), [60, 64, 72, 67]);
    for notes in [
        [degree, first, second, third, fourth],
        [third, degree, fourth, second, first],
    ] {
        assert_eq!(play(&notes), expected);
    }
}

#[test]
fn more_notes_than_a_block_can_start_are_refused_and_steal_none() {
    let mut stage = Stage::new();
    for on in 0..2 {
        stage.add_notes(on, 0, (0..8).map(|index| note(0, 100, 40 + index)));
    }
    for number in 0..12 {
        let source = NoteSource::Key(number);
        stage.press(0, source, 80 + number, 0).unwrap();
    }
    stage.play(2);
    let [first, second, ..] = stage.block();
    assert_eq!((first.starts.len(), first.ends.len()), (16, 0));
    assert_eq!(second.starts.len(), 8);
    assert_eq!(stage.sequencer.refused_starts(track(0)), 4);
}

#[test]
fn the_shortest_note_lasts_a_pulse_also_with_swing() {
    let mut stage = Stage::new();
    let swing = Swing::new(75).unwrap();
    stage.sequencer.command(Command::Tempo(Tempo::MAX));
    stage.edit(Edit::Settings(
        ClipId::new(track(0), clip(0)),
        settings(64, StepLength::ThirtySecondTriplet),
    ));
    stage.add_notes(
        0,
        0,
        (0..64).map(|step| note(step, 1, step).with_swing(swing)),
    );
    stage.play(1);
    let [played, ..] = stage.blocks(420);
    assert!(played.starts.len() > 64);
    for (end, (start, _)) in played.end_frames().iter().zip(played.notes()) {
        assert!((9..=19).contains(&(end - start)), "{start} to {end}");
    }
}

#[test]
fn an_edit_during_playback_is_heard_at_its_step() {
    let mut stage = Stage::new();
    stage.play(1);
    stage.blocks(blocks_until(4 * SIXTEENTH));
    stage.add_notes(0, 0, [note(2, 100, 50), note(8, 100, 51)]);
    let [played, ..] = stage.blocks(blocks_until(8 * SIXTEENTH));
    assert_eq!(played.notes(), [(frame(8 * SIXTEENTH), 51)]);
}

#[test]
fn a_note_keeps_its_length_in_pulses_when_the_tempo_changes() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 960, 50)]);
    stage.play(1);
    let half = blocks_until(480);
    stage.blocks(half);
    let double = Tempo::new(24_000).unwrap();
    stage.sequencer.command(Command::Tempo(double));
    let [played, ..] = stage.blocks(half);
    let expected = half * 128 + (frame(960) - half * 128) / 2;
    assert!(played.end_frames()[0].abs_diff(expected) <= 1);
}

#[test]
fn a_reset_stops_and_forgets_the_clips() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(0, 3_000, 50)]);
    stage.play(1);
    stage.press(1, NoteSource::Key(1), 60, 0).unwrap();
    stage.block();
    stage.launch(0, 0);
    stage.press(1, NoteSource::Key(2), 61, 0).unwrap();
    stage.sequencer.reset();
    let [first, second, ..] = stage.block();
    assert_eq!((first.ends.len(), second.ends.len()), (1, 1));
    assert_eq!(second.starts, []);
    assert_eq!(first.jumps.len(), 1);
    assert!(!stage.sequencer.is_running());
    assert_eq!(stage.sequencer.clip(track(0)), None);
    assert_eq!(stage.sequencer.waiting(track(0)), Launch::Keep);
}

#[test]
fn a_reset_keeps_the_settings_and_forgets_the_fill_and_the_scene() {
    let mut stage = Stage::new();
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let length = NoteLength::new(100).unwrap();
    let step = |number| ClipStep::new(number).unwrap();
    let notes = [
        Note::new(step(1), length, third),
        note(2, 100, 65).with_condition(Condition::Fill),
        note(3, 100, 67).with_condition(Condition::NotFill),
    ];
    stage.add_notes(0, 1, notes);
    let scene = SceneIndex::new(0).unwrap();
    stage.edit(Edit::SceneMode(scene, Some((Key::C, Mode::NaturalMinor))));
    let commands = [
        Command::Tempo(Tempo::new(24_000).unwrap()),
        Command::Mode(Key::new(2).unwrap(), Mode::Major),
        Command::Quantization(LaunchQuantization::Quarter),
        Command::PressFill,
        Command::Start,
    ];
    for command in commands {
        stage.sequencer.command(command);
    }
    stage.block();
    let waiting = Command::Scene(scene, *stage.song.scene(scene));
    stage.sequencer.command(waiting);
    stage.sequencer.reset();
    stage.block();
    stage.sequencer.command(Command::Start);
    let start = stage.frame;
    stage.block();
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(200);
    let half = |pulse: u32| start + frame(pulse).div_ceil(2);
    let expected = [(half(960 + 240), 66), (half(960 + 3 * 240), 67)];
    for ((frame, number), (exact, expected)) in played.notes().into_iter().zip(expected) {
        assert_eq!(number, expected);
        assert!(frame.abs_diff(exact) <= 12, "{frame} is not {exact}");
    }
    assert_eq!(played.starts.len(), 2);
}

#[test]
fn a_scene_that_waits_for_a_start_brings_its_mode() {
    let mut stage = Stage::new();
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let length = NoteLength::new(100).unwrap();
    let first_step = ClipStep::new(0).unwrap();
    stage.add_notes(0, 1, [Note::new(first_step, length, third)]);
    let scene = SceneIndex::new(0).unwrap();
    stage.edit(Edit::Launch(scene, track(0), Launch::Start(clip(1))));
    stage.edit(Edit::SceneMode(scene, Some((Key::C, Mode::NaturalMinor))));
    stage.blocks(20);
    let scene = Command::Scene(scene, *stage.song.scene(scene));
    stage.sequencer.command(scene);
    stage.blocks(20);
    stage.sequencer.command(Command::Start);
    assert_eq!(stage.block()[0].numbers(), [63]);
}

#[test]
fn a_swing_delays_the_notes_on_every_second_step_of_the_clip() {
    for (step_length, exact) in [(StepLength::Sixteenth, 72), (StepLength::Eighth, 144)] {
        for count in [16, 3] {
            let mut stage = Stage::new();
            let settings = settings(count, step_length);
            stage.edit(Edit::Settings(ClipId::new(track(0), clip(0)), settings));
            let swing = Swing::new(65).unwrap();
            let late_notes = (0..count).map(|step| note(step, 80, 40 + step).with_swing(swing));
            stage.add_notes(0, 0, late_notes);
            stage.play(1);
            let length = u32::from(step_length.pulses());
            let [played, ..] = stage.blocks(blocks_until(33 * length));
            let expected: Vec<u32> = (0..33)
                .map(|step| {
                    let is_second = step % u32::from(count) % 2 == 1;
                    frame(step * length + if is_second { exact } else { 0 })
                })
                .collect();
            let starts = played.notes().into_iter().map(|(frame, _)| frame);
            assert!(starts.take(32).eq(expected[..32].iter().copied()));
        }
    }
}

#[test]
fn notes_of_one_step_play_in_the_order_of_their_swing() {
    let on = |step, number, share| note(step, 60, number).with_swing(Swing::new(share).unwrap());
    let mut stage = Stage::new();
    let notes = [on(1, 60, 70), on(1, 62, 50), on(1, 61, 60), on(2, 63, 75)];
    stage.add_notes(0, 0, notes);
    stage.play(1);
    let [played, ..] = stage.blocks(blocks_until(3 * SIXTEENTH));
    let expected = [(240, 62), (240 + 48, 61), (240 + 96, 60), (480, 63)];
    assert_eq!(
        played.notes(),
        expected.map(|(pulse, number)| (frame(pulse), number))
    );
}

#[test]
fn a_swung_note_ends_where_a_note_with_the_same_swing_starts() {
    let swing = Swing::new(68).unwrap();
    for steps in [16, 5] {
        let mut stage = Stage::new();
        let settings = settings(steps, StepLength::Sixteenth);
        stage.edit(Edit::Settings(ClipId::new(track(0), clip(0)), settings));
        let notes = (0..steps).map(|step| note(step, 240, 40 + step).with_swing(swing));
        stage.add_notes(0, 0, notes);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(33 * SIXTEENTH));
        let starts: Vec<u32> = played.notes().iter().map(|(frame, _)| *frame).collect();
        for (end, next) in played.end_frames().iter().zip(&starts[1..]) {
            assert_eq!(end, next);
        }
    }
}

#[test]
fn the_swing_and_the_micro_timing_of_a_note_add_up_to_less_than_half_a_step() {
    let cases = [
        (60, 64, 48 + 60),
        (75, 0, 119),
        (75, 127, 119),
        (75, -128, 0),
        (50, 127, 119),
    ];
    for (share, timing, expected) in cases {
        let swung = note(1, 240, 60)
            .with_swing(Swing::new(share).unwrap())
            .with_micro_timing(timing);
        let mut stage = Stage::new();
        stage.add_notes(0, 0, [swung]);
        stage.play(1);
        let [played, ..] = stage.blocks(blocks_until(4 * SIXTEENTH));
        assert_eq!(
            played.notes(),
            [(frame(240 + expected), 60)],
            "{share} {timing}"
        );
        let shift = (i32::from(timing) * 240).div_euclid(256);
        let end = frame(480_u32.saturating_add_signed(shift));
        assert_eq!(played.end_frames(), [end], "{share} {timing}");
    }
}

#[test]
fn a_clip_launched_between_two_steps_of_the_song_starts_at_once() {
    let swing = Swing::new(70).unwrap();
    let mut stage = Stage::new();
    let notes = [note(0, 100, 60), note(1, 100, 61)];
    stage.add_notes(0, 0, notes.map(|note| note.with_swing(swing)));
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.sequencer.command(Command::Start);
    let blocks = 10;
    stage.blocks(blocks);
    let origin = (0..SIXTEENTH)
        .find(|pulse| frame(*pulse) >= blocks * 128)
        .unwrap();
    assert_ne!(origin, 0);
    stage.launch(0, 0);
    let [played, ..] = stage.blocks(100);
    let expected = [(frame(origin), 60), (frame(origin + 240 + 96), 61)];
    assert_eq!(played.notes(), expected);
}

#[test]
fn steps_of_another_length_go_on_in_their_new_grid() {
    let id = ClipId::new(track(0), clip(0));
    for gap in 1..120 {
        let mut stage = Stage::new();
        stage.add_notes(0, 0, (0..16).map(|step| note(step, 20, 40 + step)));
        stage.play(1);
        let [before, ..] = stage.blocks(gap);
        stage.edit(Edit::Settings(id, settings(16, StepLength::Eighth)));
        let [after, ..] = stage.blocks(300);
        let edited = gap * 128;
        let sixteenths = (0..16).map(|step| (frame(step * SIXTEENTH), step));
        let eighths = (0..16).map(|step| (frame(step * 2 * SIXTEENTH), step));
        let expected: Vec<(u32, i32)> = sixteenths
            .filter(|(frame, _)| *frame < edited)
            .chain(eighths.filter(|(frame, _)| (edited..edited + 300 * 128).contains(frame)))
            .map(|(frame, step)| (frame, 40 + i32::try_from(step).unwrap()))
            .collect();
        assert_eq!([before.notes(), after.notes()].concat(), expected, "{gap}");
    }
}

#[test]
fn a_new_step_length_repeats_no_step_that_has_played() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, (0..16).map(|step| note(step, 20, 40 + step)));
    stage.play(1);
    let [before, ..] = stage.blocks(blocks_until(SIXTEENTH));
    assert_eq!(before.numbers(), [40, 41]);
    let id = ClipId::new(track(0), clip(0));
    stage.edit(Edit::Settings(id, settings(16, StepLength::ThirtySecond)));
    let [after, ..] = stage.blocks(40);
    assert_eq!(after.notes()[0], (frame(360), 43));
}

#[test]
fn a_new_step_length_counts_the_passes_of_the_new_grid() {
    let mut stage = Stage::new();
    let first_pass = note(8, 20, 60).with_condition(Condition::FirstPass);
    let second_pass =
        note(9, 20, 61).with_condition(Condition::Cycle(PassCycle::new(2, 8).unwrap()));
    stage.add_notes(0, 0, [first_pass, second_pass]);
    let id = ClipId::new(track(0), clip(0));
    stage.edit(Edit::Settings(id, settings(16, StepLength::Eighth)));
    stage.play(1);
    let [before, ..] = stage.blocks(blocks_until(5 * 2 * SIXTEENTH));
    assert_eq!(before.starts, []);
    stage.edit(Edit::Settings(id, settings(16, StepLength::ThirtySecond)));
    let [played, ..] = stage.blocks(blocks_until(16 * SIXTEENTH));
    assert_eq!(played.numbers(), [61]);
}
