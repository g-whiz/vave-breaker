use vave_project::{PLACES, PROJECTS};

use super::memory::notes_of;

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
    /// alike are the same. A slot that the store remembers keeps its number, and so do the
    /// sequence numbers in its notes.
    pub(super) fn normal(mut self, slots: u8) -> Self {
        for entry in &mut self.contents {
            *entry = entry.filter(|copy| copy.header != Part::Absent);
            if let Some(copy) = entry
                && copy.is_mark
            {
                copy.label = Label::Kept;
            }
        }
        let notes = notes_of(self.memory);
        for slot in 0..slots {
            let own = notes.iter().filter(|(owner, _)| *owner == slot);
            let fixed: Vec<u8> = own.map(|(_, sequence)| *sequence).collect();
            self.lower_sequences(slot, &fixed, slots <= 2);
        }
        let first_place = |slot: u8| {
            let mut copies = self.contents.iter();
            copies.position(|copy| copy.is_some_and(|copy| copy.slot == slot))
        };
        let mut remembered: Vec<u8> = notes.iter().map(|(owner, _)| *owner).collect();
        remembered.sort_unstable();
        remembered.dedup();
        let mut order: Vec<u8> = (0..slots)
            .filter(|slot| !remembered.contains(slot))
            .collect();
        order.sort_by_key(|slot| {
            let may_be_empty = self.may_be_empty[usize::from(*slot)];
            let is_damaged = self.damaged == Some(*slot);
            (
                first_place(*slot).unwrap_or(PLACES),
                may_be_empty,
                is_damaged,
            )
        });
        for slot in remembered {
            order.insert(slot.into(), slot);
        }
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
        self.damaged = self.damaged.map(renamed);
        self
    }

    /// Lowers the sequence numbers of a slot and keeps what the store can see of
    /// them. New numbers follow the highest one that can be read, which is never
    /// below the highest solid one, as long as that one stays solid.
    ///
    /// The distances between numbers stay up to 3 if `is_fine`. Otherwise only the order
    /// stays up to the highest solid number. That is an approximation, because a solid
    /// header can become weak later, and the distance to the next lower number then
    /// decides about the new one. It keeps a search with 3 or 4 slots small enough.
    ///
    /// The numbers in `fixed` stay as they are, because the memory of the store has them.
    /// Those between the highest solid one and a fixed one stay too, because their
    /// distances matter after a start, which removes the memory.
    pub(super) fn lower_sequences(&mut self, slot: u8, fixed: &[u8], is_fine: bool) {
        const LARGEST_GAP: u8 = 3;
        let copies = || {
            self.contents
                .iter()
                .flatten()
                .filter(|copy| copy.slot == slot)
        };
        let solid = copies().filter(|copy| copy.header == Part::Solid);
        let highest_solid = solid.map(|copy| copy.sequence).max().unwrap_or(0);
        let highest_fixed = fixed.iter().copied().max().unwrap_or(0);
        let mut numbers = [0; HIGHEST as usize + 1];
        let (mut last, mut lowered) = (0, 0);
        for number in 1..=HIGHEST {
            let is_fixed =
                fixed.contains(&number) || (highest_solid..=highest_fixed).contains(&number);
            if is_fixed || copies().any(|copy| copy.sequence == number) {
                lowered = if is_fixed {
                    number
                } else if number <= highest_solid && !is_fine {
                    lowered + 1
                } else {
                    lowered + (number - last).min(LARGEST_GAP)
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
    }
}

pub(super) fn small_memory(key: u128) -> usize {
    usize::try_from(key).unwrap()
}
