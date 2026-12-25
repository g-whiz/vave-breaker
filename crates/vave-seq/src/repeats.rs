use core::num::NonZeroU8;

use crate::{Balance, Level, NoteStart, Repeats, TunedPitch};

const _: () = assert!(size_of::<Repeating>() == 24);

/// A sounding note that has repeats left, or had some.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Repeating {
    pub(crate) pitch: TunedPitch,
    /// The note count of the first repeat.
    count: u32,
    /// The count of pulses at which the first repeat started.
    start: u32,
    /// The pulses for which all repeats together sound.
    length: u16,
    repeats: Repeats,
    /// The number of the repeat that sounds, from 0.
    index: u8,
    /// The number of the repeat after it, if there is one.
    next: Option<NonZeroU8>,
    level: Level,
    pan: Balance,
    engine_value: Balance,
}

impl Repeating {
    pub(crate) const UNUSED: Self = Self {
        pitch: TunedPitch::LOWEST,
        count: 0,
        start: 0,
        length: 1,
        repeats: Repeats::ONCE,
        index: 0,
        next: None,
        level: Level::FULL,
        pan: Balance::CENTRE,
        engine_value: Balance::CENTRE,
    };

    /// Creates the repeats of a note that lasts `length` pulses, of which the first
    /// starts at the pulse count `start`, and returns the count at which that one ends.
    pub(crate) fn new(
        note: NoteStart,
        repeats: Repeats,
        (start, length): (u32, u16),
    ) -> (Self, u32) {
        let mut first = Self {
            pitch: note.pitch(),
            count: note.count(),
            start,
            length,
            repeats,
            index: 0,
            next: None,
            level: note.level(),
            pan: note.pan(),
            engine_value: note.engine_value(),
        };
        let end = first.find_next(start);
        (first, end)
    }

    /// Goes on to the next repeat, which starts at the count of pulses `now`, and
    /// returns the count at which it ends. Without a next one, it returns `None`.
    pub(crate) fn advance(&mut self, now: u32) -> Option<u32> {
        self.index = self.next?.get();
        Some(self.find_next(now))
    }

    /// Finds the next repeat, which does not share its pulse with the start of the
    /// present one at the count of pulses `now`. Returns the count at which the present
    /// one ends.
    fn find_next(&mut self, now: u32) -> u32 {
        let now = now.wrapping_sub(self.start);
        let length = u32::from(self.length);
        let count = self.repeats.count();
        let start_of = |index: u8| {
            let time = (u32::from(index) * length).checked_div(count.into());
            time.unwrap_or_default()
        };
        let next = (self.index + 1..count)
            .map(|index| (index, start_of(index)))
            .find(|(_, start)| *start > now);
        self.next = next.and_then(|(index, _)| NonZeroU8::new(index));
        let end = next.map_or(length, |(_, start)| start);
        self.start.wrapping_add(end)
    }

    /// Gives a start the values of the repeat that sounds.
    pub(crate) fn values(&self, start: NoteStart) -> NoteStart {
        start
            .with_level(self.repeats.level_of(self.index, self.level))
            .with_pan(self.pan)
            .with_engine_value(self.engine_value)
    }

    /// Returns the number on which the random values of the repeat that sounds
    /// depend.
    pub(crate) fn note_count(&self) -> u32 {
        if self.index == 0 {
            self.count
        } else {
            vave_mod::hash(self.count, &[self.index.into()])
        }
    }
}
