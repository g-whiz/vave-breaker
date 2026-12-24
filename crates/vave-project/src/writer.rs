use vave_mod::Patch;

use crate::{
    Catalogue, DamagedCopy, DeleteError, FlashPlace, LoadError, PageIndex, Project, ProjectFlash,
    ProjectName, ProjectSlot, SaveError, SectorIndex, Store,
    counts::{BODY_BYTES, BODY_START, PAGE_BYTES, PLACES, SECTOR_BYTES},
    crc::Crc,
    header::Header,
    read::{self, Check, Source},
    write,
};

/// How far a [`Save`] or a [`Delete`] has come.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller either goes on or has finished"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Progress {
    /// More steps follow.
    Working,
    /// The flash holds the result.
    Done,
}

/// A save that goes on with each [`step`](Self::step).
///
/// The project cannot change until the save ends:
///
/// ```compile_fail,E0502
/// use vave_project::{Project, ProjectFlash, ProjectName, ProjectSlot, SaveError, Store};
///
/// fn save(
///     store: &mut Store<impl ProjectFlash>,
///     slot: ProjectSlot,
///     project: &mut Project,
/// ) -> Result<(), SaveError> {
///     let save = store.save(slot, None, project)?;
///     project.set_name(ProjectName::EMPTY);
///     drop(save);
///     Ok(())
/// }
/// ```
#[derive(Debug)]
#[must_use = "a save writes only in its steps"]
pub struct Save<'a, F>(Writer<'a, F>);

/// A deletion that goes on with each [`step`](Self::step).
#[derive(Debug)]
#[must_use = "a deletion writes only in its steps"]
pub struct Delete<'a, F>(Writer<'a, F>);

/// What a save has to do.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller has to handle both, and nothing else can follow"
)]
#[derive(Debug)]
#[must_use = "a save writes only in its steps"]
pub enum SaveStart<'a, F> {
    /// The flash already holds the project, so the user can be told that it is saved.
    AlreadySaved,
    /// The project is not saved until the steps of the save have ended.
    Writing(Save<'a, F>),
}

impl<F: ProjectFlash> Store<F> {
    /// Prepares a save of `project` in a slot, and writes nothing.
    ///
    /// Returns [`SaveStart::AlreadySaved`] when the last write of this store saved the
    /// same project in the slot, and the flash still holds it. `replace` is a damaged
    /// copy that the save may overwrite, after the user has agreed to the question of
    /// [`SaveError::DamagedCopy`].
    ///
    /// Playback has to be stopped until the save ends, because an erase holds up
    /// the audio.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::TooLarge`] when the project does not fit in a flash
    /// place. The first step of the save refuses a project that would not load, before
    /// anything is written.
    pub fn save<'a>(
        &'a mut self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
        project: &'a Project,
    ) -> Result<SaveStart<'a, F>, SaveError> {
        self.rescan();
        let (length, crc) = write::measure(project);
        let length = u16::try_from(length).ok();
        let length = length.filter(|length| usize::from(*length) <= BODY_BYTES);
        let length = length.ok_or(SaveError::TooLarge)?;
        if self.holds(slot, Some(project)) {
            return Ok(SaveStart::AlreadySaved);
        }
        Ok(SaveStart::Writing(Save(Writer {
            store: self,
            replace,
            header: Header::new(slot, 0, (length, crc), project.name()),
            project: Some(project),
            old_copies: [false; PLACES],
            stage: Stage::Check,
        })))
    }

    /// Prepares the deletion of the project in a slot, and writes nothing.
    ///
    /// Returns `None` when the last write of this store deleted the project. An
    /// empty slot does not suffice, because the flash may hold a copy that cannot
    /// be read now. `replace` works as for [`save`](Self::save), and playback has
    /// to be stopped as well.
    #[must_use = "a deletion writes only in its steps"]
    pub fn delete(
        &mut self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
    ) -> Option<Delete<'_, F>> {
        self.rescan();
        if self.holds(slot, None) {
            return None;
        }
        Some(Delete(Writer {
            store: self,
            replace,
            header: Header::new(slot, 0, (0, Crc::of(&[])), &ProjectName::EMPTY),
            project: None,
            old_copies: [false; PLACES],
            stage: Stage::Clean(Cleaning::START),
        }))
    }
}

impl<F: ProjectFlash> Save<'_, F> {
    /// Checks the project or what was written, erases a sector, or programs a page. The
    /// erase of the first sector of a place programs a page as well, so it is the longest
    /// write.
    ///
    /// `scratch` holds nothing of use afterwards.
    ///
    /// After the save has ended, the function returns the same result again and
    /// writes nothing.
    ///
    /// # Errors
    ///
    /// Returns a [`SaveError`], with which the save has ended.
    pub fn step(
        &mut self,
        catalogue: &Catalogue,
        scratch: &mut Patch,
    ) -> Result<Progress, SaveError> {
        let check = &mut |source: &Source<'_>, length| {
            read::read_from(source, length, catalogue, &mut Check(scratch))
        };
        self.0.step(check).map_err(|stop| match stop {
            Stop::Flash => SaveError::Flash,
            Stop::Verify => SaveError::Verify,
            Stop::NoGoodPlace | Stop::NotErased => SaveError::NoGoodPlace,
            Stop::DamagedCopy(copy) => SaveError::DamagedCopy(copy),
            Stop::Refused(error) => SaveError::Refused(error),
            Stop::SequenceExhausted => SaveError::SequenceExhausted,
        })
    }
}

impl<F: ProjectFlash> Delete<'_, F> {
    /// Erases a sector, programs a page, or checks what was written, as for
    /// [`Save::step`].
    ///
    /// After the deletion has ended, the function returns the same result again
    /// and writes nothing.
    ///
    /// # Errors
    ///
    /// Returns a [`DeleteError`], with which the deletion has ended.
    pub fn step(&mut self) -> Result<Progress, DeleteError> {
        match self.0.step(&mut |_, _| Ok(())) {
            Ok(progress) => Ok(progress),
            Err(Stop::NoGoodPlace | Stop::SequenceExhausted) => {
                self.0.start_erasing();
                Ok(Progress::Working)
            }
            Err(Stop::Flash) => Err(DeleteError::Flash),
            Err(Stop::Verify | Stop::Refused(_)) => Err(DeleteError::Verify),
            Err(Stop::DamagedCopy(copy)) => Err(DeleteError::DamagedCopy(copy)),
            Err(Stop::NotErased) => Err(DeleteError::NotErased),
        }
    }
}

/// Checks a body with this number of bytes.
type CheckBody<'a> = dyn FnMut(&Source<'_>, usize) -> Result<(), LoadError> + 'a;

/// Why a write ends early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    Flash,
    Verify,
    NoGoodPlace,
    DamagedCopy(DamagedCopy),
    SequenceExhausted,
    Refused(LoadError),
    /// An old copy could be neither erased nor made invalid.
    NotErased,
}

/// The search for places without a valid header, whose old headers could come
/// back.
#[derive(Clone, Copy, Debug)]
struct Cleaning {
    erased: [bool; PLACES],
    has_failed: bool,
}

impl Cleaning {
    const START: Self = Self {
        erased: [false; PLACES],
        has_failed: false,
    };
}

/// A deletion that erases the copies of the project, because it cannot write a
/// newer one.
#[derive(Clone, Copy, Debug)]
struct Erasing {
    places: [Option<FlashPlace>; PLACES],
    has_failed: bool,
}

/// What follows the erase of the first sector of a place.
#[derive(Clone, Copy, Debug)]
enum Next {
    Clean(Cleaning),
    /// The rest of the new copy, or the end of the write after a failed erase.
    Copy,
    EraseCopies(Erasing),
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Checks the project before anything is written.
    Check,
    Clean(Cleaning),
    /// Erases a sector after the first one.
    Erase(FlashPlace, SectorIndex),
    Body(FlashPlace, PageIndex),
    CheckBody(FlashPlace),
    Header(FlashPlace),
    CheckHeader(FlashPlace),
    Confirmation(FlashPlace),
    CheckConfirmation(FlashPlace),
    /// Programs zeros over the header, and then over the confirmation, after an erase
    /// that failed.
    Invalidate {
        place: FlashPlace,
        is_second: bool,
        has_failed: bool,
        next: Next,
    },
    EraseCopies(Erasing),
    Ended(Result<(), Stop>),
}

const ZEROS: [u8; PAGE_BYTES] = [0; PAGE_BYTES];

/// Writes a copy of a project, or a deletion mark without one.
#[derive(Debug)]
struct Writer<'a, F> {
    store: &'a mut Store<F>,
    replace: Option<DamagedCopy>,
    /// The header of the new copy. Its sequence number follows with the place.
    header: Header,
    project: Option<&'a Project>,
    /// The places with a copy of the project that the write has tried to erase, and that
    /// can still come back.
    old_copies: [bool; PLACES],
    stage: Stage,
}

impl<F: ProjectFlash> Writer<'_, F> {
    fn step(&mut self, check: &mut CheckBody<'_>) -> Result<Progress, Stop> {
        if let Stage::Ended(result) = self.stage {
            return result.map(|()| Progress::Done);
        }
        if !matches!(self.stage, Stage::Check) {
            self.store.finished = None;
        }
        match self.advance(check) {
            Ok(Stage::Ended(result)) => {
                self.stage = Stage::Ended(result);
                result.map(|()| Progress::Done)
            }
            Ok(stage) => {
                self.stage = stage;
                Ok(Progress::Working)
            }
            Err(stop) => {
                self.stage = Stage::Ended(Err(stop));
                Err(stop)
            }
        }
    }

    /// Does the work of a stage and returns the next one.
    fn advance(&mut self, check: &mut CheckBody<'_>) -> Result<Stage, Stop> {
        match self.stage {
            Stage::Check => {
                if let Some(project) = self.project {
                    let source = |start: usize, part: &mut [u8]| {
                        write::write_part(project, start, part);
                    };
                    check(&source, self.header.length.into()).map_err(Stop::Refused)?;
                }
                Ok(Stage::Clean(Cleaning::START))
            }
            Stage::Clean(cleaning) => self.clean(cleaning),
            Stage::Erase(place, sector) => {
                if self.store.flash.erase(place, sector).is_err() {
                    return Err(self.fail(place, Stop::Flash));
                }
                Ok(self.after_sector(place, sector))
            }
            Stage::Body(place, page) => {
                let mut bytes = [0xff; PAGE_BYTES];
                let before = (usize::from(page.number()) * PAGE_BYTES).saturating_sub(BODY_START);
                if let Some(project) = self.project {
                    write::write_part(project, before, &mut bytes);
                }
                if self.store.flash.program(place, page, &bytes).is_err() {
                    return Err(self.fail(place, Stop::Flash));
                }
                let next = PageIndex::new(page.number() + 1).ok();
                let next = next.filter(|next| usize::from(next.number()) * PAGE_BYTES < self.end());
                Ok(next.map_or(Stage::CheckBody(place), |next| Stage::Body(place, next)))
            }
            Stage::CheckBody(place) => {
                let body = self.store.flash.bytes(place).get(BODY_START..self.end());
                let body = body.unwrap_or_default();
                if Crc::of(body) != self.header.body_crc {
                    return Err(self.fail(place, Stop::Verify));
                }
                check(&read::stored(body), body.len()).map_err(Stop::Refused)?;
                Ok(Stage::Header(place))
            }
            Stage::Header(place) => {
                let page = self.header.page();
                self.program(place, PageIndex::HEADER, &page)?;
                Ok(Stage::CheckHeader(place))
            }
            Stage::CheckHeader(place) => {
                let page = self.header.page();
                self.compare(place, PageIndex::HEADER, &page)?;
                Ok(Stage::Confirmation(place))
            }
            Stage::Confirmation(place) => {
                let page = self.header.confirmation();
                self.program(place, PageIndex::CONFIRMATION, &page)?;
                Ok(Stage::CheckConfirmation(place))
            }
            Stage::CheckConfirmation(place) => {
                let page = self.header.confirmation();
                self.compare(place, PageIndex::CONFIRMATION, &page)?;
                self.store.rescan();
                self.store.finished = Some(place);
                Ok(Stage::Ended(Ok(())))
            }
            Stage::Invalidate {
                place,
                is_second,
                has_failed,
                next,
            } => self.invalidate(place, (is_second, has_failed), next),
            Stage::EraseCopies(erasing) => Ok(self.erase_copies(erasing)),
            Stage::Ended(result) => Ok(Stage::Ended(result)),
        }
    }

    /// Erases a place without a valid header, or begins the copy when there is none
    /// left.
    fn clean(&mut self, mut cleaning: Cleaning) -> Result<Stage, Stop> {
        if !self.store.is_clean {
            let places = FlashPlace::all().zip(&mut cleaning.erased);
            for (place, is_erased) in places {
                if *is_erased || self.store.has_header(place) {
                    continue;
                }
                *is_erased = true;
                return Ok(self.erase_first(place, Next::Clean(cleaning)));
            }
            self.store.is_clean = !cleaning.has_failed;
        }
        self.begin()
    }

    /// Chooses the place and the number of the new copy, and erases its first sector. A
    /// mark is not worth a try in a place that has failed, because a deletion can also
    /// erase.
    fn begin(&mut self) -> Result<Stage, Stop> {
        let slot = self.header.slot;
        let highest = self.store.highest_sequence(slot);
        let sequence = highest.checked_add(1).ok_or(Stop::SequenceExhausted)?;
        let place = self.store.choose(slot, self.replace);
        let place = place.map_err(|copy| copy.map_or(Stop::NoGoodPlace, Stop::DamagedCopy))?;
        if self.project.is_none() && self.store.has_failed(place) {
            return Err(Stop::NoGoodPlace);
        }
        self.header = self.header.with_sequence(sequence);
        Ok(self.erase_first(place, Next::Copy))
    }

    /// Makes the header of a place invalid and erases its first sector. An erase that is
    /// cut or fails could otherwise leave a header that reads as valid at some starts
    /// only.
    ///
    /// The erase follows whether or not the zeros succeed, and no other step comes in
    /// between. A write that is dropped there would leave the old header if the zeros do
    /// not hold.
    fn erase_first(&mut self, place: FlashPlace, mut next: Next) -> Stage {
        if self.store.has_copy_of(self.header.slot, place) {
            self.remember_old_copy(place, true);
        }
        let _is_written = self
            .store
            .flash
            .program(place, PageIndex::HEADER, &ZEROS)
            .is_ok();
        let is_erased = self.store.flash.erase(place, SectorIndex::FIRST).is_ok();
        self.store.rescan();
        if !is_erased {
            self.store.fail(place);
            if let Next::Clean(cleaning) = &mut next {
                cleaning.has_failed = true;
            }
            return Stage::Invalidate {
                place,
                is_second: false,
                has_failed: false,
                next,
            };
        }
        self.remember_old_copy(place, false);
        match next {
            Next::Clean(cleaning) => Stage::Clean(cleaning),
            Next::Copy => self.after_sector(place, SectorIndex::FIRST),
            Next::EraseCopies(erasing) => Stage::EraseCopies(erasing),
        }
    }

    fn remember_old_copy(&mut self, place: FlashPlace, can_come_back: bool) {
        if let Some(entry) = self.old_copies.get_mut(usize::from(place.number())) {
            *entry = can_come_back;
        }
    }

    fn after_sector(&self, place: FlashPlace, sector: SectorIndex) -> Stage {
        let next = SectorIndex::new(sector.number() + 1).ok();
        let next = next.filter(|next| usize::from(next.number()) * SECTOR_BYTES < self.end());
        match next {
            Some(next) => Stage::Erase(place, next),
            None if self.header.length == 0 => Stage::Header(place),
            None => Stage::Body(place, PageIndex::BODY),
        }
    }

    /// Returns the number of bytes of the copy.
    fn end(&self) -> usize {
        BODY_START + usize::from(self.header.length)
    }

    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), Stop> {
        if self.store.flash.program(place, page, bytes).is_ok() {
            Ok(())
        } else {
            Err(self.fail(place, Stop::Flash))
        }
    }

    fn compare(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), Stop> {
        if holds(&self.store.flash, place, page, bytes) {
            Ok(())
        } else {
            Err(self.fail(place, Stop::Verify))
        }
    }

    /// Remembers that a place has failed, and returns what to tell the user.
    fn fail(&mut self, place: FlashPlace, stop: Stop) -> Stop {
        self.store.fail(place);
        self.store.rescan();
        if self.store.has_no_good_place(self.header.slot, self.replace) {
            Stop::NoGoodPlace
        } else {
            stop
        }
    }

    fn invalidate(
        &mut self,
        place: FlashPlace,
        (is_second, first_failed): (bool, bool),
        next: Next,
    ) -> Result<Stage, Stop> {
        let page = if is_second {
            PageIndex::CONFIRMATION
        } else {
            PageIndex::HEADER
        };
        let is_written = self.store.flash.program(place, page, &ZEROS).is_ok();
        let has_failed =
            first_failed || !is_written || !holds(&self.store.flash, place, page, &ZEROS);
        if !is_second {
            return Ok(Stage::Invalidate {
                place,
                is_second: true,
                has_failed,
                next,
            });
        }
        if !has_failed {
            self.remember_old_copy(place, false);
        }
        self.store.rescan();
        match next {
            Next::Clean(cleaning) => Ok(Stage::Clean(cleaning)),
            Next::EraseCopies(mut erasing) => {
                erasing.has_failed |= has_failed;
                Ok(Stage::EraseCopies(erasing))
            }
            Next::Copy => Err(self.fail(place, Stop::Flash)),
        }
    }

    /// Goes on with erasing after no mark could be written.
    fn start_erasing(&mut self) {
        self.store.rescan();
        let slot = self.header.slot;
        self.stage = Stage::EraseCopies(Erasing {
            places: self.store.places_to_erase(slot, self.replace),
            has_failed: false,
        });
    }

    /// Does the next erase. The newest copy of the project comes last, and it stays
    /// if an older one could then take its place.
    fn erase_copies(&mut self, mut erasing: Erasing) -> Stage {
        let next = erasing.places.iter_mut().find_map(Option::take);
        let Some(place) = next else {
            self.store.rescan();
            return Stage::Ended(if erasing.has_failed {
                Err(Stop::NotErased)
            } else {
                Ok(())
            });
        };
        let is_last = erasing.places.iter().all(Option::is_none);
        let is_newest = is_last && self.store.has_copy_of(self.header.slot, place);
        if is_newest && self.old_copies.contains(&true) {
            return Stage::Ended(Err(Stop::NotErased));
        }
        self.erase_first(place, Next::EraseCopies(erasing))
    }
}

fn holds(
    flash: &impl ProjectFlash,
    place: FlashPlace,
    page: PageIndex,
    bytes: &[u8; PAGE_BYTES],
) -> bool {
    let (pages, _) = flash.bytes(place).as_chunks();
    pages.get(usize::from(page.number())) == Some(bytes)
}
