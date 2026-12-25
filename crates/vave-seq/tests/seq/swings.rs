use std::collections::HashMap;

use vave_seq::{
    BLOCK_FRAMES, CLIP_NOTES, CLIP_STEPS, Changed, ClipId, ClipSettings, ClipStep, Command, Edit,
    EditError, History, Note, NoteLength, NoteNumber, Other, Pitch, RepeatLevel, Repeats,
    STEP_NOTES, Song, StepCount, StepLength, Swing, SwingGrid, Tempo,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

const GRIDS: [(SwingGrid, i64); 4] = [
    (SwingGrid::Quarter, 960),
    (SwingGrid::Eighth, 480),
    (SwingGrid::Sixteenth, 240),
    (SwingGrid::ThirtySecond, 120),
];
const STEP_LENGTHS: [StepLength; 7] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::EighthTriplet,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];

fn id() -> ClipId {
    ClipId::new(track(0), clip(0))
}

fn swing(grid: SwingGrid, share: u8) -> Edit {
    let amount = Swing::new(share).unwrap();
    Edit::Swing {
        clip: id(),
        grid,
        amount,
    }
}

fn song(steps: u8, step_length: StepLength, notes: &[Note]) -> Song {
    let mut song = Song::new();
    let settings = ClipSettings::new(StepCount::new(steps).unwrap(), step_length);
    song.apply(&Edit::Settings(id(), settings)).unwrap();
    for note in notes {
        song.apply(&Edit::Note(id(), *note)).unwrap();
    }
    song
}

fn notes(song: &Song) -> Vec<Note> {
    song.clip(id()).notes().collect()
}

/// Returns the step, the micro-timing, and the length of each note.
fn places(song: &Song) -> Vec<(u8, i8, u16)> {
    let place = |note: Note| {
        let length = note.length().number();
        (note.step().number(), note.micro_timing(), length)
    };
    notes(song).into_iter().map(place).collect()
}

fn number(note: Note) -> u8 {
    match note.pitch() {
        Pitch::Note(number) => number.number(),
        Pitch::Degree(degree) => panic!("{degree:?} is not in the test"),
    }
}

#[test]
fn a_swing_lies_between_two_equal_halves_and_three_quarters() {
    for share in 0..=u8::MAX {
        let swing = Swing::new(share).ok().map(Swing::share);
        assert_eq!(swing, (50..=75).contains(&share).then_some(share));
    }
    assert_eq!(Swing::STRAIGHT.share(), 50);
}

#[test]
fn the_values_that_share_a_byte_leave_each_other_alone() {
    let levels = [RepeatLevel::Stays, RepeatLevel::Falls, RepeatLevel::Rises];
    let step = |number| ClipStep::new(number).unwrap();
    let pitch = Pitch::Note(NoteNumber::new(42).unwrap());
    let plain = Note::new(step(0), NoteLength::new(1).unwrap(), pitch);
    let mut stored = std::collections::HashSet::new();
    for number in 0..64 {
        for (count, level) in (1..=8).flat_map(|count| levels.map(|level| (count, level))) {
            let repeats = Repeats::new(count, level).unwrap();
            let note = plain.with_repeats(repeats).with_step(step(number));
            assert_eq!(note, plain.with_step(step(number)).with_repeats(repeats));
            assert_eq!(note, note.with_step(step(63)).with_step(step(number)));
            assert_eq!((note.step(), note.repeats()), (step(number), repeats));
            assert_eq!(Note::from_bytes(note.to_bytes()), Ok(note));
            assert!(stored.insert(note.to_bytes()));
        }
    }
}

/// How the clip of the model swings. All times are pulses.
#[derive(Clone, Copy, Debug)]
struct Model {
    steps: i64,
    step_length: i64,
    grid: i64,
    share: i64,
}

impl Model {
    /// Returns a time after the swing. The times repeat after `ring`.
    fn moved(self, time: i64, ring: i64) -> i64 {
        let clip = self.steps * self.step_length;
        let first = time.div_euclid(ring) * ring;
        let pairs = (0..).map(|pair| pair * 2 * self.grid);
        let (start, next) = pairs
            .map(|start| (start, start + 2 * self.grid))
            .find(|(_, next)| time - first < *next)
            .unwrap();
        if next > ring || (start < clip && clip < next) {
            return time;
        }
        let place = time - first - start;
        let moved = if place < self.grid {
            (2 * place * self.share + 50) / 100
        } else {
            2 * self.grid - (2 * (2 * self.grid - place) * (100 - self.share) + 49) / 100
        };
        first + start + moved
    }

    fn shift(self, micro_timing: i64) -> i64 {
        (micro_timing * self.step_length).div_euclid(256)
    }

    /// Returns the step, the micro-timing, and the length that a note gets, and the
    /// time at which it then starts.
    fn place(self, note: Note) -> (i64, i64, i64, i64) {
        let step = i64::from(note.step().number());
        let is_played = step < self.steps;
        let count = if is_played { self.steps } else { 64 };
        let ring = count * self.step_length;
        let (timing, length) = (note.micro_timing().into(), note.length().number().into());
        let start = step * self.step_length + self.shift(timing);
        let moved = self.moved(start, ring);
        let distance = |step: i64| (2 * (moved - step * self.step_length)).abs();
        let mut new_step = if distance(step) <= self.step_length {
            step
        } else {
            (step..step + 14)
                .min_by_key(|step| distance(*step))
                .unwrap()
        };
        if !is_played {
            new_step = new_step.min(63);
        }
        let time = |timing: i64| new_step * self.step_length + self.shift(timing);
        let new_timing = if moved == start && new_step == step {
            timing
        } else {
            let nearest = (-128..=128).min_by_key(|timing| (time(*timing) - moved).abs());
            nearest.unwrap().min(127)
        };
        let new_length = if length > ring {
            length
        } else {
            (self.moved(start + length, ring) - time(new_timing)).clamp(1, 61_440)
        };
        (new_step, new_timing, new_length, time(new_timing))
    }
}

fn random_notes(random: &mut Random, count: usize, steps: usize) -> Vec<Note> {
    let is_played_by_hand = random.below(2) == 0;
    let pitches = random.item(&[12, 60]);
    let mut notes: Vec<Note> = Vec::new();
    for _ in 0..count {
        let length = random.item(&[1, 60, 240, 1_000, 5_000, 61_440]);
        let timing = random.word().to_le_bytes()[0].cast_signed();
        let timing = random.item(&[0, timing, i8::MIN, i8::MAX]);
        let new = note(random.byte_below(steps), length, random.byte_below(pitches))
            .with_micro_timing(if is_played_by_hand { timing } else { 0 });
        let is_same = |old: &&Note| old.step() == new.step();
        let on_step = notes.iter().filter(is_same);
        let is_free = on_step.clone().all(|old| old.pitch() != new.pitch());
        if is_free && on_step.count() < STEP_NOTES {
            notes.push(new);
        }
    }
    notes
}

/// Swings a random clip and compares every note with the model. Returns the refusal, if
/// there is one.
fn run(seed: u32) -> Option<EditError> {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let step_length = random.item(&STEP_LENGTHS);
    let (grid, pulses) = random.item(&GRIDS);
    let steps = 1 + random.byte_below(CLIP_STEPS);
    let share = random.item(&[50, 75, 50 + random.clone().byte_below(26)]);
    let count = random.item(&[4, 20, CLIP_NOTES]);
    let notes_before = {
        let steps = random.item(&[CLIP_STEPS, 20]);
        random_notes(&mut random, count, steps)
    };
    let mut song = song(steps, step_length, &notes_before);
    let result = song.apply(&swing(grid, share));
    let model = Model {
        steps: steps.into(),
        step_length: step_length.pulses().into(),
        grid: pulses,
        share: share.into(),
    };

    let is_fitting = pulses % model.step_length == 0;
    assert_eq!(grid.fits(step_length), is_fitting);
    if !is_fitting {
        assert_eq!(result, Err(EditError::UnfitGrid), "seed {seed}");
        assert_eq!(notes(&song), notes_before);
        return result.err();
    }
    let mut on_steps: HashMap<i64, Vec<u8>> = HashMap::new();
    let mut expected = Vec::new();
    let mut times = Vec::new();
    for note in &notes_before {
        let (step, timing, length, time) = model.place(*note);
        let is_played = i64::from(note.step().number()) < model.steps;
        let step = if is_played { step % model.steps } else { step };
        on_steps.entry(step).or_default().push(number(*note));
        let new = note
            .with_step(ClipStep::new(u8::try_from(step).unwrap()).unwrap())
            .with_micro_timing(i8::try_from(timing).unwrap())
            .with_length(NoteLength::new(u16::try_from(length).unwrap()).unwrap());
        expected.push(new);
        let before = i64::from(note.step().number()) * model.step_length
            + model.shift(note.micro_timing().into());
        times.push((before, time));
    }
    let is_full = on_steps.values().any(|numbers| numbers.len() > STEP_NOTES);
    let has_clash = on_steps.values_mut().any(|numbers| {
        let count = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        numbers.len() < count
    });
    let expected_result = if is_full {
        Err(EditError::StepFull)
    } else if has_clash {
        Err(EditError::PlaceTaken)
    } else {
        Ok(())
    };
    assert_eq!(result, expected_result, "seed {seed}");
    if result.is_err() {
        expected = notes_before;
    }
    assert_eq!(notes(&song), expected, "seed {seed}");

    times.sort_unstable();
    for pair in times.windows(2) {
        assert!(pair[0].1 <= pair[1].1, "seed {seed}: {pair:?}");
    }
    result.err()
}

#[test]
fn a_swing_moves_random_notes_as_in_a_simple_model() {
    let mut refusals: HashMap<Option<&str>, u32> = HashMap::new();
    for seed in 0..3_000 {
        let name = run(seed).map(|error| match error {
            EditError::UnfitGrid => "grid",
            EditError::StepFull => "full",
            EditError::PlaceTaken => "taken",
            other => panic!("{other}"),
        });
        *refusals.entry(name).or_default() += 1;
    }
    for name in [None, Some("grid"), Some("full"), Some("taken")] {
        let count = refusals.get(&name).copied().unwrap_or_default();
        assert!(count > 20, "{name:?}: {refusals:?}");
    }
}

/// The second eighth comes after 480 x 66 / 50 = 634 pulses, which is 86 pulses before
/// step 3.
#[test]
fn eighths_swing_in_a_clip_of_sixteenths() {
    let hats = [0, 2, 4, 6].map(|step| note(step, 100, 42));
    let mut song = song(8, StepLength::Sixteenth, &hats);
    song.apply(&swing(SwingGrid::Eighth, 66)).unwrap();
    let times: Vec<i32> = places(&song)
        .iter()
        .map(|(step, timing, _)| 240 * i32::from(*step) + ((i32::from(*timing) * 240) >> 8))
        .collect();
    assert_eq!(times, [0, 634, 960, 960 + 634]);
    let steps: Vec<u8> = places(&song).iter().map(|place| place.0).collect();
    assert_eq!(steps, [0, 3, 4, 7]);
}

#[test]
fn equal_notes_on_every_sixteenth_take_a_swing_of_eighths_up_to_62_percent() {
    let hats: Vec<Note> = (0..16).map(|step| note(step, 100, 42)).collect();
    for share in 50..=75 {
        let mut song = song(16, StepLength::Sixteenth, &hats);
        let result = song.apply(&swing(SwingGrid::Eighth, share));
        let is_possible = share <= 62;
        let expected = if is_possible {
            Ok(())
        } else {
            Err(EditError::PlaceTaken)
        };
        assert_eq!(result, expected, "{share}");
        assert_eq!(notes(&song).len(), 16);
        assert_eq!(notes(&song) == hats, !is_possible || share == 50);
    }
}

#[test]
fn a_swing_of_the_steps_never_moves_a_straight_note_to_another_step() {
    let chords = (0..16).flat_map(|step| (0..8).map(move |number| note(step, 240, number)));
    let chords: Vec<Note> = chords.collect();
    for share in 50..=75 {
        let mut song = song(16, StepLength::Sixteenth, &chords);
        song.apply(&swing(SwingGrid::Sixteenth, share)).unwrap();
        for (old, new) in chords.iter().zip(notes(&song)) {
            assert_eq!((old.step(), old.pitch()), (new.step(), new.pitch()));
        }
    }
}

#[test]
fn a_note_and_its_end_move_together() {
    let bass = [0, 1, 2, 3].map(|step| note(step, 240, 40));
    let mut song = song(4, StepLength::Sixteenth, &bass);
    song.apply(&swing(SwingGrid::Sixteenth, 60)).unwrap();
    let late = 52;
    assert_eq!(
        places(&song),
        [(0, 0, 288), (1, late, 192), (2, 0, 288), (3, late, 192)]
    );
}

/// After the first swing, the note has 192 pulses left to the end of its pair, and 20%
/// of them is 38.
#[test]
fn a_second_swing_begins_at_the_present_places() {
    let hats = [note(0, 10, 42), note(1, 10, 42)];
    let mut song = song(4, StepLength::Sixteenth, &hats);
    let timing = |song: &Song| (i32::from(places(song)[1].1) * 240) >> 8;
    song.apply(&swing(SwingGrid::Sixteenth, 60)).unwrap();
    assert_eq!(timing(&song), 48);
    song.apply(&swing(SwingGrid::Sixteenth, 60)).unwrap();
    assert_eq!(timing(&song), 48 + 38);
    let before = notes(&song);
    song.apply(&swing(SwingGrid::Sixteenth, 50)).unwrap();
    assert_eq!(notes(&song), before);
}

#[test]
fn a_pair_that_the_end_cuts_stays_as_it_is() {
    let hats: Vec<Note> = (0..8).map(|step| note(step, 10, 42)).collect();
    let mut song = song(5, StepLength::Sixteenth, &hats);
    song.apply(&swing(SwingGrid::Sixteenth, 75)).unwrap();
    let timings: Vec<i8> = places(&song).iter().map(|place| place.1).collect();
    assert_eq!(timings, [0, 127, 0, 127, 0, 0, 0, 127]);
}

/// The note lies 128 pulses before the end of the clip, and 64 after the swing.
#[test]
fn a_late_note_at_the_end_goes_to_the_first_step() {
    let late = note(15, 100, 42).with_micro_timing(120);
    let mut song = song(16, StepLength::Sixteenth, &[late]);
    song.apply(&swing(SwingGrid::Sixteenth, 75)).unwrap();
    let [(step, timing, _)] = places(&song)[..] else {
        panic!("the note is gone");
    };
    assert_eq!((step, (i32::from(timing) * 240) >> 8), (0, -64));
}

#[test]
fn a_silent_note_never_moves_into_the_part_that_plays() {
    let silent = note(63, 100, 42).with_micro_timing(120);
    let mut song = song(16, StepLength::Sixteenth, &[silent]);
    song.apply(&swing(SwingGrid::Sixteenth, 75)).unwrap();
    let place = places(&song)[0];
    assert_eq!((place.0, place.1), (63, 127));
}

#[test]
fn one_undo_takes_back_a_swing() {
    let hats: Vec<Note> = (0..16).map(|step| note(step, 100, 42)).collect();
    let mut song = song(16, StepLength::Sixteenth, &hats);
    let mut history = History::new();
    history
        .apply(&mut song, &swing(SwingGrid::Eighth, 60))
        .unwrap();
    let swung = notes(&song);
    assert_ne!(swung, hats);
    history.end_step(&song);
    assert!(
        history
            .apply(&mut song, &swing(SwingGrid::Eighth, 75))
            .is_err()
    );
    assert_eq!(notes(&song), swung);
    let changed = history.undo(&mut song, Other::value);
    assert_eq!(changed, Some(Changed::Clip(id())));
    assert_eq!(notes(&song), hats);
    for (grid, share) in [(SwingGrid::ThirtySecond, 60), (SwingGrid::Eighth, 75)] {
        assert!(history.apply(&mut song, &swing(grid, share)).is_err());
    }
    history
        .apply(&mut song, &swing(SwingGrid::Eighth, 50))
        .unwrap();
    assert!(history.redo(&mut song, Other::value).is_some());
    assert_eq!(notes(&song), swung, "a refusal keeps the redo");
}

#[test]
fn the_repeats_of_a_swung_note_have_equal_distances() {
    let roll = Repeats::new(4, RepeatLevel::Stays).unwrap();
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(1, 240, 60).with_repeats(roll)]);
    stage.edit(swing(SwingGrid::Sixteenth, 60));
    stage.play(1);
    let [played, ..] = stage.blocks(100);
    let tempo = Tempo::new(12_000).unwrap();
    let frame = |pulse| u32::try_from(crate::timing::frame(pulse, tempo)).unwrap();
    let expected: Vec<u32> = (0..4).map(|index| frame(288 + 48 * index)).collect();
    let starts: Vec<u32> = played.notes().iter().map(|(frame, _)| *frame).collect();
    assert_eq!(starts, expected);
    assert_eq!(played.end_frames().last(), Some(&frame(480)));
}

#[test]
fn the_player_moves_a_note_that_it_has_read_also_if_the_last_note_stays() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(1, 10, 61), note(0, 1, 60)]);
    stage.play(1);
    let tempo = Tempo::new(12_000).unwrap();
    let frame = |pulse| u32::try_from(crate::timing::frame(pulse, tempo)).unwrap();
    let given = frame(150).div_ceil(BLOCK_FRAMES.into());
    let [before, ..] = stage.blocks(given);
    assert_eq!(before.numbers(), [60]);
    stage.edit(swing(SwingGrid::Sixteenth, 60));
    let [after, ..] = stage.blocks(frame(400).div_ceil(BLOCK_FRAMES.into()) - given);
    assert_eq!(after.notes(), [(frame(288), 61)]);
}

#[test]
fn a_swing_while_the_clip_plays_keeps_its_place() {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, (0..16).map(|step| note(step, 10, 40 + step)));
    stage.sequencer.command(Command::Tempo(Tempo::MAX));
    stage.play(1);
    stage.blocks(30);
    stage.edit(swing(SwingGrid::Sixteenth, 66));
    let [played, ..] = stage.blocks(600);
    let numbers = played.numbers();
    for pair in numbers.windows(2) {
        assert_eq!((pair[0] - 40 + 1) % 16, pair[1] - 40);
    }
}
