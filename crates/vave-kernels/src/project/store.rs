use core::{cell::Cell, num::NonZeroU32};

use vave_mod::Patch;
use vave_project::{
    CATALOGUE, DamagedCopy, Delete, DeleteError, FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES,
    PLACES, PageIndex, Progress, Project, ProjectFlash, ProjectSlot, SECTOR_BYTES, Save, SaveError,
    SaveStart, SectorIndex, Store, write_copy,
};

use super::{
    content::{Content, LARGEST, USUAL, fill},
    result_word,
};
use crate::{Digest, Event, Memory, StoreCall, memory::Lent, random::Random};

/// More steps than any save or deletion takes.
const MOST_STEPS: usize = 400;

/// The word of the header that holds the length of the body.
const BODY_LENGTH: usize = 3;

/// The first page of the body, and a byte in it.
const BODY_PAGE: u8 = 2;
const BODY_BYTE: usize = 600;

type Place = [u8; PLACE_BYTES];

/// What the kernels of the store hold beside the flash places.
#[derive(Clone, Debug)]
pub(crate) struct State {
    project: Project,
    scratch: Patch,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            project: Project::new(),
            scratch: Patch::new(),
        }
    }
}

/// What is wrong with a flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    Nothing,
    /// Every erase fails and changes nothing.
    Erase,
    /// Every program of a page from this one on fails and changes nothing.
    Program(u8),
    Both,
    /// The first byte of each page of the body gets a wrong bit.
    WrongBit,
    /// After this many looks at the first place, the flash shows the last place there.
    Unstable(u32),
}

struct Flash<'a> {
    places: &'a mut [Place; PLACES],
    fault: Fault,
    looks: Cell<u32>,
}

impl<'a> Flash<'a> {
    const fn new(places: &'a mut [Place; PLACES], fault: Fault) -> Self {
        Self {
            places,
            fault,
            looks: Cell::new(0),
        }
    }

    fn part(&mut self, place: FlashPlace, start: usize, length: usize) -> Option<&mut [u8]> {
        let bytes = self.places.get_mut(usize::from(place.number()))?;
        bytes.get_mut(start..)?.get_mut(..length)
    }
}

impl ProjectFlash for Flash<'_> {
    fn bytes(&self, place: FlashPlace) -> &Place {
        let [first, .., last] = &*self.places;
        if place.number() == 0 {
            self.looks.set(self.looks.get().saturating_add(1));
            if matches!(self.fault, Fault::Unstable(looks) if self.looks.get() > looks) {
                return last;
            }
        }
        self.places
            .get(usize::from(place.number()))
            .unwrap_or(first)
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        if matches!(self.fault, Fault::Erase | Fault::Both) {
            return Err(FlashError::new());
        }
        let start = usize::from(sector.number()) * SECTOR_BYTES;
        if let Some(bytes) = self.part(place, start, SECTOR_BYTES) {
            bytes.fill(0xff);
        }
        Ok(())
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let fails = match self.fault {
            Fault::Program(first) => page.number() >= first,
            fault => fault == Fault::Both,
        };
        if fails {
            return Err(FlashError::new());
        }
        let is_wrong = self.fault == Fault::WrongBit && page.number() >= BODY_PAGE;
        let start = usize::from(page.number()) * PAGE_BYTES;
        if let Some(part) = self.part(place, start, PAGE_BYTES) {
            part.copy_from_slice(bytes);
            if let ([first, ..], true) = (part, is_wrong) {
                *first ^= 1;
            }
        }
        Ok(())
    }
}

pub(crate) fn run_usual(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, &USUAL, emit);
}

pub(crate) fn run_largest(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    run(memory, &LARGEST, emit);
}

/// Saves a project while all other places are full, checks the copy, and loads it over the
/// open project. The project then has to be the one in flash, which a further save finds
/// out.
fn run(memory: &mut Memory, content: &Content, emit: &mut dyn FnMut(Event)) {
    let Lent { state, places, .. } = memory.start::<State>();
    let State { project, scratch } = state;
    emit(Event::Result(fill(project, content, &mut Random::new())));
    emit(Event::Result(fill_places(project, places)));
    let [first, ..] = places;
    first.fill(0xff);
    let mut store = scan(Flash::new(places, Fault::Nothing), emit);
    let slot = slot(0);
    save(&mut store, (slot, None), project, scratch, emit);
    check(&store, slot, scratch, emit);
    load(&store, slot, scratch, project, emit);
    let again = start_save(&mut store, (slot, None), project, scratch);
    emit(Event::CallEnd(StoreCall::Save));
    let is_saved = matches!(again, Ok(SaveStart::AlreadySaved));
    emit(Event::Result(is_saved.into()));
    let mut digest = Digest::new();
    let [first, ..] = &*store.flash().places;
    let (words, _) = first.as_chunks::<4>();
    let length = words.get(BODY_LENGTH).copied().unwrap_or_default();
    emit(Event::Result(u32::from_le_bytes(length)));
    for word in words {
        digest.add(u32::from_le_bytes(*word));
    }
    emit(Event::Result(digest.value()));
}

/// Fills all places but the first one. The last one gets an older version of the project in
/// the first slot. Returns the number of copies that were written.
#[inline(never)]
fn fill_places(project: &Project, places: &mut [Place; PLACES]) -> u32 {
    let copies = places.iter_mut().skip(1).zip([1, 2, 3, 0]);
    let written = copies.filter_map(|(place, number)| {
        write_copy(project, slot(number), NonZeroU32::MIN, place).then_some(1)
    });
    written.sum()
}

/// Runs the paths of the store that a working flash with sound copies never takes, and
/// emits how each function ends.
pub(crate) fn run_faults(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let Lent { state, places, .. } = memory.start::<State>();
    let State { project, scratch } = state;
    emit(Event::Result(fill(project, &USUAL, &mut Random::new())));
    for (fault, is_blank) in [
        (Fault::Erase, true),
        (Fault::Program(BODY_PAGE), true),
        (Fault::WrongBit, true),
        (Fault::Erase, false),
        (Fault::Both, false),
        (Fault::Program(0), false),
        (Fault::Program(BODY_PAGE), false),
        (Fault::WrongBit, false),
    ] {
        for place in places.iter_mut() {
            place.fill(0xff);
        }
        let written = if is_blank {
            0
        } else {
            fill_places(project, places)
        };
        emit(Event::Result(written));
        let mut store = scan(Flash::new(places, fault), emit);
        for number in [0, 1] {
            let to = (slot(number), None);
            save(&mut store, to, project, scratch, emit);
        }
        for number in [0, 0, 2] {
            let to = (slot(number), None);
            delete(&mut store, to, emit);
        }
    }
    run_damaged(project, scratch, places, emit);
}

/// Damages the newest copy of the first slot, so that no place is free, and then its older
/// copy as well.
fn run_damaged(
    project: &mut Project,
    scratch: &mut Patch,
    places: &mut [Place; PLACES],
    emit: &mut dyn FnMut(Event),
) {
    let [first, ..] = places;
    let is_written = write_copy(project, slot(0), NonZeroU32::MIN.saturating_add(1), first);
    let written = fill_places(project, places);
    emit(Event::Result(u32::from(is_written) + written));
    flip(places, 0);
    let mut store = scan(Flash::new(places, Fault::Nothing), emit);
    load(&store, slot(0), scratch, project, emit);
    let refused = save(&mut store, (slot(1), None), project, scratch, emit);
    let to = (slot(1), None);
    delete(&mut store, to, emit);
    let to = (slot(1), refused);
    save(&mut store, to, project, scratch, emit);

    flip(places, 4);
    let store = scan(Flash::new(places, Fault::Nothing), emit);
    check(&store, slot(0), scratch, emit);
    load(&store, slot(0), scratch, project, emit);

    let [first, .., last] = places;
    let is_written = write_copy(project, slot(0), NonZeroU32::MAX, first);
    last.copy_from_slice(first);
    emit(Event::Result(is_written.into()));
    flip(places, 4);
    for looks in 1..4 {
        let store = scan(Flash::new(places, Fault::Unstable(looks)), emit);
        load(&store, slot(0), scratch, project, emit);
    }
}

fn flip(places: &mut [Place; PLACES], place: usize) {
    let byte = places
        .get_mut(place)
        .and_then(|bytes| bytes.get_mut(BODY_BYTE));
    if let Some(byte) = byte {
        *byte ^= 1;
    }
}

/// Returns a slot, or the first one for a number that has none.
fn slot(number: u8) -> ProjectSlot {
    let mut slots = ProjectSlot::all();
    let first = ProjectSlot::all().next();
    let slot = slots.find(|slot| slot.number() == number).or(first);
    #[expect(clippy::unreachable, reason = "there is a first project slot")]
    slot.unwrap_or_else(|| unreachable!("no project slot"))
}

/// The slot to write, and the damaged copy that may be replaced.
type Goal = (ProjectSlot, Option<DamagedCopy>);

fn scan<'a>(flash: Flash<'a>, emit: &mut dyn FnMut(Event)) -> Store<Flash<'a>> {
    let store = call_scan(flash);
    emit(Event::CallEnd(StoreCall::Scan));
    store
}

/// Saves a project and emits how the save ended. Returns the damaged copy that was in the
/// way.
fn save(
    store: &mut Store<Flash<'_>>,
    goal: Goal,
    project: &Project,
    scratch: &mut Patch,
    emit: &mut dyn FnMut(Event),
) -> Option<DamagedCopy> {
    let result = drive_save(store, goal, project, scratch, emit);
    emit(Event::Result(save_word(result)));
    match result {
        Err(SaveError::DamagedCopy(copy)) => Some(copy),
        _ => None,
    }
}

const fn save_word(result: Result<Progress, SaveError>) -> u32 {
    match result {
        Ok(Progress::Done) => 0,
        Ok(Progress::Working) => 1,
        Err(SaveError::Flash) => 2,
        Err(SaveError::Verify) => 3,
        Err(SaveError::NoGoodPlace) => 4,
        Err(SaveError::DamagedCopy(_)) => 5,
        Err(_) => 6,
    }
}

fn drive_save(
    store: &mut Store<Flash<'_>>,
    goal: Goal,
    project: &Project,
    scratch: &mut Patch,
    emit: &mut dyn FnMut(Event),
) -> Result<Progress, SaveError> {
    let start = start_save(store, goal, project, scratch);
    emit(Event::CallEnd(StoreCall::Save));
    let SaveStart::Writing(mut save) = start? else {
        return Ok(Progress::Done);
    };
    for _ in 0..MOST_STEPS {
        let progress = step_save(&mut save);
        emit(Event::CallEnd(StoreCall::Step));
        if progress? == Progress::Done {
            return Ok(Progress::Done);
        }
    }
    Ok(Progress::Working)
}

/// Deletes a project and emits how the deletion ended.
fn delete(store: &mut Store<Flash<'_>>, goal: Goal, emit: &mut dyn FnMut(Event)) {
    let result = drive_delete(store, goal, emit);
    emit(Event::Result(match result {
        Ok(Progress::Done) => 0,
        Ok(Progress::Working) => 1,
        Err(DeleteError::Flash) => 2,
        Err(DeleteError::Verify) => 3,
        Err(DeleteError::DamagedCopy(_)) => 4,
        Err(DeleteError::NotErased) => 5,
        Err(_) => 6,
    }));
}

fn drive_delete(
    store: &mut Store<Flash<'_>>,
    goal: Goal,
    emit: &mut dyn FnMut(Event),
) -> Result<Progress, DeleteError> {
    let start = start_delete(store, goal);
    emit(Event::CallEnd(StoreCall::Delete));
    let Some(mut delete) = start else {
        return Ok(Progress::Done);
    };
    for _ in 0..MOST_STEPS {
        let progress = step_delete(&mut delete);
        emit(Event::CallEnd(StoreCall::DeleteStep));
        if progress? == Progress::Done {
            return Ok(Progress::Done);
        }
    }
    Ok(Progress::Working)
}

fn check(
    store: &Store<Flash<'_>>,
    slot: ProjectSlot,
    scratch: &mut Patch,
    emit: &mut dyn FnMut(Event),
) {
    let result = call_check(store, slot, scratch);
    emit(Event::CallEnd(StoreCall::Check));
    emit(Event::Result(result));
}

fn load(
    store: &Store<Flash<'_>>,
    slot: ProjectSlot,
    scratch: &mut Patch,
    project: &mut Project,
    emit: &mut dyn FnMut(Event),
) {
    let result = call_load(store, slot, scratch, project);
    emit(Event::CallEnd(StoreCall::Load));
    emit(Event::Result(result));
}

/// Stays a call, as each function below, so that the runner sees its frame.
#[inline(never)]
fn call_scan(flash: Flash<'_>) -> Store<Flash<'_>> {
    Store::scan(flash)
}

#[inline(never)]
fn start_save<'a, 'f>(
    store: &'a mut Store<Flash<'f>>,
    (slot, replace): Goal,
    project: &'a Project,
    scratch: &'a mut Patch,
) -> Result<SaveStart<'a, Flash<'f>>, SaveError> {
    store.save(slot, replace, project, &CATALOGUE, scratch)
}

#[inline(never)]
fn step_save(save: &mut Save<'_, Flash<'_>>) -> Result<Progress, SaveError> {
    save.step()
}

#[inline(never)]
fn start_delete<'a, 'f>(
    store: &'a mut Store<Flash<'f>>,
    (slot, replace): Goal,
) -> Option<Delete<'a, Flash<'f>>> {
    store.delete(slot, replace)
}

#[inline(never)]
fn step_delete(delete: &mut Delete<'_, Flash<'_>>) -> Result<Progress, DeleteError> {
    delete.step()
}

#[inline(never)]
fn call_check(store: &Store<Flash<'_>>, slot: ProjectSlot, scratch: &mut Patch) -> u32 {
    result_word(store.check(slot, &CATALOGUE, scratch))
}

#[inline(never)]
fn call_load(
    store: &Store<Flash<'_>>,
    slot: ProjectSlot,
    scratch: &mut Patch,
    project: &mut Project,
) -> u32 {
    result_word(store.load(slot, &CATALOGUE, scratch, project))
}
