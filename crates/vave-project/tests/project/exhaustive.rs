//! Drives the real store through every state that saves, deletions, starts, and
//! faults can reach.
//!
//! A state holds for each flash place what a write has left there, and which
//! parts of it read as valid at present. The bytes that the store sees follow
//! from that. The search knows no rule of the store: it only compares what the
//! store shows with what it has reported as saved.

mod copies;
mod flash;
mod follow;
mod memory;
mod run;
mod seen;
mod state;

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::{sync::Mutex, thread};

use vave_mod::Patch;
use vave_project::{PLACES, PROJECTS, SlotContent, Store};

use self::{
    copies::name,
    follow::expand,
    memory::{Current, memory_of, store_with, use_blank, use_contents},
    seen::{Report, Seen},
    state::{Copy, Label, Part, State},
};
use crate::flash::slot;

/// What a search covers.
#[derive(Clone, Copy, Debug)]
struct Search {
    /// The project slots in use. They have one more flash place than their number,
    /// and the other slots fill the other places.
    slots: u8,
    /// Whether one erase or program may be cut or fail.
    has_interruption: bool,
    /// Whether every erase in one place fails from some state on.
    has_bad_place: bool,
    /// Whether one part of one sound copy may become unreliable.
    has_damage: bool,
    /// The largest number of operations in a sequence, which are the saves, the
    /// deletions, the starts, and the faults that hit between them.
    operations: usize,
    /// The largest number of states, before the test gives up.
    states: usize,
}

/// Visits every state within the limits, and returns their number. The search begins
/// with empty slots, or with a project in each slot if it uses all 4.
fn search(search: Search) -> usize {
    let is_full = search.slots == u8::try_from(PROJECTS).unwrap();
    let mut contents = [None; PLACES];
    for number in 0..u8::try_from(PROJECTS).unwrap() {
        let place = usize::from(number) + usize::from(!is_full);
        contents[place] = (is_full || number >= search.slots).then_some(Copy {
            slot: number,
            sequence: 1,
            label: Label::Kept,
            is_mark: false,
            header: Part::Solid,
            confirmation: Part::Solid,
            body: Part::Solid,
        });
    }
    let start = State {
        contents,
        may_be_empty: core::array::from_fn(|number| !is_full && number < usize::from(search.slots)),
        memory: memory_of(blank_store(), &contents),
        is_spent: false,
        damaged: None,
        bad_place: None,
    };
    let seen = Seen::new();
    let start = start.normal(search.slots).key();
    seen.add(start, start);
    let (mut level, mut count) = (vec![start], 1);
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let has_failed = AtomicBool::new(false);
    let mut operations = 0;
    while !level.is_empty() {
        let next_chunk = AtomicUsize::new(0);
        let next_level = Mutex::new(Vec::new());
        thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    let mut scratch = Patch::new();
                    let mut found = Vec::new();
                    while let Some(chunk) = level
                        .chunks(64)
                        .nth(next_chunk.fetch_add(1, Ordering::Relaxed))
                        && !has_failed.load(Ordering::Relaxed)
                    {
                        for key in chunk {
                            let state = State::from_key(*key);
                            let mut guard = Report {
                                seen: &seen,
                                key: *key,
                                has_failed: &has_failed,
                                is_finished: false,
                            };
                            check(search, &state);
                            if operations < search.operations {
                                expand(search, state, &mut scratch, &mut |after| {
                                    let after = after.normal(search.slots).key();
                                    if seen.add(after, *key) {
                                        found.push(after);
                                    }
                                });
                            }
                            guard.is_finished = true;
                        }
                    }
                    next_level.lock().unwrap().append(&mut found);
                });
            }
        });
        level = next_level.into_inner().unwrap();
        count += level.len();
        operations += 1;
        println!("{operations} operations, {count} states");
        assert!(
            count <= search.states,
            "more states than the limit: {count}"
        );
    }
    count
}

/// Returns the store after a start with blank flash.
fn blank_store() -> Store<Current> {
    use_blank();
    Store::scan(Current)
}

fn check(search: Search, state: &State) {
    let mut store = store_with(state.memory);
    use_contents(state.contents);
    store.rescan();
    for number in 0..u8::try_from(PROJECTS).unwrap() {
        if let Some(fault) = fault(search, state, &store, number) {
            panic!("slot {number}: {fault}");
        }
    }
}

/// Returns what is wrong with a slot, whose copy may be damaged.
fn fault(
    search: Search,
    state: &State,
    store: &Store<Current>,
    number: u8,
) -> Option<&'static str> {
    let can_be_empty = state.may_be_empty[usize::from(number)];
    if search.has_damage && state.damaged == Some(number) {
        return None;
    }
    match store.slot(slot(number)).content() {
        SlotContent::Ready(Some(shown)) => {
            let is_kept = shown == name(Label::Kept);
            (!is_kept).then_some("an older version or a deleted project comes back")
        }
        SlotContent::Ready(None) => Some("a name is wrong"),
        SlotContent::Empty => (!can_be_empty).then_some("a project is lost"),
        SlotContent::Damaged(_) => (!can_be_empty).then_some("a project is damaged"),
    }
}

const NOTHING: Search = Search {
    slots: 2,
    has_interruption: false,
    has_bad_place: false,
    has_damage: false,
    operations: usize::MAX,
    states: 200_000_000,
};

const INTERRUPTION: Search = Search {
    has_interruption: true,
    ..NOTHING
};

const DAMAGE: Search = Search {
    has_damage: true,
    ..NOTHING
};

const BAD_PLACE: Search = Search {
    has_bad_place: true,
    ..NOTHING
};

const BAD_PLACE_AND_INTERRUPTION: Search = Search {
    has_interruption: true,
    ..BAD_PLACE
};

macro_rules! searches {
    ($($(#[$attribute:meta])* $name:ident: $slots:literal, $search:expr;)*) => {
        $(
            #[test]
            $(#[$attribute])*
            fn $name() {
                let count = search(Search { slots: $slots, ..$search });
                println!("{count} states");
            }
        )*
    };
}

searches! {
    one_slot_with_an_interruption: 1, INTERRUPTION;
    one_slot_with_damage: 1, DAMAGE;
    one_slot_with_a_bad_place_and_an_interruption: 1, BAD_PLACE_AND_INTERRUPTION;
    two_slots_without_a_fault: 2, NOTHING;
    #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
    two_slots_with_an_interruption: 2, INTERRUPTION;
    #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
    two_slots_with_damage: 2, DAMAGE;
    #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
    two_slots_with_a_bad_place: 2, BAD_PLACE;
    #[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
    two_slots_with_a_bad_place_and_an_interruption: 2, BAD_PLACE_AND_INTERRUPTION;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_three_slots_with_an_interruption: 3, INTERRUPTION;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_three_slots_with_damage: 3, DAMAGE;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_three_slots_with_a_bad_place: 3, BAD_PLACE;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_three_slots_with_a_bad_place_and_an_interruption: 3, BAD_PLACE_AND_INTERRUPTION;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_four_slots_with_an_interruption: 4, INTERRUPTION;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_four_slots_with_damage: 4, DAMAGE;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_four_slots_with_a_bad_place: 4, BAD_PLACE;
    #[ignore = "takes long, and a recipe of its own runs it"]
    large_four_slots_with_a_bad_place_and_an_interruption: 4, Search { operations: 8, ..BAD_PLACE_AND_INTERRUPTION };
}
