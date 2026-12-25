use core::ops::Range;

use crate::{
    CHANNEL_PARAMETERS, INSERT_PARAMETERS, INSTRUMENT_PARAMETERS, InsertIndex, MacroIndex,
    NOTE_EFFECT_PARAMETERS, ParameterIndex, SLOT_PARAMETERS, SLOTS, SlotIndex,
};

const INSTRUMENT: usize = SLOTS * SLOT_PARAMETERS;
const INSERT: usize = INSTRUMENT + INSTRUMENT_PARAMETERS;
const NOTE_EFFECTS: usize = INSERT + crate::INSERTS * INSERT_PARAMETERS;
const CHANNEL: usize = NOTE_EFFECTS + NOTE_EFFECT_PARAMETERS;

/// A place for a module in a track.
#[expect(
    clippy::exhaustive_enums,
    reason = "a track has exactly these places, and projects store them"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The instrument.
    Instrument,
    /// An insert effect.
    Insert(InsertIndex),
    /// The chain of note effects.
    NoteEffects,
    /// The mixer channel, which includes the macros.
    Channel,
    /// A modulator slot.
    Slot(SlotIndex),
}

impl Place {
    /// Returns the positions of the parameters. The slots come first and in
    /// ascending order, so an evaluation in the order of the positions reaches the
    /// parameters of a slot after those of every lower slot.
    pub(crate) fn positions(self) -> Range<usize> {
        let (start, count) = match self {
            Self::Slot(slot) => (slot.position() * SLOT_PARAMETERS, SLOT_PARAMETERS),
            Self::Instrument => (INSTRUMENT, INSTRUMENT_PARAMETERS),
            Self::Insert(insert) => (
                INSERT + insert.position() * INSERT_PARAMETERS,
                INSERT_PARAMETERS,
            ),
            Self::NoteEffects => (NOTE_EFFECTS, NOTE_EFFECT_PARAMETERS),
            Self::Channel => (CHANNEL, CHANNEL_PARAMETERS),
        };
        start..start + count
    }

    /// Returns the place to which a parameter belongs.
    #[must_use]
    pub fn of(parameter: ParameterIndex) -> Self {
        let position = parameter.position();
        if let Some(slot) =
            small_index(position / SLOT_PARAMETERS).and_then(|slot| SlotIndex::new(slot).ok())
        {
            Self::Slot(slot)
        } else if position < INSERT {
            Self::Instrument
        } else if let Some(insert) = small_index((position - INSERT) / INSERT_PARAMETERS)
            .and_then(|insert| InsertIndex::new(insert).ok())
        {
            Self::Insert(insert)
        } else if position < CHANNEL {
            Self::NoteEffects
        } else {
            Self::Channel
        }
    }

    pub(crate) fn parameter(self, offset: usize) -> Option<ParameterIndex> {
        let positions = self.positions();
        let position = positions.start + offset;
        if position >= positions.end {
            return None;
        }
        ParameterIndex::new(u16::try_from(position).ok()?).ok()
    }

    /// Returns whether a parameter belongs to the place.
    #[must_use]
    pub fn contains(self, parameter: ParameterIndex) -> bool {
        self.positions().contains(&parameter.position())
    }
}

fn small_index(position: usize) -> Option<u8> {
    u8::try_from(position).ok()
}

/// Returns the number of the macro whose value is `parameter`, if it is one.
pub(crate) fn macro_number(parameter: ParameterIndex) -> Option<MacroIndex> {
    let number = parameter.position().checked_sub(CHANNEL)?;
    MacroIndex::new(small_index(number)?).ok()
}

pub(crate) fn macro_parameter(number: MacroIndex) -> Option<ParameterIndex> {
    Place::Channel.parameter(number.position())
}
