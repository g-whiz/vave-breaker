//! The parts of a song that a history keeps and puts back.

use vave_mod::{LANES, LaneIndex};

use super::{LaneView, Song, SwungNotes, clip_mut, release_page};
use crate::{
    CLIP_NOTES, CLIPS, ClipId, ClipSettings, ClipStep, Edit, Key, LaneSettings, Launch, Mode,
    NOTES_PER_CHUNK, Note, PAGES_PER_LANE, Pitch, SceneIndex, Swing, SwingGrid, TRACKS, TrackIndex,
    TuningOffset, UserTuningIndex,
    clip::{Clip, Lane, PARTS_PER_PAGE, Page, PagePart},
};

const LANE_PARTS: usize = PAGES_PER_LANE * PARTS_PER_PAGE;
const FIRST_PART: usize = CLIP_NOTES;
const FIRST_LANE: usize = FIRST_PART + LANES * LANE_PARTS;
const SETTINGS: usize = FIRST_LANE + LANES;

/// The number of cells of a clip.
pub(crate) const CLIP_CELLS: usize = SETTINGS + 1;

const HALF_TUNING: usize = 6;

const _: () = {
    assert!(CLIP_CELLS == 233);
    assert!(size_of::<Entry>() == 16);
};

/// A part of a clip: one of its places for notes, some neighbouring steps of a
/// lane, the settings of a lane, or those of the clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell(u8);

impl Cell {
    const SETTINGS: Self = Self(SETTINGS.to_le_bytes()[0]);

    fn new(number: usize) -> Option<Self> {
        (number < CLIP_CELLS).then_some(Self(number.to_le_bytes()[0]))
    }

    fn note(place: usize) -> Option<Self> {
        Self::new(place).filter(|_| place < CLIP_NOTES)
    }

    fn lane_settings(lane: LaneIndex) -> Option<Self> {
        Self::new(FIRST_LANE + usize::from(lane.number()))
    }

    fn value(lane: LaneIndex, step: ClipStep) -> Option<Self> {
        Self::page_part(lane, Lane::page_position(step), Page::part_position(step))
    }

    fn page_part(lane: LaneIndex, page: usize, part: usize) -> Option<Self> {
        let part = page * PARTS_PER_PAGE + part;
        Self::new(FIRST_PART + usize::from(lane.number()) * LANE_PARTS + part)
    }

    pub(crate) const fn byte(self) -> u8 {
        self.0
    }

    fn number(self) -> usize {
        usize::from(self.0)
    }

    /// Returns the lane whose settings or values the cell holds.
    fn lane(self) -> Option<LaneIndex> {
        let number = self.number();
        let lane = if number >= FIRST_LANE {
            number - FIRST_LANE
        } else {
            number.checked_sub(FIRST_PART)? / LANE_PARTS
        };
        LaneIndex::new(lane.to_le_bytes()[0]).ok()
    }

    /// Returns the places of the page in its lane and of the part in its page.
    fn part(self) -> (usize, usize) {
        let part = self.number().saturating_sub(FIRST_PART) % LANE_PARTS;
        (part / PARTS_PER_PAGE, part % PARTS_PER_PAGE)
    }
}

/// A part of a song that an [`Entry`] holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Location {
    Cell(ClipId, Cell),
    Launch(SceneIndex, TrackIndex),
    SceneMode(SceneIndex),
    LowerTuning(UserTuningIndex),
    UpperTuning(UserTuningIndex),
    Seed,
    Other(u16),
}

/// The number of bytes of a value of [`Other`].
pub const OTHER_BYTES: usize = 12;

/// A value that lies outside the song, in a step of a [`History`](crate::History).
///
/// The crate reads neither the key nor the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Other {
    key: u16,
    value: [u8; OTHER_BYTES],
}

impl Other {
    /// Creates a value for the place that the caller knows by `key`.
    #[must_use]
    pub const fn new(key: u16, value: [u8; OTHER_BYTES]) -> Self {
        Self { key, value }
    }

    /// Returns the key of the place.
    #[must_use]
    pub const fn key(self) -> u16 {
        self.key
    }

    /// Returns the value.
    #[must_use]
    pub const fn value(self) -> [u8; OTHER_BYTES] {
        self.value
    }

    pub(crate) const fn set_value(&mut self, value: [u8; OTHER_BYTES]) {
        self.value = value;
    }
}

/// The content of a place at another time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Entry {
    NoNote(ClipId, Cell),
    Note(ClipId, Cell, Note),
    Values(ClipId, Cell, PagePart),
    Lane(ClipId, Cell, Option<LaneSettings>),
    Settings(ClipId, ClipSettings),
    Launch(SceneIndex, TrackIndex, Launch),
    SceneMode(SceneIndex, Option<(Key, Mode)>),
    LowerTuning(UserTuningIndex, [TuningOffset; HALF_TUNING]),
    UpperTuning(UserTuningIndex, [TuningOffset; HALF_TUNING]),
    Seed(u32),
    Other(Other),
}

impl Entry {
    pub(crate) const fn place(&self) -> Location {
        match *self {
            Self::NoNote(clip, cell)
            | Self::Note(clip, cell, _)
            | Self::Values(clip, cell, _)
            | Self::Lane(clip, cell, _) => Location::Cell(clip, cell),
            Self::Settings(clip, _) => Location::Cell(clip, Cell::SETTINGS),
            Self::Launch(scene, track, _) => Location::Launch(scene, track),
            Self::SceneMode(scene, _) => Location::SceneMode(scene),
            Self::LowerTuning(index, _) => Location::LowerTuning(index),
            Self::UpperTuning(index, _) => Location::UpperTuning(index),
            Self::Seed(_) => Location::Seed,
            Self::Other(other) => Location::Other(other.key()),
        }
    }
}

/// What an edit can change.
#[derive(Debug)]
pub(crate) enum Touched {
    /// At most two places.
    Few([Option<Location>; 2]),
    /// Some of the cells of a clip. No limit of the song refuses the edit.
    Cells(ClipId, Content<'static>),
    /// The notes of a clip that a swing moves.
    Swung(ClipId, SwingGrid, Swing),
    /// The whole song.
    Everything,
}

/// The part of a clip that an edit can change.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Content<'a> {
    /// All that the clip has.
    All,
    /// The notes that get another place or length.
    Moved(&'a SwungNotes),
    /// A lane with its values.
    Lane(LaneIndex),
}

/// Whether an exchange may take a chunk or a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Room {
    Take,
    Leave,
}

/// What an exchange has done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exchanged {
    Done,
    /// The place is empty now, so its chunk or page may be unused.
    Emptied,
    /// Nothing, because the entry needs a chunk or a page.
    NeedsRoom,
}

/// Whether a place for a note held one.
#[derive(Clone, Copy, Debug)]
enum NoteBefore {
    Present,
    Absent,
}

/// How many notes each clip gets and loses while entries are exchanged.
///
/// The counts of the clips stay as they were until all entries of a stage are
/// done, because the entries come in no particular order.
#[derive(Debug, Default)]
pub(crate) struct NoteCounts {
    added: [[u8; CLIPS]; TRACKS],
    removed: [[u8; CLIPS]; TRACKS],
}

impl Song {
    /// Returns a number that is another one after every change of the content. An
    /// edit without an effect leaves it.
    pub(crate) const fn changes(&self) -> u32 {
        self.changes
    }

    /// Returns a number for each track, which is another one after a new module or a
    /// modulator of another kind.
    pub(crate) const fn module_changes(&self) -> &[u32; TRACKS] {
        &self.module_changes
    }

    pub(crate) fn touched(&self, edit: &Edit) -> Touched {
        let cell = |clip, cell: Option<Cell>| cell.map(|cell| Location::Cell(clip, cell));
        let one = |place| Touched::Few([place, None]);
        match *edit {
            Edit::Reset => Touched::Everything,
            Edit::Clear(clip) => Touched::Cells(clip, Content::All),
            Edit::Lane(clip, lane, None) => Touched::Cells(clip, Content::Lane(lane)),
            Edit::Swing { clip, grid, amount } => Touched::Swung(clip, grid, amount),
            Edit::Settings(clip, _) => one(cell(clip, Some(Cell::SETTINGS))),
            Edit::Lane(clip, lane, Some(_)) => one(cell(clip, Cell::lane_settings(lane))),
            Edit::Value(clip, lane, step, _) => one(cell(clip, Cell::value(lane, step))),
            Edit::Note(clip, note) => {
                let place = self.note_place(clip, note.step(), note.pitch());
                let place = place.unwrap_or_else(|| self.note_count(clip));
                one(cell(clip, Cell::note(place)))
            }
            Edit::RemoveNote(clip, step, pitch) => {
                let place = self.note_place(clip, step, pitch);
                let last = place.and_then(|_| self.note_count(clip).checked_sub(1));
                let last = last.filter(|last| Some(*last) != place);
                Touched::Few([place, last].map(|place| cell(clip, Cell::note(place?))))
            }
            Edit::Split(clip, step, pitch) => {
                let sounding = self.clip(clip).sounding_note(step, pitch);
                let place = sounding.map(|(place, _, _)| place);
                let places = [place, Some(self.note_count(clip))];
                Touched::Few(places.map(|place| cell(clip, Cell::note(place?))))
            }
            Edit::Launch(scene, track, _) => one(Some(Location::Launch(scene, track))),
            Edit::SceneMode(scene, _) => one(Some(Location::SceneMode(scene))),
            Edit::Tuning(index, _) => {
                Touched::Few([Location::LowerTuning(index), Location::UpperTuning(index)].map(Some))
            }
            Edit::Seed(_) => one(Some(Location::Seed)),
        }
    }

    /// Returns the present content of a place, or `None` outside the song.
    pub(crate) fn entry(&self, place: Location) -> Option<Entry> {
        Some(match place {
            Location::Cell(id, cell) => {
                let clip = self.clip(id);
                if cell.number() < FIRST_PART {
                    let note = self.note_in(id, cell);
                    return Some(
                        note.map_or(Entry::NoNote(id, cell), |note| Entry::Note(id, cell, note)),
                    );
                }
                let Some(lane) = cell.lane() else {
                    return Some(Entry::Settings(id, clip.settings()));
                };
                if cell.number() < FIRST_LANE {
                    let (_, part) = cell.part();
                    let page = self.page(id, cell);
                    let values = page.map_or(PagePart::EMPTY, |page| page.part(part));
                    return Some(Entry::Values(id, cell, values));
                }
                Entry::Lane(id, cell, clip.lane(lane).map(LaneView::settings))
            }
            Location::Launch(scene, track) => {
                Entry::Launch(scene, track, self.scene(scene).launch(track))
            }
            Location::SceneMode(scene) => Entry::SceneMode(scene, self.scene(scene).mode()),
            Location::LowerTuning(index) => {
                let offsets = self.tuning(index).offsets();
                Entry::LowerTuning(index, *offsets.first_chunk()?)
            }
            Location::UpperTuning(index) => {
                let offsets = self.tuning(index).offsets();
                Entry::UpperTuning(index, *offsets.last_chunk()?)
            }
            Location::Seed => Entry::Seed(self.seed),
            Location::Other(_) => return None,
        })
    }

    /// Calls `visit` with everything in a clip that a cleared one does not have, or
    /// only with a part of it.
    pub(crate) fn visit_content(
        &self,
        id: ClipId,
        content: Content<'_>,
        mut visit: impl FnMut(Cell, Entry),
    ) {
        let view = self.clip(id);
        for (place, note) in view.notes().enumerate() {
            let is_visited = match content {
                Content::All => true,
                Content::Moved(swung) => swung.moved(place, note) != note,
                Content::Lane(_) => false,
            };
            if is_visited && let Some(cell) = Cell::note(place) {
                visit(cell, Entry::Note(id, cell, note));
            }
        }
        if matches!(content, Content::All) && view.settings() != Clip::EMPTY.settings {
            visit(Cell::SETTINGS, Entry::Settings(id, view.settings()));
        }
        let is_visited = |index: &LaneIndex| match content {
            Content::All => true,
            Content::Moved(_) => false,
            Content::Lane(lane) => lane == *index,
        };
        for index in LaneIndex::all().filter(is_visited) {
            let Some(lane) = view.clip.lane(index) else {
                continue;
            };
            if let Some(cell) = Cell::lane_settings(index) {
                visit(cell, Entry::Lane(id, cell, Some(lane.settings)));
            }
            for (number, page) in lane.pages.iter().enumerate() {
                let Some(page) = page.and_then(|page| self.pages.get(page)) else {
                    continue;
                };
                for part in 0..PARTS_PER_PAGE {
                    let values = page.part(part);
                    if values != PagePart::EMPTY
                        && let Some(cell) = Cell::page_part(index, number, part)
                    {
                        visit(cell, Entry::Values(id, cell, values));
                    }
                }
            }
        }
    }

    /// Puts an entry back, which then holds what was there before.
    pub(crate) fn exchange(
        &mut self,
        entry: &mut Entry,
        room: Room,
        counts: &mut NoteCounts,
    ) -> Exchanged {
        match entry {
            Entry::NoNote(id, cell) => {
                let (id, cell) = (*id, *cell);
                let Some(note) = self.note_in(id, cell) else {
                    return Exchanged::Done;
                };
                count(&mut counts.removed, id);
                *entry = Entry::Note(id, cell, note);
                Exchanged::Emptied
            }
            Entry::Note(id, cell, note) => {
                let (id, cell) = (*id, *cell);
                match self.exchange_note(id, cell, note, room) {
                    Some(NoteBefore::Present) => Exchanged::Done,
                    Some(NoteBefore::Absent) => {
                        count(&mut counts.added, id);
                        *entry = Entry::NoNote(id, cell);
                        Exchanged::Done
                    }
                    None => Exchanged::NeedsRoom,
                }
            }
            Entry::Values(id, cell, values) => self.exchange_values(*id, *cell, values, room),
            Entry::Lane(..)
            | Entry::Settings(..)
            | Entry::Launch(..)
            | Entry::SceneMode(..)
            | Entry::LowerTuning(..)
            | Entry::UpperTuning(..)
            | Entry::Seed(_)
            | Entry::Other(_) => {
                self.exchange_item(entry);
                Exchanged::Done
            }
        }
    }

    /// Exchanges an entry that takes and leaves no room.
    fn exchange_item(&mut self, entry: &mut Entry) {
        let Some(present) = self.entry(entry.place()) else {
            return;
        };
        match core::mem::replace(entry, present) {
            Entry::Lane(id, cell, settings) => {
                self.put_lane(id, cell, settings);
                self.revise(id);
            }
            Entry::Settings(id, settings) => {
                if let Some(clip) = clip_mut(&mut self.clips, id) {
                    clip.settings = settings;
                }
                self.revise(id);
            }
            Entry::Launch(scene, track, launch) => {
                if let Some(entry) = self
                    .scenes
                    .get_mut(scene.position())
                    .and_then(|scene| scene.launches.get_mut(track.position()))
                {
                    *entry = launch;
                }
            }
            Entry::SceneMode(scene, mode) => {
                if let Some(scene) = self.scenes.get_mut(scene.position()) {
                    scene.mode = mode;
                }
            }
            Entry::LowerTuning(index, offsets) => {
                if let Some(half) = self
                    .tunings
                    .get_mut(index.position())
                    .and_then(|tuning| tuning.offsets_mut().first_chunk_mut())
                {
                    *half = offsets;
                }
            }
            Entry::UpperTuning(index, offsets) => {
                if let Some(half) = self
                    .tunings
                    .get_mut(index.position())
                    .and_then(|tuning| tuning.offsets_mut().last_chunk_mut())
                {
                    *half = offsets;
                }
            }
            Entry::Seed(seed) => self.seed = seed,
            Entry::NoNote(..) | Entry::Note(..) | Entry::Values(..) | Entry::Other(_) => {}
        }
    }

    /// Exchanges a note with the one in its place, or returns `None` when its
    /// chunk is missing.
    fn exchange_note(
        &mut self,
        id: ClipId,
        cell: Cell,
        note: &mut Note,
        room: Room,
    ) -> Option<NoteBefore> {
        let place = cell.number();
        let clip = clip_mut(&mut self.clips, id)?;
        let chunk = clip.chunks.get_mut(place / NOTES_PER_CHUNK)?;
        if chunk.is_none() && room == Room::Take {
            *chunk = self.chunks.take([Note::UNUSED; NOTES_PER_CHUNK]);
        }
        let notes = self.chunks.get_mut((*chunk)?)?;
        core::mem::swap(notes.get_mut(place % NOTES_PER_CHUNK)?, note);
        Some(if place < usize::from(clip.note_count) {
            NoteBefore::Present
        } else {
            NoteBefore::Absent
        })
    }

    fn exchange_values(
        &mut self,
        id: ClipId,
        cell: Cell,
        values: &mut PagePart,
        room: Room,
    ) -> Exchanged {
        let (page, part) = cell.part();
        let entry = clip_mut(&mut self.clips, id)
            .and_then(|clip| clip.lane_mut(cell.lane()?)?.as_mut())
            .and_then(|lane| lane.pages.get_mut(page));
        let mut index = entry.as_ref().and_then(|entry| **entry);
        if index.is_none() {
            if *values == PagePart::EMPTY {
                return Exchanged::Done;
            }
            if let Some(entry) = entry
                && room == Room::Take
            {
                index = self.pages.take(Page::EMPTY);
                *entry = index;
            }
        }
        let Some(page) = index.and_then(|index| self.pages.get_mut(index)) else {
            return Exchanged::NeedsRoom;
        };
        let is_empty = page.exchange_part(part, values);
        self.revise(id);
        if is_empty {
            Exchanged::Emptied
        } else {
            Exchanged::Done
        }
    }

    /// Takes over the numbers of notes, and starts them again from 0.
    pub(crate) fn settle(&mut self, counts: &mut NoteCounts) {
        let changes = counts.added.iter().zip(&counts.removed);
        for (clips, (added, removed)) in self.clips.iter_mut().zip(changes) {
            for (clip, (added, removed)) in clips.iter_mut().zip(added.iter().zip(removed)) {
                clip.note_count = clip.note_count.saturating_sub(*removed) + *added;
            }
        }
        *counts = NoteCounts::default();
        self.count_change();
    }

    /// Releases the chunk or the page of a place if it holds nothing any more.
    pub(crate) fn release_unused(&mut self, entry: &Entry) {
        match *entry {
            Entry::NoNote(id, cell) | Entry::Note(id, cell, _) => {
                let Some(clip) = clip_mut(&mut self.clips, id) else {
                    return;
                };
                let chunk = cell.number() / NOTES_PER_CHUNK;
                if chunk * NOTES_PER_CHUNK >= usize::from(clip.note_count)
                    && let Some(chunk) = clip.chunks.get_mut(chunk).and_then(Option::take)
                {
                    self.chunks.release(chunk);
                }
            }
            Entry::Values(id, cell, _) if self.page(id, cell).is_some_and(Page::is_empty) => {
                let (page, _) = cell.part();
                let page = cell
                    .lane()
                    .and_then(|lane| clip_mut(&mut self.clips, id)?.lane_mut(lane)?.as_mut())
                    .and_then(|lane| lane.pages.get_mut(page)?.take());
                release_page(&mut self.pages, page);
            }
            Entry::Values(..)
            | Entry::Lane(..)
            | Entry::Settings(..)
            | Entry::Launch(..)
            | Entry::SceneMode(..)
            | Entry::LowerTuning(..)
            | Entry::UpperTuning(..)
            | Entry::Seed(_)
            | Entry::Other(_) => {}
        }
    }

    pub(super) const fn count_change(&mut self) {
        self.changes = self.changes.wrapping_add(1);
    }

    fn revise(&mut self, id: ClipId) {
        if let Some(revision) = self
            .revisions
            .get_mut(id.track().position())
            .and_then(|clips| clips.get_mut(id.clip().position()))
        {
            *revision = revision.wrapping_add(1);
        }
    }

    fn note_count(&self, id: ClipId) -> usize {
        usize::from(self.clip(id).clip.note_count)
    }

    fn note_place(&self, id: ClipId, step: ClipStep, pitch: Pitch) -> Option<usize> {
        let mut notes = self.clip(id).notes();
        notes.position(|note| note.step() == step && note.pitch() == pitch)
    }

    fn note_in(&self, id: ClipId, cell: Cell) -> Option<Note> {
        let place = cell.number();
        let clip = self.clip(id).clip;
        if place >= usize::from(clip.note_count) {
            return None;
        }
        let chunk = (*clip.chunks.get(place / NOTES_PER_CHUNK)?)?;
        let chunk = self.chunks.get(chunk)?;
        chunk.get(place % NOTES_PER_CHUNK).copied()
    }

    fn page(&self, id: ClipId, cell: Cell) -> Option<&Page> {
        let (page, _) = cell.part();
        let lane = self.clip(id).clip.lane(cell.lane()?)?;
        self.pages.get((*lane.pages.get(page)?)?)
    }

    /// Sets the settings of a lane, which keeps its pages, or removes a lane whose
    /// pages are released.
    fn put_lane(&mut self, id: ClipId, cell: Cell, settings: Option<LaneSettings>) {
        if let Some(entry) = cell
            .lane()
            .and_then(|lane| clip_mut(&mut self.clips, id)?.lane_mut(lane))
        {
            let pages = entry.map_or_default(|lane| lane.pages);
            *entry = settings.map(|settings| Lane { settings, pages });
        }
    }
}

fn count(counts: &mut [[u8; CLIPS]; TRACKS], id: ClipId) {
    if let Some(count) = counts
        .get_mut(id.track().position())
        .and_then(|clips| clips.get_mut(id.clip().position()))
    {
        *count += 1;
    }
}
