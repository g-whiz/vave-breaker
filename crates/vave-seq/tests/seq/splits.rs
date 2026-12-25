use vave_seq::{
    Balance, CLIP_NOTES, Chance, ClipId, ClipSettings, ClipStep, Command, Condition, Degree, Edit,
    EditError, FineOffset, Level, Note, NoteLength, Pitch, RepeatLevel, Repeats, Song, StepCount,
    StepLength, Swing,
};

use crate::{
    random::Random,
    stage::{Played, Stage, clip, note, track},
};

const STEP: u16 = 240;
const BAR: u16 = 16 * STEP;

fn id(on: u8, place: u8) -> ClipId {
    ClipId::new(track(on), clip(place))
}

fn step(number: u8) -> ClipStep {
    ClipStep::new(number).unwrap()
}

fn length(pulses: u16) -> NoteLength {
    NoteLength::new(pulses).unwrap()
}

/// Splits the note with the pitch of `note` that sounds on a step of clip 0.
fn split(song: &mut Song, at: u8, note: Note) -> Result<(), EditError> {
    song.apply(&Edit::Split(id(0, 0), step(at), note.pitch()))
}

fn notes(song: &Song) -> Vec<Note> {
    let mut notes: Vec<Note> = song.clip(id(0, 0)).notes().collect();
    notes.sort_by_key(|note| note.to_bytes());
    notes
}

fn song(notes: impl IntoIterator<Item = Note>) -> Song {
    let mut song = Song::new();
    for note in notes {
        song.apply(&Edit::Note(id(0, 0), note)).unwrap();
    }
    song
}

/// Returns the first and the last frame of each stretch in which something sounds
/// from the frame `from` on, and the frames of the starts.
fn sound(played: &Played, from: u32) -> (Vec<(u32, u32)>, Vec<u32>) {
    let mut stretches: Vec<(u32, u32)> = Vec::new();
    for (start, note) in &played.starts {
        let ends = played.ends.iter().filter(|(_, end)| end.id() == note.id());
        let end = ends.map(|(frame, _)| *frame).next().unwrap_or(u32::MAX);
        match stretches.last_mut() {
            Some((_, last)) if *last == *start => *last = end,
            _ => stretches.push((*start, end)),
        }
    }
    stretches.retain(|(start, _)| *start >= from);
    let starts = played.starts.iter().map(|(frame, _)| *frame);
    (stretches, starts.collect())
}

#[test]
fn both_parts_sound_exactly_as_long_as_the_note_did() {
    let swing = Swing::new(71).unwrap();
    let passes = 700;
    for start in [0, 3, 14] {
        for pulses in [2 * STEP, 5 * STEP + 100, BAR - 1] {
            let whole = note(start, pulses, 60).with_swing(swing);
            let play = |at: Option<u8>| {
                let mut stage = Stage::new();
                stage.add_notes(0, 0, [whole]);
                if let Some(at) = at {
                    split(&mut stage.song, at, whole).unwrap();
                }
                stage.add_notes(
                    1,
                    0,
                    (0..16).map(|step| note(step, 1, step).with_swing(swing)),
                );
                stage.play(2);
                stage.blocks(3 * passes)
            };
            let [expected, steps, ..] = play(None);
            let last = pulses.div_ceil(STEP);
            for distance in 1..u8::try_from(last).unwrap() {
                let at = (start + distance) % 16;
                let [played, ..] = play(Some(at));
                let from = passes * 128;
                let (stretches, starts) = sound(&played, from);
                assert_eq!(stretches, sound(&expected, from).0, "{start} {pulses} {at}");
                for (frame, number) in steps.notes() {
                    let is_start = number == i32::from(start) || number == i32::from(at);
                    assert_eq!(starts.contains(&frame), is_start, "{start} {pulses} {at}");
                }
            }
        }
    }
}

#[test]
fn both_parts_keep_every_value() {
    let whole = Note::new(
        step(2),
        length(1000),
        Pitch::Degree(Degree::new(-3).unwrap()),
    )
    .with_fine_offset(FineOffset::new(-7).unwrap())
    .with_micro_timing(-9)
    .with_level(Level::new(77).unwrap())
    .with_pan(Balance::new(-33).unwrap())
    .with_engine_value(Balance::new(21).unwrap())
    .with_chance(Chance::new(42).unwrap())
    .with_condition(Condition::Fill)
    .with_repeats(Repeats::new(3, RepeatLevel::Falls).unwrap())
    .with_swing(Swing::new(63).unwrap());
    let mut song = song([whole]);
    split(&mut song, 5, whole).unwrap();
    let mut first = whole.to_bytes();
    first[1..3].copy_from_slice(&720_u16.to_le_bytes());
    let mut second = whole.to_bytes();
    second[0] = whole.to_bytes()[0] - 2 + 5;
    second[1..3].copy_from_slice(&280_u16.to_le_bytes());
    assert_eq!(
        notes(&song)
            .iter()
            .map(|note| note.to_bytes())
            .collect::<Vec<_>>(),
        [first, second]
    );
}

#[test]
fn a_length_beyond_the_clip_is_cut_to_what_sounds() {
    let whole = note(4, 61_440, 60);
    let mut song = song([whole]);
    split(&mut song, 2, whole).unwrap();
    let parts = [note(2, 2 * STEP, 60), note(4, 14 * STEP, 60)];
    assert_eq!(notes(&song), parts);
}

#[test]
fn the_lengths_follow_the_step_length_and_the_steps_of_the_clip() {
    let whole = note(4, 5 * 80, 60);
    let mut song = song([whole]);
    let steps = StepCount::new(6).unwrap();
    let settings = ClipSettings::new(steps, StepLength::ThirtySecondTriplet);
    song.apply(&Edit::Settings(id(0, 0), settings)).unwrap();
    split(&mut song, 1, whole).unwrap();
    assert_eq!(notes(&song), [note(1, 2 * 80, 60), note(4, 3 * 80, 60)]);
}

#[test]
fn a_step_without_a_note_that_began_before_refuses_the_split() {
    let whole = note(4, 3 * STEP, 60);
    let mut song = song([whole, note(4, BAR, 61)]);
    let settings = song.clip(id(0, 0)).settings();
    let long = notes(&song);
    for at in [0, 3, 4, 7, 15, 16, 63] {
        assert_eq!(split(&mut song, at, whole), Err(EditError::NoNote), "{at}");
    }
    let degree = note(4, 1, 0).step();
    let degree = Note::new(degree, length(1), Pitch::Degree(Degree::new(0).unwrap()));
    assert_eq!(split(&mut song, 5, degree), Err(EditError::NoNote));
    let steps = StepCount::new(4).unwrap();
    let short = ClipSettings::new(steps, settings.step_length());
    song.apply(&Edit::Settings(id(0, 0), short)).unwrap();
    for at in [0, 5] {
        assert_eq!(split(&mut song, at, whole), Err(EditError::NoNote), "{at}");
    }
    assert_eq!(notes(&song), long);
}

#[test]
fn a_note_that_already_begins_on_the_step_survives() {
    let whole = note(0, 8 * STEP, 60);
    let other = note(3, 100, 60).with_level(Level::new(9).unwrap());
    let mut song = song([whole, other]);
    let before = notes(&song);
    assert_eq!(split(&mut song, 3, whole), Err(EditError::NoNote));
    assert_eq!(notes(&song), before);
}

#[test]
fn a_split_without_room_changes_nothing() {
    let whole = note(0, 8 * STEP, 60);
    let on_step = (0..8).map(|number| note(3, 10, number));
    let mut full_step = song(on_step.chain([whole]));
    let others = (1..CLIP_NOTES).map(|index| {
        let index = u8::try_from(index).unwrap();
        note(8 + index % 32, 10, index / 32)
    });
    let mut full_clip = song(others.chain([whole]));
    let mut full_pool = song([whole].into_iter().chain((1..8).map(|n| note(9, 10, n))));
    for place in 4..16 {
        for index in 0..CLIP_NOTES {
            let index = u8::try_from(index).unwrap();
            let edit = Edit::Note(id(place / 4, place % 4), note(index % 64, 10, index / 64));
            let _is_full = full_pool.apply(&edit).is_err();
        }
    }
    assert_eq!(full_pool.free_note_chunks(), 0);
    for (song, error) in [
        (&mut full_step, EditError::StepFull),
        (&mut full_clip, EditError::ClipFull),
        (&mut full_pool, EditError::NotePoolFull),
    ] {
        let (before, free) = (notes(song), song.free_note_chunks());
        assert_eq!(split(song, 3, whole), Err(error));
        assert_eq!((notes(song), song.free_note_chunks()), (before, free));
    }
}

#[test]
fn the_latest_of_the_notes_that_sound_on_a_step_is_found() {
    let (first, second, wrapped) = (
        note(0, 8 * STEP, 60),
        note(2, 4 * STEP + 1, 60),
        note(14, 4 * STEP, 60),
    );
    let song = song([second, wrapped, first, note(3, BAR, 61)]);
    let at = |number| song.clip(id(0, 0)).note_at(step(number), first.pitch());
    let expected = [first, first, second, second, second, second, second];
    for (number, expected) in (0..).zip(expected) {
        assert_eq!(at(number), Some(expected), "{number}");
    }
    assert_eq!((at(7), at(13)), (None, None));
    assert_eq!(
        (at(14), at(15), at(16)),
        (Some(wrapped), Some(wrapped), None)
    );
}

#[test]
fn a_later_note_with_the_same_pitch_ends_a_longer_one_also_for_a_split() {
    let (long, short) = (note(0, 8 * STEP, 60), note(2, 60, 60));
    let mut song = song([long, short]);
    assert_eq!(song.clip(id(0, 0)).note_at(step(5), long.pitch()), None);
    let edit = Edit::Split(id(0, 0), step(5), long.pitch());
    assert_eq!(song.apply(&edit), Err(EditError::NoNote));
    assert!(song.clip(id(0, 0)).notes().eq([long, short]));
}

/// Returns when the first track sounds from the second pass on, as frames
/// without overlaps and gaps.
fn sounding_frames(song: &Song) -> Vec<(u32, u32)> {
    const WINDOW: core::ops::Range<u32> = 700 * 128..1_400 * 128;
    let mut stage = Stage::new();
    stage.song = song.clone();
    stage.play(1);
    let [played, ..] = stage.blocks(2_200);
    let mut frames: Vec<(u32, u32)> = Vec::new();
    for (start, started) in &played.starts {
        let mut ends = played.ends.iter();
        let end = ends.find(|(end, ended)| end > start && ended.id() == started.id());
        let end = end.map_or(u32::MAX, |(end, _)| *end).min(WINDOW.end);
        let start = (*start).max(WINDOW.start);
        if start >= end {
            continue;
        }
        match frames.last_mut() {
            Some((_, last)) if *last == start => *last = end,
            _ => frames.push((start, end)),
        }
    }
    frames
}

#[test]
fn a_split_leaves_the_sound_of_random_notes_with_one_pitch_as_it_was() {
    let mut random = Random::new(0x5eed_0009);
    let (mut splits, mut refusals) = (0, 0);
    while splits < 40 {
        let count = 1 + random.below(4);
        let notes = (0..count).map(|_| {
            let length = 1 + random.below(10 * u32::from(STEP));
            note(random.byte_below(16), u16::try_from(length).unwrap(), 60)
        });
        let mut song = song(notes.collect::<Vec<_>>());
        let before = sounding_frames(&song);
        let pitch = note(0, 1, 60).pitch();
        let edit = Edit::Split(id(0, 0), step(random.byte_below(16)), pitch);
        if song.apply(&edit).is_err() {
            refusals += 1;
            continue;
        }
        assert_eq!(sounding_frames(&song), before, "{edit:?}");
        splits += 1;
    }
    assert!(refusals > 10, "{refusals}");
}

#[test]
fn a_split_while_the_note_sounds_leaves_one_sound_without_a_gap() {
    let whole = note(2, 10 * STEP, 60);
    let play = |splits_after: Option<u32>| {
        let mut stage = Stage::new();
        stage.add_notes(0, 0, [whole]);
        stage.play(1);
        let before = splits_after.unwrap_or(1);
        let [mut played, ..] = stage.blocks(before);
        if splits_after.is_some() {
            split(&mut stage.song, 6, whole).unwrap();
        }
        let [after, ..] = stage.blocks(1_300 - before);
        played.starts.extend(after.starts);
        played.ends.extend(after.ends);
        played
    };
    let (expected, _) = sound(&play(None), 0);
    let blocks_until_split = 6 * 43;
    for (blocks, starts) in [(100, 4), (250, 4), (300, 3), (400, 3)] {
        assert_eq!(blocks < blocks_until_split, starts == 4);
        let (stretches, played) = sound(&play(Some(blocks)), 0);
        assert_eq!(stretches, expected, "{blocks}");
        assert_eq!(played.len(), starts, "{blocks}");
    }
}

#[test]
fn a_second_part_that_does_not_play_leaves_the_sounding_note_its_end() {
    let whole = note(0, 8 * STEP, 60).with_condition(Condition::Fill);
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [whole]);
    stage.sequencer.command(Command::PressFill);
    stage.play(1);
    stage.blocks(20);
    split(&mut stage.song, 4, whole).unwrap();
    stage.sequencer.command(Command::ReleaseFill);
    let [played, ..] = stage.blocks(500);
    assert_eq!(played.starts, []);
    assert_eq!(played.end_frames(), [44_118]);
}
