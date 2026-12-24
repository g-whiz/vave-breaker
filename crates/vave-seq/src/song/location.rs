//! The parts of a song that a history keeps and puts back.

use vave_mod::{LANES, LaneIndex};

use super::{LaneView, Song, clip_mut, note_mut, release_page};
use crate::{
    CLIP_NOTES, CLIPS, ClipId, ClipSettings, ClipStep, Edit, Key, LaneSettings, Launch, Mode,
    NOTES_PER_CHUNK, Note, PAGES_PER_LANE, Pitch, SceneIndex, TRACKS, TrackIndex, TuningOffset,
    UserTuningIndex,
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

    pub(crate) fn all() -> impl Iterator<Item = Self> {
        (0..CLIP_CELLS).filter_map(Self::new)
    }

    fn note(place: usize) -> Option<Self> {
        Self::new(place).filter(|_| place < CLIP_NOTES)
    }

    fn lane_settings(lane: LaneIndex) -> Option<Self> {
        Self::new(FIRST_LANE + usize::from(lane.number()))
    }

    fn value(lane: LaneIndex, step: ClipStep) -> Option<Self> {
        let part = Lane::page_position(step) * PARTS_PER_PAGE + Page::part_position(step);
        Self::new(FIRST_PART + usize::from(lane.number()) * LANE_PARTS + part)
    }

    pub(crate) fn number(self) -> usize {
        usize::from(self.0)
    }

    /// Returns the lane whose settings or values the cell holds.
    pub(crate) fn lane(self) -> Option<LaneIndex> {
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

    /// Returns whether a cleared clip has the same content.
    pub(crate) fn is_blank(&self) -> bool {
        match self {
            Self::NoNote(..) => true,
            Self::Values(_, _, values) => *values == PagePart::EMPTY,
            Self::Lane(_, _, settings) => settings.is_none(),
            Self::Settings(_, settings) => *settings == Clip::EMPTY.settings,
            _ => false,
        }
    }
}

/// What an edit can change.
#[derive(Debug)]
pub(crate) enum Touched {
    /// At most two places.
    Few([Option<Location>; 2]),
    /// The cells of a clip that belong to a lane, or all of them. No limit of the
    /// song refuses the edit.
    Cells(ClipId, Option<LaneIndex>),
    /// The whole song.
    Everything,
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
    /// Returns a number that is another one after every change.
    pub(crate) const fn changes(&self) -> u32 {
        self.changes
    }

    pub(crate) fn touched(&self, edit: &Edit) -> Touched {
        let cell = |clip, cell: Option<Cell>| cell.map(|cell| Location::Cell(clip, cell));
        let one = |place| Touched::Few([place, None]);
        match *edit {
            Edit::Reset => Touched::Everything,
            Edit::Clear(clip) => Touched::Cells(clip, None),
            Edit::Lane(clip, lane, None) => Touched::Cells(clip, Some(lane)),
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
                let note = self.clip(clip).note_at(step, pitch);
                let place = note.and_then(|note| self.note_place(clip, note.step(), pitch));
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

    /// Returns whether putting an entry back may take a chunk or a page.
    pub(crate) fn needs_room(&self, entry: &Entry) -> bool {
        match entry {
            Entry::Note(..) => true,
            Entry::Values(clip, cell, _) => self.page(*clip, *cell).is_none(),
            _ => false,
        }
    }

    /// Puts an entry back, which then holds what was there before.
    pub(crate) fn exchange(&mut self, entry: &mut Entry, counts: &mut NoteCounts) {
        let Some(present) = self.entry(entry.place()) else {
            return;
        };
        match core::mem::replace(entry, present) {
            Entry::NoNote(id, _) => {
                if matches!(present, Entry::Note(..)) {
                    count(&mut counts.removed, id);
                }
            }
            Entry::Note(id, cell, note) => {
                if matches!(present, Entry::NoNote(..)) {
                    count(&mut counts.added, id);
                }
                self.put_note(id, cell, note);
            }
            Entry::Values(id, cell, values) => {
                self.put_values(id, cell, values);
                self.revise(id);
            }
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
            Entry::Other(_) => {}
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
            _ => {}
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

    fn put_note(&mut self, id: ClipId, cell: Cell, note: Note) {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return;
        };
        if let Some(chunk) = clip.chunks.get_mut(cell.number() / NOTES_PER_CHUNK)
            && chunk.is_none()
        {
            *chunk = self.chunks.take([Note::UNUSED; NOTES_PER_CHUNK]);
        }
        if let Some(entry) = note_mut(&mut self.chunks, clip, cell.number()) {
            *entry = note;
        }
    }

    fn put_values(&mut self, id: ClipId, cell: Cell, values: PagePart) {
        let (page, part) = cell.part();
        let Some(entry) = cell
            .lane()
            .and_then(|lane| clip_mut(&mut self.clips, id)?.lane_mut(lane)?.as_mut())
            .and_then(|lane| lane.pages.get_mut(page))
        else {
            return;
        };
        if entry.is_none() && values != PagePart::EMPTY {
            *entry = self.pages.take(Page::EMPTY);
        }
        if let Some(page) = entry.and_then(|index| self.pages.get_mut(index)) {
            page.set_part(part, values);
        }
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
