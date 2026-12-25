use vave_seq::{
    CLIP_STEPS, ClipId, ClipSettings, Command, Edit, LaunchQuantization, StepCount, StepLength,
    Swing,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

const LOWEST: u8 = 30;

fn swing(share: u8) -> Edit {
    Edit::Swing(ClipId::new(track(0), clip(0)), Swing::new(share).unwrap())
}

/// Moves the swing by one unit per block from block `at` on, and counts the starts
/// of the only step of the first pass.
fn starts_in_sweep(shares: &[u8], at: usize) -> usize {
    let mut stage = Stage::new();
    stage.add_notes(0, 0, [note(1, 60, 60)]);
    stage.edit(swing(shares[0]));
    stage.play(1);
    let blocks = (0..200).map(|block: usize| {
        let share = block.checked_sub(at).and_then(|index| shares.get(index));
        if let Some(share) = share {
            stage.edit(swing(*share));
        }
        stage.block()[0].starts.len()
    });
    blocks.sum()
}

#[test]
fn a_turned_swing_knob_plays_a_step_once() {
    let up: Vec<u8> = (50..=75).collect();
    let down: Vec<u8> = up.iter().rev().copied().collect();
    for at in 0..120 {
        for shares in [&up, &down] {
            assert_eq!(starts_in_sweep(shares, at), 1, "from {} at {at}", shares[0]);
            let jump = [shares[0], shares[25]];
            assert_eq!(starts_in_sweep(&jump, at), 1, "{jump:?} at {at}");
        }
    }
}

/// The change comes after the middle between the first two steps, when the player has
/// read the notes of the second one.
#[test]
fn a_new_swing_reaches_a_note_of_a_step_whose_other_notes_have_it() {
    let start_of = |is_changed: bool| {
        let mut stage = Stage::new();
        let swung = |number| note(1, 60, number).with_swing(Swing::new(75).unwrap());
        stage.add_notes(0, 0, [note(1, 60, 60), swung(62)]);
        stage.play(1);
        stage.blocks(30);
        if is_changed {
            stage.edit(swing(75));
        }
        let [played, ..] = stage.blocks(200);
        let mut notes = played.notes().into_iter();
        notes.find(|(_, number)| *number == 60).unwrap().0
    };
    assert!(start_of(true) > start_of(false) + 1_000);
}

/// Changes the swing of the clip often and checks that the notes of all steps, of which each
/// has a time of its own, play in their order, each once, also after a launch.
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
    let has_timing = random.below(3) > 0;
    let notes = (0..steps).map(|step| {
        let timing = random.word().to_le_bytes()[0].cast_signed();
        note(step, 1, LOWEST + step).with_micro_timing(if has_timing { timing } else { 0 })
    });
    let notes: Vec<_> = notes.collect();
    stage.add_notes(0, 0, notes);
    stage.sequencer.command(Command::Tempo(random.tempo()));
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.play(1);

    let interval = 1 + random.below(40);
    let mut next = 0;
    let mut last = 0;
    for _ in 0..2_000 {
        if random.below(interval) == 0 {
            stage.edit(swing(50 + random.byte_below(26)));
        }
        if random.below(300) == 0 {
            stage.launch(0, 0);
            next = 0;
        }
        let [played, ..] = stage.block();
        for (frame, number) in played.notes() {
            assert_eq!(number, i32::from(LOWEST + next), "seed {seed}");
            let is_later = frame > last || (has_timing && frame == last);
            assert!(is_later || last == 0, "seed {seed}");
            next = (next + 1) % steps;
            last = frame;
        }
    }
}

#[test]
fn random_changes_of_the_swing_keep_every_step() {
    (0..60).for_each(run);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn many_random_changes_of_the_swing_keep_every_step() {
    (0..6_000).for_each(run);
}
