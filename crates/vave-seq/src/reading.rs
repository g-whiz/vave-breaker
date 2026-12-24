use crate::{
    ClipSettings, ClipView, Note, STEP_NOTES, SongTime, StepLength, Swing,
    list::List,
    playing::{Playing, Step},
    repeats::NoteTime,
};

const _: () = assert!(size_of::<Reader>() == 144);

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
    /// The time, with swing, of the next note or else of the next step to read.
    due: SongTime,
    /// The first time, without swing, that had not passed at the last change.
    first: SongTime,
    settings: ClipSettings,
    swing: Swing,
    /// The number of changes of the song at which `notes` were read.
    changes: u32,
}

impl Reader {
    /// A reader for a track without a clip.
    pub(crate) const IDLE: Self = Self {
        step: Step::first(SongTime::START),
        notes: List::new(Note::UNUSED),
        played: 0,
        due: SongTime::START,
        first: SongTime::START,
        settings: ClipSettings::DEFAULT,
        swing: Swing::STRAIGHT,
        changes: 0,
    };

    /// Begins with the first step of a clip that starts now, whose early notes are
    /// all due at once.
    pub(crate) fn start(&mut self, playing: &Playing, clip: ClipView<'_>) {
        self.settings = playing.settings;
        self.swing = playing.swing;
        self.step = Step::first(playing.origin);
        self.first = playing.origin.minus(EARLIEST);
        self.read(clip);
    }

    /// Takes over what has changed in the clip and in its swing.
    ///
    /// `now` is the next pulse to play. A note whose time has passed does not play
    /// again, and a note that still waits because of a launch stays due.
    pub(crate) fn update(&mut self, playing: &Playing, clip: ClipView<'_>, now: SongTime) {
        let (settings, swing) = (playing.settings, playing.swing);
        if (settings, swing, clip.changes()) == (self.settings, self.swing, self.changes) {
            return;
        }
        let reached = self.swing.remove(now).earlier(self.next_time());
        self.first = self.first.later(reached);
        let is_new_grid = settings.step_length() != self.settings.step_length();
        self.settings = settings;
        self.swing = swing;
        let mut start = self.step.start;
        if is_new_grid {
            self.first = self.first.later(swing.remove(now));
            let step_length = settings.step_length().pulses().into();
            let earliest = self.first.minus(self.half_step()).plus(1);
            let earliest = earliest.later(playing.origin);
            start = match earliest.offset_in(playing.origin, step_length) {
                0 => earliest,
                passed => earliest.plus(step_length - passed),
            };
        }
        self.step = Step::at(start, playing.origin, settings);
        self.read(clip);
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
            self.read(clip);
        }
        let is_replaced = launch.is_some_and(|launch| self.step_time().pulses_since(launch) >= 0);
        (self.next().is_some() && self.is_due(now) && !is_replaced).then_some(self.step)
    }

    /// Takes the next note if it is due at `now`.
    pub(crate) fn take(&mut self, now: SongTime) -> Option<(Note, NoteTime)> {
        let note = *self.next().filter(|_| self.is_due(now))?;
        let length = note.length().number().min(self.settings.pulses());
        let time = NoteTime::new((self.time(&note), self.due), length, self.swing);
        self.played += 1;
        let step_length = self.settings.step_length();
        let shares_pulse = |next: &Note| shift(next, step_length) == shift(&note, step_length);
        if !self.next().is_some_and(shares_pulse) {
            self.set_due();
        }
        Some((note, time))
    }

    /// Returns the time, with swing, of the step whose notes wait.
    pub(crate) fn step_time(&self) -> SongTime {
        self.swing.apply(self.step.start)
    }

    /// Returns whether the next note, or else the next step to read, lies exactly at
    /// `now`.
    pub(crate) fn is_on_time(&self, now: SongTime) -> bool {
        self.due == now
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

    /// Returns the time of a note without swing.
    fn time(&self, note: &Note) -> SongTime {
        let shift = shift(note, self.settings.step_length());
        match shift {
            ..0 => self.step.start.minus(shift.unsigned_abs()),
            0 => self.step.start,
            1.. => self.step.start.plus(shift.unsigned_abs()),
        }
    }

    /// Returns the time without swing of the next note or else of the next step to
    /// read.
    fn next_time(&self) -> SongTime {
        let end = || self.step.start.plus(self.half_step());
        self.next().map_or_else(end, |note| self.time(note))
    }

    fn set_due(&mut self) {
        self.due = self.swing.apply(self.next_time());
    }

    /// Reads the notes of the step whose time has not passed.
    fn read(&mut self, clip: ClipView<'_>) {
        self.changes = clip.changes();
        self.notes.clear();
        self.played = 0;
        let earliest = self.first.pulses_since(self.step.start);
        clip.visit_step(self.step.number, |note| self.insert(note, earliest));
        self.set_due();
    }

    /// Adds a note in its order, unless it lies earlier than `earliest` pulses after
    /// the step.
    fn insert(&mut self, note: Note, earliest: i32) {
        let step_length = self.settings.step_length();
        if shift(&note, step_length) < earliest {
            return;
        }
        self.notes.push(note);
        let mut place = self.notes.as_slice().len();
        while let Some([before, last]) = place
            .checked_sub(2)
            .and_then(|first| self.notes.as_mut_slice().get_mut(first..place))
            && order(last, step_length) < order(before, step_length)
        {
            core::mem::swap(before, last);
            place -= 1;
        }
    }
}

/// Returns the pulses from the step of a note to the note.
fn shift(note: &Note, step_length: StepLength) -> i32 {
    (i32::from(note.micro_timing()) * i32::from(step_length.pulses())) >> 8
}

/// Returns the key by which the notes of a step are sorted, which decides their
/// order in a frame.
fn order(note: &Note, step_length: StepLength) -> (i32, u8) {
    (shift(note, step_length), note.pitch().to_byte())
}
