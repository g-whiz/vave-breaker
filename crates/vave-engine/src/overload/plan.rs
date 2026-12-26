use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NOTE_STARTS, NoteNumber};

use super::{
    Cycles, NewNote, Sharing, TrackLoad, VoiceLoad, VoiceState, costs,
    tally::{Change, Tally, ends},
};

/// What a track does without in the next block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrackPlan {
    ended: u8,
    /// The number of ended voices that new notes can take over.
    takeovers: u8,
    skipped: u16,
}

const _: () = assert!(
    VOICES <= u8::BITS as usize && NOTE_STARTS <= u16::BITS as usize,
    "each voice and each note has a bit"
);

impl TrackPlan {
    /// The plan of a track that keeps everything.
    pub const NOTHING: Self = Self {
        ended: 0,
        takeovers: 0,
        skipped: 0,
    };

    /// Returns whether the plan ends a voice.
    ///
    /// The voice ends before the first tick of the block, unless a new note of a synthesizer
    /// takes it over. [`Voices::next_to_end`](crate::voices::Voices::next_to_end) tells these
    /// cases apart.
    #[must_use]
    pub fn ends(self, voice: VoiceIndex) -> bool {
        self.ended >> voice.number() & 1 == 1
    }

    /// Returns whether a note never starts. `place` is its place among the notes of the
    /// [`TrackLoad`].
    #[must_use]
    pub fn skips(self, place: usize) -> bool {
        place < NOTE_STARTS && self.skipped >> place & 1 == 1
    }

    /// Returns how many of the ended voices sound on until a new note takes them over. The
    /// others end before the first tick of the block.
    pub(crate) const fn takeovers(self) -> u8 {
        self.takeovers
    }
}

/// The plans of the tracks of a core for the next block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CorePlan<const TRACKS: usize> {
    tracks: [TrackPlan; TRACKS],
    cost: Cycles,
}

impl<const TRACKS: usize> CorePlan<TRACKS> {
    /// Returns the plan of each track.
    #[must_use]
    pub const fn tracks(&self) -> [TrackPlan; TRACKS] {
        self.tracks
    }

    /// Returns an estimate of what the block costs with this plan, which is never too low if
    /// the costs of the voices are right.
    ///
    /// It includes what the plan itself takes beyond its quick sum. It can exceed the budget,
    /// because the last new note of each track always starts.
    #[must_use]
    pub const fn cost(&self) -> Cycles {
        self.cost
    }
}

/// Decides which voices of the tracks of a core end, and which new notes never start, so
/// that the core stays within its budget.
///
/// If everything fits, nothing goes. A quick sum shows this in most blocks. Otherwise the
/// plan first takes [what it costs itself](costs::DECISION) off the budget, and then keeps
/// voices and notes as long as they fit, in this order:
///
/// 1. The last new note of each track. It stays even if it does not fit.
/// 2. The protected voice of each track without a new note, the most recently triggered one
///    first. It is the held voice that was triggered last, or the released one if no voice is
///    held.
/// 3. The other new notes, the last one first.
/// 4. The other voices, the most recently triggered one first.
///
/// Seen from the other side, the least recently triggered voice goes first. One that costs
/// little can stay although a dearer one that was triggered after it goes, if ending it
/// would not help. Of two that were triggered in the same frame, the one of the later track
/// is kept first, and within a track the one with the higher index.
///
/// The sum of a track is never too low. A synthesizer counts its dearest voices and new
/// notes, as many as may sound, because the plan does not know which voice the instrument
/// takes over. A voice counts at least what its end costs.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::overload::{
///     Cycles, NewNote, Sharing, TrackLoad, TrackPlan, VoiceLoad, VoiceState, costs::VoiceKind,
///     plan,
/// };
/// use vave_mod::VoiceIndex;
/// use vave_seq::{Frame, NoteNumber};
///
/// let cost = VoiceKind::Synthesizer.cost();
/// let voice = |age, number| {
///     let number = NoteNumber::new(number).ok()?;
///     Some(VoiceLoad::new(age, number, cost.running(), VoiceState::Held))
/// };
/// let pad = TrackLoad::new(Sharing::Voices(4), Cycles::ZERO)
///     .with_voices([voice(9000, 60), voice(7000, 64), None, None]);
/// let note = [NewNote::new(Frame::new(0)?, NoteNumber::new(36)?, cost)];
/// let bass = TrackLoad::new(Sharing::Voices(4), Cycles::ZERO).with_notes(&note);
///
/// let enough = Cycles::new(1_000_000);
/// assert_eq!(plan(&[pad, bass], enough).tracks(), [TrackPlan::NOTHING; 2]);
///
/// let two_voices = cost.start().plus(cost.start()).plus(Cycles::new(20_000));
/// let [pad, bass] = plan(&[pad, bass], two_voices).tracks();
/// assert!(pad.ends(VoiceIndex::new(0)?) && !pad.ends(VoiceIndex::new(1)?));
/// assert_eq!(bass, TrackPlan::NOTHING);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[must_use]
pub fn plan<const TRACKS: usize>(
    tracks: &[TrackLoad<'_>; TRACKS],
    budget: Cycles,
) -> CorePlan<TRACKS> {
    let everything = |cost| CorePlan {
        tracks: [TrackPlan::NOTHING; TRACKS],
        cost,
    };
    let estimates = tracks.each_ref().map(most);
    let sums = estimates.iter().map(|estimate| estimate.cost);
    let most = sums.fold(Cycles::ZERO, Cycles::plus);
    if most <= budget {
        return everything(most);
    }
    let of_notes = |track: &TrackLoad<'_>| {
        let notes = track.new_notes().iter();
        notes.fold(Cycles::ZERO, |sum, _| sum.plus(costs::DECISION_NOTE))
    };
    let (mut whole, mut own) = (Cycles::ZERO, Cycles::ZERO);
    for (track, estimate) in tracks.iter().zip(&estimates) {
        if estimate.is_exact {
            whole = whole.plus(estimate.cost);
        } else {
            whole = whole.plus(self::whole(track));
            own = own.plus(costs::EXACT_SUM).plus(of_notes(track));
        }
    }
    if whole.plus(own) <= budget {
        return everything(whole.plus(own));
    }
    let own = tracks.iter().fold(own.plus(costs::DECISION), |sum, track| {
        sum.plus(of_notes(track))
    });
    let mut drafts = tracks.each_ref().map(Draft::new);
    let spent = decide(&mut drafts, budget.minus(own));
    CorePlan {
        tracks: drafts.map(|draft| TrackPlan {
            takeovers: draft.tally.takeovers(),
            ..draft.plan
        }),
        cost: spent.plus(own),
    }
}

/// An estimate that is never too low.
struct Estimate {
    cost: Cycles,
    is_exact: bool,
}

/// Returns a quick estimate of what a track costs with everything that it asks for.
fn most(track: &TrackLoad<'_>) -> Estimate {
    let least = track.least_voice();
    let mut numbers = 0_u32;
    let (mut sounding, mut staying) = (0_u8, Cycles::ZERO);
    let (mut leaving, mut largest) = (Cycles::ZERO, Cycles::ZERO);
    let mut smallest = Cycles::new(u32::MAX);
    for voice in track.voices.iter().flatten() {
        let cost = voice.cost.max(least);
        sounding += 1;
        numbers |= bit_of(voice.number);
        largest = largest.max(cost);
        smallest = smallest.min(cost);
        if voice.state == VoiceState::Leaving {
            leaving = leaving.plus(cost);
        } else {
            staying = staying.plus(cost);
        }
    }
    let voices = staying.plus(leaving);
    let count = count_of(track.new_notes());
    let (mut starts, mut sum, mut dearest) = (Cycles::ZERO, voices, Cycles::ZERO);
    for note in track.new_notes() {
        let cost = note.cost.running();
        numbers |= bit_of(note.number);
        starts = starts.plus(note.cost.of_start());
        dearest = dearest.max(cost);
        smallest = smallest.min(cost.max(largest));
        sum = sum.plus(cost.max(largest));
    }
    if count == 0 {
        return Estimate {
            cost: track.fixed.plus(voices),
            is_exact: true,
        };
    }
    let largest = largest.max(dearest);
    let all_cost_the_same = smallest == largest;
    let is_exact = match track.sharing {
        Sharing::Hits => false,
        Sharing::Voices(_) => all_cost_the_same,
        Sharing::Single => true,
    };
    let sounding_together = match track.sharing {
        Sharing::Hits => {
            let survivors = if track.has_chokes || leaving > Cycles::ZERO {
                1
            } else {
                count_up_to_voices(numbers)
            };
            let ended = (sounding + count).saturating_sub(survivors);
            let ends = ends(track.first_end, track.further_end, ended);
            sum.min(largest.times(ALL_VOICES)).plus(ends)
        }
        Sharing::Voices(limit) => sum.min(largest.times(limit.clamp(1, ALL_VOICES).max(sounding))),
        Sharing::Single => dearest.max(staying).plus(leaving),
    };
    Estimate {
        cost: track.fixed.plus(starts).plus(sounding_together),
        is_exact,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a block has at most 16 new notes"
)]
const fn count_of(notes: &[NewNote]) -> u8 {
    notes.len() as u8
}

/// Returns a bit for the number of a hit. Different hits can have the same one.
fn bit_of(number: NoteNumber) -> u32 {
    1 << (number.number() % 32)
}

/// Returns how many bits are set, up to the number of voices.
fn count_up_to_voices(bits: u32) -> u8 {
    let mut rest = bits;
    let mut count = 0;
    while rest != 0 && count < ALL_VOICES {
        rest &= rest - 1;
        count += 1;
    }
    count
}

#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const ALL_VOICES: u8 = VOICES as u8;

/// Returns what a track costs with everything that it asks for.
fn whole(track: &TrackLoad<'_>) -> Cycles {
    let mut tally = Tally::new(track);
    for note in track.new_notes() {
        tally.apply(&tally.with_note(*note));
    }
    for voice in track.voices.iter().flatten() {
        tally.apply(&tally.with_voice(voice));
    }
    tally.cost()
}

/// A voice and its place in the track.
type Placed<'a> = (u8, &'a VoiceLoad);

/// The plan of a track while voices and notes are added to it.
struct Draft<'a> {
    notes: &'a [NewNote],
    /// The notes before this place are not decided yet.
    undecided: usize,
    /// The voice that goes last if no note starts, until it is decided.
    protected: Option<Placed<'a>>,
    /// The other voices that are not decided yet, the most recently triggered one first.
    voices: [Option<Placed<'a>>; VOICES],
    tally: Tally,
    plan: TrackPlan,
}

impl<'a> Draft<'a> {
    fn new(track: &'a TrackLoad<'a>) -> Self {
        let notes = track.new_notes();
        let mut plan = TrackPlan::NOTHING;
        for _ in notes {
            plan.skipped = plan.skipped << 1 | 1;
        }
        let mut voices = [None; VOICES];
        for (place, voice) in (0..).zip(&track.voices) {
            if let Some(voice) = voice {
                plan.ended |= 1 << place;
                insert(&mut voices, (place, voice));
            }
        }
        let protected = if notes.is_empty() {
            take_first(&mut voices, VoiceState::Held)
                .or_else(|| take_first(&mut voices, VoiceState::Released))
        } else {
            None
        };
        Self {
            notes,
            undecided: notes.len(),
            protected,
            voices,
            tally: Tally::new(track),
            plan,
        }
    }

    fn protected_voice(&mut self) -> Option<&mut Option<Placed<'a>>> {
        Some(&mut self.protected).filter(|voice| voice.is_some())
    }

    fn next_voice(&mut self) -> Option<&mut Option<Placed<'a>>> {
        self.voices.iter_mut().find(|voice| voice.is_some())
    }

    /// Takes the last note that is not decided yet, with its place.
    fn take_note(&mut self) -> Option<(usize, NewNote)> {
        let place = self.undecided.checked_sub(1)?;
        self.undecided = place;
        Some((place, *self.notes.get(place)?))
    }

    fn next_frame(&self) -> Option<Frame> {
        let place = self.undecided.checked_sub(1)?;
        self.notes.get(place).map(|note| note.frame)
    }
}

/// Puts a voice before those that were triggered earlier or have a lower place.
fn insert<'a>(voices: &mut [Option<Placed<'a>>; VOICES], voice: Placed<'a>) {
    let age = voice.1.age;
    let mut carried = Some(voice);
    let mut has_place = false;
    for entry in voices {
        if has_place || entry.is_none_or(|(_, other)| other.age >= age) {
            core::mem::swap(entry, &mut carried);
            has_place = true;
        }
    }
}

fn take_first<'a>(
    voices: &mut [Option<Placed<'a>>; VOICES],
    state: VoiceState,
) -> Option<Placed<'a>> {
    let mut entries = voices.iter_mut();
    entries
        .find(|entry| entry.is_some_and(|(_, voice)| voice.state == state))?
        .take()
}

/// What the core costs so far, and what it may cost.
struct Room {
    spent: Cycles,
    budget: Cycles,
}

impl Room {
    /// Makes a change to a track if it fits or costs nothing, and returns whether it did.
    fn try_change(&mut self, tally: &mut Tally, change: &Change) -> bool {
        let spent = self.spent.minus(tally.cost()).plus(change.cost());
        let is_fine = spent <= self.budget || change.cost() <= tally.cost();
        if is_fine {
            self.spent = spent;
            tally.apply(change);
        }
        is_fine
    }
}

/// Decides about every voice and every note, and returns what is spent.
fn decide<const TRACKS: usize>(drafts: &mut [Draft<'_>; TRACKS], budget: Cycles) -> Cycles {
    let mut spent = Cycles::ZERO;
    for draft in drafts.iter_mut() {
        if let Some((place, note)) = draft.take_note() {
            draft.tally.apply(&draft.tally.with_note(note));
            draft.plan.skipped &= !(1 << place);
        }
        spent = spent.plus(draft.tally.cost());
    }
    let mut room = Room { spent, budget };
    keep_voices(drafts, &mut room, Draft::protected_voice);
    while let Some(draft) = drafts
        .iter_mut()
        .filter(|draft| draft.undecided > 0)
        .max_by_key(|draft| draft.next_frame())
    {
        if let Some((place, note)) = draft.take_note() {
            let change = draft.tally.with_note(note);
            if room.try_change(&mut draft.tally, &change) {
                draft.plan.skipped &= !(1 << place);
            }
        }
    }
    keep_voices(drafts, &mut room, Draft::next_voice);
    room.spent
}

/// Keeps the voices that `next` finds in each track, as long as they fit, the most recently
/// triggered one first.
fn keep_voices<'a, const TRACKS: usize>(
    drafts: &mut [Draft<'a>; TRACKS],
    room: &mut Room,
    next: impl for<'b> Fn(&'b mut Draft<'a>) -> Option<&'b mut Option<Placed<'a>>>,
) {
    loop {
        let mut newest: Option<(usize, u32)> = None;
        for (track, draft) in drafts.iter_mut().enumerate() {
            if let Some(Some((_, voice))) = next(draft)
                && newest.is_none_or(|(_, age)| voice.age <= age)
            {
                newest = Some((track, voice.age));
            }
        }
        let Some(draft) = newest.and_then(|(track, _)| drafts.get_mut(track)) else {
            return;
        };
        let Some((place, voice)) = next(draft).and_then(Option::take) else {
            return;
        };
        let change = draft.tally.with_voice(voice);
        if room.try_change(&mut draft.tally, &change) {
            draft.plan.ended &= !(1 << place);
        }
    }
}
