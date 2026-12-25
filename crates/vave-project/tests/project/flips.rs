use core::cell::{Cell, OnceCell};

use vave_mod::Patch;
use vave_project::{
    FlashError, FlashPlace, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex, Progress, Project,
    ProjectFlash, SECTOR_BYTES, SaveError, SaveStart, SectorIndex, Store,
};

use crate::{
    compare::assert_same,
    flash::slot,
    modules::CATALOGUE,
    projects::typical,
    raw::{BODY, Bytes, body_of, stored},
};

/// What the test can see and change while a save owns the flash.
#[derive(Debug, Default)]
struct Control {
    /// The number of writes so far.
    writes: Cell<usize>,
    /// The byte in the first place whose lowest bit reads wrong from now on.
    flip: Cell<Option<usize>>,
}

struct Flash<'a> {
    places: Vec<Bytes>,
    /// The first place after the bit has changed.
    flipped: OnceCell<Bytes>,
    control: &'a Control,
}

impl Flash<'_> {
    fn write(&mut self, place: FlashPlace, start: usize, bytes: &[u8]) {
        if let Some(byte) = self.control.flip.take() {
            self.places[0][byte] ^= 1;
            self.flipped.take();
        }
        self.places[usize::from(place.number())][start..][..bytes.len()].copy_from_slice(bytes);
        self.control.writes.set(self.control.writes.get() + 1);
    }
}

impl ProjectFlash for Flash<'_> {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        let bytes = &self.places[usize::from(place.number())];
        match self.control.flip.get() {
            Some(byte) if place.number() == 0 => self.flipped.get_or_init(|| {
                let mut bytes = bytes.clone();
                bytes[byte] ^= 1;
                bytes
            }),
            _ => bytes,
        }
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        let start = usize::from(sector.number()) * SECTOR_BYTES;
        self.write(place, start, &[0xff; SECTOR_BYTES]);
        Ok(())
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        self.write(place, usize::from(page.number()) * PAGE_BYTES, bytes);
        Ok(())
    }
}

fn empty_store(control: &Control) -> Store<Flash<'_>> {
    let flash = Flash {
        places: vec![Box::new([0xff; PLACE_BYTES]); PLACES],
        flipped: OnceCell::new(),
        control,
    };
    Store::scan(flash)
}

/// Saves a project in the first place, and calls `after` with the number of steps after
/// each one.
fn save(
    store: &mut Store<Flash<'_>>,
    project: &Project,
    mut after: impl FnMut(usize),
) -> Result<(), SaveError> {
    let mut scratch = Patch::new();
    let start = store.save(slot(0), None, project, &CATALOGUE, &mut scratch)?;
    let SaveStart::Writing(mut save) = start else {
        panic!("the flash is empty")
    };
    for number in 1.. {
        if save.step()? == Progress::Done {
            break;
        }
        after(number);
    }
    Ok(())
}

/// Returns the steps of a save after the last write of the body, each with the number of
/// writes that are left.
fn last_steps(project: &Project) -> Vec<(usize, usize)> {
    let control = Control::default();
    let mut store = empty_store(&control);
    let mut writes = Vec::new();
    let after = |number| writes.push((number, control.writes.get()));
    save(&mut store, project, after).unwrap();
    let all = control.writes.get();
    let left = writes
        .into_iter()
        .map(|(number, writes)| (number, all - writes));
    left.filter(|(_, left)| *left <= 2).collect()
}

/// The checks go on over several steps, and a bit can change after they have read it.
#[test]
fn a_save_is_done_only_with_a_sound_copy() {
    let project = typical();
    let end = BODY + body_of(&stored(&project)).len();
    let (mut verified, mut done) = (0, 0);
    for (step, left) in last_steps(&project) {
        let headers = (0..BODY).step_by(8);
        for byte in headers.chain((BODY..end).step_by(211)) {
            let is_written_later = match left {
                2 => byte < BODY,
                1 => (PAGE_BYTES..BODY).contains(&byte),
                _ => false,
            };
            if is_written_later {
                continue;
            }
            let control = Control::default();
            let mut store = empty_store(&control);
            let result = save(&mut store, &project, |number| {
                if number == step {
                    control.flip.set(Some(byte));
                }
            });
            if result == Err(SaveError::Verify) {
                verified += 1;
                continue;
            }
            assert_eq!(result, Ok(()), "step {step}, byte {byte}");
            let store = Store::scan(store.into_flash());
            let state = store.slot(slot(0));
            assert!(!state.is_interrupted(), "step {step}, byte {byte}");
            let (mut loaded, mut scratch) = (Project::new(), Patch::new());
            store
                .load(slot(0), &CATALOGUE, &mut scratch, &mut loaded)
                .unwrap();
            assert_same(&loaded, &project);
            done += 1;
        }
    }
    assert!(verified > 250 && done < 150, "{verified}, {done}");
}
