use core::num::NonZeroU8;

use crate::{
    BLOCK_FRAMES, Frame, GLIDE_NOTES, Glide, NOTE_STARTS, NoteEnd, NoteId, NoteNumber, NoteSource,
    NoteStart, PreviousNote, SOUNDING_NOTES, TunedPitch, list::List, output::TrackOutput,
    repeats::Repeating,
};

const _: () = assert!(size_of::<Note>() == 12);

/// What ends a sounding note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Until {
    /// The count of pulses reaches this number. Sequenced notes have it.
    Pulse(u32),
    /// The user releases the source.
    Release(NoteSource),
    /// The block reaches this frame, which may be the first one of the next
    /// block.
    Frame(u8),
}

impl Until {
    /// Returns whether a sequenced note ends when the count of pulses is `count`.
    const fn is_reached(self, count: u32) -> bool {
        match self {
            Self::Pulse(end) => count.wrapping_sub(end).cast_signed() >= 0,
            Self::Release(_) | Self::Frame(_) => false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Note {
    until: Until,
    id: NoteId,
    number: NoteNumber,
    /// The entry of the repeats of the note, if it has some.
    repeating: Option<RepeatingIndex>,
}

/// The place of an entry in the repeats of a track, from 0 to 15.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RepeatingIndex(NonZeroU8);

impl RepeatingIndex {
    /// Returns the first place that `used` does not contain.
    fn unused(used: u16) -> Option<Self> {
        let place = u8::try_from(used.trailing_ones()).ok()?;
        (usize::from(place) < SOUNDING_NOTES)
            .then(|| NonZeroU8::new(place + 1))?
            .map(Self)
    }

    const fn place(self) -> u8 {
        self.0.get() - 1
    }

    const fn bit(self) -> u16 {
        1 << self.place()
    }
}

/// A note from which the next chord can glide.
#[derive(Clone, Copy, Debug)]
struct Remembered {
    pitch: TunedPitch,
    id: NoteId,
    /// The repeat before the note, or the note itself.
    before: NoteId,
}

/// The sounding notes of a track, from the oldest to the latest.
///
/// Every note whose start stays in an output is in the table, and it leaves the
/// table only when its end enters an output. One end therefore follows each
/// start.
///
/// Within a block, the frames of the calls never decrease, and
/// [`advance_to`](Self::advance_to) comes before every other call with a frame.
#[derive(Clone, Debug)]
pub(crate) struct SoundingNotes {
    notes: List<Note, SOUNDING_NOTES>,
    /// What the clips repeat. Each used entry belongs to a sounding note, which knows
    /// its place.
    repeating: [Repeating; SOUNDING_NOTES],
    /// A bit for each used entry of `repeating`.
    used: u16,
    chord: List<Remembered, GLIDE_NOTES>,
    next_id: u16,
    /// The number of starts at the end of the output that form a chord which has
    /// no glides yet.
    new_starts: u8,
    /// Whether a note may end at a frame, so that a search finds one.
    has_due_frames: bool,
    refused: u32,
    stolen: u32,
}

impl SoundingNotes {
    pub(crate) const fn new() -> Self {
        Self {
            notes: List::new(Note {
                until: Until::Frame(0),
                id: NoteId::new(0),
                number: NoteNumber::LOWEST,
                repeating: None,
            }),
            repeating: [Repeating::UNUSED; SOUNDING_NOTES],
            used: 0,
            chord: List::new(Remembered {
                pitch: TunedPitch::LOWEST,
                id: NoteId::new(0),
                before: NoteId::new(0),
            }),
            next_id: 0,
            new_starts: 0,
            has_due_frames: false,
            refused: 0,
            stolen: 0,
        }
    }

    /// Returns how many starts the track has refused.
    pub(crate) const fn refused(&self) -> u32 {
        self.refused
    }

    /// Returns how many notes have ended early, because the table was full.
    pub(crate) const fn stolen(&self) -> u32 {
        self.stolen
    }

    /// Returns whether a source holds a note of the track.
    pub(crate) fn has_source(&self, source: NoteSource) -> bool {
        let until = Until::Release(source);
        self.notes.as_slice().iter().any(|note| note.until == until)
    }

    /// Finishes everything that lies before `frame`, and ends the notes that are
    /// due at it.
    pub(crate) fn advance_to(&mut self, frame: Frame, output: &mut TrackOutput) {
        if output
            .starts()
            .last()
            .is_some_and(|start| start.frame() < frame)
        {
            self.finish_chord(output);
        }
        if !self.has_due_frames {
            return;
        }
        self.has_due_frames = false;
        let mut index = 0;
        while let Some(note) = self.notes.as_slice().get(index).copied() {
            match note.until {
                Until::Frame(due) if due <= frame.number() => {
                    let due = Frame::new(due).unwrap_or(frame);
                    output.push_end(NoteEnd::new(due, note.id));
                    self.notes.remove(index);
                }
                Until::Frame(_) => {
                    self.has_due_frames = true;
                    index += 1;
                }
                Until::Pulse(_) | Until::Release(_) => index += 1,
            }
        }
    }

    /// Finishes the block. A note that is due after it ends at the first frame of
    /// the next one.
    pub(crate) fn finish_block(&mut self, output: &mut TrackOutput) {
        self.advance_to(Frame::LAST, output);
        self.finish_chord(output);
        for note in self.notes.as_mut_slice() {
            if matches!(note.until, Until::Frame(_)) {
                note.until = Until::Frame(0);
            }
        }
    }

    /// Ends the sequenced notes that are due when the count of pulses is `count`,
    /// and starts their repeats.
    ///
    /// The chord of the frame starts after them, so its starts stay together at the
    /// end of the output.
    pub(crate) fn end_due(&mut self, count: u32, frame: Frame, output: &mut TrackOutput) {
        let mut place = 0;
        let mut rest = self.notes.as_slice().len();
        while let Some(passed) = self
            .notes
            .as_slice()
            .get(place..place + rest)
            .and_then(|notes| notes.iter().position(|note| note.until.is_reached(count)))
        {
            place += passed;
            rest -= passed + 1;
            match self.repeat(place, (count, frame), output) {
                Repeated::Started => {}
                Repeated::Refused => place += 1,
                Repeated::Ended => self.end_at(place, frame, output),
            }
        }
    }

    /// Ends the sequenced notes.
    pub(crate) fn end_sequenced(&mut self, frame: Frame, output: &mut TrackOutput) {
        self.end(frame, output, |note| matches!(note.until, Until::Pulse(_)));
    }

    /// Ends the note of a source that starts another one.
    pub(crate) fn end_source(
        &mut self,
        source: NoteSource,
        frame: Frame,
        output: &mut TrackOutput,
    ) {
        self.end(frame, output, |note| note.until == Until::Release(source));
    }

    /// Ends the note of a source that the user releases. A note that starts at
    /// `frame` ends one frame later.
    pub(crate) fn release(&mut self, source: NoteSource, frame: Frame, output: &mut TrackOutput) {
        let is_new = |id: NoteId| {
            let mut starts = output.starts().iter().rev();
            starts
                .find(|start| start.id() == id)
                .is_some_and(|start| start.frame() == frame)
        };
        for note in self.notes.as_mut_slice() {
            if note.until == Until::Release(source) && is_new(note.id) {
                note.until = Until::Frame(frame.number() + 1);
                self.has_due_frames = true;
            }
        }
        self.end_source(source, frame, output);
    }

    /// Starts a note, whose identifier `start` does not know yet.
    ///
    /// A sounding note of the same number ends first, and in a full table the
    /// oldest note ends. A track that has used all starts of the block refuses the
    /// note and ends none for it.
    ///
    /// Returns the identifier of the note, or `None` for a refused one.
    pub(crate) fn start(
        &mut self,
        until: Until,
        start: NoteStart,
        output: &mut TrackOutput,
    ) -> Option<NoteId> {
        if output.has_all_starts() {
            self.refused = self.refused.wrapping_add(1);
            return None;
        }
        let (frame, number) = (start.frame(), start.number());
        self.end(frame, output, |note| note.number == number);
        if self.notes.is_full() {
            self.stolen = self.stolen.wrapping_add(1);
            self.end_at(0, frame, output);
        }
        let id = unused_id(&mut self.next_id, self.notes.as_slice());
        self.notes.push(Note {
            until,
            id,
            number,
            repeating: None,
        });
        output.push_start(start.with_id(id));
        self.new_starts += 1;
        Some(id)
    }

    /// Starts a note that repeats, in the way of [`start`](Self::start).
    pub(crate) fn start_repeating(
        &mut self,
        start: NoteStart,
        (repeating, end): (Repeating, u32),
        output: &mut TrackOutput,
    ) {
        let until = Until::Pulse(end);
        if self.start(until, repeating.values(start), output).is_none() {
            return;
        }
        let Some(index) = RepeatingIndex::unused(self.used) else {
            return;
        };
        if let Some(entry) = self.repeating.get_mut(usize::from(index.place()))
            && let Some(note) = self.notes.as_mut_slice().last_mut()
        {
            *entry = repeating;
            note.repeating = Some(index);
            self.used |= index.bit();
        }
    }

    /// Goes on to the next repeat of a note that is due.
    ///
    /// The repeat takes the place of the one before in the table, as the latest
    /// note. In a block that has no room for another start, the one before sounds
    /// on until the next repeat.
    fn repeat(
        &mut self,
        place: usize,
        (count, frame): (u32, Frame),
        output: &mut TrackOutput,
    ) -> Repeated {
        let Some(note) = self.notes.as_mut_slice().get_mut(place) else {
            return Repeated::Ended;
        };
        let entry = note
            .repeating
            .and_then(|index| self.repeating.get_mut(usize::from(index.place())));
        let Some(repeating) = entry else {
            return Repeated::Ended;
        };
        let Some(end) = repeating.advance(count) else {
            return Repeated::Ended;
        };
        note.until = Until::Pulse(end);
        if output.has_all_starts() {
            self.refused = self.refused.wrapping_add(1);
            return Repeated::Refused;
        }
        let old = *note;
        let id = unused_id(&mut self.next_id, self.notes.as_slice());
        self.notes.remove(place);
        self.notes.push(Note { id, ..old });
        output.push_end(NoteEnd::new(frame, old.id));
        let start = NoteStart::new(
            frame,
            id,
            old.number,
            repeating.pitch,
            repeating.note_count(),
        );
        output.push_start(repeating.values(start));
        for remembered in self.chord.as_mut_slice() {
            if remembered.id == old.id {
                remembered.before = old.id;
                remembered.id = id;
            }
        }
        Repeated::Started
    }

    /// Lets the sequenced notes end at the first frame of the next block.
    pub(crate) fn release_sequenced(&mut self) {
        self.has_due_frames = true;
        self.used = 0;
        for note in self.notes.as_mut_slice() {
            if matches!(note.until, Until::Pulse(_)) {
                note.until = Until::Frame(0);
                note.repeating = None;
            }
        }
    }

    /// Lets every note end at the first frame of the next block.
    pub(crate) fn release_all(&mut self) {
        self.has_due_frames = true;
        self.used = 0;
        for note in self.notes.as_mut_slice() {
            note.until = Until::Frame(0);
            note.repeating = None;
        }
        self.forget_chord();
    }

    /// Lets the next note start without a glide.
    pub(crate) const fn forget_chord(&mut self) {
        self.chord.clear();
    }

    fn end(&mut self, frame: Frame, output: &mut TrackOutput, ends: impl Fn(&Note) -> bool) {
        let mut place = 0;
        loop {
            let rest = self.notes.as_slice().get(place..).unwrap_or_default();
            let Some(passed) = rest.iter().position(&ends) else {
                return;
            };
            place += passed;
            self.end_at(place, frame, output);
        }
    }

    fn end_at(&mut self, index: usize, frame: Frame, output: &mut TrackOutput) {
        let Some(note) = self.notes.remove(index) else {
            return;
        };
        if let Some(index) = note.repeating {
            self.used &= !index.bit();
        }
        let chord = output.starts().len().saturating_sub(self.new_starts.into());
        match output.remove_start(frame, note.id) {
            Some(place) if place >= chord => self.new_starts -= 1,
            Some(_) => {}
            None => output.push_end(NoteEnd::new(frame, note.id)),
        }
    }

    fn is_sounding(&self, id: NoteId) -> bool {
        is_sounding(self.notes.as_slice(), id)
    }

    /// Gives the notes that have started in the same frame their glides, and
    /// remembers them for the next chord.
    fn finish_chord(&mut self, output: &mut TrackOutput) {
        let count = usize::from(core::mem::take(&mut self.new_starts));
        let first = output.starts().len().saturating_sub(count);
        let Some(chord) = output
            .starts()
            .get(first..)
            .filter(|chord| !chord.is_empty())
        else {
            return;
        };

        let mut glides = [None; NOTE_STARTS];
        let mut remembered = [None; GLIDE_NOTES];
        let previous = self.chord.as_slice();
        for (index, start) in chord.iter().enumerate() {
            let is_lower = |(other, lower): (usize, &NoteStart)| {
                (lower.pitch(), other) < (start.pitch(), index)
            };
            let number = chord
                .iter()
                .enumerate()
                .filter(|note| is_lower(*note))
                .count();
            if let Some(place) = remembered.get_mut(number) {
                *place = Some(Remembered {
                    pitch: start.pitch(),
                    id: start.id(),
                    before: start.id(),
                });
            }
            let from = previous.get(number).or_else(|| previous.last());
            let glide = from.map(|from| {
                let ends_now = |id| output.ends().contains(&NoteEnd::new(start.frame(), id));
                let is_connected =
                    self.is_sounding(from.id) || ends_now(from.id) || ends_now(from.before);
                Glide::new(
                    from.pitch,
                    if is_connected {
                        PreviousNote::Connected
                    } else {
                        PreviousNote::Ended
                    },
                )
            });
            if let Some(place) = glides.get_mut(index) {
                *place = glide;
            }
        }

        let starts = output.starts_mut().get_mut(first..).unwrap_or_default();
        for (start, glide) in starts.iter_mut().zip(glides) {
            *start = start.with_glide(glide);
        }
        self.chord.clear();
        for note in remembered.into_iter().flatten() {
            self.chord.push(note);
        }
    }
}

/// What became of a sequenced note that was due.
#[derive(Clone, Copy, Debug)]
enum Repeated {
    /// Its next repeat has started.
    Started,
    /// The block has no room for the next repeat, so the note sounds on.
    Refused,
    /// It has no next repeat and must end.
    Ended,
}

/// Returns the next identifier that no sounding note has.
fn unused_id(next: &mut u16, notes: &[Note]) -> NoteId {
    loop {
        let id = NoteId::new(*next);
        *next = next.wrapping_add(1);
        if !is_sounding(notes, id) {
            return id;
        }
    }
}

fn is_sounding(notes: &[Note], id: NoteId) -> bool {
    notes.iter().any(|note| note.id == id)
}

const _: () = assert!(
    BLOCK_FRAMES <= u8::MAX as u16,
    "the frame after a block must fit into a u8"
);
