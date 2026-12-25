use vave_mod::VOICES;
use vave_seq::{Frame, NOTE_STARTS, NoteNumber};

use super::{
    Cycles,
    costs::{self, VoiceCost},
};

/// How long a voice may still sound.
#[expect(
    clippy::exhaustive_enums,
    reason = "the plan treats each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    /// Its key is down, or it does not listen to the key, as a drum hit.
    Held,
    /// Its key is up, and it plays its release.
    Released,
    /// It only fades out, because fewer voices may sound than before.
    Leaving,
}

/// A voice that sounds before the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceLoad {
    pub(super) age: u32,
    pub(super) cost: Cycles,
    pub(super) number: NoteNumber,
    pub(super) state: VoiceState,
}

impl VoiceLoad {
    /// Describes a voice that plays the note `number`, which started `age` frames ago, and
    /// costs `cost` in each block.
    ///
    /// A count of the age stops at its largest value and does not start again at 0, because
    /// the plan would otherwise take the oldest voice for the newest one.
    #[must_use]
    pub const fn new(age: u32, number: NoteNumber, cost: Cycles, state: VoiceState) -> Self {
        Self {
            age,
            cost,
            number,
            state,
        }
    }
}

/// A note that starts in the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewNote {
    pub(super) frame: Frame,
    pub(super) number: NoteNumber,
    pub(super) cost: VoiceCost,
}

impl NewNote {
    /// Describes a note. `cost` is that of all voices that it plays together.
    #[must_use]
    pub const fn new(frame: Frame, number: NoteNumber, cost: VoiceCost) -> Self {
        Self {
            frame,
            number,
            cost,
        }
    }
}

/// How the voices of an instrument give way to a new note.
#[expect(
    clippy::exhaustive_enums,
    reason = "the plan treats each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    /// A drum kit, of which all 4 voices may sound. A hit replaces the one with the same
    /// number, and one hit gives way if too many sound. Each replaced hit ends in the
    /// ring-down, and so does one that another hit [chokes](TrackLoad::with_chokes).
    Hits,
    /// A synthesizer, of which at most so many voices sound. A new note takes over a voice
    /// that has to go, without a ring-down.
    Voices(u8),
    /// A sampler, or a synthesizer in unison. A new note replaces all voices but the leaving
    /// ones. What their end costs is a part of the cost of the note.
    Single,
}

/// What a track asks of its core in the next block.
#[derive(Clone, Copy, Debug)]
pub struct TrackLoad<'a> {
    pub(super) sharing: Sharing,
    pub(super) fixed: Cycles,
    pub(super) first_end: Cycles,
    pub(super) further_end: Cycles,
    pub(super) has_chokes: bool,
    pub(super) voices: [Option<VoiceLoad>; VOICES],
    pub(super) notes: &'a [NewNote],
}

impl<'a> TrackLoad<'a> {
    /// Describes a track without voices and new notes.
    ///
    /// `fixed` is what the track costs whatever its voices do. This includes its tails and
    /// a ring-down from earlier blocks.
    #[must_use]
    pub const fn new(sharing: Sharing, fixed: Cycles) -> Self {
        let (first_end, further_end) = match sharing {
            Sharing::Hits => (costs::KIT_RING_DOWN_FIRST, costs::KIT_RING_DOWN_FURTHER),
            Sharing::Voices(_) | Sharing::Single => {
                (costs::RING_DOWN_FIRST, costs::RING_DOWN_FURTHER)
            }
        };
        Self {
            sharing,
            fixed,
            first_end,
            further_end,
            has_chokes: false,
            voices: [None; VOICES],
            notes: &[],
        }
    }

    /// Says that a ring-down already sounds. The first voice that ends then costs less,
    /// because `fixed` holds the [cost](costs::RING_DOWN_LATER) of what sounds.
    #[must_use]
    pub const fn with_ring_down(self) -> Self {
        Self {
            first_end: self.first_end.minus(costs::RING_DOWN_LATER),
            ..self
        }
    }

    /// Says that a new hit of the block is in the same choke group as another hit that sounds
    /// or starts, and has another number.
    ///
    /// The plan does not know the groups, so it then counts the end of every hit but one.
    #[must_use]
    pub const fn with_chokes(self) -> Self {
        Self {
            has_chokes: true,
            ..self
        }
    }

    /// Returns the least that a voice counts for, which is what its end costs.
    pub(super) fn least_voice(&self) -> Cycles {
        self.first_end.max(self.further_end)
    }

    /// Sets the voices that sound, each at the place of its index.
    #[must_use]
    pub const fn with_voices(self, voices: [Option<VoiceLoad>; VOICES]) -> Self {
        Self { voices, ..self }
    }

    /// Sets the notes that start in the block, in the order of their frames.
    ///
    /// The caller leaves out notes that make no sound. A track gets at most
    /// [`NOTE_STARTS`](vave_seq::NOTE_STARTS) notes in a block, and the plan ignores more.
    #[must_use]
    pub const fn with_notes(self, notes: &'a [NewNote]) -> Self {
        Self { notes, ..self }
    }

    /// Returns the notes that the plan looks at.
    pub(super) fn new_notes(&self) -> &'a [NewNote] {
        self.notes.get(..NOTE_STARTS).unwrap_or(self.notes)
    }
}
