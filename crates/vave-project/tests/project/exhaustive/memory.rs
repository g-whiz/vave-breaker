use core::cell::RefCell;
use std::{
    collections::HashMap,
    sync::{LazyLock, RwLock},
};

use vave_mod::Patch;
use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PageIndex, ProjectFlash, SaveStart,
    SectorIndex, Store,
};

use super::{
    copies::{BLANK, bytes_of, project},
    flash::Flash,
    state::{Contents, Label},
};
use crate::{flash::slot, modules::CATALOGUE};

/// The memories of the store, each as it is after a look at blank flash.
#[derive(Default)]
pub(super) struct Memories {
    pub(super) stores: Vec<Store<Current>>,
    /// The slot and the sequence number of each old copy that a store remembers.
    pub(super) notes: Vec<Vec<(u8, u8)>>,
    pub(super) numbers: HashMap<Store<Current>, usize>,
}

pub(super) static MEMORIES: LazyLock<RwLock<Memories>> = LazyLock::new(RwLock::default);

/// What the store of this thread sees.
enum View {
    /// A flash that is always blank, whatever is written.
    Blank,
    Contents(Contents),
    Run(Flash),
}

thread_local! {
    static VIEW: RefCell<View> = const { RefCell::new(View::Blank) };
}

/// The flash that this thread uses at present. It has no content of its own, so
/// a store of it is only what the store remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Current;

pub(super) fn use_blank() {
    VIEW.set(View::Blank);
}

pub(super) fn use_contents(contents: Contents) {
    VIEW.set(View::Contents(contents));
}

pub(super) fn use_run(flash: Flash) {
    VIEW.set(View::Run(flash));
}

/// Looks at the flash of the present run.
pub(super) fn in_run<T>(look: impl FnOnce(&mut Flash) -> T) -> T {
    VIEW.with_borrow_mut(|view| match view {
        View::Run(flash) => look(flash),
        View::Blank | View::Contents(_) => panic!("no run"),
    })
}

/// Ends the present run and returns its flash.
pub(super) fn end_run() -> Flash {
    match VIEW.replace(View::Blank) {
        View::Run(flash) => flash,
        View::Blank | View::Contents(_) => panic!("no run"),
    }
}

impl ProjectFlash for Current {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        VIEW.with_borrow(|view| match view {
            View::Blank => &BLANK,
            View::Contents(contents) => {
                contents[usize::from(place.number())].map_or(&BLANK, bytes_of)
            }
            View::Run(flash) => flash.bytes(place),
        })
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        VIEW.with_borrow_mut(|view| match view {
            View::Blank => Ok(()),
            View::Contents(_) => Err(FlashError::new()),
            View::Run(flash) => flash.erase(place, sector),
        })
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        VIEW.with_borrow_mut(|view| match view {
            View::Blank => Ok(()),
            View::Contents(_) => Err(FlashError::new()),
            View::Run(flash) => flash.program(place, page, bytes),
        })
    }
}

pub(super) fn memory_of(mut store: Store<Current>) -> usize {
    use_blank();
    store.rescan();
    if let Some(number) = MEMORIES.read().unwrap().numbers.get(&store) {
        return *number;
    }
    let mut memories = MEMORIES.write().unwrap();
    let next = memories.stores.len();
    let number = *memories.numbers.entry(store.clone()).or_insert(next);
    if number == next {
        memories.notes.push(notes_in(&store));
        memories.stores.push(store);
    }
    number
}

/// Returns the slot and the sequence number of each old copy that a store remembers
/// after a look at blank flash. Only its debug text shows them.
fn notes_in(store: &Store<Current>) -> Vec<(u8, u8)> {
    let text = format!("{store:?}");
    let notes = text.split("(ProjectSlot(").skip(1).map(|note| {
        let (slot, rest) = note.split_once("), ").expect("a slot without a number");
        let (sequence, _) = rest.split_once(')').expect("a note without an end");
        (slot.parse().unwrap(), sequence.parse().unwrap())
    });
    notes.collect()
}

/// Returns the slot and the sequence number of each old copy that the store with this
/// number remembers.
pub(super) fn notes_of(memory: usize) -> Vec<(u8, u8)> {
    MEMORIES.read().unwrap().notes[memory].clone()
}

/// Begins a save of another project and drops it. This removes what the store
/// remembers of its last write, which matters only to a save of the same project. The
/// search has none, so the states with and without it behave alike.
pub(super) fn forget_last_write(store: &mut Store<Current>) {
    use_blank();
    let mut scratch = Patch::new();
    let project = project(Label::New);
    let save = store.save(slot(0), None, project, &CATALOGUE, &mut scratch);
    let save = save.unwrap();
    let SaveStart::Writing(mut save) = save else {
        panic!("the project has changed");
    };
    for _ in 0..2 {
        save.step().unwrap();
    }
}

pub(super) fn store_with(memory: usize) -> Store<Current> {
    MEMORIES.read().unwrap().stores[memory].clone()
}
