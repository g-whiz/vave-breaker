//! Finds and changes the notes of a clip for the step editors.

use vave_seq::{
    Balance, Chance, ClipId, ClipSettings, ClipStep, Condition, Edit, EditError, FineOffset, Level,
    Note, NoteLength, NoteNumber, PassCycle, Pitch, Repeats, StepCount,
};

use crate::Session;

/// The length of a step, which is a sixteenth note, in pulses.
pub(crate) const STEP_PULSES: u16 = 240;
/// The number of steps that a step editor shows.
pub(crate) const PAGE_STEPS: u8 = 16;
/// The number of pages of a clip.
pub(crate) const PAGES: u8 = 4;

/// The level of a note that a key enters.
const NEW_LEVEL: u8 = 100;

/// The conditions that a knob steps through.
const CONDITIONS: [Condition; 9] = [
    Condition::Always,
    Condition::Fill,
    Condition::NotFill,
    Condition::FirstPass,
    Condition::NotFirstPass,
    cycle(1, 2),
    cycle(2, 2),
    cycle(1, 4),
    cycle(4, 4),
];

const fn cycle(pass: u8, passes: u8) -> Condition {
    match PassCycle::new(pass, passes) {
        Ok(cycle) => Condition::Cycle(cycle),
        Err(_) => Condition::Always,
    }
}

/// What identifies a note: its clip, the step on which it starts, and its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NotePlace {
    pub(crate) clip: ClipId,
    pub(crate) step: ClipStep,
    pub(crate) number: NoteNumber,
}

/// Four values of a note, one for each of the knobs 1 to 4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ValuePage {
    /// Level, pan, engine value, and chance.
    #[default]
    Sound,
    /// Micro-timing, repeats, condition, and fine offset.
    Rhythm,
}

/// Returns the step with this number, or the last one.
pub(crate) fn step(number: u8) -> ClipStep {
    let fallback = || ClipStep::all().last();
    let step = ClipStep::new(number).ok().or_else(fallback);
    step.unwrap_or_else(first_step)
}

#[expect(
    clippy::expect_used,
    reason = "a clip has at least one step, so the first one exists"
)]
fn first_step() -> ClipStep {
    ClipStep::new(0).expect("every clip has a first step")
}

pub(crate) const fn start(note: Note) -> u16 {
    note.step().number() as u16 * STEP_PULSES
}

/// Returns the first pulse after a note, which may lie after the end of the clip.
pub(crate) const fn end(note: Note) -> u16 {
    start(note).saturating_add(note.length().number())
}

/// Returns the number of steps in which a note sounds, of which the last one may
/// be a part.
pub(crate) const fn steps(note: Note) -> u16 {
    note.length().number().div_ceil(STEP_PULSES)
}

pub(crate) const fn number(note: Note) -> Option<NoteNumber> {
    match note.pitch() {
        Pitch::Note(number) => Some(number),
        Pitch::Degree(_) => None,
    }
}

/// Returns whether a note starts on a step or still sounds there.
pub(crate) const fn covers(note: Note, step: ClipStep) -> bool {
    let time = step.number() as u16 * STEP_PULSES;
    start(note) <= time && time < end(note)
}

/// Returns the note that starts at a place.
pub(crate) fn get(session: &Session, place: NotePlace) -> Option<Note> {
    session
        .clip(place.clip)
        .notes()
        .find(|note| note.step() == place.step && number(*note) == Some(place.number))
}

/// Returns the note with this number that sounds on a step. One that starts there
/// comes before one that began earlier.
pub(crate) fn sounding(session: &Session, place: NotePlace) -> Option<Note> {
    session
        .clip(place.clip)
        .note_at(place.step, Pitch::Note(place.number))
}

/// Adds a note that lasts for a step.
pub(crate) fn add(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    let Ok(length) = NoteLength::new(STEP_PULSES) else {
        return Ok(());
    };
    let note = Note::new(place.step, length, Pitch::Note(place.number));
    let level = Level::new(NEW_LEVEL).unwrap_or(Level::FULL);
    put(session, place.clip, note.with_level(level))
}

/// Adds a note, or replaces the one at its place.
pub(crate) fn put(session: &mut Session, clip: ClipId, note: Note) -> Result<(), EditError> {
    edit(session, clip, &Edit::Note(clip, note))
}

pub(crate) fn remove(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    let pitch = Pitch::Note(place.number);
    edit(
        session,
        place.clip,
        &Edit::RemoveNote(place.clip, place.step, pitch),
    )
}

/// Changes a note, and lets the clip end with the last page that its notes need.
///
/// A clip that was longer than its notes needed keeps its length, unless they need
/// more.
fn edit(session: &mut Session, clip: ClipId, edit: &Edit) -> Result<(), EditError> {
    let before = needed_steps(session, clip);
    session.edit(edit)?;
    let after = needed_steps(session, clip);
    let old = session.clip(clip).settings();
    let steps = old.steps().number();
    if after > steps || (before == steps && after < steps) {
        let steps = StepCount::new(after).unwrap_or(old.steps());
        let settings = ClipSettings::new(steps, old.step_length(), old.swing());
        session.edit(&Edit::Settings(clip, settings))?;
    }
    Ok(())
}

/// Returns the number of steps up to the end of the last page that holds a part of a
/// note, and at least one page.
fn needed_steps(session: &Session, clip: ClipId) -> u8 {
    let last = session.clip(clip).notes().map(end).max();
    let last = last.unwrap_or(1).saturating_sub(1);
    let pages = (last / (STEP_PULSES * u16::from(PAGE_STEPS)) + 1).min(PAGES.into());
    u8::try_from(pages).unwrap_or(PAGES) * PAGE_STEPS
}

/// Lets the note at a place last for more steps, or for fewer if `steps` is
/// negative. It keeps at least a step, and ends with the last page.
pub(crate) fn stretch(
    session: &mut Session,
    place: NotePlace,
    steps: i16,
) -> Result<(), EditError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    let shortest = STEP_PULSES.min(note.length().number());
    let longest = STEP_PULSES * u16::from(PAGES * PAGE_STEPS) - start(note);
    let difference = steps.saturating_mul(STEP_PULSES.cast_signed());
    let length = note.length().number().saturating_add_signed(difference);
    NoteLength::new(length.clamp(shortest, longest)).map_or(Ok(()), |length| {
        put(session, place.clip, note.with_length(length))
    })
}

/// Removes the notes of the same number that start while the note at a place
/// sounds.
pub(crate) fn remove_covered(session: &mut Session, place: NotePlace) -> Result<(), EditError> {
    let Some(note) = get(session, place) else {
        return Ok(());
    };
    for step in ClipStep::all().filter(|step| *step > place.step && covers(note, *step)) {
        let covered = NotePlace { step, ..place };
        if get(session, covered).is_some() {
            remove(session, covered)?;
        }
    }
    Ok(())
}

/// Returns a note after a turn of the knob with this number, counted from 0.
pub(crate) fn turned(note: Note, page: ValuePage, knob: u8, detents: i8) -> Note {
    let detents = i16::from(detents);
    match (page, knob) {
        (ValuePage::Sound, 0) => {
            let level = i16::from(note.level().number()) + 4 * detents;
            let level = u8::try_from(level.clamp(4, 128)).map(Level::new);
            level.map_or(note, |level| note.with_level(level.unwrap_or(note.level())))
        }
        (ValuePage::Sound, 1) => note.with_pan(balance(note.pan(), detents)),
        (ValuePage::Sound, 2) => note.with_engine_value(balance(note.engine_value(), detents)),
        (ValuePage::Sound, _) => {
            let chance = i16::from(note.chance().number()) + 5 * detents;
            let chance = u8::try_from((chance - chance.rem_euclid(5)).clamp(1, 100));
            let chance = chance.map(Chance::new);
            chance.map_or(note, |chance| {
                note.with_chance(chance.unwrap_or(note.chance()))
            })
        }
        (ValuePage::Rhythm, 0) => {
            let timing = (i16::from(note.micro_timing()) + 4 * detents).clamp(-64, 64);
            note.with_micro_timing(i8::try_from(timing).unwrap_or_default())
        }
        (ValuePage::Rhythm, 1) => {
            let repeats = note.repeats();
            let count = (i16::from(repeats.count()) + detents).clamp(1, 8);
            let count = u8::try_from(count).unwrap_or(1);
            note.with_repeats(Repeats::new(count, repeats.level()).unwrap_or(repeats))
        }
        (ValuePage::Rhythm, 2) => {
            let conditions = (0..).zip(CONDITIONS);
            let present = conditions
                .clone()
                .find(|(_, condition)| *condition == note.condition());
            let place = present.map_or(0, |(place, _)| place) + detents;
            let last = (0..).zip(CONDITIONS).last().map_or(0, |(place, _)| place);
            let place = place.clamp(0, last);
            let next = conditions.clone().find(|(number, _)| *number == place);
            next.map_or(note, |(_, condition)| note.with_condition(condition))
        }
        (ValuePage::Rhythm, _) => {
            let offset = (i16::from(note.fine_offset().number()) + 5 * detents).clamp(-100, 100);
            let offset = i8::try_from(offset).map(FineOffset::new);
            offset.map_or(note, |offset| {
                note.with_fine_offset(offset.unwrap_or(note.fine_offset()))
            })
        }
    }
}

fn balance(value: Balance, detents: i16) -> Balance {
    let moved = (i16::from(value.number()) + 4 * detents).clamp(-64, 64);
    let moved = i8::try_from(moved).map(Balance::new);
    moved.map_or(value, |moved| moved.unwrap_or(value))
}
