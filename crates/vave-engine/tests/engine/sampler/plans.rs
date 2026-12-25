use vave_engine::{
    overload::{Cycles, NewNote, Sharing, TrackLoad, TrackPlan, costs::VoiceCost, plan},
    voices::Placement,
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, PatchChange, Place, Scope,
    SlotIndex, Source,
};

use super::stage::{PLAIN, Stage, chop, down, noise, number, recording};
use crate::model::note;

const COST: Cycles = Cycles::new(30_000);

/// Returns a plan that ends the sounding chop, in favour of `notes`.
fn ending(stage: &Stage<'_>, notes: &[NewNote]) -> TrackPlan {
    let track = TrackLoad::new(Sharing::Single, Cycles::ZERO)
        .with_voices(stage.sampler.voice_loads(COST))
        .with_notes(notes);
    let [plan] = plan(&[track], Cycles::ZERO).tracks();
    plan
}

fn end_chop(stage: &mut Stage<'_>) {
    let plan = ending(stage, &[]);
    stage.sampler.follow_plan(plan, &mut stage.modulation);
}

/// Returns blocks of samples that all have the same value.
fn constant(blocks: usize) -> Vec<u8> {
    let mut block = [0; 192];
    block[..2].copy_from_slice(&20_000_i16.to_le_bytes());
    block.repeat(blocks)
}

/// Plays a chop from frame `start` on, which a plan ends at 8192. If `has_first`, a plan has
/// ended another chop before. Returns the sound from `start` on.
fn second_chop(start: u32, has_first: bool) -> Vec<f32> {
    let data = constant(48);
    let recordings = [recording(&data, 24_000, 1)];
    let chops = [chop(0, 0, 24_000), chop(0, 5000, 24_000)];
    let mut stage = Stage::new(&recordings, &chops, &PLAIN);
    if has_first {
        stage.press(&[down(0, 0)]);
    }
    stage.run(4096);
    end_chop(&mut stage);
    stage.press(&[down(start, 1)]);
    stage.run(8192);
    end_chop(&mut stage);
    assert_eq!(stage.sampler.voice_loads(COST), [None; 4]);
    stage.run(12_288);
    stage.audio[0][usize::try_from(start).unwrap()..].to_vec()
}

#[test]
fn a_chop_that_has_just_started_rings_down_without_the_chop_before_it() {
    for start in (8160..8192).step_by(4) {
        let alone = second_chop(start, false);
        assert_eq!(second_chop(start, true), alone, "a start at {start}");
    }
}

/// A recording of one value makes the gain visible, which has to go on where the fade was.
#[test]
fn a_chop_that_ends_during_its_last_fade_goes_on_from_the_gain_of_the_fade() {
    let data = constant(4);
    let recordings = [recording(&data, 2020, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 1152)], &PLAIN);
    stage.press(&[down(0, 0)]);
    stage.run(1024);
    let [before, last] = [512, 1023].map(|frame| stage.audio[0][frame]);
    assert!((0.3..0.7).contains(&(last / before)), "{last} of {before}");
    end_chop(&mut stage);
    assert!(stage.sampler.is_ringing_down());
    stage.run(1152);
    let next = stage.audio[0][1024];
    assert!((next - last).abs() < 0.05 * before, "{next} after {last}");
}

/// An envelope starts from the level that it has on a voice that still sounds.
#[test]
fn a_chop_that_a_plan_ends_is_free_for_its_modulators_too() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let play = |has_first: bool| {
        let mut stage = Stage::new(&recordings, &[chop(0, 0, 24_000)], &PLAIN);
        let slot = SlotIndex::new(0).unwrap();
        let envelope = Modulator::new(ModulatorKind::Envelope, Scope::Voice);
        stage.apply(PatchChange::Slot(slot, Some(envelope)));
        let patch = stage.modulation.patch();
        let pan = patch.parameter(Place::Instrument, number::PAN).unwrap();
        let connection = Connection::new(Source::Slot(slot), pan, Amount::new(16_384).unwrap());
        let place = ConnectionIndex::new(0).unwrap();
        stage.apply(PatchChange::Connection(place, Some(connection)));
        if has_first {
            stage.press(&[down(0, 0)]);
        }
        stage.run(4096);
        end_chop(&mut stage);
        stage.press(&[down(8192, 0)]);
        stage.run(12_288);
        stage.audio.map(|side| side[8192..].to_vec())
    };
    let alone = play(false);
    assert_ne!(alone[0], alone[1]);
    assert_eq!(play(true), alone);
}

/// The caller counts these notes too, because it does not look at the recordings.
#[test]
fn a_note_that_cannot_play_takes_a_place_in_the_plan() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let playable = chop(0, 0, 24_000);
    let (missing, late) = (chop(1, 0, 505), chop(0, 24_000, 25_000));
    for unplayable in [1, 2, 16] {
        let chops = [playable, missing, late];
        let mut stage = Stage::new(&recordings, &chops, &PLAIN);
        let notes = [note(0, 1, unplayable), note(1, 2, 0), note(2, 3, 0)];
        let cost = VoiceCost::new(COST.plus(COST), COST);
        let new = notes.map(|note| NewNote::new(note.frame(), note.number(), cost));
        let plan = ending(&stage, &new);
        assert_eq!(
            [0, 1, 2].map(|place| plan.skips(place)),
            [true, true, false]
        );
        stage.sampler.follow_plan(plan, &mut stage.modulation);
        let starts = notes.map(|note| {
            assert!(!stage.sampler.is_silent(note));
            let recordings = &stage.recordings;
            let placement = stage
                .sampler
                .note_on(note, recordings, &mut stage.modulation);
            matches!(placement, Placement::Started { .. })
        });
        assert_eq!(starts, [false, false, true], "the number {unplayable}");
    }
}

/// The new chop comes too soon after the one that the plan ends, so it never starts.
#[test]
fn a_chop_survives_if_the_note_that_was_to_replace_it_is_dropped() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 24_000)], &PLAIN);
    stage.press(&[down(0, 0)]);
    stage.run(128);
    let start = note(2, 9, 0);
    let cost = VoiceCost::new(COST, COST);
    let plan = ending(&stage, &[NewNote::new(start.frame(), start.number(), cost)]);
    stage.sampler.follow_plan(plan, &mut stage.modulation);
    let recordings = &stage.recordings;
    let placement = stage
        .sampler
        .note_on(start, recordings, &mut stage.modulation);
    assert_eq!(placement, Placement::Dropped);
    stage.run(256);
    let nothing = TrackPlan::NOTHING;
    stage.sampler.follow_plan(nothing, &mut stage.modulation);
    assert!(stage.sampler.voice_loads(COST)[0].is_some());
    assert!(!stage.sampler.is_ringing_down());
}
