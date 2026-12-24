use vave_mod::{Interpolation, LaneIndex, Modulator, ModulatorKind, PatchChange, Place, Scope};
use vave_project::Project;
use vave_seq::{Changed, Edit, EditError, History, HistoryError, LaneSettings, Other, PhantomStep};

use crate::{
    compare::assert_same,
    projects::{change, clip, note, slot, step, typical},
    raw::{load_over, stored},
};

/// A project with a step that can be undone and one that can be redone.
fn with_steps() -> (Project, History) {
    let (mut project, mut history) = (typical(), History::new());
    for number in 0..2 {
        let edit = Edit::Note(clip(3, 3), note(number, 60));
        project.edit_song_in(&mut history, &edit).unwrap();
        history.end_step(project.song());
    }
    project.undo(&mut history, Other::value).unwrap();
    (project, history)
}

#[test]
fn a_project_takes_steps_back_and_does_them_again() {
    let old = typical();
    let (mut project, mut history) = with_steps();
    let changed = Some(Changed::Clip(clip(3, 3)));
    assert_eq!(project.undo(&mut history, Other::value), changed);
    assert_same(&project, &old);
    assert_eq!(project.undo(&mut history, Other::value), None);
    let notes = |project: &Project| project.song().clip(clip(3, 3)).notes().count();
    for count in 1..=2 {
        assert_eq!(project.redo(&mut history, Other::value), changed);
        assert_eq!(notes(&project), notes(&old) + count);
    }
    assert_eq!(project.redo(&mut history, Other::value), None);
}

#[test]
fn the_values_of_the_caller_pass_through_the_project() {
    let (mut project, mut history) = (Project::new(), History::new());
    history
        .record(project.song(), Other::new(5, [1; 12]))
        .unwrap();
    let mut present = [2; 12];
    let changed = project.undo(&mut history, |other| {
        core::mem::replace(&mut present, other.value())
    });
    assert_eq!((changed, present), (Some(Changed::Other(5)), [1; 12]));
    project.redo(&mut history, |other| {
        core::mem::replace(&mut present, other.value())
    });
    assert_eq!(present, [2; 12]);
}

#[test]
fn a_refused_edit_leaves_the_project_and_the_history() {
    let (mut project, mut history) = with_steps();
    let before = project.clone();
    let index = LaneIndex::new(0).unwrap();
    let no_lane = Edit::Value(clip(3, 3), index, step(0), None);
    let refused = project.edit_song_in(&mut history, &no_lane);
    assert_eq!(refused, Err(HistoryError::Edit(EditError::NoLane)));
    assert_same(&project, &before);
    assert!(project.redo(&mut history, Other::value).is_some());
}

#[test]
fn an_undo_brings_back_no_lane_of_a_parameter_that_was_missing() {
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    let add = PatchChange::Slot(slot(0), Some(lfo));
    let mut other = Project::new();
    change(&mut other, 2, add);
    let rate = other.patches()[2]
        .parameter(Place::Slot(slot(0)), 1)
        .unwrap();
    let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
    let index = LaneIndex::new(0).unwrap();
    let lane = Edit::Lane(clip(2, 0), index, Some(settings));

    let (mut project, mut history) = (Project::new(), History::new());
    change(&mut project, 1, add);
    let refused = Err(EditError::NoParameter);
    assert_eq!(project.edit_song(&lane), refused);
    let refused = refused.map_err(HistoryError::Edit);
    assert_eq!(project.edit_song_in(&mut history, &lane), refused);
    assert_same(&project, &{
        let mut project = Project::new();
        change(&mut project, 1, add);
        project
    });

    change(&mut project, 2, add);
    assert_eq!(project.undo(&mut history, Other::value), None);
    project.edit_song_in(&mut history, &lane).unwrap();
    let remove = Edit::Lane(clip(2, 0), index, None);
    history.end_step(project.song());
    project.edit_song_in(&mut history, &remove).unwrap();
    change(&mut project, 2, PatchChange::Slot(slot(1), Some(lfo)));
    assert!(project.undo(&mut history, Other::value).is_some());
    assert!(project.song().clip(clip(2, 0)).lane(index).is_some());
}

type Make<'a> = &'a dyn Fn(&mut Project);

#[test]
fn what_goes_past_the_history_empties_it() {
    let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    let add = PatchChange::Slot(slot(0), Some(lfo));
    let mut project = Project::new();
    change(&mut project, 2, add);
    let rate = project.patches()[2]
        .parameter(Place::Slot(slot(0)), 1)
        .unwrap();
    let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
    let lane = Edit::Lane(clip(2, 0), LaneIndex::new(0).unwrap(), Some(settings));
    let bytes = stored(&typical());
    let cases: [(bool, Make<'_>); 4] = [
        (true, &|project| change(project, 1, add)),
        (false, &|project| {
            change(project, 2, PatchChange::Slot(slot(0), None));
        }),
        (false, &|project| {
            project.edit_song(&Edit::Seed(99)).unwrap();
        }),
        (false, &|project| {
            *project = load_over(project, &bytes).unwrap();
        }),
    ];
    for (case, (is_kept, make)) in cases.into_iter().enumerate() {
        let (mut project, mut history) = (project.clone(), History::new());
        project.edit_song_in(&mut history, &lane).unwrap();
        make(&mut project);
        let before = project.clone();
        let changed = project.undo(&mut history, Other::value);
        assert_eq!(changed.is_some(), is_kept, "{case}");
        if !is_kept {
            assert_same(&project, &before);
        }
    }
}
