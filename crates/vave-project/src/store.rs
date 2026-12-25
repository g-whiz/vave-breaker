use core::cmp::Reverse;

use vave_mod::Patch;

use crate::{
    Catalogue, DamagedCopy, FORMAT_VERSION, FlashPlace, LoadError, LoadFault, Project,
    ProjectFlash, ProjectName, ProjectSlot, StoredCopy, counts::PLACES, header::Header, write,
};

/// What the store knows of a flash place with a valid header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Copy {
    header: Header,
    is_confirmed: bool,
    is_intact: bool,
}

/// What a project slot holds.
#[expect(
    clippy::exhaustive_enums,
    reason = "a list of projects has to show every state"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlotContent {
    /// No project, or a deleted one.
    Empty,
    /// A project whose bytes are sound, with its name, or `None` when the name
    /// breaks the rules. A load can still refuse the project.
    Ready(Option<ProjectName>),
    /// A project of which no copy is sound, with the name of the newest one.
    Damaged(Option<ProjectName>),
}

/// The state of a project slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SlotState {
    content: SlotContent,
    is_older_copy: bool,
    is_interrupted: bool,
}

impl SlotState {
    /// Returns what the slot holds.
    #[must_use]
    pub const fn content(self) -> SlotContent {
        self.content
    }

    /// Returns whether a newer version was saved, but is damaged.
    #[must_use]
    pub const fn is_older_copy(self) -> bool {
        self.is_older_copy
    }

    /// Returns whether a save or a deletion was seen to end early.
    #[must_use]
    pub const fn is_interrupted(self) -> bool {
        self.is_interrupted
    }
}

/// The projects in flash.
///
/// A save writes to a flash place that no project needs, so an interruption
/// leaves the old version or the new one. The store holds the headers of the
/// places and which of them have failed, and no project.
///
/// The store owns the flash, so nothing else reads or writes the projects while it
/// exists. What it remembers is true only as long as it makes every write. A copy of
/// a store has a copy of its flash, so the flash of a device must not implement
/// [`Clone`].
///
/// # Examples
///
/// ```
/// use vave_mod::Patch;
/// use vave_project::{
///     Catalogue, FlashError, FlashPlace, ModuleLists, PAGE_BYTES, PLACE_BYTES, PLACES, PageIndex,
///     Progress, Project, ProjectFlash, ProjectName, ProjectSlot, SECTOR_BYTES, SectorIndex,
///     SaveStart, SlotContent, Store,
/// };
///
/// struct Ram(Vec<[u8; PLACE_BYTES]>);
///
/// impl ProjectFlash for Ram {
///     fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES] {
///         &self.0[usize::from(place.number())]
///     }
///
///     fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError> {
///         let start = usize::from(sector.number()) * SECTOR_BYTES;
///         self.0[usize::from(place.number())][start..][..SECTOR_BYTES].fill(0xff);
///         Ok(())
///     }
///
///     fn program(
///         &mut self,
///         place: FlashPlace,
///         page: PageIndex,
///         bytes: &[u8; PAGE_BYTES],
///     ) -> Result<(), FlashError> {
///         let start = usize::from(page.number()) * PAGE_BYTES;
///         self.0[usize::from(place.number())][start..][..PAGE_BYTES].copy_from_slice(bytes);
///         Ok(())
///     }
/// }
///
/// let catalogue = Catalogue::new(ModuleLists::new())?;
/// let mut scratch = Patch::new();
/// let mut store = Store::scan(Ram(vec![[0xff; PLACE_BYTES]; PLACES]));
///
/// let slot = ProjectSlot::new(2)?;
/// let name = ProjectName::new("Harbour")?;
/// let mut project = Project::new();
/// project.set_name(name);
/// if let SaveStart::Writing(mut save) = store.save(slot, None, &project, &catalogue, &mut scratch)? {
///     while save.step()? == Progress::Working {}
/// }
/// assert_eq!(store.slot(slot).content(), SlotContent::Ready(Some(name)));
///
/// let mut loaded = Project::new();
/// store.load(slot, &catalogue, &mut scratch, &mut loaded)?;
/// assert_eq!(loaded.name(), &name);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
///
/// While a save goes on, nothing can read the store or write to it:
///
/// ```compile_fail,E0502
/// use vave_mod::Patch;
/// use vave_project::{Catalogue, Project, ProjectFlash, ProjectSlot, SaveError, Store};
///
/// fn save(
///     store: &mut Store<impl ProjectFlash>,
///     slot: ProjectSlot,
///     (catalogue, scratch): (&Catalogue, &mut Patch),
///     project: &Project,
/// ) -> Result<(), SaveError> {
///     let save = store.save(slot, None, project, catalogue, scratch)?;
///     let state = store.slot(slot);
///     drop((save, state));
///     Ok(())
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Store<F> {
    pub(crate) flash: F,
    copies: [Option<Copy>; PLACES],
    /// The places in which a write has failed since the start.
    failed: [bool; PLACES],
    /// The slot and the sequence number of the last header that the store has read or
    /// written in a place, until an erase has removed it for good. A header that cannot be
    /// read any more can still come back.
    known: [Option<(ProjectSlot, u32)>; PLACES],
    /// Whether no place without a valid header can hold one that comes back.
    pub(crate) is_clean: bool,
    /// The place that the store has written to the end, until the next erase begins.
    pub(crate) finished: Option<FlashPlace>,
}

impl<F: ProjectFlash> Store<F> {
    /// Reads which projects the flash holds, and writes nothing.
    #[must_use]
    pub fn scan(flash: F) -> Self {
        let mut store = Self {
            flash,
            copies: [None; PLACES],
            failed: [false; PLACES],
            known: [None; PLACES],
            is_clean: false,
            finished: None,
        };
        store.rescan();
        store
    }

    /// Returns the flash.
    #[must_use]
    pub const fn flash(&self) -> &F {
        &self.flash
    }

    /// Returns the flash and forgets what the store has learned from its writes.
    #[must_use]
    pub fn into_flash(self) -> F {
        self.flash
    }

    /// Reads the flash again, and keeps what the store has learned from its
    /// writes.
    pub fn rescan(&mut self) {
        for (entry, place) in self.copies.iter_mut().zip(FlashPlace::all()) {
            *entry = StoredCopy::read(self.flash.bytes(place)).map(|copy| Copy {
                header: *copy.header(),
                is_confirmed: copy.is_confirmed(),
                is_intact: copy.is_intact(),
            });
        }
        for (entry, copy) in self.known.iter_mut().zip(self.copies) {
            *entry = copy.map(|copy| number_of(&copy.header)).or(*entry);
        }
    }

    /// Returns the state of a project slot at the last scan or write.
    #[must_use]
    pub fn slot(&self, slot: ProjectSlot) -> SlotState {
        let Some((place, copy)) = self.shown(slot) else {
            return SlotState {
                content: SlotContent::Empty,
                is_older_copy: false,
                is_interrupted: false,
            };
        };
        let name = ProjectName::from_bytes(&copy.header.name);
        let is_newer = |other: &(FlashPlace, Copy)| age(*other) > age((place, copy));
        SlotState {
            content: if !copy.is_intact {
                SlotContent::Damaged(name)
            } else if copy.header.length == 0 {
                SlotContent::Empty
            } else {
                SlotContent::Ready(name)
            },
            is_older_copy: self.kept(slot).is_some(),
            is_interrupted: copy.is_intact
                && (!copy.is_confirmed
                    || self
                        .copies_of(slot)
                        .filter(is_newer)
                        .any(|(_, newer)| newer.is_intact)),
        }
    }

    /// Makes every check of a load, and changes no project. `scratch` holds
    /// nothing of use afterwards.
    ///
    /// The function is not for the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault, or [`LoadFault::EmptySlot`] when there is no
    /// project.
    pub fn check(
        &self,
        slot: ProjectSlot,
        catalogue: &Catalogue,
        scratch: &mut Patch,
    ) -> Result<(), LoadError> {
        self.open(slot)?.check(catalogue, scratch)
    }

    /// Fills `project` with the project of a slot, after a
    /// [`check`](Self::check) of all its bytes.
    ///
    /// The function is not for the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault, which leaves `project` as it was. Only
    /// [`LoadFault::Unstable`] leaves it empty.
    pub fn load(
        &self,
        slot: ProjectSlot,
        catalogue: &Catalogue,
        scratch: &mut Patch,
        project: &mut Project,
    ) -> Result<(), LoadError> {
        self.check(slot, catalogue, scratch)?;
        if let Ok(copy) = self.open(slot) {
            copy.transfer(catalogue, project)
        } else {
            project.clear();
            Err(LoadError::new(LoadFault::Unstable))
        }
    }

    /// Reads the copy that a slot shows.
    fn open(&self, slot: ProjectSlot) -> Result<StoredCopy<'_>, LoadError> {
        let empty = LoadError::new(LoadFault::EmptySlot);
        let (place, known) = self.shown(slot).ok_or(empty)?;
        if known.header.length == 0 && known.is_intact {
            return Err(empty);
        }
        StoredCopy::read(self.flash.bytes(place))
            .filter(|copy| *copy.header() == known.header)
            .ok_or(LoadError::new(LoadFault::Damaged))
    }

    /// Returns whether the last write of this store ended with the present copy
    /// of a slot, and that copy still holds `project`, or no project for `None`.
    pub(crate) fn holds(&self, slot: ProjectSlot, project: Option<&Project>) -> bool {
        let state = self.slot(slot);
        let Some((place, copy)) = self.current(slot) else {
            return false;
        };
        let is_sound = copy.is_confirmed && !state.is_older_copy && !state.is_interrupted;
        if self.finished != Some(place) || !is_sound || copy.header.version != FORMAT_VERSION {
            return false;
        }
        project.map_or(copy.header.length == 0, |project| {
            let stored = StoredCopy::read(self.flash.bytes(place));
            copy.header.name == *project.name().bytes()
                && stored.is_some_and(|stored| write::is_body(project, stored.body()))
        })
    }

    pub(crate) fn has_header(&self, place: FlashPlace) -> bool {
        self.copy(place).is_some()
    }

    /// Returns whether the copy in a place is intact and confirmed.
    pub(crate) fn has_sound_copy(&self, place: FlashPlace) -> bool {
        let copy = self.copy(place);
        copy.is_some_and(|copy| copy.is_intact && copy.is_confirmed)
    }

    /// Returns whether a place holds a copy of a slot.
    pub(crate) fn has_copy_of(&self, slot: ProjectSlot, place: FlashPlace) -> bool {
        self.copies_of(slot).any(|(own, _)| own == place)
    }

    pub(crate) fn has_failed(&self, place: FlashPlace) -> bool {
        let entry = self.failed.get(usize::from(place.number()));
        entry.copied().unwrap_or(true)
    }

    /// Remembers that a write in a place has failed. An unfinished header there
    /// can come back.
    pub(crate) fn fail(&mut self, place: FlashPlace) {
        if let Some(entry) = self.failed.get_mut(usize::from(place.number())) {
            *entry = true;
        }
        self.is_clean = false;
    }

    /// Remembers the header that a write has put in a place, or has tried to.
    pub(crate) fn begin_copy(&mut self, place: FlashPlace, header: &Header) {
        if let Some(entry) = self.known.get_mut(usize::from(place.number())) {
            *entry = Some(number_of(header));
        }
    }

    /// Remembers that the old copy in a place is gone for good.
    pub(crate) fn end_erase(&mut self, place: FlashPlace) {
        if let Some(entry) = self.known.get_mut(usize::from(place.number())) {
            *entry = None;
        }
    }

    /// Returns whether another place than this one holds a copy of a slot, or one that can
    /// come back.
    pub(crate) fn has_other_copy(&self, slot: ProjectSlot, except: FlashPlace) -> bool {
        let mut places = FlashPlace::all().zip(self.known);
        places.any(|(place, copy)| place != except && copy.is_some_and(|(owner, _)| owner == slot))
    }

    /// Returns the highest sequence number of a slot in the headers that the flash holds,
    /// and in those that can come back.
    pub(crate) fn highest_sequence(&self, slot: ProjectSlot) -> u32 {
        let known = self.known.iter().flatten();
        let own = known.filter(|(owner, _)| *owner == slot);
        own.map(|(_, sequence)| *sequence).max().unwrap_or(0)
    }

    /// Returns whether each place that a write in `slot` may use has failed. The
    /// damaged copy `replace` counts as free.
    pub(crate) fn has_no_good_place(
        &self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> bool {
        self.free(slot, replace).all(|place| self.has_failed(place))
    }

    /// Chooses the place of a new copy, or returns a damaged copy that takes the last
    /// room.
    pub(crate) fn choose(
        &self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> Result<FlashPlace, Option<DamagedCopy>> {
        let must_be_good = !self.has_no_good_place(slot, replace);
        let candidates = || {
            let free = self.free(slot, replace);
            free.filter(move |place| !must_be_good || !self.has_failed(*place))
        };
        let holds_oldest = |place: &FlashPlace| {
            self.copy(*place).is_none_or(|copy| {
                let mut others = candidates().filter_map(|other| Some((other, self.copy(other)?)));
                others.all(|(other, older)| {
                    older.header.slot != copy.header.slot
                        || age((other, older)) >= age((*place, copy))
                })
            })
        };
        let last = self.shown(slot).map(|(place, _)| place);
        let distance = |place: &FlashPlace| (last.is_some_and(|last| *place <= last), *place);
        let chosen = candidates().filter(holds_oldest).min_by_key(distance);
        chosen.ok_or_else(|| {
            let mut kept = self.kept_by_others(slot, replace);
            kept.next().map(|(_, copy)| DamagedCopy::new(&copy.header))
        })
    }

    /// Returns the places to erase for a deletion that cannot write a mark, in
    /// the order in which no older copy outlives a newer one.
    pub(crate) fn places_to_erase(
        &self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> [Option<FlashPlace>; PLACES] {
        let mut places = [None; PLACES];
        let is_own = |place| self.shown(slot).is_some_and(|(shown, _)| shown == place);
        let erased = FlashPlace::all()
            .filter(|place| is_own(*place) || self.free(slot, replace).any(|free| free == *place));
        for (entry, place) in places.iter_mut().zip(erased) {
            *entry = Some(place);
        }
        places.sort_unstable_by_key(|place| {
            let copy = place.and_then(|place| Some((place, self.copy(place)?)));
            let order = copy.map(|(place, copy)| {
                let other = copy.header.slot;
                (other == slot, other, age((place, copy)))
            });
            (place.is_none(), order)
        });
        places
    }

    /// Returns the places that no copy needs, in ascending order.
    fn free(
        &self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> impl Iterator<Item = FlashPlace> {
        FlashPlace::all().filter(move |place| {
            let mut shown = ProjectSlot::all().filter_map(|slot| self.shown(slot));
            let mut kept = self.kept_by_others(slot, replace);
            !shown.any(|(shown, _)| shown == *place) && !kept.any(|(kept, _)| kept == *place)
        })
    }

    /// Returns the damaged copies that a write in `slot` may not use, in the
    /// order of their places.
    fn kept_by_others(
        &self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> impl Iterator<Item = (FlashPlace, Copy)> {
        self.placed().filter(move |(place, copy)| {
            let owner = copy.header.slot;
            owner != slot
                && Some(DamagedCopy::new(&copy.header)) != replace
                && self.kept(owner).is_some_and(|(kept, _)| kept == *place)
        })
    }

    /// Returns the damaged copy that is newer than the present one of its slot.
    fn kept(&self, slot: ProjectSlot) -> Option<(FlashPlace, Copy)> {
        let current = self.current(slot)?;
        let newest = newest(self.copies_of(slot).filter(|(_, copy)| copy.is_confirmed))?;
        (age(newest) > age(current)).then_some(newest)
    }

    /// Returns the copy that a slot shows, which is damaged only when the slot has
    /// no sound one.
    fn shown(&self, slot: ProjectSlot) -> Option<(FlashPlace, Copy)> {
        self.current(slot).or_else(|| newest(self.copies_of(slot)))
    }

    /// Returns the copy that a load opens.
    fn current(&self, slot: ProjectSlot) -> Option<(FlashPlace, Copy)> {
        let intact = || self.copies_of(slot).filter(|(_, copy)| copy.is_intact);
        newest(intact().filter(|(_, copy)| copy.is_confirmed)).or_else(|| newest(intact()))
    }

    fn copies_of(&self, slot: ProjectSlot) -> impl Iterator<Item = (FlashPlace, Copy)> {
        self.placed()
            .filter(move |(_, copy)| copy.header.slot == slot)
    }

    fn placed(&self) -> impl Iterator<Item = (FlashPlace, Copy)> {
        let places = FlashPlace::all().zip(self.copies);
        places.filter_map(|(place, copy)| Some((place, copy?)))
    }

    fn copy(&self, place: FlashPlace) -> Option<Copy> {
        self.copies.get(usize::from(place.number())).copied()?
    }
}

const fn number_of(header: &Header) -> (ProjectSlot, u32) {
    (header.slot, header.sequence)
}

/// Returns a key by which a newer copy of a slot is greater. Of two copies with
/// the same number, the one in the lower place counts as newer.
const fn age((place, copy): (FlashPlace, Copy)) -> (u32, Reverse<FlashPlace>) {
    (copy.header.sequence, Reverse(place))
}

fn newest(copies: impl Iterator<Item = (FlashPlace, Copy)>) -> Option<(FlashPlace, Copy)> {
    copies.max_by_key(|copy| age(*copy))
}
