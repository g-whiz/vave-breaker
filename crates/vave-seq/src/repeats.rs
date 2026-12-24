use core::num::NonZeroU8;

use crate::{Balance, Level, NoteId, NoteStart, Repeats, SongTime, Swing, TunedPitch};

const _: () = assert!(size_of::<Repeating>() == 40);

/// When a sequenced note starts, and when it and its parts end.
///
/// Later changes of the swing do not move them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteTime {
    /// The pulse in its quarter note, without swing. Swing depends on no more than
    /// this, because each of its pairs lies within a quarter note.
    pulse: u16,
    /// The pulse of the start with swing, from the same quarter note on.
    swung: u16,
    length: u16,
    /// The pulses for which the note sounds, with swing.
    duration: u16,
    swing: Swing,
}

impl NoteTime {
    const UNUSED: Self = Self {
        pulse: 0,
        swung: 0,
        length: 0,
        duration: 1,
        swing: Swing::STRAIGHT,
    };

    /// Creates the time of a note of `length` pulses from its start without and with
    /// swing.
    pub(crate) fn new((start, delayed): (SongTime, SongTime), length: u16, swing: Swing) -> Self {
        let pulse = start.pulse();
        let delay = u16::try_from(delayed.pulses_since(start)).unwrap_or_default();
        let mut time = Self {
            pulse,
            swung: pulse + delay,
            length,
            duration: 1,
            swing,
        };
        let duration = u16::try_from(time.passed(length.into()));
        time.duration = duration.unwrap_or(u16::MAX).max(1);
        time
    }

    /// Returns the pulses for which the note sounds.
    pub(crate) fn duration(self) -> u32 {
        self.duration.into()
    }

    /// Returns the pulses from the start of the note to the start of the repeat
    /// `index`, counted from 0.
    fn repeat(self, index: u8, repeats: Repeats) -> u32 {
        let time = u32::from(index) * u32::from(self.length);
        let time = time.checked_div(repeats.count().into());
        self.passed(time.unwrap_or_default())
    }

    /// Returns the pulses with swing in the first `pulses` without it.
    fn passed(self, pulses: u32) -> u32 {
        if self.swing == Swing::STRAIGHT {
            return pulses;
        }
        let end = SongTime::START.plus(u32::from(self.pulse) + pulses);
        let end = self.swing.apply(end).pulses_since(SongTime::START);
        end.cast_unsigned().saturating_sub(self.swung.into())
    }
}

/// A sounding note that has repeats left, or had some.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Repeating {
    /// The repeat that sounds.
    pub(crate) id: NoteId,
    pub(crate) pitch: TunedPitch,
    /// The note count of the first repeat.
    count: u32,
    /// The count of pulses at which the first repeat started.
    start: u32,
    /// The count of pulses at which the repeat that sounds ends.
    end: u32,
    time: NoteTime,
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
        id: NoteId::new(0),
        pitch: TunedPitch::LOWEST,
        count: 0,
        start: 0,
        end: 0,
        time: NoteTime::UNUSED,
        repeats: Repeats::ONCE,
        index: 0,
        next: None,
        level: Level::FULL,
        pan: Balance::CENTRE,
        engine_value: Balance::CENTRE,
    };

    /// Creates the repeats of a note, of which the first starts at the pulse count
    /// `start`.
    pub(crate) fn new(note: NoteStart, repeats: Repeats, (start, time): (u32, NoteTime)) -> Self {
        let mut first = Self {
            id: note.id(),
            pitch: note.pitch(),
            count: note.count(),
            start,
            end: start,
            time,
            repeats,
            index: 0,
            next: None,
            level: note.level(),
            pan: note.pan(),
            engine_value: note.engine_value(),
        };
        first.find_next();
        first
    }

    pub(crate) const fn with_id(self, id: NoteId) -> Self {
        Self { id, ..self }
    }

    /// Returns the count of pulses at which the repeat that sounds ends.
    pub(crate) const fn end(&self) -> u32 {
        self.end
    }

    /// Goes on to the next repeat, and returns whether there is one.
    pub(crate) fn advance(&mut self) -> bool {
        let Some(next) = self.next else {
            return false;
        };
        self.index = next.get();
        self.find_next();
        true
    }

    /// Finds the end of the repeat that starts at `end`, and the next repeat that
    /// shares its pulse with neither that start nor the end of the note.
    fn find_next(&mut self) {
        let now = self.end.wrapping_sub(self.start);
        let duration = self.time.duration();
        let next = (self.index + 1..self.repeats.count())
            .map(|index| (index, self.time.repeat(index, self.repeats)))
            .find(|(_, start)| *start > now)
            .filter(|(_, start)| *start < duration);
        self.next = next.and_then(|(index, _)| NonZeroU8::new(index));
        let end = next.map_or(duration, |(_, start)| start);
        self.end = self.start.wrapping_add(end);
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
