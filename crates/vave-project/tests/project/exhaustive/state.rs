use vave_project::{PLACES, PROJECTS};

use super::memory::{Notes, notes_of, with_notes};

/// What a copy is worth to the user. The label of a deletion mark says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Label {
    /// The version that was last reported as saved, or a later one whose save did not
    /// end. The slot may show either.
    Kept,
    /// A version from before the last one, or of a deleted project.
    Old,
    /// The version that is being saved.
    New,
}

pub(super) const LABELS: [Label; 3] = [Label::Kept, Label::Old, Label::New];

/// A part of a copy, and whether it reads as valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Absent,
    Solid,
    Weak { is_valid: bool },
}

impl Part {
    pub(super) const fn is_valid(self) -> bool {
        matches!(self, Self::Solid | Self::Weak { is_valid: true })
    }

    pub(super) const fn weaken(self, is_valid: bool) -> Self {
        match self {
            Self::Absent => Self::Absent,
            Self::Solid | Self::Weak { .. } => Self::Weak { is_valid },
        }
    }

    pub(super) const fn code(self) -> u128 {
        match self {
            Self::Absent => 0,
            Self::Solid => 1,
            Self::Weak { is_valid: false } => 2,
            Self::Weak { is_valid: true } => 3,
        }
    }

    pub(super) const fn from_code(code: u128) -> Self {
        match code {
            0 => Self::Absent,
            1 => Self::Solid,
            code => Self::Weak {
                is_valid: code == 3,
            },
        }
    }
}

pub(super) const HIGHEST: u8 = 15;

/// A copy in a flash place. Without a header, only its body is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Copy {
    pub(super) slot: u8,
    pub(super) sequence: u8,
    pub(super) label: Label,
    pub(super) is_mark: bool,
    pub(super) header: Part,
    pub(super) confirmation: Part,
    pub(super) body: Part,
}

impl Copy {
    /// Returns the copy with other readings of its weak parts, one bit for each.
    pub(super) fn reading(self, bits: u8) -> Self {
        let read = |part: Part, bit: u8| match part {
            Part::Weak { .. } => part.weaken(bits >> bit & 1 != 0),
            Part::Absent | Part::Solid => part,
        };
        Self {
            header: read(self.header, 0),
            confirmation: read(self.confirmation, 1),
            body: read(self.body, 2),
            ..self
        }
    }

    /// Returns every way to read the weak parts.
    pub(super) fn readings(self) -> impl Iterator<Item = Self> {
        (0..8)
            .filter(move |bits| {
                let parts = [self.header, self.confirmation, self.body];
                (0..)
                    .zip(parts)
                    .all(|(bit, part)| bits >> bit & 1 == 0 || matches!(part, Part::Weak { .. }))
            })
            .map(move |bits| self.reading(bits))
    }

    pub(super) fn weaken(self) -> Self {
        Self {
            header: self.header.weaken(false),
            confirmation: self.confirmation.weaken(false),
            body: if self.is_mark {
                self.body
            } else {
                self.body.weaken(false)
            },
            ..self
        }
    }
}

pub(super) type Contents = [Option<Copy>; PLACES];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct State {
    pub(super) contents: Contents,
    /// Whether each slot may show no project, because it never held one or a deletion
    /// of the last version has begun.
    pub(super) may_be_empty: [bool; PROJECTS],
    /// The number of the memory of the store.
    pub(super) memory: usize,
    /// Whether the interruption or the damage has happened.
    pub(super) is_spent: bool,
    /// The slot whose copy was damaged.
    pub(super) damaged: Option<u8>,
    pub(super) bad_place: Option<u8>,
}

pub(super) fn put(key: &mut u128, bits: u32, value: u128) {
    assert!(value < 1 << bits, "a field is too small");
    *key = *key << bits | value;
}

pub(super) fn take(key: &mut u128, bits: u32) -> u128 {
    let value = *key & ((1 << bits) - 1);
    *key >>= bits;
    value
}

pub(super) fn small(value: u128) -> u8 {
    u8::try_from(value).unwrap()
}

impl State {
    pub(super) fn key(&self) -> u128 {
        let mut key = 0;
        let option = |value: Option<u8>| value.map_or(7, u128::from);
        put(&mut key, 16, self.memory.try_into().unwrap());
        put(&mut key, 1, self.is_spent.into());
        put(&mut key, 3, option(self.damaged));
        put(&mut key, 3, option(self.bad_place));
        for may_be_empty in self.may_be_empty {
            put(&mut key, 1, may_be_empty.into());
        }
        for copy in self.contents {
            let Some(copy) = copy else {
                put(&mut key, 15, 0);
                continue;
            };
            put(&mut key, 2, copy.slot.into());
            put(&mut key, 4, copy.sequence.into());
            let label = LABELS.iter().position(|label| *label == copy.label);
            put(&mut key, 2, label.unwrap().try_into().unwrap());
            put(&mut key, 1, copy.is_mark.into());
            put(&mut key, 2, copy.header.code());
            put(&mut key, 2, copy.confirmation.code());
            put(&mut key, 2, copy.body.code());
        }
        key
    }

    pub(super) fn from_key(mut key: u128) -> Self {
        let key = &mut key;
        let mut contents = [None; PLACES];
        for entry in contents.iter_mut().rev() {
            let body = Part::from_code(take(key, 2));
            let confirmation = Part::from_code(take(key, 2));
            let header = Part::from_code(take(key, 2));
            let is_mark = take(key, 1) != 0;
            let label = LABELS[usize::from(small(take(key, 2)))];
            let sequence = small(take(key, 4));
            let slot = small(take(key, 2));
            *entry = (header != Part::Absent).then_some(Copy {
                slot,
                sequence,
                label,
                is_mark,
                header,
                confirmation,
                body,
            });
        }
        let mut may_be_empty = [false; PROJECTS];
        for entry in may_be_empty.iter_mut().rev() {
            *entry = take(key, 1) != 0;
        }
        let option = |value| (value != 7).then(|| small(value));
        let bad_place = option(take(key, 3));
        let damaged = option(take(key, 3));
        let is_spent = take(key, 1) != 0;
        Self {
            contents,
            may_be_empty,
            memory: small_memory(*key),
            is_spent,
            damaged,
            bad_place,
        }
    }

    /// Returns the state in which slots, sequence numbers, and marks that behave
    /// alike are the same. The notes of the store follow the copies.
    pub(super) fn normal(mut self, slots: u8) -> Self {
        for entry in &mut self.contents {
            *entry = entry.filter(|copy| copy.header != Part::Absent);
            if let Some(copy) = entry
                && copy.is_mark
            {
                copy.label = Label::Kept;
            }
        }
        let mut notes = notes_of(self.memory);
        let is_used = self
            .contents
            .map(|copy| copy.is_none_or(|copy| !copy.header.is_valid()));
        for slot in 0..slots {
            self.lower_sequences(slot, (&mut notes, is_used), slots <= 2);
        }
        let first_place = |slot: u8| {
            let mut copies = self.contents.iter();
            copies.position(|copy| copy.is_some_and(|copy| copy.slot == slot))
        };
        let first_note = |slot: u8| {
            let mut notes = notes.iter().zip(is_used);
            notes.position(|(note, is_used)| is_used && note.is_some_and(|(own, _)| own == slot))
        };
        let mut order: Vec<u8> = (0..slots).collect();
        order.sort_by_key(|slot| {
            let may_be_empty = self.may_be_empty[usize::from(*slot)];
            let is_damaged = self.damaged == Some(*slot);
            (
                first_place(*slot).unwrap_or(PLACES),
                may_be_empty,
                is_damaged,
                first_note(*slot).unwrap_or(PLACES),
            )
        });
        let renamed = |slot: u8| {
            let place = order.iter().position(|old| *old == slot);
            place.map_or(slot, |place| place.try_into().unwrap())
        };
        let may_be_empty = self.may_be_empty;
        for (entry, old) in self.may_be_empty.iter_mut().zip(&order) {
            *entry = may_be_empty[usize::from(*old)];
        }
        for copy in self.contents.iter_mut().flatten() {
            copy.slot = renamed(copy.slot);
        }
        for (slot, _) in used(&mut notes, is_used) {
            *slot = renamed(*slot);
        }
        self.damaged = self.damaged.map(renamed);
        self.memory = with_notes(self.memory, notes);
        self
    }

    /// Lowers the sequence numbers of a slot, in the copies and in the notes that the store
    /// uses, and keeps what the store can see of them. New numbers follow the highest one
    /// that can be read or that is in a note. It is never below the highest solid one, as
    /// long as that one stays solid.
    ///
    /// The distances between numbers stay up to 3 if `is_fine`. Otherwise only the order
    /// stays up to the highest solid number. That is an approximation, because a solid
    /// header can become weak later, and the distance to the next lower number then
    /// decides about the new one. It keeps a search with 3 or 4 slots small enough.
    fn lower_sequences(
        &mut self,
        slot: u8,
        (notes, is_used): (&mut Notes, [bool; PLACES]),
        is_fine: bool,
    ) {
        const LARGEST_GAP: u8 = 3;
        let copies = || {
            self.contents
                .iter()
                .flatten()
                .filter(|copy| copy.slot == slot)
        };
        let solid = copies().filter(|copy| copy.header == Part::Solid);
        let highest_solid = solid.map(|copy| copy.sequence).max().unwrap_or(0);
        let mut is_present = [false; HIGHEST as usize + 1];
        for copy in copies() {
            is_present[usize::from(copy.sequence)] = true;
        }
        for (owner, sequence) in used(notes, is_used) {
            is_present[usize::from(*sequence)] |= *owner == slot;
        }
        let mut numbers = [0; HIGHEST as usize + 1];
        let (mut last, mut lowered) = (0, 0);
        for number in 1..=HIGHEST {
            if is_present[usize::from(number)] {
                lowered += if number <= highest_solid && !is_fine {
                    1
                } else {
                    (number - last).min(LARGEST_GAP)
                };
                last = number;
            }
            numbers[usize::from(number)] = lowered;
        }
        for copy in self.contents.iter_mut().flatten() {
            if copy.slot == slot {
                copy.sequence = numbers[usize::from(copy.sequence)];
            }
        }
        for (owner, sequence) in used(notes, is_used) {
            if *owner == slot {
                *sequence = numbers[usize::from(*sequence)];
            }
        }
    }
}

/// Returns the notes of the places without a valid header. The store replaces the others
/// before it uses them.
fn used(notes: &mut Notes, is_used: [bool; PLACES]) -> impl Iterator<Item = &mut (u8, u8)> {
    let notes = notes.iter_mut().zip(is_used);
    notes.filter_map(|(note, is_used)| note.as_mut().filter(|_| is_used))
}

pub(super) fn small_memory(key: u128) -> usize {
    usize::try_from(key).unwrap()
}
