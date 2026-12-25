use vave_mod::Patch;

use crate::{
    Catalogue, DamagedCopy, DeleteError, FlashPlace, LoadError, PageIndex, Project, ProjectFlash,
    ProjectName, ProjectSlot, SaveError, SectorIndex, Store,
    counts::{BODY_START, PAGE_BYTES, PLACES, SECTOR_BYTES},
    crc::Crc,
    header::Header,
    read::{self, Check, Reading, Source},
    write::{self, Cursor},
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
/// use vave_mod::Patch;
/// use vave_project::{
///     Catalogue, Project, ProjectFlash, ProjectName, ProjectSlot, SaveError, Store,
/// };
///
/// fn save(
///     store: &mut Store<impl ProjectFlash>,
///     slot: ProjectSlot,
///     (catalogue, scratch): (&Catalogue, &mut Patch),
///     project: &mut Project,
/// ) -> Result<(), SaveError> {
///     let save = store.save(slot, None, project, catalogue, scratch)?;
///     project.set_name(ProjectName::EMPTY);
///     drop(save);
///     Ok(())
/// }
/// ```
#[derive(Debug)]
#[must_use = "a save writes only in its steps"]
pub struct Save<'a, F> {
    writer: Writer<'a, F>,
    catalogue: &'a Catalogue,
    scratch: &'a mut Patch,
}

/// A deletion that goes on with each [`step`](Self::step).
#[derive(Debug)]
#[must_use = "a deletion writes only in its steps"]
pub struct Delete<'a, F>(Writer<'a, F>);

/// What a save has to do.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller has to handle both, and nothing else can follow"
)]
#[expect(
    clippy::large_enum_variant,
    reason = "the crate allocates nothing, and the value goes straight into a match"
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
    /// [`SaveError::DamagedCopy`]. The save refuses what a load with `catalogue` would
    /// refuse. `scratch` holds nothing of use afterwards.
    ///
    /// Playback has to be stopped until the save ends, because an erase holds up
    /// the audio.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::TooLarge`] when the project does not fit in a flash
    /// place. The first steps of the save refuse a project that would not load, before
    /// anything is written.
    pub fn save<'a>(
        &'a mut self,
        slot: ProjectSlot,
        replace: Option<DamagedCopy>,
        project: &'a Project,
        catalogue: &'a Catalogue,
        scratch: &'a mut Patch,
    ) -> Result<SaveStart<'a, F>, SaveError> {
        self.rescan();
        let length = write::stored_length(project).ok_or(SaveError::TooLarge)?;
        if self.holds(slot, Some(project)) {
            return Ok(SaveStart::AlreadySaved);
        }
        Ok(SaveStart::Writing(Save {
            writer: Writer {
                store: self,
                replace,
                header: Header::new(slot, 0, (length, 0), project.name()),
                project: Some(project),
                stage: Stage::Check,
                encoding: Encoding::START,
                reading: Reading::new(length.into()),
            },
            catalogue,
            scratch,
        }))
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
            header: Header::new(slot, 0, (0, 0), &ProjectName::EMPTY),
            project: None,
            stage: Stage::Clean(Cleaning::START),
            encoding: Encoding::START,
            reading: Reading::new(0),
        }))
    }
}

impl<F: ProjectFlash> Save<'_, F> {
    /// Checks a part of the project or of what was written, erases a sector, or programs a
    /// page. The erase of the first sector of a place programs a page as well, so it is the
    /// longest write.
    ///
    /// After the save has ended, the function returns the same result again and
    /// writes nothing.
    ///
    /// # Errors
    ///
    /// Returns a [`SaveError`], with which the save has ended.
    pub fn step(&mut self) -> Result<Progress, SaveError> {
        let check = &mut |reading: &mut Reading, source: &mut Source<'_>| {
            reading.go_on(source, self.catalogue, &mut Check(self.scratch), STEP_BYTES)
        };
        self.writer.step(check).map_err(|stop| match stop {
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
        match self.0.step(&mut |_, _| Ok(true)) {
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

/// The number of bytes of a body that a step checks at least.
const STEP_BYTES: usize = PAGE_BYTES;

/// Checks more of a body, and returns whether all of it is checked.
type CheckBody<'a> = dyn FnMut(&mut Reading, &mut Source<'_>) -> Result<bool, LoadError> + 'a;

/// The bytes of the project that is saved.
#[derive(Clone, Copy, Debug)]
struct Encoding {
    cursor: Cursor,
    crc: Crc,
    /// The number of bytes that `crc` covers.
    covered: usize,
}

impl Encoding {
    const START: Self = Self {
        cursor: Cursor::START,
        crc: Crc::START,
        covered: 0,
    };

    /// Copies a part of a body with `length` bytes. The parts together cover the body
    /// without a gap, and can overlap.
    fn read(&mut self, project: &Project, length: usize, (start, part): (usize, &mut [u8])) {
        write::write_part(project, &mut self.cursor, start, part);
        let end = length.min(start + part.len());
        let fresh = self.covered.saturating_sub(start)..end.saturating_sub(start);
        if let Some(fresh) = part.get(fresh) {
            self.crc.add(fresh);
            self.covered = end;
        }
    }
}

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

/// The page that zeros make invalid next.
#[derive(Clone, Copy, Debug)]
enum Zeros {
    Header,
    Confirmation {
        /// Whether the zeros did not reach the header.
        keeps_header: bool,
    },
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
    /// Programs zeros after an erase that failed.
    Invalidate(FlashPlace, Zeros, Next),
    EraseCopies(Erasing),
    Ended(Result<(), Stop>),
}

const ZEROS: [u8; PAGE_BYTES] = [0; PAGE_BYTES];

/// A page after an erase.
const BLANK: [u8; PAGE_BYTES] = [0xff; PAGE_BYTES];

/// Writes a copy of a project, or a deletion mark without one.
#[derive(Debug)]
struct Writer<'a, F> {
    store: &'a mut Store<F>,
    replace: Option<DamagedCopy>,
    /// The header of the new copy. Its sequence number and the CRC of the body follow with
    /// the place.
    header: Header,
    project: Option<&'a Project>,
    stage: Stage,
    encoding: Encoding,
    /// How far the check has come that goes on.
    reading: Reading,
}

impl<F: ProjectFlash> Writer<'_, F> {
    fn step(&mut self, check: &mut CheckBody<'_>) -> Result<Progress, Stop> {
        if let Stage::Ended(result) = self.stage {
            return result.map(|()| Progress::Done);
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
            Stage::Check => self.check_project(check),
            Stage::Clean(cleaning) => self.clean(cleaning),
            Stage::Erase(place, sector) => {
                if self.store.flash.erase(place, sector).is_err() {
                    return Err(self.fail(place, Stop::Flash));
                }
                Ok(self.after_sector(place, sector))
            }
            Stage::Body(place, page) => self.program_body(place, page),
            Stage::CheckBody(place) => self.check_body(place, check),
            Stage::Header(place) => {
                let page = self.header.page();
                self.store.begin_copy(place, &self.header);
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
                if !self.store.has_sound_copy(place) {
                    return Err(self.fail_after_rescan(place, Stop::Verify));
                }
                self.store.finished = Some(place);
                Ok(Stage::Ended(Ok(())))
            }
            Stage::Invalidate(place, zeros, next) => self.invalidate(place, zeros, next),
            Stage::EraseCopies(erasing) => Ok(self.erase_copies(erasing)),
            Stage::Ended(result) => Ok(Stage::Ended(result)),
        }
    }

    /// Checks a part of the project, before anything is written.
    fn check_project(&mut self, check: &mut CheckBody<'_>) -> Result<Stage, Stop> {
        if let Some(project) = self.project {
            let source = &mut |start: usize, part: &mut [u8]| {
                let length = self.header.length.into();
                self.encoding.read(project, length, (start, part));
            };
            if !check(&mut self.reading, source).map_err(Stop::Refused)? {
                return Ok(Stage::Check);
            }
        }
        Ok(Stage::Clean(Cleaning::START))
    }

    fn program_body(&mut self, place: FlashPlace, page: PageIndex) -> Result<Stage, Stop> {
        let mut bytes = BLANK;
        let before = (usize::from(page.number()) * PAGE_BYTES).saturating_sub(BODY_START);
        if let Some(project) = self.project {
            write::write_part(project, &mut self.encoding.cursor, before, &mut bytes);
        }
        self.program(place, page, &bytes)?;
        let next = PageIndex::new(page.number() + 1).ok();
        let next = next.filter(|next| usize::from(next.number()) * PAGE_BYTES < self.end());
        if let Some(next) = next {
            return Ok(Stage::Body(place, next));
        }
        self.reading = Reading::new(self.header.length.into());
        Ok(Stage::CheckBody(place))
    }

    /// Checks a part of the body in flash.
    fn check_body(&mut self, place: FlashPlace, check: &mut CheckBody<'_>) -> Result<Stage, Stop> {
        let body = self.store.flash.bytes(place).get(BODY_START..self.end());
        let body = body.unwrap_or_default();
        if self.reading.is_at_start() && Crc::of(body) != self.header.body_crc {
            return Err(self.fail(place, Stop::Verify));
        }
        let is_checked = check(&mut self.reading, &mut read::stored(body));
        match is_checked {
            Ok(true) => Ok(Stage::Header(place)),
            Ok(false) => Ok(Stage::CheckBody(place)),
            Err(_) if Crc::of(body) != self.header.body_crc => Err(self.fail(place, Stop::Verify)),
            Err(error) => Err(Stop::Refused(error)),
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
        self.header = self.header.completed(sequence, self.encoding.crc.value());
        Ok(self.erase_first(place, Next::Copy))
    }

    /// Makes the header of a place invalid and erases its first sector. An erase that is
    /// cut or fails could otherwise leave a header that reads as valid at some starts
    /// only.
    ///
    /// The erase follows whether or not the zeros succeed, and no other step comes in
    /// between. A write that is dropped there would leave the old header if the zeros do
    /// not hold.
    ///
    /// No write comes before the first call, so the store forgets its last write here. One
    /// that ends earlier has changed nothing, and the last one still counts.
    fn erase_first(&mut self, place: FlashPlace, mut next: Next) -> Stage {
        self.store.finished = None;
        let _is_written = self
            .store
            .flash
            .program(place, PageIndex::HEADER, &ZEROS)
            .is_ok();
        let is_reported = self.store.flash.erase(place, SectorIndex::FIRST).is_ok();
        let is_blank = [PageIndex::HEADER, PageIndex::CONFIRMATION]
            .iter()
            .all(|page| holds(&self.store.flash, place, *page, &BLANK));
        let is_erased = is_reported && is_blank;
        self.store.rescan();
        if !is_erased {
            self.store.fail(place);
            if let Next::Clean(cleaning) = &mut next {
                cleaning.has_failed = true;
            }
            return Stage::Invalidate(place, Zeros::Header, next);
        }
        self.store.end_erase(place);
        match next {
            Next::Clean(cleaning) => Stage::Clean(cleaning),
            Next::Copy => self.after_sector(place, SectorIndex::FIRST),
            Next::EraseCopies(erasing) => Stage::EraseCopies(erasing),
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

    /// Reads the flash again, remembers that a place has failed, and returns what to tell
    /// the user.
    fn fail(&mut self, place: FlashPlace, stop: Stop) -> Stop {
        self.store.rescan();
        self.fail_after_rescan(place, stop)
    }

    /// Does the same when the store has read the flash since the last write.
    fn fail_after_rescan(&mut self, place: FlashPlace, stop: Stop) -> Stop {
        self.store.fail(place);
        if self.store.has_no_good_place(self.header.slot, self.replace) {
            Stop::NoGoodPlace
        } else {
            stop
        }
    }

    fn invalidate(&mut self, place: FlashPlace, zeros: Zeros, next: Next) -> Result<Stage, Stop> {
        let page = match zeros {
            Zeros::Header => PageIndex::HEADER,
            Zeros::Confirmation { .. } => PageIndex::CONFIRMATION,
        };
        let is_written = self.store.flash.program(place, page, &ZEROS).is_ok();
        let keeps_page = !is_written || !holds(&self.store.flash, place, page, &ZEROS);
        let Zeros::Confirmation { keeps_header } = zeros else {
            let zeros = Zeros::Confirmation {
                keeps_header: keeps_page,
            };
            return Ok(Stage::Invalidate(place, zeros, next));
        };
        let has_failed = keeps_header || keeps_page;
        if !has_failed {
            self.store.end_erase(place);
        }
        self.store.rescan();
        match next {
            Next::Clean(cleaning) => Ok(Stage::Clean(cleaning)),
            Next::EraseCopies(mut erasing) => {
                erasing.has_failed |= has_failed;
                Ok(Stage::EraseCopies(erasing))
            }
            Next::Copy => Err(self.fail_after_rescan(place, Stop::Flash)),
        }
    }

    /// Goes on with erasing after no mark could be written. The store has read the flash
    /// since the last write.
    fn start_erasing(&mut self) {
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
        let slot = self.header.slot;
        let is_newest = is_last && self.store.has_copy_of(slot, place);
        if is_newest && self.store.has_other_copy(slot, place) {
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
