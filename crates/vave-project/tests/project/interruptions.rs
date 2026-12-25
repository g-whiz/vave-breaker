use vave_project::{
    DeleteError, FlashPlace, PLACES, Progress, Project, ProjectName, SaveError, SlotContent,
    StoredCopy,
};

use crate::{
    flash::{Fault, Unit, slot},
    projects::{largest, typical},
    random::Random,
    raw::Image,
    stores::named,
};

const FAULTS: [Fault; 5] = [
    Fault::CutBefore,
    Fault::Cut,
    Fault::CutAfter,
    Fault::Error,
    Fault::WrongBit,
];

/// More steps than any save takes, with both checks, the cleaning, and the zeros.
const STEPS: usize = 210;

fn with_name(mut project: Project, name: &str) -> Project {
    project.set_name(ProjectName::new(name).unwrap());
    project
}

/// What a slot shows: the name of a project that loads, or `None` when it is empty.
fn shown(unit: &Unit, number: u8) -> Option<String> {
    if unit.store().slot(slot(number)).content() == SlotContent::Empty {
        return None;
    }
    let project = unit.load(number).unwrap();
    Some(project.name().as_str().to_owned())
}

/// Returns the places with the newest copy of each project, which no write in slot 0
/// may touch. A deletion may erase the copies of its own project.
fn needed(unit: &Unit, is_deletion: bool) -> Vec<u8> {
    let copies: Vec<_> = FlashPlace::all()
        .filter_map(|place| {
            Some((
                place.number(),
                StoredCopy::read(unit.place(place.number()))?,
            ))
        })
        .collect();
    let newest = (u8::from(is_deletion)..4).filter_map(|number| {
        let own = copies
            .iter()
            .filter(|(_, copy)| copy.slot() == slot(number));
        own.max_by_key(|(_, copy)| copy.sequence())
    });
    newest.map(|(place, _)| *place).collect()
}

/// Saves projects in the slots from 0, one of them in several versions.
fn prepared(count: u8, seed: u32) -> Unit {
    let mut unit = Unit::new(seed);
    for number in 0..count {
        for name in ["Older", "Old"] {
            unit.save(number, &named(name)).unwrap();
        }
    }
    unit
}

/// Makes a save, or a deletion without a project, and returns whether it ended.
fn write(unit: &mut Unit, project: Option<&Project>, steps: usize) -> Result<bool, &'static str> {
    let progress = if let Some(project) = project {
        let result = unit.save_partly((0, None), project, steps);
        result.map_err(|error| match error {
            SaveError::Flash | SaveError::Verify | SaveError::NoGoodPlace => "fault",
            error => panic!("{error}"),
        })
    } else {
        let result = unit.delete_partly((0, None), steps);
        result.map_err(|error| match error {
            DeleteError::Flash | DeleteError::Verify => "fault",
            DeleteError::NotErased if unit.is_off() => "fault",
            error => panic!("{error}"),
        })
    };
    progress.map(|progress| progress == Progress::Done)
}

/// Checks that slot 0 shows the new version at each start, or one of two versions if the
/// write did not end, that the other slots are as before, and that the next save ends all
/// doubt.
fn check_after(mut unit: Unit, count: u8, new: Option<&str>, is_done: bool) {
    unit.clear_fault();
    unit.protect(Vec::new());
    let old = (count > 0).then_some("Old");
    for _ in 0..4 {
        unit.start();
        let project = shown(&unit, 0);
        let project = project.as_deref();
        let is_old = !is_done && project == old;
        assert!(project == new || is_old, "{project:?}, done: {is_done}");
        for number in 1..4 {
            let expected = (number < count).then_some("Old");
            assert_eq!(shown(&unit, number).as_deref(), expected);
        }
    }
    unit.start();
    unit.save(0, &named("Next")).unwrap();
    for _ in 0..4 {
        unit.start();
        assert_eq!(shown(&unit, 0).as_deref(), Some("Next"));
    }
}

/// The numbers of projects before a fault: none, one, and the most.
const COUNTS: [u8; 3] = [0, 1, 4];

/// The first seeds, which also place a fault in each page of the body.
const BODY_SEEDS: u32 = 4;

/// Places each fault in each write. With the later seeds, that leaves out the pages of
/// the body, which all go the same way.
fn check_every_fault(
    project: Option<&Project>,
    counts: &[u8],
    faults: &[Fault],
    seeds: core::ops::Range<u32>,
) {
    let new = project.map(|project| project.name().as_str().to_owned());
    for seed in seeds {
        for count in counts.iter().copied() {
            let body = body_writes(project, count, seed);
            for fault in faults.iter().copied() {
                for number in 0.. {
                    if seed >= BODY_SEEDS && body.contains(&number) {
                        continue;
                    }
                    let mut unit = prepared(count, seed);
                    if seed % 2 == 1 {
                        unit.start();
                    }
                    unit.protect(needed(&unit, project.is_none()));
                    let first = unit.writes();
                    unit.fail_after(number, fault);
                    let is_done = write(&mut unit, project, usize::MAX);
                    if unit.writes() <= first + number {
                        assert_eq!(is_done, Ok(true));
                        assert!(number > 0, "no write had a fault");
                        break;
                    }
                    let is_done = is_done == Ok(true);
                    if is_done {
                        assert_eq!(shown(&unit, 0), new, "{fault:?} at {number}");
                    }
                    check_after(unit, count, new.as_deref(), is_done);
                }
            }
        }
    }
}

/// Returns the numbers of the writes to the body in a save after the start of
/// [`check_every_fault`].
fn body_writes(project: Option<&Project>, count: u8, seed: u32) -> Vec<usize> {
    let mut unit = prepared(count, seed);
    if seed % 2 == 1 {
        unit.start();
    }
    let (first, body) = (unit.writes(), unit.body_writes().len());
    write(&mut unit, project, usize::MAX).unwrap();
    let body = unit.body_writes()[body..].iter();
    body.map(|write| write - first).collect()
}

fn check_every_drop(project: Option<&Project>) {
    let new = project.map(|project| project.name().as_str().to_owned());
    for count in [0, 1, 4] {
        for steps in 0.. {
            let mut unit = prepared(count, 1);
            unit.start();
            unit.protect(needed(&unit, project.is_none()));
            let is_done = write(&mut unit, project, steps).unwrap();
            check_after(unit, count, new.as_deref(), is_done);
            if is_done {
                break;
            }
            assert!(steps < STEPS, "a write needs too many steps");
        }
    }
}

#[test]
fn a_fault_in_a_save_leaves_the_old_or_the_new_version() {
    let project = with_name(typical(), "New");
    check_every_fault(Some(&project), &COUNTS, &FAULTS, 0..2);
}

#[test]
fn a_fault_in_a_deletion_leaves_the_project_or_deletes_it() {
    check_every_fault(None, &COUNTS, &FAULTS, 0..2);
}

macro_rules! many_faults {
    ($($name:ident: $check:expr;)*) => {
        $(
            #[test]
            #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
            fn $name() {
                $check;
            }
        )*
    };
}

many_faults! {
    many_saves_with_a_cut_before_a_write: many_saves(Fault::CutBefore);
    many_saves_with_a_cut_in_a_write: many_saves(Fault::Cut);
    many_saves_with_a_cut_after_a_write: many_saves(Fault::CutAfter);
    many_saves_with_an_error: many_saves(Fault::Error);
    many_saves_with_a_wrong_bit: many_saves(Fault::WrongBit);
    many_deletions_without_a_project: many_deletions(0);
    many_deletions_with_one_project: many_deletions(1);
    many_deletions_with_four_projects: many_deletions(4);
}

fn many_saves(fault: Fault) {
    let project = with_name(largest(), "New");
    check_every_fault(Some(&project), &COUNTS, &[fault], 0..60);
}

fn many_deletions(count: u8) {
    check_every_fault(None, &[count], &FAULTS, 0..600);
}

#[test]
fn a_dropped_save_leaves_the_old_or_the_new_version() {
    check_every_drop(Some(&with_name(typical(), "New")));
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn a_dropped_save_of_the_largest_project_leaves_the_old_or_the_new_version() {
    check_every_drop(Some(&with_name(largest(), "New")));
}

#[test]
fn a_dropped_deletion_leaves_the_project_or_deletes_it() {
    check_every_drop(None);
}

/// Makes one cut, and then saves, deletions, and starts of all projects. Each slot
/// shows what was last saved, or the version of the write that was cut.
fn check_one_cut(seed: u32) {
    let random = &mut Random::new(seed);
    let mut unit = Unit::new(seed);
    let mut versions = [None, None, None, None];
    let mut interrupted: Option<(u8, Option<String>)> = None;
    let cut = random.place(60);
    for round in 0..40 {
        if round > 3 && unit.fault().is_none() {
            let fault = random.item(&FAULTS);
            unit.fail_after(cut, fault);
        }
        let number = random.byte_below(4);
        let new = random.chance(70).then(|| format!("V{round}"));
        let writes = |unit: &Unit| {
            let fault = unit.fault();
            fault.is_some_and(|after| unit.writes() > after)
        };
        let was_faulty = writes(&unit);
        let is_done = if let Some(name) = &new {
            unit.save(number, &named(name)).is_ok()
        } else {
            let result = unit.delete_partly((number, None), usize::MAX);
            result == Ok(Progress::Done)
        };
        if is_done {
            versions[usize::from(number)] = new;
            if interrupted
                .as_ref()
                .is_some_and(|(slot, _)| *slot == number)
            {
                interrupted = None;
            }
        } else {
            assert!(
                !was_faulty && writes(&unit),
                "a write fails without a fault"
            );
            interrupted = Some((number, new));
        }
        if unit.is_off() || random.chance(40) {
            unit.start();
        }
        for (number, version) in (0..).zip(&versions) {
            let shown = shown(&unit, number);
            let is_interrupted = interrupted.as_ref();
            let is_interrupted =
                is_interrupted.is_some_and(|(slot, new)| *slot == number && *new == shown);
            assert!(
                shown == *version || is_interrupted,
                "seed {seed}, round {round}, slot {number}: {shown:?}, not {version:?}"
            );
        }
    }
}

#[test]
fn one_cut_among_many_writes_loses_no_project() {
    (0..200).for_each(check_one_cut);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn one_cut_among_many_writes_loses_no_project_with_many_seeds() {
    (200..100_000).for_each(check_one_cut);
}

/// Cuts two saves in turn, with bits that keep their value after each cut.
#[test]
fn a_second_cut_leaves_one_of_the_versions() {
    for seed in 0..4 {
        for (first, second) in (0..10).flat_map(|first| (0..10).map(move |second| (first, second)))
        {
            let mut unit = prepared(4, seed);
            for (number, name) in [(first, "First"), (second, "Second")] {
                unit.fail_after(number, Fault::Cut);
                let _is_done = write(&mut unit, Some(&named(name)), usize::MAX);
                unit.start_as(&[]);
            }
            unit.clear_fault();
            let project = shown(&unit, 0).unwrap();
            assert!(["Old", "First", "Second"].contains(&project.as_str()));
        }
    }
}

#[test]
fn a_check_and_a_load_agree_on_random_content() {
    let random = &mut Random::new(7);
    for seed in 0..300 {
        let mut unit = Unit::new(seed);
        for place in 0..u8::try_from(PLACES).unwrap() {
            let mut image = Image::of(&named("A"));
            image.slot = random.byte_below(4);
            image.sequence = 1 + random.below(3);
            image.version = 1 + u16::from(random.byte_below(5) == 0);
            image.name[0] = random.byte();
            if random.chance(20) {
                image.body.clear();
            }
            let mut bytes = image.bytes();
            for byte in [0, 256, 512] {
                bytes[byte] ^= u8::from(random.chance(25));
            }
            if random.chance(80) {
                unit.set_place(place, bytes);
            }
        }
        unit.start();
        for number in 0..4 {
            let result = unit.load(number);
            let is_ready = matches!(
                unit.store().slot(slot(number)).content(),
                SlotContent::Ready(_)
            );
            assert!(is_ready || result.is_err());
        }
    }
}
