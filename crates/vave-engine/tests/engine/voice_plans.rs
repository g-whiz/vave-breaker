use vave_engine::{
    overload::{
        Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState, costs::VoiceCost,
        plan,
    },
    voices::{Previous, Voices},
};
use vave_mod::VoiceIndex;
use vave_seq::{Frame, NoteEnd, NoteId};

use crate::model::{note, started, voice};

const COST: Cycles = Cycles::new(100_000);

/// Returns voices that play `count` held notes, the oldest one on the first voice.
fn holding(count: u8) -> Voices {
    let mut voices = Voices::new();
    for number in 0..count {
        voices.start_note(note(0, number.into(), 60 + number), 4, |_| 1.0);
        voices.finish_tick();
    }
    voices
}

/// Makes voices leave until `limit` stay.
fn lower_limit(voices: &mut Voices, limit: u8) {
    while voices.surplus_note(limit, |_| 1.0).is_some() {}
}

/// Returns the plan for a block with one new note and room for `room` voices, and checks
/// which voices it ends.
fn plan_with_note(voices: &Voices, limit: u8, room: u32, ended: &[u8]) -> TrackPlan {
    let notes = [NewNote::new(
        note(0, 0, 0).frame(),
        note(0, 0, 70).number(),
        VoiceCost::new(COST, COST),
    )];
    let track = TrackLoad::new(Sharing::Voices(limit), Cycles::ZERO)
        .with_voices(voices.loads(|_| COST))
        .with_notes(&notes);
    let budget = Cycles::new(room * COST.number() + COST.number() / 2);
    let [plan] = plan(&[track], budget).tracks();
    let ends: Vec<u8> = VoiceIndex::all()
        .filter(|voice| plan.ends(*voice))
        .map(VoiceIndex::number)
        .collect();
    assert_eq!(ends, ended);
    plan
}

/// The note takes over the staying voice, so no leaving one may wait for it.
#[test]
fn leaving_voices_end_at_once_if_the_limit_leaves_no_room_for_them() {
    let mut voices = holding(3);
    lower_limit(&mut voices, 1);
    voices.follow(plan_with_note(&voices, 1, 2, &[0, 1]));
    assert_eq!(voices.next_to_end(1, |_| 1.0), Some(voice(0)));
    assert_eq!(voices.next_to_end(1, |_| 1.0), Some(voice(1)));
    assert_eq!(voices.next_to_end(1, |_| 1.0), None);
    let placement = voices.start_note(note(0, 9, 70), 1, |_| 1.0);
    assert_eq!(placement, started(2, Previous::Sounding));
}

#[test]
fn the_quieter_of_two_ended_voices_ends_at_once_and_the_louder_one_is_taken_over() {
    for quiet in [0, 1] {
        let loudness = |index: VoiceIndex| if index == voice(quiet) { 0.1 } else { 0.9 };
        let mut voices = holding(2);
        voices.follow(plan_with_note(&voices, 4, 1, &[0, 1]));
        assert_eq!(voices.next_to_end(4, loudness), Some(voice(quiet)));
        assert_eq!(voices.next_to_end(4, loudness), None);
        let placement = voices.start_note(note(0, 9, 70), 4, loudness);
        assert_eq!(placement, started(1 - quiet, Previous::Sounding));
    }
}

/// An instrument can drop the note for which the plan ends a voice.
#[test]
fn a_voice_that_no_note_took_over_is_safe_from_the_next_plan() {
    let mut voices = holding(1);
    voices.follow(plan_with_note(&voices, 4, 1, &[0]));
    assert_eq!(voices.next_to_end(4, |_| 1.0), None);
    voices.finish_tick();
    voices.follow(TrackPlan::NOTHING);
    assert_eq!(voices.next_to_end(4, |_| 1.0), None);
    assert_eq!(voices.number(voice(0)), Some(note(0, 0, 60).number()));
}

/// A change of the patch can lower the limit after the block has begun.
#[test]
fn a_note_leaves_an_ended_voice_alone_if_the_limit_has_fallen_since() {
    let play = |limit| {
        let mut voices = holding(3);
        lower_limit(&mut voices, 1);
        voices.follow(plan_with_note(&voices, 2, 2, &[0, 1]));
        assert_eq!(voices.next_to_end(2, |_| 1.0), Some(voice(0)));
        assert_eq!(voices.next_to_end(2, |_| 1.0), None);
        voices.start_note(note(40, 9, 70), limit, |_| 1.0)
    };
    assert_eq!(play(2), started(1, Previous::Sounding));
    assert_eq!(play(1), started(2, Previous::Sounding));
}

/// A drum hit sounds on after the end of its note, so a plan must not end it as a released
/// voice.
#[test]
fn a_hit_counts_as_held_after_the_end_of_its_note_until_it_leaves() {
    let mut voices = Voices::new();
    for number in 0..3 {
        voices.start_hit(note(0, number.into(), number), 4, |_| 1.0);
        voices.finish_tick();
    }
    voices.note_off(NoteEnd::new(Frame::new(0).unwrap(), NoteId::new(1)));
    let quietest = |index: VoiceIndex| if index == voice(2) { 0.1 } else { 0.9 };
    assert_eq!(voices.surplus_hit(2, quietest), Some(voice(2)));
    let cost = |index: VoiceIndex| Cycles::new(1000 + u32::from(index.number()));
    let expected = |states: [VoiceState; 3]| {
        let [first, second, third] = states;
        let load = |age, number: u8, state| {
            let number_of_note = note(0, 0, number).number();
            Some(VoiceLoad::new(
                age,
                number_of_note,
                cost(voice(number)),
                state,
            ))
        };
        [
            load(96, 0, first),
            load(64, 1, second),
            load(32, 2, third),
            None,
        ]
    };
    let [held, released, leaving] = [VoiceState::Held, VoiceState::Released, VoiceState::Leaving];
    assert_eq!(voices.hit_loads(cost), expected([held, held, leaving]));
    assert_eq!(voices.loads(cost), expected([held, released, leaving]));
}
