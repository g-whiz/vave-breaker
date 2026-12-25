use vave_mod::Patch;
use vave_project::{DamagedCopy, DeleteError, PLACES, Progress, SaveError, SaveStart};

use super::{
    Search,
    copies::project,
    flash::{Flash, Script},
    memory::{end_run, forget_last_write, in_run, memory_of, store_with, use_run},
    state::{Copy, Label, Part, State},
};
use crate::{flash::slot, modules::CATALOGUE};

/// What a run asks of the store.
#[derive(Clone, Copy, Debug)]
pub(super) struct Request {
    pub(super) slot: u8,
    pub(super) is_deletion: bool,
    pub(super) replace: Option<DamagedCopy>,
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Done,
    Dropped,
    Failed,
    /// A deletion could not remove an old copy, and has said so.
    NotErased,
    /// This damaged copy is in the way.
    Blocked(DamagedCopy),
}

/// Runs one save or deletion with the choices of the script, and returns the state
/// after it.
pub(super) fn run(
    search: Search,
    state: State,
    request: Request,
    script: &mut Script,
    cuts: &mut Vec<State>,
    scratch: &mut Patch,
) -> (State, End) {
    let mut store = store_with(state.memory);
    use_run(Flash {
        search,
        state,
        script: core::mem::take(script),
        cuts: core::mem::take(cuts),
        slot: request.slot,
        is_mark: request.is_deletion,
        writes: 0,
        have_zeros_failed: false,
        has_failed_erase: [false; PLACES],
        zeroed: [false; PLACES],
    });
    let (target, replace) = (slot(request.slot), request.replace);
    let end = if request.is_deletion {
        store
            .delete(target, replace)
            .map_or(End::Done, |mut delete| {
                drive(|| match delete.step() {
                    Ok(Progress::Working) => None,
                    Ok(Progress::Done) => Some(End::Done),
                    Err(DeleteError::DamagedCopy(copy)) => Some(End::Blocked(copy)),
                    Err(DeleteError::NotErased) => Some(End::NotErased),
                    Err(_) => Some(End::Failed),
                })
            })
    } else {
        let save = store
            .save(target, replace, project(Label::New), &CATALOGUE, scratch)
            .unwrap();
        let SaveStart::Writing(mut save) = save else {
            panic!("the project has changed");
        };
        drive(|| match save.step() {
            Ok(Progress::Working) => None,
            Ok(Progress::Done) => Some(End::Done),
            Err(SaveError::DamagedCopy(copy)) => Some(End::Blocked(copy)),
            Err(SaveError::Flash | SaveError::Verify | SaveError::NoGoodPlace) => Some(End::Failed),
            Err(error) => panic!("a save ends with {error:?}"),
        })
    };
    let (mut after, has_written, have_zeros_failed) = in_run(|flash| {
        let has_written = flash.writes > 0;
        (flash.state, has_written, flash.have_zeros_failed)
    });
    if end == End::Done && has_written {
        let has_mark = |copy: &Copy| copy.slot == request.slot && copy.is_mark;
        let is_repeated = if request.is_deletion {
            store.delete(target, replace).is_none()
                || !after.contents.iter().flatten().any(has_mark)
        } else {
            let save = store.save(target, replace, project(Label::New), &CATALOGUE, scratch);
            matches!(save, Ok(SaveStart::AlreadySaved))
        };
        assert!(is_repeated, "a write is repeated");
    }
    let flash = end_run();
    (*script, *cuts) = (flash.script, flash.cuts);
    if end == End::Done && !request.is_deletion {
        forget_last_write(&mut store);
    }
    after.memory = memory_of(store);
    assert!(end != End::NotErased || have_zeros_failed, "a false alarm");
    let has_fault = state.bad_place.is_some() || after.is_spent != state.is_spent;
    assert!(
        end != End::Failed || has_fault,
        "a write fails without a fault"
    );
    (after, end)
}

/// Makes the steps of a save or a deletion until it ends or is dropped. A drop after a
/// page of the body leaves the same as a drop before it, so it is left out.
pub(super) fn drive(mut step: impl FnMut() -> Option<End>) -> End {
    loop {
        let look = || in_run(|flash| (flash.writes, flash.state.contents));
        let (writes, contents) = look();
        if let Some(end) = step() {
            return end;
        }
        let (writes_after, contents_after) = look();
        let has_only_body =
            |copy: &Option<Copy>| copy.is_some_and(|copy| copy.header == Part::Absent);
        let is_body_written =
            contents != contents_after && contents_after.iter().any(has_only_body);
        if writes_after > writes && !is_body_written && in_run(|flash| flash.script.choose(2)) == 1
        {
            return End::Dropped;
        }
    }
}

/// Returns the state after a run, with the labels that follow from its
/// end.
///
/// A completed write ends the doubt about a damaged slot. The one exception is an old copy
/// whose header cannot be read at that time. The store does not know its number, so the copy
/// can come back with a number that is not lower than the new one.
pub(super) fn settle(
    before: &State,
    mut after: State,
    request: Request,
    end: Option<End>,
) -> State {
    let may_be_empty = &mut after.may_be_empty[usize::from(request.slot)];
    let copies = || {
        let own = move |copy: &&Copy| copy.slot == request.slot;
        [&before.contents, &after.contents].map(|contents| contents.iter().flatten().filter(own))
    };
    if end == Some(End::Done) {
        *may_be_empty = request.is_deletion;
        let [_, mut own] = copies();
        let can_come_back = own.any(|copy| copy.header == Part::Weak { is_valid: false });
        if after.damaged == Some(request.slot) && !can_come_back {
            after.damaged = None;
        }
    } else if request.is_deletion {
        let is_kept =
            |copy: &Copy| copy.label != Label::Old && !copy.is_mark && copy.header == Part::Solid;
        let [was_there, is_there] = copies().map(|mut own| own.any(is_kept));
        let mut marks = copies().into_iter().flatten().filter(|copy| copy.is_mark);
        let is_marked = marks.any(|copy| copy.label == Label::New);
        *may_be_empty |= is_marked || was_there && !is_there;
    }
    for copy in after.contents.iter_mut().flatten() {
        if copy.slot != request.slot {
            continue;
        }
        copy.label = match (copy.label, end) {
            (Label::New, Some(End::Done)) => Label::Kept,
            (_, Some(End::Done)) => Label::Old,
            (Label::New, _) => Label::Kept,
            (label, _) => label,
        };
    }
    after
}
