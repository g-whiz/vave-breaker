use core::cell::{Cell, OnceCell, RefCell};

use vave_mod::Patch;
use vave_project::{
    DamagedCopy, DeleteError, FlashError, FlashPlace, LoadError, PAGE_BYTES, PLACE_BYTES, PLACES,
    PageIndex, Progress, Project, ProjectFlash, ProjectSlot, SECTOR_BYTES, SaveError, SaveStart,
    SectorIndex, Store,
};

use crate::{modules::CATALOGUE, random::Random, raw::Bytes};

/// The writes of a save of a small project after the cleaning, by their number. The
/// cleaning makes two writes for each place.
pub(crate) const ZEROS: usize = 0;
pub(crate) const HEADER: usize = 3;
pub(crate) const CONFIRMATION: usize = 4;

/// What goes wrong with a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The power fails before the write, during it, or after it.
    CutBefore,
    Cut,
    CutAfter,
    /// The write reports a failure and leaves weak bits.
    Error,
    /// The write reports success and leaves one wrong bit.
    WrongBit,
}

/// A flash in which bits that an interrupted write has left can change with each
/// start.
#[derive(Clone, Debug)]
pub(crate) struct RamFlash {
    places: Vec<Bytes>,
    /// What a place holds instead, after a change that no write has made.
    changed: Vec<[OnceCell<Bytes>; 4]>,
    /// The bits that read at random.
    weak: Vec<Bytes>,
    is_programmed: Vec<[bool; PLACE_BYTES / PAGE_BYTES]>,
    /// Whether the header page held zeros before an interrupted erase, so that its weak
    /// bits know nothing of an earlier header.
    has_noise: [bool; PLACES],
    has_failed_erase: [bool; PLACES],
    /// The place whose header the last write has made invalid.
    zeroed: Option<u8>,
    /// The places that nothing may erase.
    protected: RefCell<Vec<u8>>,
    /// The places in which each erase fails.
    bad: RefCell<Vec<u8>>,
    /// The places in which each write fails and changes nothing.
    dead: RefCell<Vec<u8>>,
    /// The places in which each program changes nothing, and whether it reports that.
    read_only: RefCell<Vec<(u8, bool)>>,
    /// The places in which every erase reports a success and changes nothing.
    unerasable: RefCell<Vec<u8>>,
    /// The places in which the zeros over a header leave weak bits, although they report a
    /// success and read back as zeros until the next start.
    fading: RefCell<Vec<u8>>,
    /// The sector in which each erase fails.
    bad_sector: Cell<Option<(u8, u8)>>,
    /// What a place holds after a number of writes.
    later: RefCell<Option<(usize, u8, Bytes)>>,
    /// The fault of the write after this many others.
    fault: Cell<Option<(usize, Fault)>>,
    writes: usize,
    /// The numbers of the writes to the body.
    body_writes: Vec<usize>,
    erased: Vec<u8>,
    is_off: bool,
    random: Random,
}

impl RamFlash {
    fn new(seed: u32) -> Self {
        Self {
            places: vec![Box::new([0xff; PLACE_BYTES]); PLACES],
            changed: vec![Default::default(); PLACES],
            weak: vec![Box::new([0; PLACE_BYTES]); PLACES],
            is_programmed: vec![[false; PLACE_BYTES / PAGE_BYTES]; PLACES],
            has_noise: [false; PLACES],
            has_failed_erase: [false; PLACES],
            zeroed: None,
            protected: RefCell::default(),
            bad: RefCell::default(),
            dead: RefCell::default(),
            read_only: RefCell::default(),
            unerasable: RefCell::default(),
            fading: RefCell::default(),
            bad_sector: Cell::default(),
            later: RefCell::default(),
            fault: Cell::new(None),
            writes: 0,
            body_writes: Vec::new(),
            erased: Vec::new(),
            is_off: false,
            random: Random::new(seed),
        }
    }

    pub(crate) fn place(&self, place: u8) -> &Bytes {
        let place = usize::from(place);
        let changed = self.changed[place].iter().rev().find_map(OnceCell::get);
        changed.unwrap_or(&self.places[place])
    }

    /// Replaces a whole place. Until the next write or start, that is possible 4 times.
    pub(crate) fn set_place(&self, place: u8, bytes: Bytes) {
        let mut changes = self.changed[usize::from(place)].iter();
        let next = changes.find(|change| change.get().is_none());
        next.expect("too many changes").set(bytes).unwrap();
    }

    /// Takes over the changes that no write has made.
    fn settle(&mut self) {
        for (place, changed) in self.changed.iter_mut().enumerate() {
            for bytes in changed.iter_mut().filter_map(OnceCell::take) {
                self.places[place] = bytes;
                self.is_programmed[place] = [true; PLACE_BYTES / PAGE_BYTES];
            }
        }
    }

    /// Switches the power on, with new values of the weak bits.
    fn start(&mut self) {
        self.settle();
        self.is_off = false;
        for (bytes, weak) in self.places.iter_mut().zip(&self.weak) {
            for (byte, weak) in bytes.iter_mut().zip(weak.iter()) {
                if *weak != 0 {
                    *byte = *byte & !weak | self.random.byte() & weak;
                }
            }
        }
    }

    /// Returns the weak bits of a place to what `earlier` held, except where they are
    /// noise.
    fn read_as(&self, place: u8, earlier: &Bytes) {
        let mut bytes = self.place(place).clone();
        let noise = if self.has_noise[usize::from(place)] {
            PAGE_BYTES
        } else {
            0
        };
        let weak = self.weak[usize::from(place)].iter();
        for ((byte, weak), earlier) in bytes.iter_mut().zip(weak).zip(earlier.iter()).skip(noise) {
            *byte = *byte & !weak | earlier & weak;
        }
        self.set_place(place, bytes);
    }

    fn write(
        &mut self,
        place: FlashPlace,
        start: usize,
        new: &[u8],
        is_bad: bool,
    ) -> Result<(), FlashError> {
        let result = self.write_now(place, start, new, is_bad);
        let writes = self.writes;
        let later = self.later.get_mut();
        if let Some((_, place, bytes)) = later.take_if(|(after, ..)| *after <= writes) {
            self.set_place(place, bytes);
        }
        result
    }

    fn write_now(
        &mut self,
        place: FlashPlace,
        start: usize,
        new: &[u8],
        is_bad: bool,
    ) -> Result<(), FlashError> {
        if self.is_off {
            return Err(FlashError::new());
        }
        self.settle();
        let number = self.writes;
        self.writes += 1;
        if self.dead.borrow().contains(&place.number()) {
            return Err(FlashError::new());
        }
        let fault = self.fault.get().filter(|(after, _)| *after == number);
        let fault = fault.map(|(_, fault)| fault);
        let place = usize::from(place.number());
        let bytes = &mut self.places[place][start..][..new.len()];
        let weak = &mut self.weak[place][start..][..new.len()];
        match fault {
            Some(Fault::CutBefore) => {
                self.is_off = true;
                return Err(FlashError::new());
            }
            None if !is_bad => {
                bytes.copy_from_slice(new);
                weak.fill(0);
                return Ok(());
            }
            Some(Fault::CutAfter | Fault::WrongBit) => {
                bytes.copy_from_slice(new);
                weak.fill(0);
                if fault == Some(Fault::WrongBit) {
                    bytes[0] ^= 1;
                    return Ok(());
                }
                self.is_off = true;
            }
            None | Some(Fault::Cut | Fault::Error) => {
                for ((byte, weak), new) in bytes.iter_mut().zip(weak).zip(new) {
                    *weak |= *byte ^ new;
                    *byte = *byte & !*weak | self.random.byte() & *weak;
                }
                self.is_off = fault == Some(Fault::Cut);
            }
        }
        Err(FlashError::new())
    }
}

impl ProjectFlash for RamFlash {
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
        self.place(place.number())
    }

    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
        let (place_number, sector) = (place.number(), usize::from(sector.number()));
        assert!(
            !self.protected.borrow().contains(&place_number),
            "the store erases place {place_number}, which a project needs"
        );
        assert!(
            sector > 0 || self.zeroed == Some(place_number),
            "the header of place {place_number} is valid before its erase"
        );
        self.erased.push(place_number);
        if self.unerasable.borrow().contains(&place_number) {
            self.settle();
            self.writes += 1;
            self.has_failed_erase[usize::from(place_number)] = true;
            return Ok(());
        }
        let is_bad = self.bad.borrow().contains(&place_number)
            || self.bad_sector.get() == Some((place_number, sector.try_into().unwrap()));
        let start = sector * SECTOR_BYTES;
        let place_index = usize::from(place_number);
        let is_zeroed = self.places[place_index][..PAGE_BYTES] == [0; PAGE_BYTES];
        let result = self.write(place, start, &[0xff; SECTOR_BYTES], is_bad);
        let place = place_index;
        if sector == 0 {
            self.has_noise[place] = is_zeroed && result.is_err();
        }
        self.has_failed_erase[place] = result.is_err();
        if result.is_ok() {
            let pages = SECTOR_BYTES / PAGE_BYTES;
            self.is_programmed[place][sector * pages..][..pages].fill(false);
        }
        result
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError> {
        let (number, page) = (usize::from(place.number()), usize::from(page.number()));
        let is_zeros = bytes == &[0; PAGE_BYTES];
        let is_invalidation = is_zeros && (page == 0 || page == 1 && self.has_failed_erase[number]);
        self.zeroed = (is_zeros && page == 0).then_some(place.number());
        self.settle();
        let read_only = self
            .read_only
            .borrow()
            .iter()
            .copied()
            .find(|(number, _)| *number == place.number());
        if let Some((_, is_reported)) = read_only {
            self.writes += 1;
            return if is_reported {
                Err(FlashError::new())
            } else {
                Ok(())
            };
        }
        let is_second = core::mem::replace(&mut self.is_programmed[number][page], true);
        assert!(
            !is_second || is_invalidation,
            "page {page} is programmed twice"
        );
        if page > 1 {
            self.body_writes.push(self.writes);
        }
        let start = page * PAGE_BYTES;
        let mut new = *bytes;
        for (new, old) in new.iter_mut().zip(&self.places[number][start..]) {
            *new &= old;
        }
        let earlier: [u8; PAGE_BYTES] = *self.places[number][start..].first_chunk().unwrap();
        let result = self.write(place, start, &new, false);
        if is_invalidation && self.fading.borrow().contains(&place.number()) {
            for (weak, earlier) in self.weak[number][start..].iter_mut().zip(earlier) {
                *weak |= earlier;
            }
        }
        result
    }
}

pub(crate) fn slot(number: u8) -> ProjectSlot {
    ProjectSlot::new(number).unwrap()
}

/// A store with a simulated flash.
#[derive(Clone)]
pub(crate) struct Unit(Option<Store<RamFlash>>);

impl Unit {
    pub(crate) fn new(seed: u32) -> Self {
        Self(Some(Store::scan(RamFlash::new(seed))))
    }

    pub(crate) fn store(&self) -> &Store<RamFlash> {
        self.0.as_ref().unwrap()
    }

    pub(crate) fn store_mut(&mut self) -> &mut Store<RamFlash> {
        self.0.as_mut().unwrap()
    }

    pub(crate) fn flash(&self) -> &RamFlash {
        self.store().flash()
    }

    fn switch_on(&mut self, start: impl FnOnce(&mut RamFlash)) {
        let mut flash = self.0.take().unwrap().into_flash();
        start(&mut flash);
        self.0 = Some(Store::scan(flash));
    }

    /// Switches the power off and on, with new values of the weak bits.
    pub(crate) fn start(&mut self) {
        self.switch_on(RamFlash::start);
    }

    /// Switches the power off and on, and returns the weak bits of the given places
    /// to what `earlier` held.
    pub(crate) fn start_as(&mut self, earlier: &[(u8, &Bytes)]) {
        self.switch_on(|flash| {
            flash.settle();
            flash.is_off = false;
            for (place, bytes) in earlier {
                flash.read_as(*place, bytes);
            }
        });
    }

    /// Does the same without a start, so that the store keeps what it remembers.
    pub(crate) fn read_as(&self, place: u8, earlier: &Bytes) {
        self.flash().read_as(place, earlier);
    }

    pub(crate) fn place(&self, place: u8) -> &Bytes {
        self.flash().place(place)
    }

    pub(crate) fn set_place(&self, place: u8, bytes: Bytes) {
        self.flash().set_place(place, bytes);
    }

    pub(crate) fn flip(&self, place: u8, byte: usize) {
        let mut bytes = self.place(place).clone();
        bytes[byte] ^= 1;
        self.set_place(place, bytes);
    }

    /// Lets the test fail when the store erases one of these places.
    pub(crate) fn protect(&self, places: Vec<u8>) {
        self.flash().protected.replace(places);
    }

    /// Lets each erase in these places fail.
    pub(crate) fn break_places(&self, places: Vec<u8>) {
        self.flash().bad.replace(places);
    }

    /// Lets each write in these places fail and change nothing.
    pub(crate) fn kill_places(&self, places: Vec<u8>) {
        self.flash().dead.replace(places);
    }

    /// Lets each program in these places fail and change nothing.
    pub(crate) fn refuse_programs(&self, places: Vec<u8>) {
        let places = places.into_iter().map(|place| (place, true)).collect();
        self.flash().read_only.replace(places);
    }

    /// Lets each program in these places report a success and change nothing.
    pub(crate) fn ignore_programs(&self, places: Vec<u8>) {
        let places = places.into_iter().map(|place| (place, false)).collect();
        self.flash().read_only.replace(places);
    }

    /// Lets each erase in these places report a success and change nothing.
    pub(crate) fn ignore_erases(&self, places: Vec<u8>) {
        self.flash().unerasable.replace(places);
    }

    /// Lets the zeros over a header in these places hold only until the next start.
    pub(crate) fn weaken_zeros(&self, places: Vec<u8>) {
        self.flash().fading.replace(places);
    }

    /// Lets each erase of one sector fail.
    pub(crate) fn break_sector(&self, place: u8, sector: u8) {
        self.flash().bad_sector.set(Some((place, sector)));
    }

    /// Replaces a whole place after `writes` more writes.
    pub(crate) fn set_place_after(&self, writes: usize, place: u8, bytes: Bytes) {
        let writes = self.writes() + writes;
        self.flash().later.replace(Some((writes, place, bytes)));
    }

    /// Returns the numbers of the writes to the body since the beginning.
    pub(crate) fn body_writes(&self) -> &[usize] {
        &self.flash().body_writes
    }

    /// Makes the next fault come after `writes` more writes.
    pub(crate) fn fail_after(&self, writes: usize, fault: Fault) {
        let writes = self.writes() + writes;
        self.flash().fault.set(Some((writes, fault)));
    }

    /// Returns the number of the write that has the fault.
    pub(crate) fn fault(&self) -> Option<usize> {
        self.flash().fault.get().map(|(write, _)| write)
    }

    pub(crate) fn clear_fault(&self) {
        self.flash().fault.set(None);
    }

    pub(crate) fn writes(&self) -> usize {
        self.flash().writes
    }

    /// Returns the place of each erase since the beginning.
    pub(crate) fn erased(&self) -> &[u8] {
        &self.flash().erased
    }

    pub(crate) fn is_off(&self) -> bool {
        self.flash().is_off
    }

    /// Makes at most `steps` steps of a save.
    pub(crate) fn save_partly(
        &mut self,
        (number, replace): (u8, Option<DamagedCopy>),
        project: &Project,
        steps: usize,
    ) -> Result<Progress, SaveError> {
        let mut scratch = Patch::new();
        let save =
            self.store_mut()
                .save(slot(number), replace, project, &CATALOGUE, &mut scratch)?;
        let SaveStart::Writing(mut save) = save else {
            return Ok(Progress::Done);
        };
        let mut progress = Progress::Working;
        for _ in 0..steps {
            if progress == Progress::Done {
                break;
            }
            progress = save.step()?;
        }
        Ok(progress)
    }

    pub(crate) fn save(&mut self, number: u8, project: &Project) -> Result<(), SaveError> {
        let progress = self.save_partly((number, None), project, usize::MAX)?;
        assert_eq!(progress, Progress::Done);
        Ok(())
    }

    /// Makes at most `steps` steps of a deletion.
    pub(crate) fn delete_partly(
        &mut self,
        (number, replace): (u8, Option<DamagedCopy>),
        steps: usize,
    ) -> Result<Progress, DeleteError> {
        let Some(mut delete) = self.store_mut().delete(slot(number), replace) else {
            return Ok(Progress::Done);
        };
        let mut progress = Progress::Working;
        for _ in 0..steps {
            if progress == Progress::Done {
                break;
            }
            progress = delete.step()?;
        }
        Ok(progress)
    }

    pub(crate) fn delete(&mut self, number: u8) -> Result<(), DeleteError> {
        let progress = self.delete_partly((number, None), usize::MAX)?;
        assert_eq!(progress, Progress::Done);
        Ok(())
    }

    pub(crate) fn load(&self, number: u8) -> Result<Project, LoadError> {
        let mut project = Project::new();
        let mut scratch = Patch::new();
        let store = self.store();
        let checked = store.check(slot(number), &CATALOGUE, &mut scratch);
        let result = store.load(slot(number), &CATALOGUE, &mut scratch, &mut project);
        assert_eq!(checked, result);
        result.map(|()| project)
    }
}
