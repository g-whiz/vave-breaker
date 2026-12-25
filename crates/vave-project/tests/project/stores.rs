use core::{cell::Cell, fmt::Debug, num::NonZeroU32};

use vave_mod::{
    Curve, Descriptor, InsertIndex, Interpolation, LaneIndex, ModuleDescriptor, ModuleKind, Norm,
    Patch, Place, Unit as ValueUnit,
};
use vave_project::{
    DeleteError, FlashError, FlashPlace, LoadFault, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex,
    Progress, Project, ProjectFlash, ProjectName, SaveError, SaveStart, SectorIndex, SharedModule,
    SlotContent, Store, write_copy,
};

use vave_seq::{Edit, LaneSettings, PhantomStep};

use crate::{
    compare::assert_same,
    flash::{CONFIRMATION, Fault, HEADER, Unit, ZEROS, slot},
    modules::{CATALOGUE, FILTER, SAMPLER},
    projects::{add_module, clip, edit, insert, largest, note, random, typical},
    raw::{BODY, Image, body_of, correct, crc, stored},
};

pub(crate) fn named(name: &str) -> Project {
    let mut project = Project::new();
    project.set_name(ProjectName::new(name).unwrap());
    project
}

/// Returns what the list shows for a slot, with the two flags.
fn state(unit: &Unit, number: u8) -> (SlotContent, bool, bool) {
    let state = unit.store().slot(slot(number));
    (
        state.content(),
        state.is_older_copy(),
        state.is_interrupted(),
    )
}

fn ready(name: &str) -> SlotContent {
    SlotContent::Ready(Some(ProjectName::new(name).unwrap()))
}

#[test]
fn projects_of_every_size_survive_a_restart() {
    let mut unit = Unit::new(1);
    let projects = vec![Project::new(), typical(), largest(), named("Four")];
    for (number, project) in (0..).zip(&projects) {
        unit.save(number, project).unwrap();
    }
    unit.start();
    for (number, project) in (0..).zip(&projects) {
        assert_same(&unit.load(number).unwrap(), project);
    }
}

/// A save encodes the project page by page, and a copy is encoded in one go.
#[test]
fn a_save_gives_the_bytes_of_a_copy() {
    for project in (0..100).map(random).chain([largest()]) {
        let mut unit = Unit::new(1);
        unit.save(0, &project).unwrap();
        assert!(*unit.place(0) == stored(&project), "{:?}", project.name());
    }
}

#[test]
fn an_empty_flash_shows_empty_slots() {
    let unit = Unit::new(1);
    for number in 0..4 {
        assert_eq!(state(&unit, number), (SlotContent::Empty, false, false));
        let fault = unit.load(number).unwrap_err().fault();
        assert_eq!(fault, LoadFault::EmptySlot);
    }
    assert_eq!(unit.writes(), 0);
}

#[test]
fn an_unchanged_project_is_not_written_again() {
    let mut unit = Unit::new(1);
    let project = &mut typical();
    unit.save(0, project).unwrap();
    let writes = unit.writes();
    unit.save(0, project).unwrap();
    assert_eq!(unit.writes(), writes);

    project.set_name(ProjectName::new("Other").unwrap());
    unit.save(0, project).unwrap();
    assert!(unit.writes() > writes, "a new name is a change");
}

/// The body of the settings alone is the beginning of every other body.
#[test]
fn a_project_whose_body_begins_like_the_stored_one_is_written() {
    let mut longer = named("Same");
    edit(&mut longer, Edit::Note(clip(0, 0), note(0, 60)));
    let shorter = named("Same");
    let bodies = [&longer, &shorter].map(stored);
    assert!(body_of(&bodies[0]).starts_with(body_of(&bodies[1])));
    for [first, second] in [[&longer, &shorter], [&shorter, &longer]] {
        let mut unit = Unit::new(1);
        unit.save(0, first).unwrap();
        let writes = unit.writes();
        unit.save(0, second).unwrap();
        assert!(unit.writes() > writes);
        assert_same(&unit.load(0).unwrap(), second);
    }
}

#[test]
fn the_first_save_after_a_start_always_writes() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.start();
    let writes = unit.writes();
    unit.save(0, &named("A")).unwrap();
    assert!(unit.writes() > writes);
}

#[test]
fn a_copy_that_was_damaged_after_the_save_is_written_again() {
    for byte in [0, 256, 512] {
        let mut unit = Unit::new(1);
        unit.save(0, &named("A")).unwrap();
        unit.flip(0, byte);
        unit.save(0, &named("A")).unwrap();
        unit.start();
        assert_eq!(state(&unit, 0).0, ready("A"));
    }
}

#[test]
fn a_deletion_leaves_an_empty_slot_and_is_not_repeated() {
    let mut unit = Unit::new(1);
    unit.save(2, &named("A")).unwrap();
    unit.delete(2).unwrap();
    let writes = unit.writes();
    unit.delete(2).unwrap();
    assert_eq!(unit.writes(), writes);
    unit.start();
    assert_eq!(state(&unit, 2), (SlotContent::Empty, false, false));
    let fault = unit.load(2).unwrap_err().fault();
    assert_eq!(fault, LoadFault::EmptySlot);
}

#[test]
fn a_save_without_a_step_writes_nothing() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let progress = unit.save_partly((0, None), &named("B"), 0);
    assert_eq!(progress, Ok(Progress::Working));
    assert_eq!(unit.writes(), writes);
    assert_eq!(state(&unit, 0).0, ready("A"));
}

/// Makes the steps of a write until it ends, and then `more` steps, which have to return the
/// same result.
fn drive<E: Copy + Debug + PartialEq>(
    mut step: impl FnMut() -> Result<Progress, E>,
    more: usize,
) -> Result<Progress, E> {
    let end = loop {
        let result = step();
        if result != Ok(Progress::Working) {
            break result;
        }
    };
    for _ in 0..more {
        assert_eq!(step(), end);
    }
    end
}

/// Ends a save in the first slot, and checks that more steps of it change nothing in the
/// flash.
fn end_save(unit: &Unit, project: &Project) -> Result<Progress, SaveError> {
    let end = |more| {
        let (mut unit, mut scratch) = (unit.clone(), Patch::new());
        let store = unit.store_mut();
        let save = store.save(slot(0), None, project, &CATALOGUE, &mut scratch);
        let Ok(SaveStart::Writing(mut save)) = save else {
            panic!("nothing to write");
        };
        (drive(|| save.step(), more), unit)
    };
    let ((result, ended), (_, stepped)) = (end(0), end(5));
    assert_same_flash(&ended, &stepped);
    result
}

/// Does the same with a deletion.
fn end_deletion(unit: &Unit) -> Result<Progress, DeleteError> {
    let end = |more| {
        let mut unit = unit.clone();
        let mut delete = unit.store_mut().delete(slot(0), None).unwrap();
        (drive(|| delete.step(), more), unit)
    };
    let ((result, ended), (_, stepped)) = (end(0), end(5));
    assert_same_flash(&ended, &stepped);
    result
}

fn assert_same_flash(ended: &Unit, stepped: &Unit) {
    assert_eq!(ended.writes(), stepped.writes());
    for place in 0..5 {
        assert!(ended.place(place) == stepped.place(place), "place {place}");
    }
}

#[test]
fn an_ended_save_writes_nothing_more() {
    let new = named("New");
    let mut unit = Unit::new(1);
    unit.save(0, &named("Old")).unwrap();
    assert_eq!(end_save(&unit, &new), Ok(Progress::Done));
    unit.fail_after(HEADER, Fault::Error);
    assert_eq!(end_save(&unit, &new), Err(SaveError::Flash));
    unit.fail_after(CONFIRMATION, Fault::WrongBit);
    assert_eq!(end_save(&unit, &new), Err(SaveError::Verify));
    unit.clear_fault();
    for (_, project) in refused_projects() {
        let result = end_save(&unit, &project);
        assert!(matches!(result, Err(SaveError::Refused(_))), "{result:?}");
    }

    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.break_places(vec![4]);
    assert_eq!(end_save(&unit, &new), Err(SaveError::NoGoodPlace));
}

#[test]
fn a_deletion_that_changes_nothing_is_not_done() {
    let mut unit = Unit::new(1);
    for number in 0..4 {
        unit.save(number, &named("Old")).unwrap();
    }
    unit.ignore_erases(vec![0, 1, 2, 3, 4]);
    unit.ignore_programs(vec![0, 1, 2, 3, 4]);
    for _ in 0..2 {
        assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
        assert_eq!(unit.load(0).unwrap().name().as_str(), "Old");
    }
}

#[test]
fn an_erase_that_changes_nothing_ends_a_save() {
    let mut unit = Unit::new(1);
    for name in ["First", "Second", "Third", "Fourth", "Fifth"] {
        unit.save(0, &named(name)).unwrap();
    }
    unit.ignore_erases(vec![0]);
    assert_eq!(unit.save(0, &named("Sixth")), Err(SaveError::Flash));
    assert_eq!(unit.load(0).unwrap().name().as_str(), "Fifth");
    unit.save(0, &named("Sixth")).unwrap();
    assert_eq!(unit.load(0).unwrap().name().as_str(), "Sixth");
}

#[test]
fn an_ended_deletion_writes_nothing_more() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(end_deletion(&unit), Ok(Progress::Done));
    unit.fail_after(ZEROS + 2, Fault::Error);
    assert_eq!(end_deletion(&unit), Err(DeleteError::Flash));
    unit.clear_fault();

    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.break_places(vec![4]);
    assert_eq!(end_deletion(&unit), Ok(Progress::Done));
    unit.kill_places(vec![4]);
    assert_eq!(end_deletion(&unit), Err(DeleteError::NotErased));
}

/// Projects that [`Project`] can hold and no load takes, each with the fault.
fn refused_projects() -> Vec<(LoadFault, Project)> {
    let mut fixed = named("Refused");
    let insert = Place::Insert(InsertIndex::new(0).unwrap());
    add_module(&mut fixed, 0, insert, &FILTER);
    let parameter = fixed.patches()[0].parameter(insert, 7).unwrap();
    let lane = LaneSettings::new(parameter, Interpolation::Hold, PhantomStep::Wrap);
    let lane = Edit::Lane(clip(0, 0), LaneIndex::new(0).unwrap(), Some(lane));
    edit(&mut fixed, lane);
    let mut unknown = named("Refused");
    add_module(&mut unknown, 0, insert, &UNKNOWN);
    let mut twice = named("Refused");
    for on in [0, 3] {
        add_module(&mut twice, on, Place::Instrument, &SAMPLER);
    }
    vec![
        (LoadFault::RefusedLane, fixed),
        (LoadFault::UnknownModule, unknown),
        (LoadFault::TooManyTracks, twice),
    ]
}

const fn one_parameter(number: u8) -> [Descriptor; 1] {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    [Descriptor::new(
        number,
        "Value",
        ValueUnit::Percent,
        curve,
        Norm::ZERO,
    )]
}

/// Returns a project whose first insert is `last`. No catalogue would accept its modules.
fn oversized(last: &'static ModuleDescriptor) -> Project {
    static LONGEST: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(98), &one_parameter(254));
    let mut project = named("Oversized");
    project
        .shared_mut()
        .fill(SharedModule::new(&LONGEST).unwrap());
    for on in 0..4 {
        for number in 0..3 {
            add_module(&mut project, on, insert(number), &LONGEST);
        }
    }
    add_module(&mut project, 0, insert(0), last);
    for (place, count) in [(0, 128), (1, 128), (2, 128), (3, 79)] {
        for number in 0..count {
            let note = note(number / 8, number % 8);
            edit(&mut project, Edit::Note(clip(0, place), note));
        }
    }
    project
}

#[test]
fn a_body_of_more_than_15_872_bytes_is_too_large() {
    static FITTING: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(97), &one_parameter(253));
    static TOO_LONG: ModuleDescriptor =
        ModuleDescriptor::declare(ModuleKind::new(97), &one_parameter(254));
    let fitting = oversized(&FITTING);
    assert_eq!(body_of(&stored(&fitting)).len(), 15_872);
    let mut unit = Unit::new(1);
    let error = unit.save(0, &fitting).unwrap_err();
    assert!(matches!(error, SaveError::Refused(_)), "{error}");

    let too_long = oversized(&TOO_LONG);
    let mut bytes = [0x5a; PLACE_BYTES];
    assert!(!write_copy(&too_long, slot(0), NonZeroU32::MIN, &mut bytes));
    assert_eq!(bytes, [0x5a; PLACE_BYTES]);
    let writes = unit.writes();
    assert_eq!(unit.save(0, &too_long), Err(SaveError::TooLarge));
    assert_eq!(unit.writes(), writes);
}

/// A module that the catalogue does not have.
static UNKNOWN: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(99), &[]);

#[test]
fn a_save_that_no_load_would_take_names_the_fault_and_writes_nothing() {
    for (fault, project) in refused_projects() {
        let mut unit = Unit::new(1);
        for number in 0..4 {
            unit.save(number, &named("Old")).unwrap();
        }
        unit.save(0, &named("New")).unwrap();
        unit.flip(4, 512);
        let writes = unit.writes();
        let error = unit.save(1, &named("B")).unwrap_err();
        let SaveError::DamagedCopy(copy) = error else {
            panic!("another error than a damaged copy");
        };
        for number in 0..4 {
            let result = unit.save_partly((number, Some(copy)), &project, usize::MAX);
            let SaveError::Refused(error) = result.unwrap_err() else {
                panic!("another error than a refusal");
            };
            assert_eq!(error.fault(), fault);
            assert!(error.position().is_some());
        }
        assert_eq!(unit.writes(), writes);
        unit.start();
        assert_eq!(state(&unit, 0), (ready("Old"), true, false));
    }
}

#[test]
fn a_refused_save_does_not_make_the_store_forget_its_last_write() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    for (_, project) in refused_projects() {
        unit.save(0, &project).unwrap_err();
    }
    let writes = unit.writes();
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

/// Fills every place but one: three projects, and a newer copy of the second one that is
/// damaged. A write in the first slot takes the last place.
fn with_one_place_left() -> Unit {
    let mut unit = Unit::new(1);
    for (number, name) in [(1, "B"), (2, "Old C"), (3, "D"), (2, "New C")] {
        unit.save(number, &named(name)).unwrap();
    }
    unit.flip(3, 512);
    unit
}

#[test]
fn a_save_without_room_does_not_make_the_store_forget_its_last_write() {
    let mut unit = with_one_place_left();
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("New B")).unwrap_err();
    assert!(matches!(error, SaveError::DamagedCopy(_)), "{error}");
    let error = unit.delete(1).unwrap_err();
    assert!(matches!(error, DeleteError::DamagedCopy(_)), "{error}");
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn a_save_without_room_does_not_make_the_store_forget_its_last_deletion() {
    let mut unit = with_one_place_left();
    unit.delete(0).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("New B")).unwrap_err();
    assert!(matches!(error, SaveError::DamagedCopy(_)), "{error}");
    unit.delete(0).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn a_save_without_a_number_left_does_not_make_the_store_forget_its_last_write() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&Project::new());
    (image.slot, image.sequence) = (1, u32::MAX);
    unit.set_place(0, image.bytes());
    unit.save(0, &named("A")).unwrap();
    let writes = unit.writes();
    let error = unit.save(1, &named("B")).unwrap_err();
    assert_eq!(error, SaveError::SequenceExhausted);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.writes(), writes);
}

#[test]
fn saves_take_turns_on_the_free_places() {
    let mut unit = Unit::new(1);
    for name in ["A", "B", "C", "D", "E", "F"] {
        unit.save(0, &named(name)).unwrap();
    }
    let order = &unit.erased()[PLACES..];
    assert_eq!(order, [0, 1, 2, 3, 4, 0]);
}

#[test]
fn a_damaged_newer_copy_shows_the_older_one() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("Old")).unwrap();
    unit.save(0, &named("New")).unwrap();
    unit.flip(1, 512);
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Old"), true, false));
    assert_eq!(unit.load(0).unwrap().name().as_str(), "Old");
}

#[test]
fn a_slot_without_a_sound_copy_is_damaged_and_keeps_its_name() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("Only")).unwrap();
    unit.flip(0, 512);
    unit.start();
    let name = ProjectName::new("Only").unwrap();
    let damaged = SlotContent::Damaged(Some(name));
    assert_eq!(state(&unit, 0), (damaged, false, false));
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::Damaged);

    unit.protect(vec![0]);
    for number in 1..4 {
        unit.save(number, &named("Other")).unwrap();
    }
    unit.save(1, &named("More")).unwrap();
    assert_eq!(state(&unit, 0).0, damaged);
}

#[test]
fn an_unconfirmed_copy_shows_an_interruption() {
    let mut unit = Unit::new(1);
    unit.fail_after(2 * PLACES + CONFIRMATION, Fault::CutBefore);
    unit.save(0, &named("First")).unwrap_err();
    unit.start();
    assert_eq!(state(&unit, 0), (ready("First"), false, true));

    unit.save(0, &named("Second")).unwrap();
    unit.fail_after(CONFIRMATION, Fault::CutBefore);
    unit.save(0, &named("Third")).unwrap_err();
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Second"), false, true));
}

#[test]
fn both_flags_can_be_set_at_once() {
    let mut unit = Unit::new(1);
    let copy = |sequence, name: &str| {
        let mut image = Image::of(&Project::new());
        image.sequence = sequence;
        image.name[..name.len()].copy_from_slice(name.as_bytes());
        image.bytes()
    };
    unit.set_place(0, copy(1, "Old"));
    unit.set_place(1, copy(2, "Broken"));
    unit.flip(1, 512);
    unit.set_place(2, copy(3, "Cut"));
    unit.flip(2, 256);
    unit.start();
    assert_eq!(state(&unit, 0), (ready("Old"), true, true));
}

#[test]
fn a_project_of_a_newer_firmware_is_shown_and_never_overwritten() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&Project::new());
    image.version = 2;
    image.name[..5].copy_from_slice(b"Later");
    unit.set_place(3, image.bytes());
    unit.protect(vec![3]);
    unit.start();
    assert_eq!(state(&unit, 0).0, ready("Later"));
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::NewerVersion);
    for round in 0..4 {
        for number in 1..4 {
            let name = ["A", "B", "C", "D"][round];
            unit.save(number, &named(name)).unwrap();
        }
    }
    assert_eq!(unit.place(3), &image.bytes());
}

#[test]
fn a_new_save_is_newer_than_every_copy_with_a_valid_header() {
    let mut unit = Unit::new(1);
    let mut image = Image::of(&Project::new());
    image.sequence = 700;
    unit.set_place(2, image.bytes());
    unit.flip(2, 512);
    unit.start();
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.place(3)[8..12], 701_u32.to_le_bytes());
}

#[test]
fn a_header_that_changes_after_the_scan_is_damaged() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    let mut image = Image::of(&Project::new());
    image.sequence = 2;
    unit.set_place(0, image.bytes());
    let fault = unit.load(0).unwrap_err().fault();
    assert_eq!(fault, LoadFault::Damaged);
}

/// A flash whose bytes change after a number of reads.
struct Unstable {
    flash: [Unit; 2],
    reads: Cell<usize>,
}

impl ProjectFlash for Unstable {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let is_changed = self.reads.get() > PLACES;
        self.reads.set(self.reads.get() + 1);
        self.flash[usize::from(is_changed)].place(place.number())
    }

    fn erase(&mut self, _: FlashPlace, _: SectorIndex) -> Result<(), FlashError> {
        Err(FlashError::new())
    }

    fn program(
        &mut self,
        _: FlashPlace,
        _: PageIndex,
        _: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        Err(FlashError::new())
    }
}

/// Changes the 4 bytes of the seed so that the body has the given checksum. Each bit
/// of them flips a fixed set of bits of the checksum, which gives 32 linear equations.
fn forge(body: &mut [u8], checksum: u32) {
    const SEED: usize = 4 + 7;
    let present = crc(body);
    let mut rows: Vec<(u32, u32)> = Vec::new();
    let reduce = |rows: &[(u32, u32)], mut row: (u32, u32)| {
        for (change, bits) in rows {
            if row.0 ^ change < row.0 {
                row = (row.0 ^ change, row.1 ^ bits);
            }
        }
        row
    };
    for bit in 0..32 {
        let byte = SEED + bit / 8;
        body[byte] ^= 1 << (bit % 8);
        let row = reduce(&rows, (crc(body) ^ present, 1 << bit));
        body[byte] ^= 1 << (bit % 8);
        rows.push(row);
        rows.sort_unstable_by(|first, second| second.cmp(first));
    }
    let (rest, bits) = reduce(&rows, (checksum ^ present, 0));
    assert_eq!(rest, 0);
    for (byte, bits) in body[SEED..].iter_mut().zip(bits.to_le_bytes()) {
        *byte ^= bits;
    }
}

#[test]
fn a_flash_that_reads_differently_leaves_an_empty_project() {
    let mut sound = Unit::new(1);
    sound.save(0, &typical()).unwrap();
    let bytes = sound.place(0).clone();
    let length = body_of(&bytes).len();

    let mut other_body = bytes.clone();
    other_body[600] ^= 1;
    let mut other_header = bytes.clone();
    other_header[8] ^= 1;
    correct(&mut other_header);
    let mut wrong_record = bytes.clone();
    let body = &mut wrong_record[BODY..][..length];
    body[length - 1] = 0xff;
    forge(body, crc(body_of(&bytes)));
    assert_eq!(crc(body_of(&wrong_record)), crc(body_of(&bytes)));

    for changed in [other_body, other_header, wrong_record] {
        let other = Unit::new(1);
        other.set_place(0, changed);
        let store = Store::scan(Unstable {
            flash: [sound.clone(), other],
            reads: Cell::new(0),
        });
        let mut project = largest();
        let mut scratch = Patch::new();
        let result = store.load(slot(0), &CATALOGUE, &mut scratch, &mut project);
        assert_eq!(result.unwrap_err().fault(), LoadFault::Unstable);
        assert_same(&project, &Project::new());
        assert_eq!(project.patches(), Project::new().patches());
    }
}

/// A body that changes in flash and keeps its checksum, but that no load would take.
#[test]
fn a_save_checks_the_body_that_flash_holds() {
    let project = typical();
    let mut other = Unit::new(1);
    other.save(0, &project).unwrap();
    let mut bytes = other.place(0).clone();
    let length = body_of(&bytes).len();
    let checksum = crc(body_of(&bytes));
    bytes[..BODY].fill(0xff);
    let body = &mut bytes[BODY..][..length];
    body[length - 1] = 0xff;
    forge(body, checksum);

    let mut unit = Unit::new(1);
    unit.set_place_after(other.writes() - 2, 0, bytes);
    let result = unit.save(0, &project);
    assert!(matches!(result, Err(SaveError::Refused(_))), "{result:?}");
    unit.start();
    assert_eq!(state(&unit, 0), (SlotContent::Empty, false, false));
}

#[test]
fn a_failed_load_changes_no_project() {
    let mut unit = Unit::new(1);
    unit.save(0, &named("A")).unwrap();
    unit.flip(0, 512);
    unit.start();
    let mut project = typical();
    let mut scratch = Patch::new();
    let result = unit
        .store()
        .load(slot(0), &CATALOGUE, &mut scratch, &mut project);
    assert_eq!(result.unwrap_err().fault(), LoadFault::Damaged);
    assert_same(&project, &typical());
}

#[test]
fn every_slot_can_be_saved_again_while_all_are_full() {
    let mut unit = Unit::new(1);
    for round in ["First", "Second", "Third"] {
        let project = |number: u8| named(&format!("{round} {number}"));
        for number in 0..4 {
            unit.save(number, &project(number)).unwrap();
        }
        unit.start();
        for number in 0..4 {
            assert_same(&unit.load(number).unwrap(), &project(number));
        }
    }
}
