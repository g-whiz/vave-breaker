//! The places that the notes of a clip get by a swing.

use super::{ClipView, Song, clip_mut, note_mut, replace};
use crate::{
    CLIP_NOTES, CLIP_STEPS, ClipId, ClipSettings, ClipStep, EditError, Note, NoteLength,
    STEP_NOTES, StepCount, StepLength, Swing, SwingGrid,
    reading::{micro_timing_pulses, nearest_micro_timing},
    swing::Stretch,
};

/// The place and the length that a note gets.
#[derive(Clone, Copy, Debug)]
struct NewPlace {
    step: ClipStep,
    micro_timing: i8,
    length: NoteLength,
}

impl NewPlace {
    const UNUSED: Self = Self::of(Note::UNUSED);

    const fn of(note: Note) -> Self {
        Self {
            step: note.step(),
            micro_timing: note.micro_timing(),
            length: note.length(),
        }
    }
}

/// The new places of all notes of a clip, in the order of the notes.
#[derive(Clone, Debug)]
pub(crate) struct SwungNotes([NewPlace; CLIP_NOTES]);

impl SwungNotes {
    /// Returns the note with the number `index` at its new place.
    pub(crate) fn moved(&self, index: usize, note: Note) -> Note {
        let place = self.0.get(index).copied();
        let place = place.unwrap_or(NewPlace::of(note));
        note.with_step(place.step)
            .with_micro_timing(place.micro_timing)
            .with_length(place.length)
    }

    /// Returns whether two notes with the same pitch would lie on the same step, which
    /// only a note that leaves its step can cause.
    fn has_clash(&self, clip: ClipView<'_>) -> bool {
        self.0.iter().zip(clip.notes()).any(|(place, note)| {
            place.step != note.step() && {
                let others = self.0.iter().zip(clip.notes());
                let same = others.filter(|(other, other_note)| {
                    other.step == place.step && other_note.pitch() == note.pitch()
                });
                same.count() > 1
            }
        })
    }
}

/// The steps between which the notes of a clip move, and how they do.
#[derive(Clone, Copy, Debug)]
struct Range {
    stretch: Stretch,
    step_length: StepLength,
    steps: StepCount,
    /// Whether the first step follows the last one.
    is_loop: bool,
}

impl Range {
    fn new(clip: ClipSettings, steps: StepCount, (grid, amount): (SwingGrid, Swing)) -> Self {
        let step_length = clip.step_length();
        let ring = i32::from(ClipSettings::new(steps, step_length).pulses());
        Self {
            stretch: Stretch::new(grid, amount, clip, ring),
            step_length,
            steps,
            is_loop: steps == clip.steps(),
        }
    }

    /// Finds the place of a note after the swing. Its end moves like any other time.
    fn place(&self, note: Note) -> NewPlace {
        let step_length = i32::from(self.step_length.pulses());
        let pulses_of = |units: i8| micro_timing_pulses(units.into(), self.step_length);
        let step_start = i32::from(note.step().number()) * step_length;
        let start = step_start + pulses_of(note.micro_timing());
        let end = start + i32::from(note.length().number());
        let mut place = NewPlace::of(note);
        let mut new_start = start;
        let delay = self.stretch.delay(start);
        if delay != 0 {
            let pulses = start + delay - step_start;
            let steps = (pulses + step_length / 2 - 1).checked_div(step_length);
            let steps = self.steps_on(note.step(), steps.unwrap_or_default());
            let rest = (pulses - steps * step_length).min(step_length / 2);
            let units = nearest_micro_timing(rest, self.step_length);
            place.step = self.step_after(note.step(), steps);
            place.micro_timing = i8::try_from(units).unwrap_or(i8::MAX);
            new_start = step_start + steps * step_length + pulses_of(place.micro_timing);
        }
        if end - start <= self.stretch.ring() {
            let end = end + self.stretch.delay(end);
            place.length = NoteLength::nearest(end - new_start);
        }
        place
    }

    /// Returns how many steps a note goes on, which is fewer than `steps` if there are
    /// no more.
    fn steps_on(&self, step: ClipStep, steps: i32) -> i32 {
        let last = i32::from(self.steps.number()) - 1;
        if self.is_loop {
            steps
        } else {
            steps.min(last - i32::from(step.number()))
        }
    }

    fn step_after(&self, step: ClipStep, steps: i32) -> ClipStep {
        let number = i32::from(step.number()) + steps;
        let number = number.checked_rem(self.steps.number().into());
        let number = number.and_then(|number| u8::try_from(number).ok());
        number
            .and_then(|number| ClipStep::new(number).ok())
            .unwrap_or(step)
    }
}

impl Song {
    /// Finds the places that a swing gives to the notes of a clip.
    ///
    /// # Errors
    ///
    /// Returns why the clip cannot hold one of the notes there.
    pub(crate) fn swung(
        &self,
        id: ClipId,
        grid: SwingGrid,
        amount: Swing,
    ) -> Result<SwungNotes, EditError> {
        let clip = self.clip(id);
        let settings = clip.settings();
        if !grid.fits(settings.step_length()) {
            return Err(EditError::UnfitGrid);
        }
        let played = Range::new(settings, settings.steps(), (grid, amount));
        let unplayed = Range::new(settings, StepCount::MAX, (grid, amount));
        let mut swung = SwungNotes([NewPlace::UNUSED; CLIP_NOTES]);
        let mut on_steps = [0_u8; CLIP_STEPS];
        for (place, note) in swung.0.iter_mut().zip(clip.notes()) {
            let is_played = note.step().number() < settings.steps().number();
            let range = if is_played { &played } else { &unplayed };
            *place = range.place(note);
            if let Some(count) = on_steps.get_mut(place.step.position()) {
                *count += 1;
            }
        }
        if on_steps
            .iter()
            .any(|count| usize::from(*count) > STEP_NOTES)
        {
            return Err(EditError::StepFull);
        }
        if swung.has_clash(clip) {
            return Err(EditError::PlaceTaken);
        }
        Ok(swung)
    }

    /// Moves the notes of a clip to the places of [`swung`](Self::swung).
    pub(crate) fn move_all(&mut self, id: ClipId, swung: &SwungNotes) {
        if self.move_notes(id, swung) {
            self.count_change();
        }
    }

    /// Does the same without counting a change, and returns whether there is one.
    pub(super) fn move_notes(&mut self, id: ClipId, swung: &SwungNotes) -> bool {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return false;
        };
        let mut has_changed = false;
        for index in 0..usize::from(clip.note_count) {
            if let Some(entry) = note_mut(&mut self.chunks, clip, index) {
                let note = swung.moved(index, *entry);
                has_changed |= replace(entry, note);
            }
        }
        has_changed
    }
}
