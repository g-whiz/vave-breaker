use crate::{
    ClipSettings, ClipView, Note, STEP_NOTES, SongTime, StepLength,
    list::List,
    playing::{Playing, Step},
    repeats::NoteTime,
};

const _: () = assert!(size_of::<Reader>() == 148);

/// The largest number of pulses by which a note can come before its step, so that no
/// early note of a new clip has passed whatever length its steps get.
const EARLIEST: u32 = StepLength::Quarter.pulses() as u32 / 2;

/// Reads the notes of a clip that plays, each at its own time.
///
/// The notes of a step lie less than a step apart around it, from half a step
/// before it on. The reader therefore holds the notes of one step at a time, and
/// goes on to the next step in the middle between the two.
#[derive(Clone, Debug)]
pub(crate) struct Reader {
    step: Step,
    /// The notes of the step that have not played, in the order in which they
    /// start.
    notes: List<Note, STEP_NOTES>,
    /// The number of `notes` that have played.
    played: u8,
    /// The pitches of all notes of the step that have played, also before a change.
    heard: List<u8, STEP_NOTES>,
    /// The time of the next note or else of the next step to read.
    due: SongTime,
    /// The first time that had not passed at the last change.
    first: SongTime,
    settings: ClipSettings,
    /// The number of changes of the song at which `notes` were read.
    changes: u32,
}

impl Reader {
    /// A reader for a track without a clip.
    pub(crate) const IDLE: Self = Self {
        step: Step::first(SongTime::START),
        notes: List::new(Note::UNUSED),
        played: 0,
        heard: List::new(0),
        due: SongTime::START,
        first: SongTime::START,
        settings: ClipSettings::DEFAULT,
        changes: 0,
    };

    /// Begins with the first step of a clip that starts now, whose early notes are
    /// all due at once.
    pub(crate) fn start(&mut self, playing: &Playing, clip: ClipView<'_>) {
        self.settings = playing.settings;
        self.step = Step::first(playing.origin);
        self.first = playing.origin.minus(EARLIEST);
        self.heard.clear();
        self.read(clip, &List::new(0));
    }

    /// Takes over what has changed in the clip.
    ///
    /// `now` is the next pulse to play. As long as the steps keep their length, a note
    /// that has played does not play again, and one that has not plays late if its new
    /// time has passed. A new note, and each note after a change of the step length,
    /// plays only if its time has not passed.
    pub(crate) fn update(&mut self, playing: &Playing, clip: ClipView<'_>, now: SongTime) {
        let settings = playing.settings;
        if (settings, clip.changes()) == (self.settings, self.changes) {
            return;
        }
        self.first = self.first.later(now.earlier(self.due));
        let is_new_grid = settings.step_length() != self.settings.step_length();
        self.settings = settings;
        let mut start = self.step.start;
        let mut waiting = List::new(0);
        if is_new_grid {
            self.heard.clear();
            self.first = self.first.later(now);
            let step_length = settings.step_length().pulses().into();
            let earliest = self.first.minus(self.half_step()).plus(1);
            let earliest = earliest.later(playing.origin);
            start = match earliest.offset_in(playing.origin, step_length) {
                0 => earliest,
                passed => earliest.plus(step_length - passed),
            };
        } else {
            let rest = self.notes.as_slice().iter().skip(self.played.into());
            rest.for_each(|note| waiting.push(note.pitch().to_byte()));
        }
        self.step = Step::at(start, playing.origin, settings);
        self.read(clip, &waiting);
    }

    /// Returns the step of the notes that are due at `now`, or `None` when no note
    /// is.
    ///
    /// `launch` is the time at which another clip replaces this one. The notes of
    /// a step that lies there or later wait. The function reads at most one step.
    pub(crate) fn due_step(
        &mut self,
        clip: ClipView<'_>,
        now: SongTime,
        launch: Option<SongTime>,
    ) -> Option<Step> {
        if !self.is_due(now) {
            return None;
        }
        if self.next().is_none() {
            self.step = self.step.next(self.settings);
            self.heard.clear();
            self.read(clip, &List::new(0));
        }
        let is_replaced = launch.is_some_and(|launch| self.step.start.pulses_since(launch) >= 0);
        (self.next().is_some() && self.is_due(now) && !is_replaced).then_some(self.step)
    }

    /// Takes the next note if it is due at `now`.
    pub(crate) fn take(&mut self, now: SongTime) -> Option<(Note, NoteTime)> {
        let note = *self.next().filter(|_| self.is_due(now))?;
        let lead = Shift::of(&note, self.settings).lead;
        self.played += 1;
        self.heard.push(note.pitch().to_byte());
        self.set_due();
        Some((note, NoteTime::new(note, self.settings, lead)))
    }

    /// Returns the time of the step whose notes wait.
    pub(crate) const fn step_time(&self) -> SongTime {
        self.step.start
    }

    /// Returns whether the next note, or else the next step to read, is due at `now`.
    #[inline]
    pub(crate) const fn is_due(&self, now: SongTime) -> bool {
        now.pulses_since(self.due) >= 0
    }

    fn next(&self) -> Option<&Note> {
        self.notes.as_slice().get(usize::from(self.played))
    }

    fn half_step(&self) -> u32 {
        u32::from(self.settings.step_length().pulses()) / 2
    }

    /// Finds the time of the next note or else of the next step to read.
    fn set_due(&mut self) {
        let shift = self
            .next()
            .map(|note| Shift::of(note, self.settings).pulses);
        let shift = shift.unwrap_or_else(|| self.half_step().cast_signed());
        self.due = if shift < 0 {
            self.step.start.minus(shift.unsigned_abs())
        } else {
            self.step.start.plus(shift.unsigned_abs())
        };
    }

    /// Reads the notes of the step that have not played and whose time has not passed,
    /// and those with a pitch in `waiting`, whatever their time is.
    fn read(&mut self, clip: ClipView<'_>, waiting: &List<u8, STEP_NOTES>) {
        self.changes = clip.changes();
        self.notes.clear();
        self.played = 0;
        let earliest = self.first.pulses_since(self.step.start);
        clip.visit_step(self.step.number, |note| {
            let is_in = |list: &List<u8, STEP_NOTES>| {
                let pitch = note.pitch().to_byte();
                list.as_slice().contains(&pitch)
            };
            if is_in(waiting) {
                self.insert(note, i32::MIN);
            } else if !is_in(&self.heard) {
                self.insert(note, earliest);
            }
        });
        self.set_due();
    }

    /// Adds a note in its order, unless it lies earlier than `earliest` pulses after
    /// the step.
    fn insert(&mut self, note: Note, earliest: i32) {
        let settings = self.settings;
        let new = order(&note, settings);
        if new.0 < earliest {
            return;
        }
        self.notes.push(note);
        let mut place = self.notes.as_slice().len();
        while let Some([before, last]) = place
            .checked_sub(2)
            .and_then(|first| self.notes.as_mut_slice().get_mut(first..place))
            && new < order(before, settings)
        {
            core::mem::swap(before, last);
            place -= 1;
        }
    }
}

/// How far a note lies from its step.
#[derive(Clone, Copy, Debug)]
struct Shift {
    /// The pulses from the step to the note, less than half a step.
    pulses: i32,
    /// The pulses by which the note would come later without this limit.
    lead: u16,
}

impl Shift {
    /// Adds the swing of a note to its micro-timing.
    fn of(note: &Note, clip: ClipSettings) -> Self {
        let step_length = clip.step_length().pulses();
        let delay = note.swing().delay_of_step(note.step(), step_length);
        let step_length = i32::from(step_length);
        let micro_timing = (i32::from(note.micro_timing()) * step_length) >> 8;
        let sum = micro_timing + delay.cast_signed();
        let pulses = sum.min(step_length / 2 - 1);
        Self {
            pulses,
            lead: u16::try_from(sum - pulses).unwrap_or_default(),
        }
    }
}

/// Returns the key by which the notes of a step are sorted, which decides their
/// order in a frame.
fn order(note: &Note, clip: ClipSettings) -> (i32, u8) {
    (Shift::of(note, clip).pulses, note.pitch().to_byte())
}
