use core::ops::Range;

use vave_mod::{LaneIndex, Modulator, Norm, Patch, PatchChange, PatchError, Place};

use crate::{
    CLIP_NOTES, CLIPS, ClipIndex, ClipSettings, ClipStep, Key, LANE_PAGES, LaneSettings, Launch,
    Mode, NOTE_CHUNKS, NOTES_PER_CHUNK, Note, NoteLength, Pitch, SCENES, STEP_NOTES,
    STEPS_PER_PAGE, Scene, SceneIndex, Swing, SwingGrid, TRACKS, TrackIndex, Tuning, USER_TUNINGS,
    UserTuningIndex,
    clip::{Clip, Lane, Page},
    pool::{Pool, PoolIndex},
};

mod location;
mod swung;

pub(crate) use location::{Content, Entry, Exchanged, Location, NoteCounts, Room, Touched};
pub use location::{OTHER_BYTES, Other};
pub(crate) use swung::SwungNotes;

type Chunk = [Note; NOTES_PER_CHUNK];
type Chunks = Pool<Chunk, NOTE_CHUNKS>;
type Pages = Pool<Page, LANE_PAGES>;

const _: () = {
    assert!(size_of::<[Chunk; NOTE_CHUNKS]>() + size_of::<[Page; LANE_PAGES]>() == 8_192);
    assert!(size_of::<[[Clip; CLIPS]; TRACKS]>() == 1_856);
    assert!(size_of::<Song>().next_multiple_of(8) == 8_192 + 1_856 + 160 + 48);
    assert!(CLIP_NOTES <= u8::MAX as usize);
};

/// A clip of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipId {
    track: TrackIndex,
    clip: ClipIndex,
}

impl ClipId {
    /// Names the clip in the place `clip` of `track`.
    #[must_use]
    pub const fn new(track: TrackIndex, clip: ClipIndex) -> Self {
        Self { track, clip }
    }

    /// Returns the track.
    #[must_use]
    pub const fn track(self) -> TrackIndex {
        self.track
    }

    /// Returns the place in the track.
    #[must_use]
    pub const fn clip(self) -> ClipIndex {
        self.clip
    }
}

/// A change to a [`Song`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// Empties the song, so that a stored one can be read into it.
    Reset,
    /// Sets the length and the rhythm of a clip.
    ///
    /// A shorter clip keeps the notes and values on the steps after its end,
    /// which do not play until it becomes longer again.
    Settings(ClipId, ClipSettings),
    /// Removes the notes and lanes of a clip and restores its first settings.
    Clear(ClipId),
    /// Adds a note, or replaces the one with the same step and pitch.
    Note(ClipId, Note),
    /// Moves the notes of a clip so that they swing.
    ///
    /// The grid divides the clip from its start into pairs of intervals. The first one
    /// of each pair becomes as long as `amount` says, and the second one shorter. Every
    /// note between them moves along with its end, so the notes keep their order, and
    /// one that was played by hand stays as far from the others as before in proportion.
    /// A pair that the end of the clip cuts stays as it is.
    ///
    /// The clip does not remember its swing. Another one moves the notes from the places
    /// that they have then, and only an undo leads back. A note that moves by more than
    /// half a step gets another step.
    Swing {
        /// The clip, of which the notes after the last step move too.
        clip: ClipId,
        /// The distance between the times that move apart.
        grid: SwingGrid,
        /// How far they move.
        amount: Swing,
    },
    /// Removes the note with this step and pitch, if there is one.
    RemoveNote(ClipId, ClipStep, Pitch),
    /// Ends the note with this pitch that sounds on the step there, and begins a
    /// second one with the same values.
    ///
    /// [`ClipView::note_at`] returns the note. Together, the two last as long as
    /// the note did in the clip. Each of them has its own chance, and plays all of
    /// its repeats.
    Split(ClipId, ClipStep, Pitch),
    /// Sets what a lane moves, or removes the lane with its values.
    ///
    /// A lane that exists keeps its values. The parameter is not checked against
    /// the modules of the track.
    Lane(ClipId, LaneIndex, Option<LaneSettings>),
    /// Sets or removes the value of a lane on a step.
    Value(ClipId, LaneIndex, ClipStep, Option<Norm>),
    /// Sets what a scene does to a track.
    Launch(SceneIndex, TrackIndex, Launch),
    /// Sets the key and mode that a scene brings, if any.
    SceneMode(SceneIndex, Option<(Key, Mode)>),
    /// Stores a tuning that the user edited.
    Tuning(UserTuningIndex, Tuning),
    /// Sets the seed of all random values.
    Seed(u32),
}

/// The reason why a [`Song`] refuses an edit.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditError {
    /// No note with this pitch began before the step and still sounds there.
    NoNote,
    /// The step has the largest number of notes.
    StepFull,
    /// The clip has the largest number of notes.
    ClipFull,
    /// The clips of the song have taken every chunk of notes.
    NotePoolFull,
    /// The lanes of the song have taken every page of values.
    LanePoolFull,
    /// The clip has no such lane.
    NoLane,
    /// The grid of the swing does not consist of whole steps of the clip.
    UnfitGrid,
    /// Two notes with the same pitch would get the same step.
    PlaceTaken,
    /// Another lane of the clip moves the parameter.
    AlreadyAutomated,
    /// No module of the track has the parameter. Only a caller that knows the sound
    /// can find this.
    NoParameter,
}

impl core::fmt::Display for EditError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::NoNote => "no note to split on the step",
            Self::StepFull => "too many notes on the step",
            Self::ClipFull => "too many notes in the clip",
            Self::NotePoolFull => "no room for notes in the song",
            Self::LanePoolFull => "no room for automation in the song",
            Self::NoLane => "no such lane",
            Self::UnfitGrid => "steps too long for this swing",
            Self::PlaceTaken => "two equal notes on one step",
            Self::AlreadyAutomated => "parameter already has a lane",
            Self::NoParameter => "no such parameter",
        })
    }
}

impl core::error::Error for EditError {}

/// The clips, scenes, and edited tunings of a project, and its random seed.
///
/// All clips always exist, and an empty one has a bar of sixteenth notes. They
/// share one pool of room for notes and one for values of lanes. Every change
/// goes through [`apply`](Self::apply), which refuses what would break a limit.
///
/// A program that reads a stored project applies [`Edit::Reset`] and then one
/// edit for each stored item. The types of the values check their ranges, so
/// damaged data can lead to a refusal and never to a broken song.
///
/// # Examples
///
/// ```
/// use vave_seq::{
///     ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, Song, TrackIndex,
/// };
///
/// let mut song = Song::new();
/// let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
/// let kick = Pitch::Note(NoteNumber::new(36)?);
/// let note = Note::new(ClipStep::new(4)?, NoteLength::new(240)?, kick);
/// song.apply(&Edit::Note(clip, note))?;
/// assert!(song.clip(clip).notes().eq([note]));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Song {
    chunks: Chunks,
    pages: Pages,
    clips: [[Clip; CLIPS]; TRACKS],
    tunings: [Tuning; USER_TUNINGS],
    seed: u32,
    scenes: [Scene; SCENES],
    /// How often the settings and lanes of each clip have changed.
    revisions: [[u16; CLIPS]; TRACKS],
    /// How often anything has changed that a history describes.
    changes: u32,
    /// How often each track has lost or replaced a module or modulator.
    module_changes: [u32; TRACKS],
}

impl Default for Song {
    fn default() -> Self {
        Self::new()
    }
}

impl Song {
    /// Creates a song with empty clips, scenes that change nothing, tunings in
    /// equal temperament, and the seed 0.
    ///
    /// The value takes about 10 KiB. A constant or a static holds the result
    /// without the temporary copies that a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            chunks: Pool::new([Note::UNUSED; NOTES_PER_CHUNK]),
            pages: Pool::new(Page::EMPTY),
            clips: [[Clip::EMPTY; CLIPS]; TRACKS],
            tunings: [Tuning::EQUAL; USER_TUNINGS],
            seed: 0,
            scenes: [Scene::EMPTY; SCENES],
            revisions: [[0; CLIPS]; TRACKS],
            changes: 0,
            module_changes: [0; TRACKS],
        }
    }

    /// Applies a change.
    ///
    /// The song does not know the sound, so it accepts a lane for a parameter that no
    /// module of the track has. The caller has to refuse such a lane, because an undo
    /// could otherwise bring it back after a new module has taken the parameter.
    ///
    /// The function has a bounded cost and is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the song as it was.
    pub fn apply(&mut self, edit: &Edit) -> Result<(), EditError> {
        if let Edit::Settings(clip, _)
        | Edit::Clear(clip)
        | Edit::Lane(clip, ..)
        | Edit::Value(clip, ..) = *edit
            && let Some(revision) = self
                .revisions
                .get_mut(clip.track.position())
                .and_then(|clips| clips.get_mut(clip.clip.position()))
        {
            *revision = revision.wrapping_add(1);
        }
        let has_changed = match *edit {
            Edit::Reset => {
                self.reset();
                true
            }
            Edit::Settings(clip, settings) => clip_mut(&mut self.clips, clip)
                .is_some_and(|clip| replace(&mut clip.settings, settings)),
            Edit::Clear(clip) => self.clear(clip),
            Edit::Note(clip, note) => self.set_note(clip, note)?,
            Edit::Swing { clip, grid, amount } => {
                let swung = self.swung(clip, grid, amount)?;
                self.move_notes(clip, &swung)
            }
            Edit::RemoveNote(clip, step, pitch) => self.remove_note(clip, step, pitch),
            Edit::Split(clip, step, pitch) => self.split_note(clip, step, pitch)?,
            Edit::Lane(clip, lane, settings) => self.set_lane(clip, lane, settings)?,
            Edit::Value(clip, lane, step, value) => self.set_value(clip, lane, step, value)?,
            Edit::Launch(scene, track, launch) => self
                .scenes
                .get_mut(scene.position())
                .and_then(|scene| scene.launches.get_mut(track.position()))
                .is_some_and(|entry| replace(entry, launch)),
            Edit::SceneMode(scene, mode) => self
                .scenes
                .get_mut(scene.position())
                .is_some_and(|scene| replace(&mut scene.mode, mode)),
            Edit::Tuning(index, tuning) => self
                .tunings
                .get_mut(index.position())
                .is_some_and(|entry| replace(entry, tuning)),
            Edit::Seed(seed) => replace(&mut self.seed, seed),
        };
        if has_changed {
            self.count_change();
        }
        Ok(())
    }

    /// Applies a change to the patch of a track, and removes the lanes that lose
    /// their parameter from every clip of the track.
    ///
    /// A new module, or a modulator of another kind, takes the parameters of its
    /// place. A clip that kept their lanes would move whatever parameters come
    /// there next. A program that changes the patch in another way has to remove
    /// these lanes itself.
    ///
    /// The function has a bounded cost and is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{
    ///     Interpolation, LaneIndex, Modulator, ModulatorKind, Patch, PatchChange, Place, Scope,
    ///     SlotIndex,
    /// };
    /// use vave_seq::{ClipId, ClipIndex, Edit, LaneSettings, PhantomStep, Song, TrackIndex};
    ///
    /// let (mut song, mut patch) = (Song::new(), Patch::new());
    /// let (track, slot) = (TrackIndex::new(0)?, SlotIndex::new(0)?);
    /// let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    /// song.change_patch(track, &mut patch, &PatchChange::Slot(slot, Some(lfo)))?;
    ///
    /// let (clip, lane) = (ClipId::new(track, ClipIndex::new(0)?), LaneIndex::new(0)?);
    /// let rate = patch.parameter(Place::Slot(slot), 1).ok_or("no rate")?;
    /// let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
    /// song.apply(&Edit::Lane(clip, lane, Some(settings)))?;
    ///
    /// song.change_patch(track, &mut patch, &PatchChange::Slot(slot, None))?;
    /// assert!(song.clip(clip).lane(lane).is_none());
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the reason why the patch refuses the change, which leaves the patch
    /// and the song as they were.
    pub fn change_patch(
        &mut self,
        track: TrackIndex,
        patch: &mut Patch,
        change: &PatchChange,
    ) -> Result<(), PatchError> {
        let place = match *change {
            PatchChange::Module(place, _) => Some(place),
            PatchChange::Slot(slot, modulator) => {
                let previous = patch.slot(slot).map(Modulator::kind);
                (previous != modulator.map(Modulator::kind)).then_some(Place::Slot(slot))
            }
            _ => None,
        };
        let had_module = place.is_some_and(|place| patch.module(place).is_some());
        patch.apply(change)?;
        if let Some(place) = place {
            if self.remove_lanes(track, place) {
                self.count_change();
            }
            if had_module && let Some(changes) = self.module_changes.get_mut(track.position()) {
                *changes = changes.wrapping_add(1);
            }
        }
        Ok(())
    }

    /// Returns a clip.
    #[must_use]
    pub fn clip(&self, id: ClipId) -> ClipView<'_> {
        const NO_CLIP: &Clip = &Clip::EMPTY;
        let clip = self
            .clips
            .get(id.track.position())
            .and_then(|clips| clips.get(id.clip.position()))
            .unwrap_or(NO_CLIP);
        let revisions = self.revisions.get(id.track.position());
        let revision = revisions.and_then(|clips| clips.get(id.clip.position()));
        ClipView {
            song: self,
            clip,
            revision: revision.copied().unwrap_or_default(),
        }
    }

    /// Returns a scene.
    #[must_use]
    pub fn scene(&self, index: SceneIndex) -> &Scene {
        const NO_SCENE: &Scene = &Scene::EMPTY;
        self.scenes.get(index.position()).unwrap_or(NO_SCENE)
    }

    /// Returns a tuning that the user edited.
    #[must_use]
    pub fn tuning(&self, index: UserTuningIndex) -> &Tuning {
        const NO_TUNING: &Tuning = &Tuning::EQUAL;
        self.tunings.get(index.position()).unwrap_or(NO_TUNING)
    }

    /// Returns the seed of all random values.
    #[must_use]
    pub const fn seed(&self) -> u32 {
        self.seed
    }

    /// Returns how many of the [`NOTE_CHUNKS`] chunks no clip has taken.
    #[must_use]
    pub const fn free_note_chunks(&self) -> u32 {
        self.chunks.free_count()
    }

    /// Returns how many of the [`LANE_PAGES`] pages no lane has taken.
    #[must_use]
    pub const fn free_lane_pages(&self) -> u32 {
        self.pages.free_count()
    }

    fn reset(&mut self) {
        self.chunks.release_all();
        self.pages.release_all();
        self.clips.as_flattened_mut().fill(Clip::EMPTY);
        self.tunings.fill(Tuning::EQUAL);
        self.seed = 0;
        self.scenes.fill(Scene::EMPTY);
        self.revisions.iter_mut().for_each(revise);
    }

    /// Returns whether a clip had such a lane.
    fn remove_lanes(&mut self, track: TrackIndex, place: Place) -> bool {
        if let Some(revisions) = self.revisions.get_mut(track.position()) {
            revise(revisions);
        }
        let Some(clips) = self.clips.get_mut(track.position()) else {
            return false;
        };
        let mut has_removed = false;
        for entry in clips.iter_mut().flat_map(|clip| &mut clip.lanes) {
            let removed = entry.take_if(|lane| place.contains(lane.settings.parameter()));
            has_removed |= removed.is_some();
            for page in removed.into_iter().flat_map(|lane| lane.pages) {
                release_page(&mut self.pages, page);
            }
        }
        has_removed
    }

    /// Returns whether the clip was not empty, as the functions for the other edits
    /// return whether they have changed anything.
    fn clear(&mut self, id: ClipId) -> bool {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return false;
        };
        let has_content = clip.note_count > 0
            || clip.settings != Clip::EMPTY.settings
            || clip.lanes.iter().any(Option::is_some);
        for chunk in clip.chunks.iter().flatten() {
            self.chunks.release(*chunk);
        }
        for page in clip.lanes.iter().flatten().flat_map(|lane| lane.pages) {
            release_page(&mut self.pages, page);
        }
        *clip = Clip::EMPTY;
        has_content
    }

    fn set_note(&mut self, id: ClipId, note: Note) -> Result<bool, EditError> {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return Ok(false);
        };
        let mut on_step = 0;
        for place in 0..usize::from(clip.note_count) {
            let Some(entry) = note_mut(&mut self.chunks, clip, place) else {
                continue;
            };
            if entry.step() == note.step() {
                if entry.pitch() == note.pitch() {
                    return Ok(replace(entry, note));
                }
                on_step += 1;
            }
        }
        if on_step >= STEP_NOTES {
            return Err(EditError::StepFull);
        }
        let place = usize::from(clip.note_count);
        if place >= CLIP_NOTES {
            return Err(EditError::ClipFull);
        }
        if place.is_multiple_of(NOTES_PER_CHUNK)
            && let Some(entry) = clip.chunks.get_mut(place / NOTES_PER_CHUNK)
        {
            let chunk = self.chunks.take([Note::UNUSED; NOTES_PER_CHUNK]);
            *entry = Some(chunk.ok_or(EditError::NotePoolFull)?);
        }
        if let Some(entry) = note_mut(&mut self.chunks, clip, place) {
            *entry = note;
            clip.note_count += 1;
        }
        Ok(true)
    }

    fn remove_note(&mut self, id: ClipId, step: ClipStep, pitch: Pitch) -> bool {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return false;
        };
        let Some(last) = usize::from(clip.note_count).checked_sub(1) else {
            return false;
        };
        let Some(last_note) = note_mut(&mut self.chunks, clip, last).copied() else {
            return false;
        };
        let removed = (0..=last).find_map(|place| {
            note_mut(&mut self.chunks, clip, place)
                .filter(|note| note.step() == step && note.pitch() == pitch)
                .map(|note| *note = last_note)
        });
        if removed.is_none() {
            return false;
        }
        clip.note_count -= 1;
        if last.is_multiple_of(NOTES_PER_CHUNK)
            && let Some(chunk) = clip
                .chunks
                .get_mut(last / NOTES_PER_CHUNK)
                .and_then(Option::take)
        {
            self.chunks.release(chunk);
        }
        true
    }

    fn split_note(&mut self, id: ClipId, step: ClipStep, pitch: Pitch) -> Result<bool, EditError> {
        let clip = self.clip(id);
        let (_, passed, note) = clip.sounding_note(step, pitch).ok_or(EditError::NoNote)?;
        let length = note.length().number().min(clip.settings().pulses());
        let rest = length.saturating_sub(passed);
        let (Ok(first), Ok(second)) = (NoteLength::new(passed), NoteLength::new(rest)) else {
            return Err(EditError::NoNote);
        };
        self.set_note(id, note.with_step(step).with_length(second))?;
        self.set_note(id, note.with_length(first))?;
        Ok(true)
    }

    fn set_lane(
        &mut self,
        id: ClipId,
        index: LaneIndex,
        settings: Option<LaneSettings>,
    ) -> Result<bool, EditError> {
        let Some(clip) = clip_mut(&mut self.clips, id) else {
            return Ok(false);
        };
        if let Some(settings) = settings {
            let is_taken = LaneIndex::all()
                .filter(|other| *other != index)
                .filter_map(|other| clip.lane(other))
                .any(|lane| lane.settings.parameter() == settings.parameter());
            if is_taken {
                return Err(EditError::AlreadyAutomated);
            }
        }
        let Some(entry) = clip.lane_mut(index) else {
            return Ok(false);
        };
        let has_changed = entry.map(|lane| lane.settings) != settings;
        let pages = entry.map_or_default(|lane| lane.pages);
        if settings.is_none() {
            for page in pages {
                release_page(&mut self.pages, page);
            }
        }
        *entry = settings.map(|settings| Lane { settings, pages });
        Ok(has_changed)
    }

    fn set_value(
        &mut self,
        id: ClipId,
        lane: LaneIndex,
        step: ClipStep,
        value: Option<Norm>,
    ) -> Result<bool, EditError> {
        let entry = clip_mut(&mut self.clips, id)
            .and_then(|clip| clip.lane_mut(lane)?.as_mut())
            .and_then(|lane| lane.pages.get_mut(Lane::page_position(step)))
            .ok_or(EditError::NoLane)?;
        let index = match (*entry, value) {
            (Some(index), _) => index,
            (None, None) => return Ok(false),
            (None, Some(_)) => {
                let index = self.pages.take(Page::EMPTY);
                index.ok_or(EditError::LanePoolFull)?
            }
        };
        *entry = Some(index);
        let mut has_changed = false;
        if let Some(page) = self.pages.get_mut(index) {
            has_changed = page.value(step) != value;
            page.set(step, value);
            if page.is_empty() {
                *entry = None;
                self.pages.release(index);
            }
        }
        Ok(has_changed)
    }
}

/// Sets `place` and returns whether it had another value.
fn replace<T: PartialEq + Copy>(place: &mut T, value: T) -> bool {
    core::mem::replace(place, value) != value
}

fn revise(revisions: &mut [u16; CLIPS]) {
    for revision in revisions {
        *revision = revision.wrapping_add(1);
    }
}

fn clip_mut(clips: &mut [[Clip; CLIPS]; TRACKS], id: ClipId) -> Option<&mut Clip> {
    clips
        .get_mut(id.track.position())?
        .get_mut(id.clip.position())
}

fn note_mut<'a>(chunks: &'a mut Chunks, clip: &Clip, place: usize) -> Option<&'a mut Note> {
    let chunk = (*clip.chunks.get(place / NOTES_PER_CHUNK)?)?;
    chunks.get_mut(chunk)?.get_mut(place % NOTES_PER_CHUNK)
}

fn release_page(pages: &mut Pages, page: Option<PoolIndex>) {
    if let Some(page) = page {
        pages.release(page);
    }
}

/// A clip of a [`Song`], for reading.
#[derive(Clone, Copy, Debug)]
pub struct ClipView<'a> {
    song: &'a Song,
    clip: &'a Clip,
    revision: u16,
}

impl<'a> ClipView<'a> {
    /// Returns the length and the rhythm of the clip.
    #[must_use]
    pub const fn settings(self) -> ClipSettings {
        self.clip.settings
    }

    /// Returns a number that is another one after a change of the settings or the
    /// lanes of the clip.
    pub(crate) const fn revision(self) -> u16 {
        self.revision
    }

    /// Calls `visit` with the notes of a step, in no particular order.
    pub(crate) fn visit_step(self, step: ClipStep, mut visit: impl FnMut(Note)) {
        let mut rest = usize::from(self.clip.note_count);
        for chunk in self.clip.chunks.iter().flatten() {
            let Some(notes) = self.song.chunks.get(*chunk) else {
                continue;
            };
            for note in notes.iter().take(rest) {
                if note.step() == step {
                    visit(*note);
                }
            }
            rest = rest.saturating_sub(NOTES_PER_CHUNK);
        }
    }

    /// Returns a number that is another one after a change of a clip.
    pub(crate) const fn changes(self) -> u32 {
        self.song.changes
    }

    /// Returns the notes in no particular order, also those after the last step.
    pub fn notes(self) -> impl Iterator<Item = Note> + use<'a> {
        self.clip
            .chunks
            .iter()
            .flatten()
            .filter_map(|chunk| self.song.chunks.get(*chunk))
            .flatten()
            .copied()
            .take(usize::from(self.clip.note_count))
    }

    /// Returns the note with this pitch that sounds on a step.
    ///
    /// It is the note that began last, there or before, also across the end of the
    /// clip, if it still lasts. An older note does not count, because the later one
    /// ends it. Chance, conditions, micro-timing, and repeats do not count, so the
    /// function also names a note that does not play in every pass. A step after
    /// the end of the clip has no note.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_seq::{
    ///     ClipId, ClipIndex, ClipStep, Edit, Note, NoteLength, NoteNumber, Pitch, Song,
    ///     TrackIndex,
    /// };
    ///
    /// let mut song = Song::new();
    /// let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
    /// let pitch = Pitch::Note(NoteNumber::new(60)?);
    /// let long = Note::new(ClipStep::new(2)?, NoteLength::new(4 * 240)?, pitch);
    /// song.apply(&Edit::Note(clip, long))?;
    /// let step = ClipStep::new(3)?;
    /// assert_eq!(song.clip(clip).note_at(step, pitch), Some(long));
    ///
    /// song.apply(&Edit::Split(clip, step, pitch))?;
    /// let first = long.with_length(NoteLength::new(240)?);
    /// let second = long.with_step(step).with_length(NoteLength::new(3 * 240)?);
    /// assert!(song.clip(clip).notes().eq([first, second]));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn note_at(self, step: ClipStep, pitch: Pitch) -> Option<Note> {
        self.sounding_note(step, pitch).map(|(_, _, note)| note)
    }

    /// Returns the note of [`note_at`](Self::note_at), after its place in the clip
    /// and the pulses from its step to `step`.
    fn sounding_note(self, step: ClipStep, pitch: Pitch) -> Option<(usize, u16, Note)> {
        let settings = self.settings();
        self.notes()
            .enumerate()
            .filter(|(_, note)| note.pitch() == pitch)
            .filter_map(|(place, note)| {
                Some((place, settings.pulses_between(note.step(), step)?, note))
            })
            .min_by_key(|(_, passed, _)| *passed)
            .filter(|(_, passed, note)| *passed < note.length().number())
    }

    /// Returns a lane, if the clip has it.
    #[must_use]
    pub fn lane(self, index: LaneIndex) -> Option<LaneView<'a>> {
        let lane = self.clip.lane(index)?;
        Some(LaneView { clip: self, lane })
    }
}

/// An automation lane of a [`Song`], for reading.
#[derive(Clone, Copy, Debug)]
pub struct LaneView<'a> {
    clip: ClipView<'a>,
    lane: &'a Lane,
}

impl<'a> LaneView<'a> {
    /// Returns the clip of the lane.
    #[must_use]
    pub const fn clip(self) -> ClipView<'a> {
        self.clip
    }

    /// Returns what the lane moves, and how.
    #[must_use]
    pub const fn settings(self) -> LaneSettings {
        self.lane.settings
    }

    /// Returns the value on a step, which may lie after the end of the clip.
    #[must_use]
    pub fn value(self, step: ClipStep) -> Option<Norm> {
        let page = (*self.lane.pages.get(Lane::page_position(step))?)?;
        self.clip.song.pages.get(page)?.value(step)
    }

    /// Returns the first of the steps `steps` that has a value, and the value.
    pub(crate) fn first(self, steps: Range<usize>) -> Option<(usize, Norm)> {
        self.pages(steps)
            .find_map(|(start, page, places)| found(start, page.first(places)))
    }

    /// Returns the last of the steps `steps` that has a value, and the value.
    pub(crate) fn last(self, steps: Range<usize>) -> Option<(usize, Norm)> {
        self.pages(steps)
            .rev()
            .find_map(|(start, page, places)| found(start, page.last(places)))
    }

    /// Returns the pages with values that contain some of the steps `steps`, with
    /// the number of their first step and the places of the steps in them.
    fn pages(
        self,
        steps: Range<usize>,
    ) -> impl DoubleEndedIterator<Item = (usize, &'a Page, Range<usize>)> {
        let pages = self.lane.pages.iter().enumerate();
        pages.filter_map(move |(number, index)| {
            let start = number * STEPS_PER_PAGE;
            let end = steps.end.min(start + STEPS_PER_PAGE);
            let from = steps.start.max(start);
            if from >= end {
                return None;
            }
            let page = self.clip.song.pages.get((*index)?)?;
            Some((start, page, from - start..end - start))
        })
    }
}

fn found(start: usize, value: Option<(usize, Norm)>) -> Option<(usize, Norm)> {
    value.map(|(place, value)| (start + place, value))
}
