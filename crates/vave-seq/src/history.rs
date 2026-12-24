use core::ops::Range;

use crate::{
    ClipId, Edit, EditError, OTHER_BYTES, Other, SceneIndex, Song, UserTuningIndex,
    song::{Cell, Entry, Location, NoteCounts, Touched},
};

/// The number of entries. A position in the ring is a byte, which wraps around.
const ENTRIES: u16 = 256;

const _: () = assert!(size_of::<History>() == 4_140);

/// What an undo or a redo has changed, which a screen can then show.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changed {
    /// A clip.
    Clip(ClipId),
    /// A scene.
    Scene(SceneIndex),
    /// A tuning that the user edited.
    Tuning(UserTuningIndex),
    /// The seed of all random values.
    Seed,
    /// Something outside the song, with the key of its [`Other`].
    Other(u16),
}

/// The last changes of a [`Song`], in steps that the user can take back.
///
/// A step holds what its edits have replaced. It begins with the first change
/// after [`end_step`](Self::end_step), so the caller decides what one step is for
/// the user. A place that changes many times in a step takes room only once.
///
/// The history has room for 256 replaced notes or values. When it is full, it
/// loses the oldest steps. Any step fits that changes at most one clip. A larger
/// one can become several steps.
///
/// Every edit of the song has to go through [`apply`](Self::apply). After a change
/// that the history does not know, such as [`Song::apply`] or a new module in
/// [`Song::change_patch`], it forgets all steps, because their places can have a
/// new meaning. A program that puts another song in the place of this one calls
/// [`clear`](Self::clear).
///
/// The functions allocate nothing, have a bounded cost, and are safe to call in the
/// audio path. Each of them does all of its changes at once, so a player that
/// reads the song between two calls never sees half a step.
///
/// # Examples
///
/// ```
/// use vave_seq::{
///     Changed, ClipId, ClipIndex, ClipStep, Edit, History, Level, Note, NoteLength, NoteNumber,
///     Pitch, Song, TrackIndex,
/// };
///
/// let (mut song, mut history) = (Song::new(), History::new());
/// let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
/// let kick = Pitch::Note(NoteNumber::new(36)?);
/// let note = Note::new(ClipStep::new(4)?, NoteLength::new(240)?, kick);
/// history.apply(&mut song, &Edit::Note(clip, note))?;
/// history.end_step(&song);
///
/// for level in 1..=40 {
///     let note = note.with_level(Level::new(level)?);
///     history.apply(&mut song, &Edit::Note(clip, note))?;
/// }
/// history.end_step(&song);
///
/// let changed = history.undo(&mut song, |other| other.value());
/// assert_eq!(changed, Some(Changed::Clip(clip)));
/// assert!(song.clip(clip).notes().eq([note]));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct History {
    entries: [Entry; ENTRIES as usize],
    /// The positions at which a step starts.
    starts: Bits,
    /// The number of changes of the song after the last one that is known.
    song_changes: u32,
    /// The number of entries that undo can put back.
    done: u16,
    /// The number of entries after them that redo can put back.
    undone: u16,
    /// The number of entries of the step that has not ended.
    open: u16,
    /// The position of the first entry.
    oldest: u8,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    /// Creates a history without steps.
    ///
    /// The value takes about 4 KiB. A constant or a static holds the result without
    /// the temporary copies that a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [Entry::Seed(0); ENTRIES as usize],
            starts: Bits::NONE,
            song_changes: 0,
            done: 0,
            undone: 0,
            open: 0,
            oldest: 0,
        }
    }

    /// Forgets all steps.
    pub const fn clear(&mut self) {
        self.done = 0;
        self.undone = 0;
        self.open = 0;
    }

    /// Applies a change to the song and adds it to the present step.
    ///
    /// The first change after an undo takes away what redo could bring back. An
    /// edit that changes nothing does not. [`Edit::Reset`] cannot be undone and
    /// empties the history.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the song as it was.
    pub fn apply(&mut self, song: &mut Song, edit: &Edit) -> Result<(), EditError> {
        self.follow(song);
        match song.touched(edit) {
            Touched::Few(places) => {
                if self.open + 2 > ENTRIES {
                    self.end_step(song);
                }
                let entries = places.map(|place| song.entry(place?));
                song.apply(edit)?;
                for entry in entries.into_iter().flatten() {
                    if is_changed(song, &entry) {
                        self.keep(entry);
                    }
                }
            }
            Touched::Cells(clip, lane) => {
                self.keep_cells(song, clip, |cell| lane.is_none() || cell.lane() == lane);
                song.apply(edit)?;
            }
            Touched::Everything => {
                song.apply(edit)?;
                self.clear();
            }
        }
        self.song_changes = song.changes();
        Ok(())
    }

    /// Adds a change outside the song to the present step.
    ///
    /// `previous` holds the value from before the change. If the step already has a
    /// value with this key, that one stays, because it is the older one. The
    /// history cannot compare the value with the present one, so the caller
    /// records only what has changed.
    pub fn record(&mut self, song: &Song, previous: Other) {
        self.follow(song);
        if self.open == ENTRIES {
            self.end_step(song);
        }
        self.keep(Entry::Other(previous));
    }

    /// Ends the present step, so that the next change begins another one.
    ///
    /// A step whose changes have cancelled each other out is forgotten.
    pub fn end_step(&mut self, song: &Song) {
        self.follow(song);
        let mut step = self.present_step();
        let has_changed = step.any(|offset| {
            self.entry(offset)
                .is_some_and(|entry| is_changed(song, entry))
        });
        if !has_changed {
            self.done -= self.open;
        }
        self.open = 0;
    }

    /// Takes back the last step, after ending the present one.
    ///
    /// Returns what the first change of the step was, or `None` if there is no
    /// step. `exchange` gets each value of [`record`](Self::record) in the step, in
    /// no particular order. It puts the value back and returns the one that it
    /// replaces, for the redo.
    pub fn undo(
        &mut self,
        song: &mut Song,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        self.end_step(song);
        let start = (0..self.done).rev().find(|offset| self.is_start(*offset))?;
        let step = start..self.done;
        self.undone += self.done - start;
        self.done = start;
        self.exchange_step(song, step, exchange)
    }

    /// Does the step again that was undone last.
    ///
    /// Returns the same as [`undo`](Self::undo), or `None` if there is no such step
    /// or if something has changed since.
    pub fn redo(
        &mut self,
        song: &mut Song,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        self.follow(song);
        if self.undone == 0 {
            return None;
        }
        let end = self.done + self.undone;
        let next = (self.done + 1..end).find(|offset| self.is_start(*offset));
        let step = self.done..next.unwrap_or(end);
        self.undone = end - step.end;
        self.done = step.end;
        self.exchange_step(song, step, exchange)
    }

    /// Forgets all steps if the song has changed without the history.
    const fn follow(&mut self, song: &Song) {
        if self.song_changes != song.changes() {
            self.clear();
            self.song_changes = song.changes();
        }
    }

    const fn present_step(&self) -> Range<u16> {
        self.done - self.open..self.done
    }

    const fn position(&self, offset: u16) -> u8 {
        self.oldest.wrapping_add(offset.to_le_bytes()[0])
    }

    fn is_start(&self, offset: u16) -> bool {
        self.starts.contains(self.position(offset))
    }

    fn entry(&self, offset: u16) -> Option<&Entry> {
        self.entries.get(usize::from(self.position(offset)))
    }

    /// Adds an entry to the present step, unless the step has one for its place.
    fn keep(&mut self, entry: Entry) {
        let place = entry.place();
        let is_kept = self
            .present_step()
            .any(|offset| self.entry(offset).map(Entry::place) == Some(place));
        if !is_kept {
            self.make_room(1);
            self.push(entry);
        }
    }

    /// Adds what a clip has in the cells that an edit empties.
    fn keep_cells(&mut self, song: &Song, clip: ClipId, is_emptied: impl Fn(Cell) -> bool) {
        let entries = |kept: Bits| {
            let is_emptied = &is_emptied;
            Cell::all()
                .filter(move |cell| {
                    is_emptied(*cell) && !kept.contains(cell.number().to_le_bytes()[0])
                })
                .filter_map(|cell| song.entry(Location::Cell(clip, cell)))
                .filter(|entry| !entry.is_blank())
        };
        let count = |kept| entries(kept).fold(0_u16, |count, _| count + 1);
        let mut kept = self.kept_cells(clip);
        let mut missing = count(kept);
        if self.open + missing > ENTRIES {
            self.end_step(song);
            kept = Bits::NONE;
            missing = count(kept);
        }
        if missing > 0 {
            self.make_room(missing);
        }
        for entry in entries(kept) {
            self.push(entry);
        }
    }

    /// Returns the numbers of the cells of a clip that the present step holds.
    fn kept_cells(&self, clip: ClipId) -> Bits {
        let mut cells = Bits::NONE;
        for offset in self.present_step() {
            if let Some(Location::Cell(id, cell)) = self.entry(offset).map(Entry::place)
                && id == clip
            {
                cells.insert(cell.number().to_le_bytes()[0]);
            }
        }
        cells
    }

    /// Forgets the undone steps, and the oldest ones until `count` entries fit
    /// beside the present step.
    fn make_room(&mut self, count: u16) {
        self.undone = 0;
        while self.done + count > ENTRIES {
            let next = (1..self.done).find(|offset| self.is_start(*offset));
            let length = next.unwrap_or(self.done);
            self.oldest = self.position(length);
            self.done -= length;
        }
    }

    fn push(&mut self, entry: Entry) {
        let position = self.position(self.done);
        if let Some(place) = self.entries.get_mut(usize::from(position)) {
            *place = entry;
        }
        if self.open == 0 {
            self.starts.insert(position);
        } else {
            self.starts.remove(position);
        }
        self.done += 1;
        self.open += 1;
    }

    fn exchange_step(
        &mut self,
        song: &mut Song,
        step: Range<u16>,
        mut exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        let first = self.entry(step.start).map(Entry::place);
        self.exchange_entries(song, step.clone());
        for offset in step {
            let position = usize::from(self.position(offset));
            if let Some(Entry::Other(other)) = self.entries.get_mut(position) {
                other.set_value(exchange(*other));
            }
        }
        first.map(|place| match place {
            Location::Cell(clip, _) => Changed::Clip(clip),
            Location::Launch(scene, _) | Location::SceneMode(scene) => Changed::Scene(scene),
            Location::LowerTuning(index) | Location::UpperTuning(index) => Changed::Tuning(index),
            Location::Seed => Changed::Seed,
            Location::Other(key) => Changed::Other(key),
        })
    }

    /// Exchanges the entries of a step with the song.
    ///
    /// What takes room comes last, after everything else has given its room back.
    /// The song has held the result before, so there is always enough. A lane
    /// changes after the values that go and before those that come.
    fn exchange_entries(&mut self, song: &mut Song, step: Range<u16>) {
        let mut needs_room = Bits::NONE;
        let mut counts = NoteCounts::default();
        for offset in step.clone() {
            let position = self.position(offset);
            if let Some(entry) = self.entries.get_mut(usize::from(position)) {
                if song.needs_room(entry) {
                    needs_room.insert(position);
                } else if !matches!(entry, Entry::Lane(..)) {
                    song.exchange(entry, &mut counts);
                }
            }
        }
        song.settle(&mut counts);
        for offset in step.clone() {
            if let Some(entry) = self.entry(offset) {
                song.release_unused(entry);
            }
        }
        for is_lane in [true, false] {
            for offset in step.clone() {
                let position = self.position(offset);
                if let Some(entry) = self.entries.get_mut(usize::from(position))
                    && matches!(entry, Entry::Lane(..)) == is_lane
                    && (is_lane || needs_room.contains(position))
                {
                    song.exchange(entry, &mut counts);
                }
            }
        }
        song.settle(&mut counts);
        self.song_changes = song.changes();
    }
}

/// Returns whether the song holds something else than an entry. A value outside the
/// song counts as changed.
fn is_changed(song: &Song, entry: &Entry) -> bool {
    song.entry(entry.place()).as_ref() != Some(entry)
}

/// A set of bytes.
#[derive(Clone, Copy, Debug)]
struct Bits([u32; 8]);

impl Bits {
    const NONE: Self = Self([0; 8]);

    fn contains(self, number: u8) -> bool {
        let word = self.0.get(usize::from(number / 32));
        word.is_some_and(|word| word & (1 << (number % 32)) != 0)
    }

    fn insert(&mut self, number: u8) {
        if let Some(word) = self.0.get_mut(usize::from(number / 32)) {
            *word |= 1 << (number % 32);
        }
    }

    fn remove(&mut self, number: u8) {
        if let Some(word) = self.0.get_mut(usize::from(number / 32)) {
            *word &= !(1 << (number % 32));
        }
    }
}
