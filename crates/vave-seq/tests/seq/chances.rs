use std::collections::HashSet;

use vave_seq::{
    Chance, ClipId, ClipSettings, Command, Condition, Edit, NoteId, NoteSource, NoteStart,
    PassCycle, StepCount, StepLength, Tempo,
};

use crate::stage::{Stage, clip, note, track};

/// Creates a stage at the fastest tempo, whose clip 0 on track 0 has one short
/// step, so a pass takes 80 pulses.
fn one_step() -> Stage {
    let mut stage = Stage::new();
    let settings = ClipSettings::new(StepCount::new(1).unwrap(), StepLength::ThirtySecondTriplet);
    stage.edit(Edit::Settings(ClipId::new(track(0), clip(0)), settings));
    stage.sequencer.command(Command::Tempo(Tempo::MAX));
    stage
}

/// Returns the passes in which a note with this condition plays.
fn passes(condition: Condition, count: usize) -> Vec<usize> {
    let mut stage = one_step();
    stage.add_notes(
        0,
        0,
        [note(0, 1, 1).with_condition(condition), note(0, 1, 2)],
    );
    stage.play(1);
    let [played, ..] = stage.blocks(u32::try_from(count * 6).unwrap());
    let mut pass = 0;
    let mut frame = None;
    let mut passes = Vec::new();
    for (start, number) in played.notes() {
        pass += usize::from(frame.is_some_and(|frame| frame != start));
        frame = Some(start);
        if number == 1 && pass < count {
            passes.push(pass);
        }
    }
    passes
}

#[test]
fn a_condition_chooses_the_passes() {
    let cycle = |pass, passes| Condition::Cycle(PassCycle::new(pass, passes).unwrap());
    let cases = [
        (Condition::Always, vec![0, 1, 2, 3, 4, 5, 6, 7]),
        (Condition::FirstPass, vec![0]),
        (Condition::NotFirstPass, vec![1, 2, 3, 4, 5, 6, 7]),
        (cycle(1, 3), vec![0, 3, 6]),
        (cycle(3, 3), vec![2, 5]),
        (cycle(8, 8), vec![7]),
        (Condition::Fill, vec![]),
        (Condition::NotFill, vec![0, 1, 2, 3, 4, 5, 6, 7]),
    ];
    for (condition, expected) in cases {
        assert_eq!(passes(condition, 8), expected, "{condition:?}");
    }
}

#[test]
fn a_condition_counts_on_after_many_passes() {
    let condition = Condition::Cycle(PassCycle::new(1, 5).unwrap());
    let expected: Vec<usize> = (0..2_000).step_by(5).collect();
    assert_eq!(passes(condition, 2_000), expected);
}

#[test]
fn the_fill_switch_chooses_between_two_conditions() {
    let mut stage = one_step();
    let notes = [
        note(0, 1, 1).with_condition(Condition::Fill),
        note(0, 1, 2).with_condition(Condition::NotFill),
    ];
    stage.add_notes(0, 0, notes);
    stage.play(1);
    let mut numbers = |command| {
        stage.sequencer.command(command);
        let [played, ..] = stage.blocks(30);
        let mut numbers = played.numbers();
        numbers.dedup();
        numbers
    };
    assert_eq!(numbers(Command::PressFill), [1]);
    assert_eq!(numbers(Command::ReleaseFill), [2]);
}

/// Counts the notes of 10,000 passes with a chance of half.
fn check_half(seed: u32) {
    let mut stage = one_step();
    stage.edit(Edit::Seed(seed));
    stage.add_notes(0, 0, [note(0, 1, 1).with_chance(half())]);
    stage.play(1);
    let passes_per_block = 128.0 * 17.0 * 30_000.0 / 4_687_500.0 / 80.0;
    let blocks = (0..).take_while(|block| f64::from(*block) * passes_per_block < 10_000.0);
    let count: usize = blocks.map(|_| stage.block()[0].starts.len()).sum();
    assert!((4_800..=5_200).contains(&count), "seed {seed}: {count}");
}

#[test]
fn a_chance_of_half_plays_half_of_the_passes() {
    check_half(0);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn a_chance_of_half_plays_half_of_the_passes_for_a_hundred_seeds() {
    (0..100).for_each(check_half);
}

#[test]
fn a_higher_chance_plays_more() {
    let counts = [1, 30, 60, 100].map(|chance| {
        let mut stage = one_step();
        let chance = Chance::new(chance).unwrap();
        stage.add_notes(0, 0, [note(0, 1, 1).with_chance(chance)]);
        stage.play(1);
        stage.blocks(576)[0].starts.len()
    });
    assert!(counts.is_sorted_by(|a, b| a < b), "{counts:?}");
    assert!((95..105).contains(&counts[3]), "{counts:?}");
}

/// Plays 16 steps with a chance of half on tracks 0 and 1 and in two clips, and
/// returns the starts of a run of two bars.
fn run(seed: u32, plays_live: bool) -> [Vec<(u32, NoteStart)>; 2] {
    let mut stage = Stage::new();
    stage.edit(Edit::Seed(seed));
    for on in 0..2 {
        for place in 0..2 {
            let notes = (0..16).map(|step| note(step, 100, 40).with_chance(half()));
            stage.add_notes(on, place, notes);
        }
    }
    stage.launch(0, 0);
    stage.launch(1, 0);
    stage.sequencer.command(Command::Start);
    if plays_live {
        stage.press(0, NoteSource::Key(1), 90, 77).unwrap();
    }
    let mut played = stage.blocks(680);
    stage.launch(0, 1);
    let later = stage.blocks(700);
    let starts = played[0].starts.iter().chain(&later[0].starts);
    let first = starts
        .filter(|(_, start)| start.pitch().tenths() == 40_000)
        .map(|(frame, start)| {
            (
                *frame,
                NoteStart::new(
                    start.frame(),
                    id(),
                    start.number(),
                    start.pitch(),
                    start.count(),
                ),
            )
        })
        .collect();
    let second = core::mem::take(&mut played[1].starts);
    [first, second]
}

fn half() -> Chance {
    Chance::new(50).unwrap()
}

const fn id() -> NoteId {
    NoteId::new(0)
}

#[test]
fn a_frozen_seed_repeats_a_run_also_with_live_notes() {
    assert_eq!(run(5, false), run(5, false));
    assert_eq!(run(5, false)[0], run(5, true)[0]);
    assert_ne!(run(5, false), run(6, false));
}

/// Returns the steps of a bar on which notes start, from the frames of a run.
fn steps_of_bar(starts: &[(u32, NoteStart)], bar: u32) -> Vec<u32> {
    let step_of = |frame: u32| (frame + 1) * 10 / 55_147;
    starts
        .iter()
        .map(|(frame, _)| step_of(*frame))
        .filter(|step| step / 16 == bar)
        .map(|step| step % 16)
        .collect()
}

#[test]
fn equal_clips_on_two_tracks_and_in_two_places_differ() {
    let [first, second] = run(9, false);
    let bars = [
        steps_of_bar(&first, 0),
        steps_of_bar(&second, 0),
        steps_of_bar(&first, 1),
    ];
    assert!(bars.iter().all(|bar| (2..15).contains(&bar.len())));
    assert_ne!(bars[0], bars[1]);
    assert_ne!(bars[0], bars[2]);
    let counts: HashSet<u32> = first.iter().map(|(_, start)| start.count()).collect();
    assert_eq!(counts.len(), first.len());
}
