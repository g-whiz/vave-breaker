use core::num::NonZeroU8;

use crate::{Balance, ClipSettings, Level, Note, NoteStart, Repeats, Swing, TunedPitch};

const _: () = assert!(size_of::<Repeating>() == 32);

/// When a sequenced note ends, and when its repeats start.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoteTime {
    length: u16,
    /// The pulses for which the note sounds.
    duration: u16,
    /// The pulses from the start of the note to that of its first repeat without
    /// swing. They are negative by the delay of the swing at the step.
    offset: i16,
    /// The pulses from the start of the clip to the step.
    start: u16,
    clip: ClipSettings,
    swing: Swing,
}

impl NoteTime {
    const UNUSED: Self = Self {
        length: 0,
        duration: 1,
        offset: 0,
        start: 0,
        clip: ClipSettings::DEFAULT,
        swing: Swing::STRAIGHT,
    };

    /// Creates the time of a note in a clip.
    ///
    /// The note starts `lead` pulses earlier than its swing and micro-timing say,
    /// because they move it by half a step at most.
    pub(crate) fn new(note: Note, clip: ClipSettings, lead: u16) -> Self {
        let swing = note.swing();
        let step_length = clip.step_length().pulses();
        let start = u16::from(note.step().number()) * step_length;
        let delay = swing.delay_of_step(note.step(), step_length);
        let offset = lead.cast_signed() - i16::try_from(delay).unwrap_or_default();
        let mut time = Self {
            length: note.length().number().min(clip.pulses()),
            duration: 1,
            offset,
            start,
            clip,
            swing,
        };
        let duration = u16::try_from(time.passed(time.length.into()));
        time.duration = duration.unwrap_or(u16::MAX).max(1);
        time
    }

    /// Returns the pulses for which the note sounds.
    pub(crate) fn duration(&self) -> u32 {
        self.duration.into()
    }

    /// Returns the pulses with swing from the start of the note to the time `pulses`
    /// after it without swing.
    fn passed(&self, pulses: u32) -> u32 {
        self.groove().passed(pulses)
    }

    #[inline]
    fn groove(&self) -> Groove {
        let step_length = u32::from(self.clip.step_length().pulses());
        let steps = u32::from(self.clip.steps().number());
        Groove {
            swing: self.swing,
            offset: self.offset.into(),
            start: self.start.into(),
            step_length,
            paired: (steps & !1) * step_length,
            clip_length: steps * step_length,
        }
    }
}

/// How the swing moves the times of a note.
#[derive(Clone, Copy, Debug)]
struct Groove {
    swing: Swing,
    offset: i32,
    start: u32,
    step_length: u32,
    /// The pulses of the steps that have a partner.
    paired: u32,
    clip_length: u32,
}

impl Groove {
    #[inline]
    fn passed(&self, pulses: u32) -> u32 {
        let end = self.start + pulses;
        let end = end.checked_sub(self.clip_length).unwrap_or(end);
        let delay = if self.swing == Swing::STRAIGHT || end >= self.paired {
            0
        } else {
            self.swing.delay_in_pair(end, self.step_length)
        };
        (pulses + delay).saturating_add_signed(self.offset)
    }
}

/// A sounding note that has repeats left, or had some.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Repeating {
    pub(crate) pitch: TunedPitch,
    /// The note count of the first repeat.
    count: u32,
    /// The count of pulses at which the first repeat started.
    start: u32,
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
        pitch: TunedPitch::LOWEST,
        count: 0,
        start: 0,
        time: NoteTime::UNUSED,
        repeats: Repeats::ONCE,
        index: 0,
        next: None,
        level: Level::FULL,
        pan: Balance::CENTRE,
        engine_value: Balance::CENTRE,
    };

    /// Creates the repeats of a note, of which the first starts at the pulse count
    /// `start`, and returns the count at which that one ends.
    pub(crate) fn new(
        note: NoteStart,
        repeats: Repeats,
        (start, time): (u32, NoteTime),
    ) -> (Self, u32) {
        let mut first = Self {
            pitch: note.pitch(),
            count: note.count(),
            start,
            time,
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

    /// Finds the next repeat, which shares its pulse with neither the start of the
    /// present one at the count of pulses `now` nor the end of the note. Returns the
    /// count at which the present one ends.
    fn find_next(&mut self, now: u32) -> u32 {
        let now = now.wrapping_sub(self.start);
        let groove = self.time.groove();
        let length = u32::from(self.time.length);
        let count = self.repeats.count();
        let start_of = |index: u8| {
            let time = (u32::from(index) * length).checked_div(count.into());
            groove.passed(time.unwrap_or_default())
        };
        let duration = self.time.duration();
        let next = (self.index + 1..count)
            .map(|index| (index, start_of(index)))
            .find(|(_, start)| *start > now)
            .filter(|(_, start)| *start < duration);
        self.next = next.and_then(|(index, _)| NonZeroU8::new(index));
        let end = next.map_or(duration, |(_, start)| start);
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
