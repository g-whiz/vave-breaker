use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use vave_mod::Patch;
use vave_project::PLACES;

use super::{
    Search, blank_store,
    flash::Script,
    memory::{memory_of, store_with, use_contents},
    run::{End, Request, run, settle},
    state::{Contents, Copy, Part, State},
};

/// Calls `emit` with every state that can follow.
pub(super) fn expand(
    search: Search,
    state: State,
    scratch: &mut Patch,
    emit: &mut dyn FnMut(State),
) {
    let mut restart = |state: State| {
        let mut readings = vec![state.contents];
        for place in 0..PLACES {
            let Some(copy) = state.contents[place] else {
                continue;
            };
            let others = readings.iter().flat_map(|contents| {
                copy.readings().map(|reading| {
                    let mut contents = *contents;
                    contents[place] = Some(reading);
                    contents
                })
            });
            readings = others.collect();
        }
        for contents in readings {
            emit(State {
                contents,
                memory: fresh_memory(&contents),
                ..state
            });
        }
    };
    restart(state);

    let mut cuts = Vec::new();
    let mut ends = Vec::new();
    for number in 0..search.slots {
        for is_deletion in [false, true] {
            let mut replacements = vec![None];
            while let Some(replace) = replacements.pop() {
                let request = Request {
                    slot: number,
                    is_deletion,
                    replace,
                };
                let mut script = Script::default();
                loop {
                    let (after, end) = run(search, state, request, &mut script, &mut cuts, scratch);
                    let cut = |cut| settle(&state, cut, request, None);
                    cuts.drain(..).map(cut).for_each(&mut restart);
                    if let End::Blocked(blocking) = end {
                        let can_be_kept =
                            search.has_damage || search.has_interruption && search.has_bad_place;
                        assert!(can_be_kept, "no copy can be in the way");
                        assert_ne!(replace, Some(blocking), "a yes has no effect");
                        if replace.is_none() {
                            replacements.push(Some(blocking));
                        }
                    }
                    check_kept(search, &state, &after, request);
                    ends.push(settle(&state, after, request, Some(end)));
                    if !script.advance() {
                        break;
                    }
                }
            }
        }
    }
    ends.into_iter().for_each(&mut *emit);

    if search.has_damage && !state.is_spent {
        for place in 0..PLACES {
            damage(search, state, place, emit);
        }
    }
    if search.has_bad_place && state.bad_place.is_none() {
        for place in 0..=search.slots {
            emit(State {
                bad_place: Some(place),
                ..state
            });
        }
    }
}

/// Returns the number of the memory after a start.
fn fresh_memory(contents: &Contents) -> usize {
    static FRESH: LazyLock<Mutex<HashMap<[bool; PLACES], usize>>> = LazyLock::new(Mutex::default);
    let valid = contents.map(|copy| copy.is_some_and(|copy| copy.header.is_valid()));
    let mut fresh = FRESH.lock().unwrap();
    *fresh
        .entry(valid)
        .or_insert_with(|| memory_of(blank_store(), contents))
}

/// Makes each part of a sound copy unreliable in turn. The store has read its header
/// before.
pub(super) fn damage(search: Search, state: State, place: usize, emit: &mut dyn FnMut(State)) {
    let Some(copy) = state.contents[place].filter(|copy| copy.slot < search.slots) else {
        return;
    };
    let parts = [
        Copy {
            header: copy.header.weaken(false),
            ..copy
        },
        Copy {
            confirmation: copy.confirmation.weaken(false),
            ..copy
        },
        Copy {
            body: copy.body.weaken(false),
            ..copy
        },
    ];
    let parts = if copy.is_mark {
        &parts[..2]
    } else {
        &parts[..]
    };
    let mut store = store_with(state.memory);
    use_contents(state.contents);
    store.rescan();
    for damaged in parts {
        let mut after = state;
        after.contents[place] = Some(*damaged);
        after.is_spent = true;
        after.damaged = Some(copy.slot);
        after.memory = memory_of(store.clone(), &after.contents);
        emit(after);
    }
}

/// Checks that no write takes the newest version of another slot, whose body is
/// damaged, without a yes.
pub(super) fn check_kept(search: Search, before: &State, after: &State, request: Request) {
    let Some(damaged) = before.damaged.filter(|_| search.has_damage) else {
        return;
    };
    if damaged == request.slot
        || request
            .replace
            .is_some_and(|copy| copy.slot().number() == damaged)
    {
        return;
    }
    let of_slot = |(_, copy): &(usize, &Copy)| copy.slot == damaged;
    let copies = before.contents.iter().enumerate();
    let copies = copies.filter_map(|(place, copy)| Some((place, copy.as_ref()?)));
    let newest = copies
        .filter(of_slot)
        .max_by_key(|(place, copy)| (copy.sequence, PLACES - place));
    if let Some((place, copy)) = newest
        && [copy.header, copy.confirmation] == [Part::Solid; 2]
        && copy.body != Part::Solid
    {
        let after = after.contents[place];
        assert_eq!(
            after,
            Some(*copy),
            "a damaged copy is overwritten without a yes"
        );
    }
}
