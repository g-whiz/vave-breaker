use vave_engine::overload::{
    Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState,
    costs::{
        CHANNEL, DECISION, DECISION_NOTE, EXACT_SUM, InsertKind, KIT_RING_DOWN_FIRST,
        KIT_RING_DOWN_FURTHER, RING_DOWN_FIRST, RING_DOWN_FURTHER, RING_DOWN_LATER, VoiceCost,
        VoiceKind,
    },
    plan,
};
use vave_mod::VoiceIndex;
use vave_seq::{Frame, NOTE_STARTS, NoteNumber};

mod instrument;
mod loads;
mod pressure;
pub(crate) mod reference;

const NO_CYCLES: Cycles = Cycles::ZERO;

fn number(number: u8) -> NoteNumber {
    NoteNumber::new(number).unwrap()
}

fn new_note(frame: u8, note: u8, cost: VoiceCost) -> NewNote {
    NewNote::new(Frame::new(frame).unwrap(), number(note), cost)
}

fn held(age: u32, note: u8) -> VoiceLoad {
    in_state(age, note, VoiceState::Held)
}

fn in_state(age: u32, note: u8, state: VoiceState) -> VoiceLoad {
    let cost = VoiceKind::Synthesizer.cost().running();
    VoiceLoad::new(age, number(note), cost, state)
}

fn cycles(numbers: impl IntoIterator<Item = Cycles>) -> Cycles {
    numbers.into_iter().fold(NO_CYCLES, Cycles::plus)
}

/// Returns the cost of the channel and the inserts of a track in the kernels `song-*`.
fn channel() -> Cycles {
    use InsertKind::{Distortion, Filter};
    let inserts = [Distortion, Filter, Distortion].map(InsertKind::cost);
    inserts.into_iter().fold(CHANNEL, Cycles::plus)
}

fn ended(plan: TrackPlan) -> Vec<u8> {
    let voices = VoiceIndex::all().filter(|voice| plan.ends(*voice));
    voices.map(VoiceIndex::number).collect()
}

fn skipped(plan: TrackPlan) -> Vec<usize> {
    (0..NOTE_STARTS)
        .filter(|place| plan.skips(*place))
        .collect()
}

fn synthesizer<'a>() -> TrackLoad<'a> {
    TrackLoad::new(Sharing::Voices(4), NO_CYCLES)
}

/// Returns the plans for a budget to which the cost of a plan that leaves something out is
/// added.
fn plans<const TRACKS: usize>(
    tracks: &[TrackLoad<'_>; TRACKS],
    notes: u8,
    budget: Cycles,
) -> [TrackPlan; TRACKS] {
    let of_notes = (0..2 * notes).map(|_| DECISION_NOTE);
    let of_sums = if notes > 0 { EXACT_SUM } else { NO_CYCLES };
    plan(tracks, cycles(of_notes.chain([DECISION, of_sums, budget]))).tracks()
}

/// The largest budget at which something still goes.
fn just_too_little<const TRACKS: usize>(tracks: &[TrackLoad<'_>; TRACKS]) -> Cycles {
    let (mut low, mut high) = (0, 10_000_000);
    while low < high {
        let middle = u32::midpoint(low, high + 1);
        if plan(tracks, Cycles::new(middle)).tracks() == [TrackPlan::NOTHING; TRACKS] {
            high = middle - 1;
        } else {
            low = middle;
        }
    }
    Cycles::new(low)
}

#[test]
fn a_start_costs_at_least_as_much_as_a_later_block() {
    let dearest_end = RING_DOWN_FIRST.max(RING_DOWN_FURTHER);
    for kind in VoiceKind::ALL {
        let cost = kind.cost();
        assert!(cost.start() >= cost.running(), "{kind:?}");
        assert!(cost.running() >= dearest_end, "{kind:?}");
    }
}

#[test]
fn a_new_bass_note_ends_the_one_that_is_still_held() {
    let note = [new_note(0, 38, VoiceKind::Synthesizer.cost())];
    let pad = synthesizer().with_voices([
        Some(held(500, 60)),
        Some(held(500, 64)),
        Some(held(500, 67)),
        None,
    ]);
    let bass = synthesizer()
        .with_voices([Some(held(900, 36)), None, None, None])
        .with_notes(&note);
    let tracks = [pad, bass];
    let [pad, bass] = plan(&tracks, just_too_little(&tracks)).tracks();
    assert_eq!((ended(pad), ended(bass)), (vec![], vec![0]));
}

#[test]
fn the_oldest_note_of_a_chord_ends_before_an_older_bass() {
    let note = [new_note(0, 72, VoiceKind::Synthesizer.cost())];
    let pad = synthesizer()
        .with_voices([
            Some(held(500, 60)),
            Some(held(700, 64)),
            Some(held(500, 67)),
            None,
        ])
        .with_notes(&note);
    for state in [VoiceState::Held, VoiceState::Released] {
        let bass = synthesizer().with_voices([Some(in_state(9000, 36, state)), None, None, None]);
        let tracks = [bass, pad];
        let [bass, pad] = plan(&tracks, just_too_little(&tracks)).tracks();
        assert_eq!((ended(bass), ended(pad)), (vec![], vec![1]));
    }
}

#[test]
fn a_held_note_is_protected_from_a_younger_release_and_from_a_leaving_voice() {
    let voices = [
        Some(in_state(900, 36, VoiceState::Held)),
        Some(in_state(100, 40, VoiceState::Released)),
        Some(in_state(50, 43, VoiceState::Leaving)),
        None,
    ];
    let one_voice = cycles([
        VoiceKind::Synthesizer.cost().running(),
        RING_DOWN_FIRST,
        RING_DOWN_FURTHER,
    ]);
    let [plan] = plans(&[synthesizer().with_voices(voices)], 0, one_voice);
    assert_eq!(ended(plan), [1, 2]);
}

#[test]
fn each_track_starts_its_last_note_even_without_a_budget() {
    let cost = VoiceKind::Kick.cost();
    let hits = [36, 38, 40, 42].map(|note| new_note(0, note, cost));
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_notes(&hits);
    let bass = synthesizer().with_voices([Some(held(9000, 36)), None, None, None]);
    let [kit_plan, bass_plan] = plan(&[kit, bass], NO_CYCLES).tracks();
    assert_eq!(skipped(kit_plan), [0, 1, 2]);
    assert_eq!(ended(bass_plan), [0]);

    let enough = cycles([cost.start(), VoiceKind::Synthesizer.cost().running()]);
    let [kit_plan, bass_plan] = plans(&[kit, bass], 4, enough);
    assert_eq!(skipped(kit_plan), [0, 1, 2]);
    assert_eq!(bass_plan, TrackPlan::NOTHING);
}

#[test]
fn a_repeated_hit_counts_only_once_more_in_the_ring_down() {
    let cost = VoiceKind::Snare.cost();
    let snare = Some(VoiceLoad::new(
        4000,
        number(38),
        cost.running(),
        VoiceState::Held,
    ));
    let bass = synthesizer().with_voices([Some(held(9000, 36)), None, None, None]);
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_voices([snare, None, None, None]);
    let budget = cycles([
        cost.start(),
        KIT_RING_DOWN_FIRST,
        VoiceKind::Synthesizer.cost().running(),
    ]);
    let same = [new_note(0, 38, cost)];
    let exact = cycles([budget, EXACT_SUM, DECISION_NOTE]);
    let same = plan(&[bass, kit.with_notes(&same)], exact).tracks();
    assert_eq!(same, [TrackPlan::NOTHING; 2]);

    let other = [new_note(0, 40, cost)];
    let [bass_plan, kit_plan] = plans(&[bass, kit.with_notes(&other)], 1, budget);
    assert_eq!((ended(bass_plan), ended(kit_plan)), (vec![], vec![0]));
}

#[test]
fn a_new_chop_replaces_the_old_one_without_a_further_cost() {
    let cost = VoiceKind::ReplacingChop.cost();
    let chop = VoiceLoad::new(4000, number(3), cost.running(), VoiceState::Held);
    let note = [new_note(0, 4, cost)];
    let sampler = TrackLoad::new(Sharing::Single, NO_CYCLES)
        .with_voices([Some(chop), None, None, None])
        .with_notes(&note);
    let fitting = plan(&[sampler], cost.start());
    assert_eq!(fitting.tracks(), [TrackPlan::NOTHING]);
    assert_eq!(fitting.cost(), cost.start());
}

#[test]
fn a_ring_down_that_sounds_makes_the_next_end_cheaper() {
    let running = VoiceKind::Synthesizer.cost().running();
    let voices = [
        Some(held(900, 60)),
        Some(held(500, 64)),
        Some(held(300, 67)),
        None,
    ];
    let track = synthesizer().with_voices(voices);
    let budget = cycles([running, running, RING_DOWN_FIRST.minus(RING_DOWN_LATER)]);
    let [without] = plans(&[track], 0, budget);
    let [with] = plans(&[track.with_ring_down()], 0, budget);
    assert_eq!((ended(without), ended(with)), (vec![0, 1], vec![0]));
}

#[test]
fn an_empty_core_and_too_many_notes_are_fine() {
    assert_eq!(plan(&[], NO_CYCLES).tracks(), []);
    let cost = VoiceKind::Kick.cost();
    let hits = [new_note(0, 36, cost); NOTE_STARTS + 4];
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES).with_notes(&hits);
    let [plan] = plan(&[kit], NO_CYCLES).tracks();
    assert_eq!(skipped(plan), (0..NOTE_STARTS - 1).collect::<Vec<_>>());
    assert!(!plan.skips(NOTE_STARTS));
}

#[test]
fn a_cheap_hit_does_not_count_like_the_dearest_one() {
    let (snare, clap) = (VoiceKind::Snare.cost(), VoiceKind::Clap.cost());
    let voice = VoiceLoad::new(4000, number(38), snare.running(), VoiceState::Held);
    let note = [new_note(0, 39, clap)];
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES)
        .with_voices([Some(voice), None, None, None])
        .with_notes(&note);
    let budget = cycles([snare.running(), clap.start(), EXACT_SUM, DECISION_NOTE]);
    let fitting = plan(&[kit], budget);
    assert_eq!(fitting.tracks(), [TrackPlan::NOTHING]);
    assert_eq!(fitting.cost(), budget);
}

/// Four notes in unison, one in each tick, start all four voices anew each time.
#[test]
fn each_start_of_a_block_counts() {
    let voice = VoiceKind::Synthesizer.cost();
    let chord = voice.times(4);
    let notes = [0, 32, 64, 96].map(|frame| new_note(frame, 60, chord));
    let track = TrackLoad::new(Sharing::Single, NO_CYCLES).with_notes(&notes);
    let of_start = voice.start().minus(voice.running());
    let expected = cycles([chord.running()].into_iter().chain([of_start; 16]));
    assert_eq!(plan(&[track], Cycles::new(1_000_000)).cost(), expected);
}

#[test]
fn a_leaving_voice_counts_beside_a_note_in_unison() {
    let voice = VoiceKind::Synthesizer.cost();
    let leaving = Some(in_state(100, 48, VoiceState::Leaving));
    let note = [new_note(0, 60, voice.times(2))];
    let track = TrackLoad::new(Sharing::Single, NO_CYCLES)
        .with_voices([Some(held(100, 50)), leaving, None, None])
        .with_notes(&note);
    let expected = cycles([voice.start(), voice.start(), voice.running()]);
    assert_eq!(plan(&[track], Cycles::new(1_000_000)).cost(), expected);
}

#[test]
fn only_hits_that_give_way_count_in_the_ring_down() {
    let cost = VoiceKind::Snare.cost();
    let voice = |note| {
        Some(VoiceLoad::new(
            4000,
            number(note),
            cost.running(),
            VoiceState::Held,
        ))
    };
    let voices = [voice(0), voice(1), voice(2), voice(3)];
    let same = [0, 1, 2, 3].map(|note| new_note(0, note, cost));
    let other = [4, 5].map(|note| new_note(0, note, cost));
    let kit = TrackLoad::new(Sharing::Hits, NO_CYCLES);
    let full = kit.with_voices(voices);
    let two = kit.with_voices([voices[0], voices[1], None, None]);
    for (kit, starts, ends) in [
        (full.with_notes(&same), 4, 4),
        (full.with_notes(&same).with_chokes(), 4, 7),
        (full.with_notes(&other), 2, 2),
        (two.with_notes(&other), 2, 0),
        (two.with_notes(&other).with_chokes(), 2, 3),
    ] {
        let hits = [cost.running(); 4];
        let starts = vec![cost.start().minus(cost.running()); starts];
        let mut of_ends = vec![KIT_RING_DOWN_FURTHER; ends];
        if let Some(first) = of_ends.first_mut() {
            *first = KIT_RING_DOWN_FIRST;
        }
        let expected = cycles(hits.into_iter().chain(starts).chain(of_ends));
        assert_eq!(plan(&[kit], Cycles::new(1_000_000)).cost(), expected);
    }
}
