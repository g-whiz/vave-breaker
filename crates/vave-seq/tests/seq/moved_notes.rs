use vave_seq::{
    CLIP_STEPS, ClipId, ClipSettings, Command, Edit, LaunchQuantization, StepCount, StepLength,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

const LOWEST: u8 = 30;

fn moved(step: u8, timing: i8) -> vave_seq::Note {
    note(step, 1, LOWEST + step).with_micro_timing(timing)
}

/// Moves the note of the second step once per block from block `at` on, and counts its
/// starts in the first pass.
fn starts_in_sweep(timings: &[i8], at: usize) -> usize {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [moved(1, timings[0])]);
    stage.play(1);
    let blocks = (0..200).map(|block: usize| {
        let timing = block.checked_sub(at).and_then(|index| timings.get(index));
        stage.add_notes(0, 0, timing.map(|timing| moved(1, *timing)));
        stage.block()[0].starts.len()
    });
    blocks.sum()
}

#[test]
fn a_turned_timing_knob_plays_a_note_once() {
    let up: Vec<i8> = (0..=126).step_by(5).collect();
    let down: Vec<i8> = up.iter().rev().copied().collect();
    for at in 0..120 {
        for timings in [&up, &down] {
            assert_eq!(
                starts_in_sweep(timings, at),
                1,
                "from {} at {at}",
                timings[0]
            );
            let jump = [timings[0], timings[25]];
            assert_eq!(starts_in_sweep(&jump, at), 1, "{jump:?} at {at}");
        }
    }
}

/// Often moves the notes of all steps, each to a time of its own, and checks that they
/// play in their order, each once, also after a launch.
fn run(seed: u32) {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let mut stage = Stage::new();
    let steps = 1 + random.byte_below(CLIP_STEPS);
    let lengths = [
        StepLength::Eighth,
        StepLength::Sixteenth,
        StepLength::SixteenthTriplet,
        StepLength::ThirtySecond,
        StepLength::ThirtySecondTriplet,
    ];
    let settings = ClipSettings::new(StepCount::new(steps).unwrap(), random.item(&lengths));
    stage.edit(Edit::Settings(ClipId::new(track(0), clip(0)), settings));
    let notes = |random: &mut Random| {
        let timing = |random: &mut Random| random.word().to_le_bytes()[0].cast_signed();
        let notes: Vec<_> = (0..steps).map(|step| moved(step, timing(random))).collect();
        notes
    };
    stage.add_notes(0, 0, notes(&mut random));
    stage.sequencer.command(Command::Tempo(random.tempo()));
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.play(1);

    let interval = 1 + random.below(40);
    let mut next = 0;
    let mut last = 0;
    for _ in 0..2_000 {
        if random.below(interval) == 0 {
            stage.add_notes(0, 0, notes(&mut random));
        }
        if random.below(300) == 0 {
            stage.launch(0, 0);
            next = 0;
        }
        let [played, ..] = stage.block();
        for (frame, number) in played.notes() {
            assert_eq!(number, i32::from(LOWEST + next), "seed {seed}");
            assert!(frame >= last, "seed {seed}");
            next = (next + 1) % steps;
            last = frame;
        }
    }
}

#[test]
fn random_moves_of_the_notes_keep_every_step() {
    (0..60).for_each(run);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_random_moves_of_the_notes_keep_every_step() {
    (0..6_000).for_each(run);
}
