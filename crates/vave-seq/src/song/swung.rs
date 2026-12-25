//! The places that the notes of a clip get by a swing.

use super::{Song, clip_mut, note_mut, replace};
use crate::{
    CLIP_NOTES, CLIP_STEPS, ClipId, ClipSettings, ClipStep, EditError, Note, NoteLength, Pitch,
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
    pub(crate) const UNUSED: Self = Self([NewPlace::UNUSED; CLIP_NOTES]);

    /// Returns the note with the number `index` at its new place.
    pub(crate) fn moved(&self, index: usize, note: Note) -> Note {
        let place = self.0.get(index).copied();
        let place = place.unwrap_or(NewPlace::of(note));
        note.with_step(place.step)
            .with_micro_timing(place.micro_timing)
            .with_length(place.length)
    }
}

/// The notes on each step of a clip, by the stored byte of their pitch.
struct Steps {
    pitches: [[u8; STEP_NOTES]; CLIP_STEPS],
    counts: [u8; CLIP_STEPS],
}

impl Steps {
    /// Adds a note, and returns whether the step has another one with its pitch.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::StepFull`] when the step has no room.
    fn add(&mut self, step: ClipStep, pitch: Pitch) -> Result<bool, EditError> {
        let place = step.position();
        let pitches = self.pitches.get_mut(place).ok_or(EditError::StepFull)?;
        let count = self.counts.get_mut(place).ok_or(EditError::StepFull)?;
        let (others, free) = pitches
            .split_at_mut_checked((*count).into())
            .ok_or(EditError::StepFull)?;
        let is_taken = others.contains(&pitch.to_byte());
        *free.first_mut().ok_or(EditError::StepFull)? = pitch.to_byte();
        *count += 1;
        Ok(is_taken)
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
    /// Moves the notes of a clip by a swing, and returns whether that has changed one.
    ///
    /// # Errors
    ///
    /// Returns why the clip cannot hold one of the notes at its new place.
    pub(super) fn swing(
        &mut self,
        clip: ClipId,
        grid: SwingGrid,
        amount: Swing,
    ) -> Result<bool, EditError> {
        let mut swung = SwungNotes::UNUSED;
        self.find_swung((clip, grid, amount), &mut swung)?;
        Ok(self.move_notes(clip, &swung))
    }

    /// Finds the places that a swing gives to the notes of a clip.
    ///
    /// # Errors
    ///
    /// Returns why the clip cannot hold one of the notes there.
    pub(crate) fn find_swung(
        &self,
        (id, grid, amount): (ClipId, SwingGrid, Swing),
        swung: &mut SwungNotes,
    ) -> Result<(), EditError> {
        let clip = self.clip(id);
        let settings = clip.settings();
        if !grid.fits(settings.step_length()) {
            return Err(EditError::UnfitGrid);
        }
        let played = Range::new(settings, settings.steps(), (grid, amount));
        let unplayed = Range::new(settings, StepCount::MAX, (grid, amount));
        let mut steps = Steps {
            pitches: [[0; STEP_NOTES]; CLIP_STEPS],
            counts: [0; CLIP_STEPS],
        };
        let mut has_clash = false;
        for (place, note) in swung.0.iter_mut().zip(clip.notes()) {
            let is_played = note.step().number() < settings.steps().number();
            let range = if is_played { &played } else { &unplayed };
            *place = range.place(note);
            has_clash |= steps.add(place.step, note.pitch())?;
        }
        if has_clash {
            return Err(EditError::PlaceTaken);
        }
        Ok(())
    }

    /// Moves the notes of a clip to the places of [`find_swung`](Self::find_swung).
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
