//! Sequences of saves, deletions, and faults with a known danger. A, B, C, and D
//! are the projects of the slots 0 to 3.

use vave_project::{
    DamagedCopy, DeleteError, PLACE_BYTES, PLACES, Progress, Project, SECTOR_BYTES, SaveError,
    SlotContent, StoredCopy,
};

use crate::{
    compare::assert_same,
    flash::{CONFIRMATION, Fault, HEADER, Unit, ZEROS, slot},
    projects::{largest, typical, with_length},
    raw::{Bytes, Image, body_of},
    stores::named,
};

fn name(unit: &Unit, number: u8) -> String {
    let project = unit.load(number);
    project.map_or_else(
        |error| error.to_string(),
        |project| project.name().as_str().to_owned(),
    )
}

fn is_empty(unit: &Unit, number: u8) -> bool {
    unit.store().slot(slot(number)).content() == SlotContent::Empty
}

/// Returns a clean store with a small project in each named slot.
fn with_projects(names: &[(u8, &str)]) -> Unit {
    let mut unit = Unit::new(1);
    for (number, name) in names {
        unit.save(*number, &named(name)).unwrap();
    }
    unit
}

/// Returns a copy of the bytes of a place in which one page is erased.
fn without_page(bytes: &Bytes, page: usize) -> Bytes {
    let mut blank = bytes.clone();
    blank[page * 256..][..256].fill(0xff);
    blank
}

/// Cuts the confirmation of a save of A at place 3, after saves of A and B and then a second
/// save or, without a name for it, a deletion of A.
fn interrupted_third_version(second: Option<&str>) -> (Unit, Bytes) {
    let mut unit = with_projects(&[(0, "First"), (1, "B")]);
    match second {
        Some(name) => unit.save(0, &named(name)).unwrap(),
        None => unit.delete(0).unwrap(),
    }
    unit.fail_after(CONFIRMATION, Fault::Cut);
    unit.save(0, &named("Third")).unwrap_err();
    let mut complete = without_page(unit.place(3), 1);
    let mut image = Image::of(&named("Third"));
    image.sequence = 3;
    image.name[..5].copy_from_slice(b"Third");
    complete.copy_from_slice(&*image.bytes());
    (unit, complete)
}

#[test]
fn old_version_stays_away() {
    let (mut unit, complete) = interrupted_third_version(Some("Second"));
    unit.start_as(&[(3, &complete)]);
    assert_eq!(name(&unit, 0), "Third");
    unit.save(1, &named("New B")).unwrap();
    assert_eq!(unit.erased().last(), Some(&4));
    unit.start_as(&[(3, &without_page(&complete, 1))]);
    assert_eq!(name(&unit, 0), "Second");
}

#[test]
fn deleted_project_stays_away() {
    let (mut unit, complete) = interrupted_third_version(None);
    unit.start_as(&[(3, &complete)]);
    unit.save(1, &named("New B")).unwrap();
    assert_eq!(unit.erased().last(), Some(&4));
    unit.start_as(&[(3, &without_page(&complete, 1))]);
    assert!(is_empty(&unit, 0));
}

#[test]
fn a_new_copy_never_shares_its_number_with_a_weak_one() {
    for is_deletion in [false, true] {
        let mut unit = with_projects(&[(0, "First")]);
        unit.fail_after(CONFIRMATION, Fault::Cut);
        unit.save(0, &named("Second")).unwrap_err();
        let weak = without_page(unit.place(1), 1);
        unit.start_as(&[(1, &weak)]);
        let before = unit.place(1).clone();
        unit.fail_after(2 * (PLACES - 2) + ZEROS, Fault::Cut);
        unit.save(0, &named("Third")).unwrap_err();
        assert_eq!(unit.erased().last(), Some(&1));

        let mut invalid = before.clone();
        invalid[..512].fill(0xff);
        unit.start_as(&[(1, &invalid)]);
        if is_deletion {
            unit.delete(0).unwrap();
        } else {
            unit.save(0, &named("Fourth")).unwrap();
        }
        unit.start_as(&[(1, &before)]);
        if is_deletion {
            assert!(is_empty(&unit, 0));
        } else {
            assert_eq!(name(&unit, 0), "Fourth");
        }
    }
}

#[test]
fn a_deletion_covers_a_copy_with_a_weak_header() {
    let mut unit = Unit::new(1);
    unit.fail_after(2 * PLACES + HEADER, Fault::Cut);
    unit.save(0, &named("A")).unwrap_err();
    let invalid = without_page(unit.place(0), 0);
    unit.start_as(&[(0, &invalid)]);
    assert!(is_empty(&unit, 0));
    assert!(unit.store_mut().delete(slot(0), None).is_some());
    unit.delete(0).unwrap();
    let mut image = Image::of(&named("A"));
    image.name[0] = b'A';
    unit.start_as(&[(0, &image.bytes())]);
    assert!(is_empty(&unit, 0));
}

fn exhausted(place: u8, name: u8, sequence: u32, unit: &Unit) {
    let mut image = Image::of(&named("A"));
    image.sequence = sequence;
    image.name[0] = name;
    unit.set_place(place, image.bytes());
}

#[test]
fn a_deletion_works_when_the_numbers_are_exhausted() {
    let new = || {
        let mut unit = Unit::new(1);
        exhausted(0, b'N', u32::MAX, &unit);
        exhausted(1, b'U', u32::MAX - 1, &unit);
        unit.flip(1, 256);
        exhausted(2, b'O', 5, &unit);
        unit.start();
        unit
    };
    let mut unit = new();
    unit.start();
    let error = unit.save(0, &named("New")).unwrap_err();
    assert_eq!(error, SaveError::SequenceExhausted);
    assert_eq!(name(&unit, 0), "N");
    unit.delete(0).unwrap();
    assert_eq!(unit.erased()[2..], [3, 4, 2, 1, 0]);
    assert!(is_empty(&unit, 0));
    unit.save(0, &named("New")).unwrap();
    assert_eq!(name(&unit, 0), "New");

    for failing in 0..14 {
        let mut unit = new();
        unit.start();
        unit.fail_after(failing, Fault::Error);
        unit.delete(0).unwrap();
        for _ in 0..20 {
            unit.start();
            assert!(is_empty(&unit, 0), "erase {failing}");
        }
    }
}

#[test]
fn a_deletion_makes_room_when_the_only_free_place_is_bad() {
    let mut unit = with_projects(&[(0, "A"), (1, "B"), (2, "C"), (3, "D")]);
    unit.break_places(vec![4]);
    let a = named("New A");
    for _ in 0..2 {
        let error = unit.save(0, &a).unwrap_err();
        assert_eq!(error, SaveError::NoGoodPlace);
        assert_eq!(name(&unit, 0), "A");
    }
    let erases = unit.erased().len();
    unit.delete(1).unwrap();
    assert_eq!(unit.erased()[erases..], [4, 4, 1]);
    assert!(is_empty(&unit, 1));
    unit.save(0, &a).unwrap();
    unit.start();
    let shown = [0, 2, 3].map(|number| name(&unit, number));
    assert_eq!(shown, ["New A", "C", "D"]);
    assert!(is_empty(&unit, 1));
}

/// Four projects, of which A has its old copy in place 0 and the new one in place 4.
fn full_with_old_copy() -> Unit {
    let mut unit = with_projects(&[(0, "Old"), (1, "B"), (2, "C"), (3, "D")]);
    unit.save(0, &named("New")).unwrap();
    unit
}

#[test]
fn a_deletion_makes_an_old_copy_in_a_bad_place_invalid() {
    let mut unit = full_with_old_copy();
    unit.break_places(vec![0]);
    unit.delete(0).unwrap();
    for _ in 0..20 {
        unit.start();
        assert!(is_empty(&unit, 0));
    }

    let mut unit = full_with_old_copy();
    unit.break_places(vec![0]);
    unit.fail_after(6, Fault::Error);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    assert!(is_empty(&unit, 0));
    let shown = [1, 2, 3].map(|number| name(&unit, number));
    assert_eq!(shown, ["B", "C", "D"]);
}

/// A deletion that cannot remove the old copy keeps the new one, because the old
/// version would come back otherwise.
#[test]
fn a_deletion_keeps_the_newest_copy_over_an_old_one_in_a_dead_place() {
    let mut unit = full_with_old_copy();
    unit.kill_places(vec![0]);
    for _ in 0..3 {
        assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
        assert_eq!(name(&unit, 0), "New");
        unit.start();
        let shown = [0, 1, 2, 3].map(|number| name(&unit, number));
        assert_eq!(shown, ["New", "B", "C", "D"]);
    }
    unit.kill_places(Vec::new());
    unit.delete(0).unwrap();
    assert!(is_empty(&unit, 0));
}

/// The old copy reads as invalid after the failed erase, and comes back at a later start.
#[test]
fn a_deletion_keeps_the_newest_copy_over_a_weak_old_one() {
    let mut unit = full_with_old_copy();
    let old = unit.place(0).clone();
    unit.break_places(vec![0]);
    unit.refuse_programs(vec![0]);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    assert!(StoredCopy::read(unit.place(0)).is_none());
    assert_eq!(name(&unit, 0), "New");
    unit.start_as(&[(0, &old)]);
    assert!(StoredCopy::read(unit.place(0)).is_some());
    assert_eq!(name(&unit, 0), "New");
}

/// Later deletions in the same session, which cannot see the old copy any more. Other
/// projects can still be deleted, and one that works makes room for a deletion mark.
#[test]
fn more_deletions_keep_the_newest_copy_over_a_weak_old_one() {
    let mut unit = full_with_old_copy();
    let old = unit.place(0).clone();
    unit.break_places(vec![0]);
    unit.refuse_programs(vec![0]);
    for _ in 0..3 {
        assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
        assert!(StoredCopy::read(unit.place(0)).is_none());
        assert_eq!(name(&unit, 0), "New");
    }
    unit.delete_partly((0, None), 4).unwrap();
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));

    let mut repaired = unit.clone();
    repaired.break_places(Vec::new());
    repaired.refuse_programs(Vec::new());
    repaired.delete(0).unwrap();
    assert!(is_empty(&repaired, 0));

    assert_eq!(unit.delete(1), Err(DeleteError::NotErased));
    assert!(is_empty(&unit, 1));
    assert_eq!(name(&unit, 0), "New");
    unit.delete(0).unwrap();
    unit.start_as(&[(0, &old)]);
    assert!(StoredCopy::read(unit.place(0)).is_some());
    let shown = [2, 3].map(|number| name(&unit, number));
    assert_eq!(shown, ["C", "D"]);
    assert!(is_empty(&unit, 0));
}

/// A deletion that fails at the only copy of the project can be repeated.
#[test]
fn failed_erase_of_the_newest_copy_is_repeated() {
    let mut unit = with_projects(&[(0, "A"), (1, "B"), (2, "C"), (3, "D")]);
    unit.kill_places(vec![0, 4]);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    assert_eq!(name(&unit, 0), "A");
    unit.kill_places(vec![4]);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    assert!(is_empty(&unit, 0));
}

/// A newest copy that can come back after a write that has succeeded. Its header cannot
/// be read, so only the store knows its number.
#[test]
fn unreadable_newest_copy_loses_to_a_later_write() {
    let projects = [
        (0, "A1"),
        (1, "B"),
        (2, "C"),
        (3, "D"),
        (0, "A2"),
        (1, "B2"),
    ];
    let mut unit = with_projects(&projects);
    let old = unit.place(4).clone();
    unit.break_places(vec![1, 4]);
    unit.refuse_programs(vec![1, 4]);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    assert_eq!(unit.delete(2), Err(DeleteError::NotErased));
    assert!(StoredCopy::read(unit.place(4)).is_none());

    let mut deleted = unit.clone();
    deleted.delete(0).unwrap();
    deleted.start_as(&[(4, &old)]);
    assert!(StoredCopy::read(deleted.place(4)).is_some());
    assert!(is_empty(&deleted, 0));

    unit.save(0, &named("New")).unwrap();
    unit.start_as(&[(4, &old)]);
    assert!(StoredCopy::read(unit.place(4)).is_some());
    assert_eq!(name(&unit, 0), "New");
}

/// An unconfirmed newest copy that can come back confirmed. An older copy of the same project
/// can still be read, with a number that is 1 lower.
#[test]
fn unreadable_unconfirmed_copy_loses_to_a_later_save() {
    let projects = [(1, "B"), (0, "A1"), (2, "C"), (3, "D"), (1, "B2")];
    let mut unit = with_projects(&projects);
    let mut image = Image::of(&named("A2"));
    image.sequence = 2;
    image.name[..2].copy_from_slice(b"A2");
    let second = image.bytes();
    unit.fail_after(CONFIRMATION, Fault::Error);
    unit.save(0, &named("A2")).unwrap_err();
    unit.read_as(0, &without_page(&second, 1));
    unit.break_places(vec![0]);
    unit.refuse_programs(vec![0]);
    let result = unit.save(3, &named("New D"));
    assert_eq!(result, Err(SaveError::NoGoodPlace));
    assert!(StoredCopy::read(unit.place(0)).is_none());
    assert_eq!(unit.delete(2), Err(DeleteError::NotErased));
    assert!(is_empty(&unit, 2));

    unit.save(0, &named("A3")).unwrap();
    unit.start_as(&[(0, &second)]);
    let copies = [0, 2].map(|place| StoredCopy::read(unit.place(place)).unwrap());
    assert_eq!(copies.map(|copy| copy.sequence()), [2, 3]);
    assert!(copies.iter().all(StoredCopy::is_confirmed));
    assert_eq!(name(&unit, 0), "A3");
}

/// The erases in the place of the old copy fail, and the programs there report a success and
/// change nothing.
#[test]
fn a_deletion_notices_that_zeros_over_an_old_copy_are_ignored() {
    let mut unit = full_with_old_copy();
    let old = unit.place(0).clone();
    unit.break_places(vec![0]);
    unit.ignore_programs(vec![0]);
    assert_eq!(unit.delete(0), Err(DeleteError::NotErased));
    unit.start_as(&[(0, &old)]);
    assert_eq!(name(&unit, 0), "New");
}

/// Returns a damaged copy of a slot in another flash.
fn other_damaged_copy(number: u8, last: u32, project: &Project) -> DamagedCopy {
    let mut unit = Unit::new(1);
    for (place, sequence) in [(0, last - 1), (1, last)] {
        let mut image = Image::of(project);
        (image.slot, image.sequence) = (number, sequence);
        unit.set_place(place, image.bytes());
    }
    for (place, other) in (2..).zip((0..4).filter(|other| *other != number)) {
        let mut image = Image::of(&named("Other"));
        image.slot = other;
        unit.set_place(place, image.bytes());
    }
    unit.start();
    unit.flip(1, 512);
    let writer = (number + 1) % 4;
    match unit.save(writer, &named("New")) {
        Err(SaveError::DamagedCopy(copy)) => copy,
        result => panic!("{result:?}"),
    }
}

#[test]
fn a_damaged_newer_copy_is_replaced_only_with_permission() {
    for is_deletion in [false, true] {
        let mut unit = with_projects(&[(0, "Old A"), (1, "B"), (2, "C"), (3, "D"), (0, "New A")]);
        unit.flip(4, 512);
        unit.store_mut().rescan();
        assert_eq!(name(&unit, 0), "Old A");
        let kept = unit.place(4).clone();
        unit.protect(vec![0, 1, 2, 3, 4]);
        let run = |unit: &mut Unit, replace| {
            if is_deletion {
                match unit.delete_partly((1, replace), usize::MAX) {
                    Err(DeleteError::DamagedCopy(copy)) => Some(copy),
                    result => result.map(|_| None).unwrap(),
                }
            } else {
                let b = named("New B");
                match unit.save_partly((1, replace), &b, usize::MAX) {
                    Err(SaveError::DamagedCopy(copy)) => Some(copy),
                    result => result.map(|_| None).unwrap(),
                }
            }
        };
        let copy = run(&mut unit, None).unwrap();
        assert_eq!(copy.slot(), slot(0));
        let (same_body, other_body) = (named("Other"), typical());
        for (sequence, project) in [(8, &same_body), (2, &other_body)] {
            let other = Some(other_damaged_copy(0, sequence, project));
            assert_eq!(run(&mut unit, other), Some(copy));
            assert_eq!(unit.place(4), &kept);
        }
        let equal = other_damaged_copy(0, 2, &same_body);
        assert_eq!(equal, copy, "only the body tells the last value apart");
        unit.protect(vec![0, 1, 2, 3]);
        assert_eq!(run(&mut unit, Some(copy)), None);
        unit.start();
        assert_eq!(name(&unit, 0), "Old A");
        if is_deletion {
            assert!(is_empty(&unit, 1));
        } else {
            assert_eq!(name(&unit, 1), "New B");
        }
    }
}

#[test]
fn two_kept_copies_are_named_in_the_order_of_their_places() {
    let mut unit = Unit::new(1);
    for (place, number, sequence) in [(0, 2, 1), (1, 1, 2), (2, 2, 2), (3, 1, 1), (4, 0, 1)] {
        let mut image = Image::of(&named("A"));
        (image.slot, image.sequence) = (number, sequence);
        unit.set_place(place, image.bytes());
    }
    unit.start();
    unit.flip(1, 512);
    unit.flip(2, 512);
    unit.store_mut().rescan();
    let d = named("D");
    let blocking = |unit: &mut Unit, number| match unit.save(number, &d) {
        Err(SaveError::DamagedCopy(copy)) => copy,
        result => panic!("{result:?}"),
    };
    let copy = blocking(&mut unit, 3);
    assert_eq!(copy.slot(), slot(1));
    unit.protect(vec![0, 2, 3, 4]);
    unit.save_partly((3, Some(copy)), &d, usize::MAX).unwrap();
    assert_eq!(blocking(&mut unit, 0).slot(), slot(2));
}

#[test]
fn cleaning_is_repeated() {
    let mut unit = Unit::new(1);
    unit.save_partly((0, None), &named("A"), 2).unwrap();
    assert_eq!(unit.erased(), [0]);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.erased(), [0, 0, 1, 2, 3, 4, 0]);
}

/// A header that cannot be read at first, and that reads as valid once the cleaning has
/// begun.
#[test]
fn a_header_that_becomes_valid_during_a_cleaning_is_kept() {
    for writes in 1..=5 {
        let mut unit = with_projects(&[(0, "A")]);
        let mut image = Image::of(&named("B"));
        (image.slot, image.name[0]) = (1, b'B');
        unit.start();
        unit.protect(vec![0, 4]);
        unit.set_place_after(writes, 4, image.bytes());
        unit.save(0, &named("New A")).unwrap();
        assert_eq!([0, 1].map(|number| name(&unit, number)), ["New A", "B"]);
    }
}

#[test]
fn failed_cleaning_is_repeated() {
    let mut unit = Unit::new(1);
    unit.fail_after(7, Fault::Error);
    unit.save(0, &named("A")).unwrap();
    assert_eq!(unit.erased(), [0, 1, 2, 3, 4, 0]);
    unit.save(0, &named("B")).unwrap();
    assert_eq!(unit.erased()[6..], [1, 2, 3, 4, 1]);
    unit.save(0, &named("C")).unwrap();
    assert_eq!(unit.erased()[11..], [2]);
}

#[test]
fn cleaning_follows_a_failed_save() {
    for write in [HEADER - 1, HEADER, CONFIRMATION] {
        let mut unit = with_projects(&[(0, "A")]);
        unit.fail_after(write, Fault::Error);
        unit.save(0, &named("B")).unwrap_err();
        unit.set_place(1, Box::new([0xff; PLACE_BYTES]));
        let erases = unit.erased().len();
        unit.save(0, &named("B")).unwrap();
        assert_eq!(unit.erased()[erases..], [1, 2, 3, 4, 2]);
    }
}

#[test]
fn place_with_one_bad_sector_is_not_used_again() {
    let project = largest();
    for sector in 0..4 {
        let mut unit = with_projects(&[(0, "A")]);
        unit.break_sector(1, sector);
        assert_eq!(unit.save(0, &project), Err(SaveError::Flash));
        assert_eq!(name(&unit, 0), "A");
        unit.save(0, &project).unwrap();
        assert_same(&unit.load(0).unwrap(), &project);
        assert_eq!(unit.erased().last(), Some(&2));
    }
}

/// Places full of zeros show whether a save erases every sector that it needs.
#[test]
fn a_save_erases_every_sector_that_its_body_needs() {
    for sectors in [1, 2] {
        for after in [1, 256] {
            let length = sectors * SECTOR_BYTES + after - 512;
            let project = with_length(length);
            let mut unit = Unit::new(1);
            for place in 0..5 {
                unit.set_place(place, Box::new([0; PLACE_BYTES]));
            }
            unit.save(0, &project).unwrap();
            assert_eq!(body_of(unit.place(0)).len(), length);
            assert_same(&unit.load(0).unwrap(), &project);
        }
    }
}

/// Two interruptions can lose a project. The test shows the present result.
#[test]
fn gap_other_save_loses_project() {
    let mut unit = with_projects(&[(0, "First")]);
    unit.fail_after(CONFIRMATION, Fault::Cut);
    unit.save(0, &named("Second")).unwrap_err();
    let mut image = Image::of(&named("Second"));
    image.sequence = 2;
    image.name[..6].copy_from_slice(b"Second");
    let complete = image.bytes();
    let invalid = without_page(&complete, 1);
    unit.start_as(&[(1, &invalid)]);
    unit.fail_after(2 * (PLACES - 2) + ZEROS, Fault::Cut);
    unit.save(0, &named("Third")).unwrap_err();
    unit.start_as(&[(1, &complete)]);
    assert_eq!(name(&unit, 0), "Second");
    unit.save(1, &named("B")).unwrap();
    assert_eq!(unit.erased().last(), Some(&0));
    let mut blank = complete;
    blank[..512].fill(0);
    unit.start_as(&[(1, &blank)]);
    assert!(is_empty(&unit, 0));
}

/// Two interruptions can bring an old version back. The test shows the present
/// result.
#[test]
fn gap_old_version_returns() {
    let mut unit = Unit::new(1);
    let complete = |sequence, name: &str| {
        let mut image = Image::of(&named(name));
        image.sequence = sequence;
        image.name[..name.len()].copy_from_slice(name.as_bytes());
        image.bytes()
    };
    let (first, third) = (complete(1, "First"), complete(3, "Third"));
    let [no_first, no_third] = [&first, &third].map(|bytes| without_page(bytes, 1));
    unit.fail_after(2 * PLACES + CONFIRMATION, Fault::Error);
    unit.save(0, &named("First")).unwrap_err();
    unit.read_as(0, &no_first);
    unit.save(0, &named("Second")).unwrap();
    unit.fail_after(CONFIRMATION, Fault::Error);
    unit.save(0, &named("Third")).unwrap_err();
    unit.read_as(2, &third);
    unit.save(1, &named("B")).unwrap();
    assert_eq!(unit.erased().last(), Some(&1));
    unit.start_as(&[(0, &first), (2, &no_third)]);
    assert_eq!(name(&unit, 0), "First");
}

/// A header that cannot be read for a time, during a save or a deletion of its slot in the same
/// session or after a start. Its copy is older than the new one when it can be read again.
#[test]
fn an_unreadable_header_does_not_come_back_after_a_save() {
    for (has_start, is_deletion) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut unit = with_projects(&[(0, "First"), (0, "Second"), (2, "C"), (2, "New C")]);
        unit.flip(1, 0);
        if has_start {
            unit.start();
        }
        if is_deletion {
            unit.delete(0).unwrap();
        } else {
            unit.save(0, &named("Third")).unwrap();
        }
        if !has_start {
            unit.flip(1, 0);
        }
        unit.start();
        if is_deletion {
            assert!(is_empty(&unit, 0));
        } else {
            assert_eq!(name(&unit, 0), "Third");
        }
        assert_eq!(name(&unit, 2), "New C");
    }
}

/// A save that is dropped before its last check, so that the store has never read its header.
/// The header then cannot be read, and its place takes neither an erase nor zeros.
#[test]
fn a_dropped_copy_in_a_dead_place_does_not_share_its_number() {
    let mut unit = with_projects(&[(0, "First")]);
    let has_confirmed_copy =
        |unit: &Unit| StoredCopy::read(unit.place(1)).is_some_and(|copy| copy.is_confirmed());
    let dropped = (1..100).find_map(|steps| {
        let mut unit = unit.clone();
        let progress = unit.save_partly((0, None), &named("Second"), steps);
        assert_eq!(progress.unwrap(), Progress::Working);
        has_confirmed_copy(&unit).then_some(unit)
    });
    unit = dropped.unwrap();
    unit.flip(1, 0);
    unit.kill_places(vec![1]);
    unit.save(0, &named("Third")).unwrap_err();
    unit.save(0, &named("Third")).unwrap();
    assert_eq!(name(&unit, 0), "Third");
    unit.flip(1, 0);
    unit.start();
    assert!(has_confirmed_copy(&unit));
    assert_eq!(name(&unit, 0), "Third");
}

/// A place whose erase fails for good after an interruption, and a save that is dropped
/// right after it.
#[test]
fn a_drop_after_a_failed_erase_keeps_the_saved_version() {
    let mut unit = with_projects(&[(0, "First")]);
    unit.fail_after(CONFIRMATION, Fault::Cut);
    unit.save(0, &named("Second")).unwrap_err();
    let mut image = Image::of(&named("Second"));
    image.sequence = 2;
    image.name[..6].copy_from_slice(b"Second");
    let complete = image.bytes();
    unit.start_as(&[(1, &without_page(&complete, 1))]);
    unit.break_places(vec![1]);
    let steps = 1 + (PLACES - 2) + 1;
    unit.save_partly((0, None), &named("Third"), steps).unwrap();
    assert_eq!(unit.erased().last(), Some(&1));
    unit.start_as(&[(1, &complete)]);
    assert_eq!(name(&unit, 0), "First");
    unit.save(1, &named("B")).unwrap();
    for _ in 0..20 {
        unit.start();
        assert_eq!(name(&unit, 0), "First");
    }
}

/// Zeros that do not hold, over a copy whose confirmation is weak, and a save that is
/// dropped at any step.
#[test]
fn a_drop_after_zeros_that_do_not_hold_keeps_a_version() {
    let mut unit = with_projects(&[(0, "First")]);
    unit.fail_after(CONFIRMATION, Fault::Cut);
    unit.save(0, &named("Second")).unwrap_err();
    let mut image = Image::of(&named("Second"));
    image.sequence = 2;
    image.name[..6].copy_from_slice(b"Second");
    let complete = image.bytes();
    unit.start_as(&[(1, &without_page(&complete, 1))]);
    unit.weaken_zeros(vec![1]);
    for steps in 0.. {
        let mut unit = unit.clone();
        let third = unit.save_partly((0, None), &named("Third"), steps);
        let has_written = unit.place(1)[..256] != without_page(&complete, 1)[..256];
        unit.start_as(&[(1, &complete)]);
        let shown = name(&unit, 0);
        assert!(["First", "Second", "Third"].contains(&&*shown), "{shown}");
        assert!(!has_written || shown != "Second", "{steps}");
        unit.save(1, &named("B")).unwrap();
        for page in [0, 1] {
            unit.start_as(&[(1, &without_page(&complete, page))]);
            let shown = name(&unit, 0);
            assert!(["First", "Second", "Third"].contains(&&*shown), "{shown}");
        }
        if third.unwrap() == Progress::Done {
            break;
        }
    }
}
