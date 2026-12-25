use core::hint::black_box;

use vave_engine::overload::{
    Budget, CorePlan, Cycles, NewNote, PressureState, Sharing, TrackLoad, TrackPlan, VoiceLoad,
    VoiceState,
    costs::{CHANNEL, InsertKind, SYNTHESIZER_MODULATION, VoiceCost, VoiceKind},
    plan,
};
use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NOTE_STARTS, NoteNumber};

use crate::{Digest, Event, Memory, load::Stage};

/// The number of tracks of a core.
const TRACKS: usize = 2;

/// The numbers of new notes on each track.
const COUNTS: [usize; 4] = [0, 1, 4, NOTE_STARTS];

const SHARINGS: [Sharing; 3] = [Sharing::Voices(4), Sharing::Hits, Sharing::Single];

const RESERVE: Cycles = Cycles::new(20_000);

/// Plans blocks that exceed the budget of a core. All start with the same voices, and up to
/// 16 new notes start on each track.
pub(super) fn run(_: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run_with(Cycles::new(280_000), emit);
}

/// Plans the same blocks with a budget into which all of them fit.
pub(super) fn run_quiet(_: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run_with(Cycles::new(3_000_000), emit);
}

fn run_with(limit: Cycles, emit: &mut dyn FnMut(Event)) {
    let budget = Budget::new(limit, RESERVE);
    let mut pressure = PressureState::new();
    let kind = VoiceKind::Synthesizer.cost();
    let voices = black_box(voices(kind.running()));
    let Some(notes) = black_box(notes(kind)) else {
        return;
    };
    let inserts = [
        InsertKind::Distortion,
        InsertKind::Filter,
        InsertKind::Distortion,
    ];
    let fixed = inserts
        .map(InsertKind::cost)
        .into_iter()
        .fold(CHANNEL, Cycles::plus);
    let fixed = fixed.plus(SYNTHESIZER_MODULATION);
    for sharing in SHARINGS {
        for count in COUNTS {
            let notes = notes.get(..count).unwrap_or(&[]);
            let track = TrackLoad::new(sharing, fixed)
                .with_voices(voices)
                .with_notes(notes);
            let tracks = [track; TRACKS];
            emit(Event::BlockStart);
            pressure.finish_block(fixed, fixed, budget);
            let plans = plan_block(&tracks, budget.cycles(pressure.pressure()));
            emit(Event::StageEnd(Stage::Modulation));
            for plan in plans.tracks() {
                emit(Event::Result(digest(plan)));
            }
        }
    }
}

#[inline(never)]
fn plan_block(tracks: &[TrackLoad<'_>; TRACKS], budget: Cycles) -> CorePlan<TRACKS> {
    plan(tracks, budget)
}

/// Returns voices that started one after the other, the oldest one first.
fn voices(cost: Cycles) -> [Option<VoiceLoad>; VOICES] {
    let mut voices = [None; VOICES];
    for (age, voice) in (1..).zip(voices.iter_mut().rev()) {
        let number = NoteNumber::new(age).ok();
        *voice = number.map(|number| VoiceLoad::new(age.into(), number, cost, VoiceState::Held));
    }
    voices
}

/// Returns notes with different numbers, one in every eighth frame.
fn notes(cost: VoiceCost) -> Option<[NewNote; NOTE_STARTS]> {
    let note = |place: u8| {
        let (frame, number) = (Frame::new(place * 8).ok()?, NoteNumber::new(place).ok()?);
        Some(NewNote::new(frame, number, cost))
    };
    let mut notes = [note(0)?; NOTE_STARTS];
    for (place, entry) in (0..).zip(&mut notes) {
        *entry = note(place)?;
    }
    Some(notes)
}

fn digest(plan: TrackPlan) -> u32 {
    let mut digest = Digest::new();
    for voice in VoiceIndex::all() {
        digest.add(plan.ends(voice).into());
    }
    for place in 0..NOTE_STARTS {
        digest.add(plan.skips(place).into());
    }
    digest.value()
}
