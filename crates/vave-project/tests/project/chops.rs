use vave_engine::chops::{Chop, Chops};
use vave_mod::{PatchChange, PatchError, Place};
use vave_project::{LoadFault, Project, SaveError};
use vave_seq::TrackIndex;

use crate::{
    codes::section,
    flash::Unit,
    modules::{FILTER, KIT, SAMPLER},
    projects::{add_module, change, fill_chops, insert, set_chop},
    raw::{load, stored},
};

fn with_sampler() -> Project {
    let mut project = Project::new();
    add_module(&mut project, 1, Place::Instrument, &SAMPLER);
    project
}

#[test]
fn chops_have_their_bytes() {
    let mut project = with_sampler();
    let whole = section(&project, 0x21);
    set_chop(
        &mut project,
        1,
        2,
        Chop::new(5, 0x01_0203, 0x04_0506).unwrap(),
    );
    set_chop(&mut project, 1, 15, Chop::new(63, 0, 256).unwrap());
    let expected = [2, 5, 3, 2, 1, 6, 5, 4, 15, 63, 0, 0, 0, 0, 1, 0];
    assert_eq!(section(&project, 0x25), expected);
    assert_eq!(section(&project, 0x21), whole);
}

#[test]
fn a_load_replaces_every_chop() {
    let mut open = with_sampler();
    fill_chops(&mut open, 1);
    fill_chops(&mut open, 3);
    let mut stored_project = with_sampler();
    let chop = Chop::new(1, 2, 3000).unwrap();
    set_chop(&mut stored_project, 1, 4, chop);
    let loaded = crate::raw::load_over(&open, &stored(&stored_project)).unwrap();
    let mut expected = Chops::new();
    expected.set(4, Some(chop)).unwrap();
    assert_eq!(loaded.chops()[1], expected);
    assert_eq!(loaded.chops()[3], Chops::new());
}

#[test]
fn a_new_instrument_empties_the_chops_of_its_track() {
    for module in [None, Some(&KIT), Some(&SAMPLER)] {
        let mut project = with_sampler();
        fill_chops(&mut project, 1);
        fill_chops(&mut project, 0);
        let full = project.chops()[1].clone();
        add_module(&mut project, 1, insert(0), &FILTER);
        assert_eq!(project.chops()[1], full);
        change(
            &mut project,
            1,
            PatchChange::Module(Place::Instrument, module),
        );
        assert_eq!(project.chops()[1], Chops::new());
        assert_eq!(project.chops()[0], full);
    }
}

#[test]
fn a_refused_module_leaves_the_chops() {
    let mut project = with_sampler();
    fill_chops(&mut project, 1);
    let before = project.chops().clone();
    let track = TrackIndex::new(1).unwrap();
    for place in [insert(0), Place::NoteEffects] {
        let result = project.change_patch(track, &PatchChange::Module(place, Some(&KIT)));
        assert_eq!(result, Err(PatchError::ModuleTooLarge));
        assert_eq!(project.chops(), &before);
    }
}

#[test]
fn a_changed_chop_is_saved_again() {
    let mut unit = Unit::new(1);
    let mut project = with_sampler();
    unit.save(0, &project).unwrap();
    let writes = unit.writes();
    unit.save(0, &project).unwrap();
    assert_eq!(unit.writes(), writes);
    set_chop(&mut project, 1, 0, Chop::new(0, 0, 256).unwrap());
    unit.save(0, &project).unwrap();
    assert!(unit.writes() > writes);
    assert_eq!(unit.load(0).unwrap().chops(), project.chops());
}

#[test]
fn chops_without_a_sampler_are_refused_before_a_write() {
    let mut project = Project::new();
    fill_chops(&mut project, 0);
    let error = load(&stored(&project)).unwrap_err();
    assert_eq!(error.fault(), LoadFault::RefusedChops);
    assert!(error.to_string().starts_with("chops without a sampler"));
    let mut unit = Unit::new(1);
    assert_eq!(unit.save(0, &project), Err(SaveError::Refused(error)));
    assert_eq!(unit.writes(), 0);
}
