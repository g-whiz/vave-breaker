use crate::{
    MACROS, SLOTS, Source, VOICES,
    counts::{NOTE_VALUES, SOURCES},
    voice::{Column, exchange},
};

const MACRO: usize = SLOTS;
const NOTE: usize = MACRO + MACROS;
const ONE: usize = NOTE + NOTE_VALUES;

/// The place of the first value that a note adds to a parameter.
const OFFSET: usize = SOURCES;

const _: () = assert!(ONE < SOURCES && SOURCES <= 32);

/// The place of a source in [`Sources`] and in [`VoiceSources`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceIndex(u8);

impl SourceIndex {
    /// The place of the number 1, which scales nothing.
    pub(crate) const ONE: Self = Self::at(ONE);

    /// The places of the level, the key tracking, and the random value of a note.
    pub(crate) const NOTE: [Self; NOTE_VALUES] =
        [Self::at(NOTE), Self::at(NOTE + 1), Self::at(NOTE + 2)];

    /// The places of what a note adds to its parameters, in the order of
    /// `NoteValue::ALL`. Only [`VoiceSources`] has them.
    pub(crate) const OFFSETS: [Self; NOTE_VALUES] =
        [Self::at(OFFSET), Self::at(OFFSET + 1), Self::at(OFFSET + 2)];

    /// The outputs of all modulators, one [`bit`](Self::bit) for each.
    pub(crate) const SLOT_BITS: u32 = (1 << SLOTS) - 1;

    /// The values of a note, which change only when one starts, one [`bit`](Self::bit) for
    /// each.
    pub(crate) const NOTE_BITS: u32 = ((1 << NOTE_VALUES) - 1) << NOTE;

    #[inline]
    pub(crate) fn of(source: Source) -> Self {
        Self::at(match source {
            Source::Slot(slot) => slot.position(),
            Source::Macro(number) => MACRO + number.position(),
            Source::NoteLevel => NOTE,
            Source::KeyTracking => NOTE + 1,
            Source::NoteRandom => NOTE + 2,
        })
    }

    #[expect(clippy::cast_possible_truncation, reason = "every place lies below 32")]
    const fn at(position: usize) -> Self {
        Self(position as u8)
    }

    pub(crate) const fn bit(self) -> u32 {
        1 << (self.0 % 32)
    }
}

/// The value of every source for the track.
///
/// A connection finds each of its sources by one place, whatever it is, so the
/// evaluation makes no decision for each connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sources([f32; SOURCES]);

impl Sources {
    pub(crate) const INITIAL: Self = {
        let mut values = [0.0; SOURCES];
        values[ONE] = 1.0;
        Self(values)
    };

    #[inline]
    pub(crate) const fn read(&self, source: SourceIndex) -> f32 {
        self.0[source.0 as usize % SOURCES]
    }

    #[inline]
    pub(crate) const fn set(&mut self, source: SourceIndex, value: f32) {
        self.0[source.0 as usize % SOURCES] = value;
    }

    pub(crate) fn set_note(&mut self, values: [f32; NOTE_VALUES]) {
        for (source, value) in SourceIndex::NOTE.into_iter().zip(values) {
            self.set(source, value);
        }
    }
}

/// The values that move the parameters of each voice, by source and then by
/// column.
#[derive(Clone, Copy, Debug)]
pub(crate) struct VoiceSources([[f32; VOICES]; SOURCES + NOTE_VALUES]);

impl VoiceSources {
    pub(crate) const INITIAL: Self = Self([[0.0; VOICES]; SOURCES + NOTE_VALUES]);

    #[inline]
    pub(crate) fn of(&self, source: SourceIndex) -> &[f32; VOICES] {
        self.0.get(usize::from(source.0)).unwrap_or(&[0.0; VOICES])
    }

    #[inline]
    pub(crate) fn of_mut(&mut self, source: SourceIndex) -> Option<&mut [f32; VOICES]> {
        self.0.get_mut(usize::from(source.0))
    }

    pub(crate) fn exchange(&mut self, first: Column, second: Column) {
        exchange(&mut self.0, first, second);
    }
}
