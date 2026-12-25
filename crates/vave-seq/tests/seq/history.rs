extern crate alloc;

use alloc::collections::BTreeMap;
use std::collections::HashSet;

use vave_mod::{
    Interpolation, LaneIndex, Modulator, ModulatorKind, Norm, ParameterIndex, Patch, PatchChange,
    Place, Scope, SlotIndex,
};
use vave_seq::{
    CLIP_NOTES, Changed, ClipId, ClipIndex, ClipSettings, ClipStep, Edit, EditError, History,
    HistoryError, Key, LaneSettings, Launch, Level, MELODIC_EFFECTS, Mode, Note, NoteLength,
    NoteNumber, Other, PhantomStep, Pitch, SceneIndex, Song, StepCount, StepLength, Swing,
    TrackIndex, Tuning, TuningOffset, UserTuningIndex,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

/// The number of replaced values for which a history has room.
const ENTRIES: usize = 256;

fn id(on: u8, place: u8) -> ClipId {
    ClipId::new(track(on), clip(place))
}

fn lane(number: u8) -> LaneIndex {
    LaneIndex::new(number).unwrap()
}

fn step(number: u8) -> ClipStep {
    ClipStep::new(number).unwrap()
}

fn lane_settings(parameter: u16) -> LaneSettings {
    let parameter = ParameterIndex::new(parameter).unwrap();
    LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap)
}

fn value(number: u16) -> Norm {
    Norm::new(number).unwrap()
}

type ClipContent = (
    ClipSettings,
    Vec<Note>,
    Vec<Option<(LaneSettings, Vec<Option<Norm>>)>>,
);

/// Everything that a song shows, with the order of its notes, and the values
/// outside it.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    clips: Vec<ClipContent>,
    scenes: Vec<vave_seq::Scene>,
    tunings: Vec<Tuning>,
    seed: u32,
    free: (u32, u32),
    others: BTreeMap<u16, u8>,
}

impl Snapshot {
    fn new(song: &Song) -> Self {
        let clips = TrackIndex::all()
            .flat_map(|track| ClipIndex::all().map(move |clip| ClipId::new(track, clip)));
        Self {
            clips: clips.map(|id| clip_content(song, id)).collect(),
            scenes: SceneIndex::all().map(|index| *song.scene(index)).collect(),
            tunings: (0..4)
                .map(|index| *song.tuning(UserTuningIndex::new(index).unwrap()))
                .collect(),
            seed: song.seed(),
            free: (song.free_note_chunks(), song.free_lane_pages()),
            others: BTreeMap::new(),
        }
    }
}

fn clip_content(song: &Song, id: ClipId) -> ClipContent {
    let clip = song.clip(id);
    let lanes = LaneIndex::all().map(|index| {
        let lane = clip.lane(index)?;
        let values = ClipStep::all().map(|step| lane.value(step)).collect();
        Some((lane.settings(), values))
    });
    (clip.settings(), clip.notes().collect(), lanes.collect())
}

struct Step {
    before: Snapshot,
    after: Snapshot,
    /// The largest number of entries that the step can take.
    size: usize,
}

struct OpenStep {
    before: Snapshot,
    size: usize,
    has_other: bool,
}

/// A song with a history, and a copy of the song for the border of each step.
struct Model {
    song: Song,
    history: History,
    others: BTreeMap<u16, u8>,
    open: Option<OpenStep>,
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The largest number of entries that the history can have held.
    largest: usize,
    losses: u32,
    too_large: u32,
}

impl Model {
    fn new(song: Song) -> Self {
        Self {
            song,
            history: History::new(),
            others: BTreeMap::new(),
            open: None,
            done: Vec::new(),
            undone: Vec::new(),
            largest: 0,
            losses: 0,
            too_large: 0,
        }
    }

    fn snapshot(&self) -> Snapshot {
        let mut snapshot = Snapshot::new(&self.song);
        snapshot.others.clone_from(&self.others);
        snapshot
    }

    fn apply(&mut self, edit: &Edit) -> Result<(), EditError> {
        let size = match *edit {
            Edit::Clear(clip) => {
                let (_, notes, lanes) = clip_content(&self.song, clip);
                notes.len() + 13 * lanes.iter().flatten().count() + 1
            }
            Edit::Swing(clip, _) => clip_content(&self.song, clip).1.len() + 1,
            Edit::Lane(_, _, None) => 13,
            _ => 2,
        };
        let before = self.snapshot();
        let mut plain = self.song.clone();
        let mut result = self.history.apply(&mut self.song, edit);
        if result == Err(HistoryError::StepTooLarge) {
            assert_eq!(self.snapshot(), before);
            self.end_large_step(size);
            result = self.history.apply(&mut self.song, edit);
        }
        let result = result.map_err(|error| match error {
            HistoryError::Edit(error) => error,
            other => panic!("{other}"),
        });
        assert_eq!(result, plain.apply(edit));
        let after = self.snapshot();
        plain_equals(&plain, &after);
        if result.is_err() {
            assert_eq!(before, after);
        }
        if before != after {
            self.grow(before, size, false);
        }
        result
    }

    fn change_other(&mut self, key: u16, value: u8) {
        let before = self.snapshot();
        let previous = Other::new(key, [set_other(&mut self.others, key, value); 12]);
        if self.history.record(&self.song, previous).is_err() {
            self.end_large_step(1);
            self.history.record(&self.song, previous).unwrap();
        }
        self.grow(before, 1, true);
    }

    /// Ends a step that has no room for a change of at most `size` entries.
    fn end_large_step(&mut self, size: usize) {
        let open = self.open.as_ref().map_or(0, |open| open.size);
        assert!(open + size > ENTRIES, "{open} + {size}");
        self.too_large += 1;
        self.end_step();
    }

    fn grow(&mut self, before: Snapshot, size: usize, has_other: bool) {
        self.undone.clear();
        let open = self.open.get_or_insert(OpenStep {
            before,
            size: 0,
            has_other: false,
        });
        open.size += size;
        open.has_other |= has_other;
        let done: usize = self.done.iter().map(|step| step.size).sum();
        self.largest = self.largest.max(done + open.size);
    }

    fn end_step(&mut self) {
        self.history.end_step(&self.song);
        self.close();
    }

    fn close(&mut self) {
        let after = self.snapshot();
        if let Some(open) = self.open.take()
            && (open.has_other || open.before != after)
        {
            self.done.push(Step {
                before: open.before,
                after,
                size: open.size,
            });
        }
    }

    fn undo(&mut self) -> bool {
        self.close();
        let others = &mut self.others;
        let changed = self
            .history
            .undo(&mut self.song, |other| exchange(others, other));
        if changed.is_none() {
            assert!(
                self.done.is_empty() || self.largest > ENTRIES,
                "a step is lost"
            );
            self.losses += u32::from(!self.done.is_empty());
            self.done.clear();
            self.largest = 0;
            return false;
        }
        let step = self.done.pop().expect("the history invents a step");
        assert_eq!(self.snapshot(), step.before);
        self.undone.push(step);
        true
    }

    fn redo(&mut self) -> bool {
        let others = &mut self.others;
        let changed = self
            .history
            .redo(&mut self.song, |other| exchange(others, other));
        let step = self.undone.pop();
        assert_eq!(changed.is_some(), step.is_some());
        let Some(step) = step else {
            return false;
        };
        assert_eq!(self.snapshot(), step.after);
        self.done.push(step);
        true
    }
}

fn plain_equals(plain: &Song, after: &Snapshot) {
    let mut plain = Snapshot::new(plain);
    plain.others.clone_from(&after.others);
    assert_eq!(plain, *after);
}

fn exchange(others: &mut BTreeMap<u16, u8>, other: Other) -> [u8; 12] {
    let [value, ..] = other.value();
    assert_eq!(other.value(), [value; 12]);
    [set_other(others, other.key(), value); 12]
}

/// Sets a value outside the song, which is 0 at first, and returns the old one.
fn set_other(others: &mut BTreeMap<u16, u8>, key: u16, value: u8) -> u8 {
    let previous = others.remove(&key).unwrap_or_default();
    if value > 0 {
        others.insert(key, value);
    }
    previous
}

/// Returns a song whose clips have taken every chunk and every page.
fn full_song() -> Song {
    let mut song = Song::new();
    for on in 0..4 {
        for number in 0..128 {
            let note = note(number % 64, 100, number / 64);
            song.apply(&Edit::Note(id(on, 0), note)).unwrap();
        }
    }
    for on in 0..2 {
        for number in 0..8 {
            let settings = Some(lane_settings(number.into()));
            song.apply(&Edit::Lane(id(on, 0), lane(number), settings))
                .unwrap();
            for step in ClipStep::all() {
                let edit = Edit::Value(id(on, 0), lane(number), step, Some(value(7)));
                song.apply(&edit).unwrap();
            }
        }
    }
    assert_eq!((song.free_note_chunks(), song.free_lane_pages()), (0, 0));
    song
}

/// Returns an edit of a few places in two clips, so that edits often meet.
fn random_edit(random: &mut Random) -> Edit {
    let clip = id(random.byte_below(2), random.byte_below(2));
    let on_step = step(random.byte_below(64));
    let pitch = Pitch::Note(NoteNumber::new(random.byte_below(3)).unwrap());
    let lane = lane(random.byte_below(8));
    let scene = SceneIndex::new(random.byte_below(4)).unwrap();
    match random.below(64) {
        0 => Edit::Clear(clip),
        1 => Edit::Swing(clip, Swing::new(50 + random.byte_below(3)).unwrap()),
        2..4 => {
            let steps = StepCount::new(1 + random.byte_below(64)).unwrap();
            let length = random.item(&[StepLength::Eighth, StepLength::Sixteenth]);
            Edit::Settings(clip, ClipSettings::new(steps, length))
        }
        4 => Edit::Lane(clip, lane, None),
        5..12 => Edit::Lane(
            clip,
            lane,
            Some(lane_settings(random.byte_below(10).into())),
        ),
        12..24 => Edit::RemoveNote(clip, on_step, pitch),
        24..28 => Edit::Split(clip, on_step, pitch),
        28..36 => Edit::Value(clip, lane, on_step, None),
        36..46 => Edit::Value(clip, lane, on_step, Some(random.norm())),
        46 => Edit::Launch(
            scene,
            track(random.byte_below(4)),
            random.item(&[Launch::Keep, Launch::Stop]),
        ),
        47 => {
            let key = Key::new(random.byte_below(12)).unwrap();
            let mode = random.item(&[None, Some((key, Mode::Dorian))]);
            Edit::SceneMode(scene, mode)
        }
        48 => {
            let mut offsets = [TuningOffset::ZERO; 12];
            offsets[usize::from(random.byte_below(12))] = TuningOffset::new(500).unwrap();
            let index = UserTuningIndex::new(random.byte_below(4)).unwrap();
            Edit::Tuning(index, Tuning::new(offsets))
        }
        49 => Edit::Seed(random.below(4)),
        _ => {
            let length = NoteLength::new(1 + 8 * u16::from(random.byte_below(250))).unwrap();
            let level = Level::new(1 + random.byte_below(128)).unwrap();
            Edit::Note(clip, Note::new(on_step, length, pitch).with_level(level))
        }
    }
}

#[test]
fn random_steps_are_undone_and_redone_exactly() {
    let mut random = Random::new(0x5eed_0101);
    let (mut undone, mut redone, mut losses, mut refused) = (0, 0, 0, Vec::new());
    let mut too_large = 0;
    for run in 0..40 {
        let is_full = run % 2 == 0;
        let is_long = run % 5 == 0;
        let mut model = Model::new(if is_full { full_song() } else { Song::new() });
        for _ in 0..600 {
            match random.below(40) {
                0..6 if !is_long || random.below(40) == 0 => model.end_step(),
                6..12 if !is_long || random.below(20) == 0 => undone += u32::from(model.undo()),
                12..16 => redone += u32::from(model.redo()),
                16 if !is_long => {
                    for _ in 0..random.below(60) {
                        undone += u32::from(model.undo());
                    }
                }
                17 => while model.redo() {},
                18 => model.change_other(random.byte_below(4).into(), random.byte_below(5)),
                _ => {
                    if let Err(error) = model.apply(&random_edit(&mut random)) {
                        refused.push(error);
                    }
                }
            }
        }
        while model.undo() {}
        while model.redo() {}
        losses += model.losses;
        too_large += model.too_large;
    }
    assert!(undone > 2_000 && redone > 500, "{undone} {redone}");
    assert!(losses > 3, "{losses}");
    assert!(too_large > 3, "{too_large}");
    for error in [
        EditError::NotePoolFull,
        EditError::LanePoolFull,
        EditError::ClipFull,
        EditError::NoLane,
        EditError::NoNote,
        EditError::AlreadyAutomated,
    ] {
        assert!(refused.contains(&error), "{error:?}");
    }
}

#[test]
fn a_value_that_moves_many_times_is_one_step_with_one_entry() {
    let mut model = Model::new(Song::new());
    let first = note(3, 240, 60);
    model.apply(&Edit::Note(id(0, 0), first)).unwrap();
    model.end_step();
    for level in 0..1_000 {
        let level = Level::new(level_below(level)).unwrap();
        let louder = Edit::Note(id(0, 0), first.with_level(level));
        model.history.apply(&mut model.song, &louder).unwrap();
    }
    let clip = Some(Changed::Clip(id(0, 0)));
    assert_eq!(model.history.undo(&mut model.song, Other::value), clip);
    assert!(model.song.clip(id(0, 0)).notes().eq([first]));
    assert_eq!(model.history.undo(&mut model.song, Other::value), clip);
    assert_eq!(model.song.clip(id(0, 0)).notes().count(), 0);
    assert_eq!(model.history.undo(&mut model.song, Other::value), None);
}

fn level_below(number: u16) -> u8 {
    u8::try_from(number % 128).unwrap()
}

#[test]
fn a_step_that_cancels_itself_out_is_not_a_step() {
    let mut model = Model::new(Song::new());
    let first = Edit::Note(id(0, 0), note(3, 240, 60));
    model.apply(&first).unwrap();
    model.end_step();
    model.apply(&Edit::Seed(5)).unwrap();
    model.apply(&Edit::Seed(0)).unwrap();
    model.end_step();
    assert!(model.undo());
    assert_eq!(model.song.clip(id(0, 0)).notes().count(), 0);
}

#[test]
fn the_history_holds_256_values_and_loses_whole_steps() {
    let seeds = |count: u32| {
        let (mut song, mut history) = (Song::new(), History::new());
        for seed in 1..=count {
            history.apply(&mut song, &Edit::Seed(seed)).unwrap();
            history.end_step(&song);
        }
        (song, history)
    };
    let undo_all = |song: &mut Song, history: &mut History| {
        core::iter::from_fn(|| history.undo(song, Other::value)).count()
    };
    let (mut song, mut history) = seeds(256);
    assert_eq!(undo_all(&mut song, &mut history), 256);
    assert_eq!(song.seed(), 0);

    let (mut song, mut history) = seeds(1_000);
    assert_eq!(undo_all(&mut song, &mut history), 256);
    assert_eq!(song.seed(), 744);
    let redone = core::iter::from_fn(|| history.redo(&mut song, Other::value));
    assert_eq!(redone.count(), 256);
    assert_eq!(song.seed(), 1_000);

    let (mut song, mut history) = (Song::new(), History::new());
    for number in 1..=100 {
        history.apply(&mut song, &Edit::Seed(number)).unwrap();
        for scene in SceneIndex::all().take(2) {
            let launch = random_launch(number);
            let edit = Edit::Launch(scene, track(0), launch);
            history.apply(&mut song, &edit).unwrap();
        }
        history.end_step(&song);
    }
    assert_eq!(undo_all(&mut song, &mut history), 85);
    assert_eq!(song.seed(), 15);
}

fn random_launch(number: u32) -> Launch {
    Launch::Start(clip(u8::try_from(number % 4).unwrap()))
}

#[test]
fn the_fullest_clip_is_cleared_and_comes_back_in_one_step() {
    let mut model = Model::new(full_song());
    let settings = ClipSettings::new(StepCount::new(64).unwrap(), StepLength::Eighth);
    model.apply(&Edit::Settings(id(0, 0), settings)).unwrap();
    model.end_step();
    model.apply(&Edit::Clear(id(0, 0))).unwrap();
    assert_eq!(model.song.free_note_chunks(), 16);
    for _ in 0..3 {
        assert!(model.undo());
        assert_eq!(model.song.clip(id(0, 0)).notes().count(), CLIP_NOTES);
        assert!(model.redo());
        assert_eq!(model.song.free_lane_pages(), 32);
    }
    assert!(model.undo());
    assert!(model.undo());
}

#[test]
fn a_new_swing_of_a_clip_is_undone_for_each_note() {
    let mut model = Model::new(full_song());
    let share = |song: &Song, on: u8| {
        let notes = song.clip(id(on, 0)).notes();
        notes
            .map(|note| note.swing().share())
            .collect::<HashSet<_>>()
    };
    let one = note(0, 100, 1).with_swing(Swing::new(58).unwrap());
    model.apply(&Edit::Note(id(0, 0), one)).unwrap();
    model.end_step();
    let swing = Edit::Swing(id(0, 0), Swing::new(66).unwrap());
    model.apply(&swing).unwrap();
    assert_eq!(share(&model.song, 0), HashSet::from([66]));
    assert_eq!(share(&model.song, 1), HashSet::from([50]));
    assert!(model.undo());
    assert_eq!(share(&model.song, 0), HashSet::from([50, 58]));
    assert!(model.redo());
    assert_eq!(share(&model.song, 0), HashSet::from([66]));
    assert!(model.undo());
    let same = Edit::Swing(id(1, 0), Swing::STRAIGHT);
    model.apply(&same).unwrap();
    assert!(model.redo(), "an edit without an effect keeps the redo");
}

/// Changes 256 notes of a full song in one step, and returns the song before it.
fn full_step(song: &mut Song, history: &mut History) -> Snapshot {
    let before = Snapshot::new(song);
    for number in 0..=255 {
        let edit = Edit::Note(id(number / 128, 0), louder(number % 128, 9));
        history.apply(song, &edit).unwrap();
    }
    before
}

fn louder(place: u8, level: u8) -> Note {
    note(place % 64, 100, place / 64).with_level(Level::new(level).unwrap())
}

#[test]
fn a_full_step_refuses_another_change_and_comes_back_whole() {
    let settings = ClipSettings::new(StepCount::new(7).unwrap(), StepLength::Eighth);
    let first = louder(0, 1);
    let split = Edit::Split(id(2, 0), step(1), first.pitch());
    let edits = [
        Edit::Note(id(2, 0), first),
        Edit::Note(id(3, 1), first),
        Edit::RemoveNote(id(2, 0), first.step(), first.pitch()),
        split,
        Edit::Settings(id(0, 0), settings),
        Edit::Clear(id(2, 0)),
        Edit::Clear(id(0, 0)),
        Edit::Lane(id(0, 0), lane(3), None),
        Edit::Lane(id(0, 0), lane(3), Some(lane_settings(50))),
        Edit::Value(id(0, 0), lane(3), step(5), None),
        Edit::Value(id(3, 1), lane(0), step(5), Some(value(1))),
        Edit::Launch(
            SceneIndex::new(0).unwrap(),
            track(0),
            Launch::Start(clip(0)),
        ),
        Edit::Tuning(
            UserTuningIndex::new(0).unwrap(),
            Tuning::new([TuningOffset::new(3).unwrap(); 12]),
        ),
        Edit::Seed(5),
    ];
    for edit in edits {
        let mut song = full_song();
        let room = [
            Edit::Clear(id(3, 0)),
            Edit::Lane(id(1, 0), lane(7), None),
            Edit::Lane(id(3, 1), lane(0), Some(lane_settings(3))),
        ];
        let is_split = edit == split;
        if is_split {
            song.apply(&Edit::Clear(id(2, 0))).unwrap();
            let long = first.with_length(NoteLength::new(1_000).unwrap());
            song.apply(&Edit::Note(id(2, 0), long)).unwrap();
        }
        for edit in room {
            song.apply(&edit).unwrap();
        }
        let mut history = History::new();
        let before = full_step(&mut song, &mut history);
        let full = Snapshot::new(&song);
        let result = history.apply(&mut song, &edit);
        assert_eq!(result, Err(HistoryError::StepTooLarge), "{edit:?}");
        assert_eq!(Snapshot::new(&song), full, "{edit:?}");
        assert!(history.undo(&mut song, Other::value).is_some());
        assert_eq!(Snapshot::new(&song), before);
        assert!(history.redo(&mut song, Other::value).is_some());
        assert_eq!(Snapshot::new(&song), full);
        history.apply(&mut song, &edit).unwrap();
        history.undo(&mut song, Other::value).unwrap();
        assert_eq!(Snapshot::new(&song), full);
    }
}

#[test]
fn a_full_step_takes_what_needs_no_further_entry() {
    let (mut song, mut history) = (full_song(), History::new());
    let before = full_step(&mut song, &mut history);
    let no_lane = Edit::Value(id(2, 0), lane(0), step(0), None);
    let refused = [
        (no_lane, EditError::NoLane),
        (
            Edit::Note(id(2, 1), note(0, 100, 0)),
            EditError::NotePoolFull,
        ),
        (
            Edit::Split(id(2, 0), step(0), note(0, 100, 90).pitch()),
            EditError::NoNote,
        ),
    ];
    for (edit, error) in refused {
        let result = history.apply(&mut song, &edit);
        assert_eq!(result, Err(HistoryError::Edit(error)));
    }
    let neutral = [
        Edit::Note(id(0, 0), louder(0, 9)),
        Edit::Note(id(0, 0), louder(0, 7)),
        Edit::Note(id(2, 0), note(0, 100, 0)),
        Edit::RemoveNote(id(0, 0), step(0), note(0, 1, 90).pitch()),
        Edit::RemoveNote(id(0, 0), step(0), louder(0, 1).pitch()),
        Edit::Clear(id(3, 3)),
        Edit::RemoveNote(id(1, 0), step(0), louder(0, 1).pitch()),
        Edit::Seed(0),
    ];
    for edit in neutral {
        history.apply(&mut song, &edit).unwrap();
    }
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), before);
    assert_eq!(history.undo(&mut song, Other::value), None);
}

#[test]
fn clearing_a_track_is_one_step_up_to_256_values() {
    for (notes, fits) in [(64, 4), (100, 2)] {
        let mut song = Song::new();
        for place in 0..4 {
            for number in 0..notes {
                let note = note(number % 64, 100, number / 64);
                song.apply(&Edit::Note(id(0, place), note)).unwrap();
            }
        }
        let mut history = History::new();
        let before = Snapshot::new(&song);
        for place in 0..4 {
            let cleared = history.apply(&mut song, &Edit::Clear(id(0, place)));
            assert_eq!(cleared.is_ok(), place < fits);
        }
        assert!(history.undo(&mut song, Other::value).is_some());
        assert_eq!(Snapshot::new(&song), before);
        assert_eq!(history.undo(&mut song, Other::value), None);
    }
}

#[test]
fn the_fullest_clip_fits_beside_23_entries_and_no_more() {
    let settings = ClipSettings::new(StepCount::new(64).unwrap(), StepLength::Eighth);
    for (others, held) in [(23, 0), (24, 0), (0, 23), (23, 100), (24, 100)] {
        let mut song = full_song();
        song.apply(&Edit::Settings(id(0, 0), settings)).unwrap();
        let mut history = History::new();
        let before = Snapshot::new(&song);
        for place in 0..others {
            let edit = Edit::Note(id(2, 0), louder(place, 9));
            history.apply(&mut song, &edit).unwrap();
        }
        for place in 0..held {
            let edit = Edit::Note(id(0, 0), louder(place, 9));
            history.apply(&mut song, &edit).unwrap();
        }
        let changed = Snapshot::new(&song);
        let result = history.apply(&mut song, &Edit::Clear(id(0, 0)));
        assert_eq!(result.is_ok(), others <= 23, "{others} {held}");
        if result.is_err() {
            assert_eq!(result, Err(HistoryError::StepTooLarge));
            assert_eq!(Snapshot::new(&song), changed);
        }
        assert!(history.undo(&mut song, Other::value).is_some());
        assert_eq!(Snapshot::new(&song), before);
    }
}

#[test]
fn an_undo_passes_an_open_step_that_has_cancelled_itself_out() {
    let (mut song, mut history) = (full_song(), History::new());
    let before = Snapshot::new(&song);
    for place in 0..100 {
        let edit = Edit::Note(id(2, 0), louder(place, 9));
        history.apply(&mut song, &edit).unwrap();
    }
    history.end_step(&song);
    let after = Snapshot::new(&song);
    for level in [9, 100] {
        for place in 0..100 {
            let note = louder(place, 1).with_level(note(0, 1, 0).level());
            let note = if level == 9 { louder(place, 9) } else { note };
            history
                .apply(&mut song, &Edit::Note(id(3, 0), note))
                .unwrap();
        }
    }
    assert_eq!(Snapshot::new(&song), after);
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), before);
    assert!(history.redo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), after);
    assert_eq!(history.redo(&mut song, Other::value), None);
}

#[test]
fn a_change_ends_the_redo_and_a_refused_or_empty_one_does_not() {
    let mut model = Model::new(Song::new());
    for number in 0..3 {
        let edit = Edit::Note(id(0, 0), note(number, 240, 60));
        model.apply(&edit).unwrap();
        model.end_step();
    }
    assert!(model.undo() && model.undo());
    let absent = Edit::RemoveNote(id(0, 0), step(9), note(9, 1, 60).pitch());
    model.apply(&absent).unwrap();
    model.apply(&Edit::Seed(0)).unwrap();
    model.apply(&Edit::Clear(id(3, 3))).unwrap();
    model.apply(&Edit::Lane(id(0, 0), lane(0), None)).unwrap();
    let no_lane = Edit::Value(id(0, 0), lane(0), step(0), None);
    assert_eq!(model.apply(&no_lane), Err(EditError::NoLane));
    assert!(model.redo());
    model.apply(&Edit::Seed(8)).unwrap();
    assert!(!model.redo());
    assert!(model.undo() && model.undo() && model.undo());
    assert!(!model.undo());
}

type Change<'a> = &'a dyn Fn(&mut Song, &mut History, &mut Patch);

#[test]
fn a_change_without_the_history_empties_it() {
    let effects = PatchChange::Module(Place::NoteEffects, Some(&MELODIC_EFFECTS));
    let mut patch = Patch::new();
    patch.apply(&effects).unwrap();
    let base = PatchChange::Base(
        patch.parameter(Place::NoteEffects, 0).unwrap(),
        value(3_000),
    );
    let cases: [(bool, Change<'_>); 8] = [
        (true, &|_, _, _| {}),
        (true, &|song, _, patch| {
            song.change_patch(track(0), patch, &base).unwrap();
        }),
        (true, &|song, _, _| {
            let no_lane = Edit::Value(id(0, 0), lane(0), step(0), None);
            song.apply(&no_lane).unwrap_err();
        }),
        (true, &|song, _, patch| {
            song.change_patch(track(0), patch, &effects).unwrap();
        }),
        (true, &|song, _, _| {
            let seed = song.seed();
            song.apply(&Edit::Seed(seed)).unwrap();
        }),
        (false, &|song, _, _| song.apply(&Edit::Seed(9)).unwrap()),
        (false, &|song, history, _| {
            history.apply(song, &Edit::Reset).unwrap();
        }),
        (false, &|_, history, _| history.clear()),
    ];
    for (case, (is_kept, change)) in cases.iter().enumerate() {
        for (ends, begins_with_redo) in [(false, false), (false, true), (true, false), (true, true)]
        {
            let (mut song, mut history) = (Song::new(), History::new());
            history.apply(&mut song, &Edit::Seed(1)).unwrap();
            history.end_step(&song);
            history.apply(&mut song, &Edit::Seed(2)).unwrap();
            if ends {
                history.end_step(&song);
                history.undo(&mut song, Other::value).unwrap();
            }
            change(&mut song, &mut history, &mut patch.clone());
            let before = Snapshot::new(&song);
            if begins_with_redo {
                let redo = history.redo(&mut song, Other::value);
                assert_eq!(redo.is_some(), *is_kept && ends, "{case}");
            }
            let undo = history.undo(&mut song, Other::value);
            assert_eq!(undo.is_some(), *is_kept, "{case}");
            if !is_kept {
                assert_eq!(Snapshot::new(&song), before);
            }
        }
    }
}

#[test]
fn every_call_notices_a_change_without_the_history() {
    let calls: [Change<'_>; 6] = [
        &|song, history, _| history.end_step(song),
        &|song, history, _| assert_eq!(history.undo(song, Other::value), None),
        &|song, history, _| assert_eq!(history.redo(song, Other::value), None),
        &|song, history, _| history.apply(song, &Edit::Seed(7)).unwrap(),
        &|song, history, _| history.record(song, Other::new(0, [0; 12])).unwrap(),
        &|song, history, _| {
            history.apply(song, &Edit::Seed(8)).unwrap();
            history.undo(song, Other::value).unwrap();
        },
    ];
    for call in calls {
        let (mut song, mut history) = (Song::new(), History::new());
        for number in 0..4 {
            let edit = Edit::Note(id(0, 0), note(number, 240, 60));
            history.apply(&mut song, &edit).unwrap();
            history.end_step(&song);
        }
        history.undo(&mut song, Other::value).unwrap();
        song.apply(&Edit::Seed(9)).unwrap();
        call(&mut song, &mut history, &mut Patch::new());
        while history.undo(&mut song, Other::value).is_some() {}
        assert_eq!(song.clip(id(0, 0)).notes().count(), 3);
        while history.redo(&mut song, Other::value).is_some() {}
        assert_eq!(song.clip(id(0, 0)).notes().count(), 3);
    }
}

#[test]
fn a_value_recorded_after_a_change_without_the_history_stays() {
    let (mut song, mut history) = (Song::new(), History::new());
    history.apply(&mut song, &Edit::Seed(1)).unwrap();
    song.apply(&Edit::Seed(2)).unwrap();
    history.record(&song, Other::new(6, [0; 12])).unwrap();
    let undone = history.undo(&mut song, Other::value);
    assert_eq!(undone, Some(Changed::Other(6)));
    assert_eq!(history.undo(&mut song, Other::value), None);
    assert_eq!(song.seed(), 2);
}

#[test]
fn a_direct_edit_counts_only_if_it_changes_something() {
    let clip = id(0, 0);
    let long = note(0, 1_000, 1);
    let split = Edit::Split(clip, step(1), long.pitch());
    let mut offsets = [TuningOffset::ZERO; 12];
    offsets[4] = TuningOffset::new(9).unwrap();
    let scene = SceneIndex::new(1).unwrap();
    let steps = StepCount::new(5).unwrap();
    let edits = [
        Edit::Note(clip, note(3, 1, 1)),
        Edit::Note(clip, long.with_level(Level::new(3).unwrap())),
        Edit::RemoveNote(clip, step(0), long.pitch()),
        Edit::Lane(clip, lane(0), Some(lane_settings(5))),
        Edit::Lane(clip, lane(1), Some(lane_settings(6))),
        Edit::Lane(clip, lane(0), None),
        Edit::Value(clip, lane(0), step(2), Some(value(8))),
        Edit::Value(clip, lane(0), step(9), Some(value(8))),
        Edit::Value(clip, lane(0), step(2), None),
        Edit::Settings(clip, ClipSettings::new(steps, StepLength::Sixteenth)),
        Edit::Launch(scene, track(2), Launch::Stop),
        Edit::SceneMode(scene, Some((Key::C, Mode::Dorian))),
        Edit::Tuning(UserTuningIndex::new(2).unwrap(), Tuning::new(offsets)),
        Edit::Seed(6),
        split,
    ];
    for edit in edits {
        for is_repeated in [false, true] {
            if is_repeated && edit == split {
                continue;
            }
            let (mut song, mut history) = (Song::new(), History::new());
            for prepared in [
                Edit::Note(clip, long),
                Edit::Lane(clip, lane(0), Some(lane_settings(3))),
                Edit::Value(clip, lane(0), step(2), Some(value(7))),
            ] {
                song.apply(&prepared).unwrap();
            }
            if is_repeated {
                song.apply(&edit).unwrap();
            }
            let other = Edit::Launch(scene, track(0), Launch::Stop);
            history.apply(&mut song, &other).unwrap();
            song.apply(&edit).unwrap();
            let undone = history.undo(&mut song, Other::value);
            assert_eq!(undone.is_some(), is_repeated, "{edit:?}");
        }
    }
}

#[test]
fn a_direct_clear_counts_only_if_the_clip_has_content() {
    let clip = id(0, 0);
    let steps = StepCount::new(5).unwrap();
    let contents = [
        None,
        Some(Edit::Note(clip, note(0, 1, 1))),
        Some(Edit::Lane(clip, lane(0), Some(lane_settings(3)))),
        Some(Edit::Settings(
            clip,
            ClipSettings::new(steps, StepLength::Sixteenth),
        )),
    ];
    for content in contents {
        let (mut song, mut history) = (Song::new(), History::new());
        if let Some(content) = content {
            history.apply(&mut song, &content).unwrap();
        }
        history.apply(&mut song, &Edit::Seed(1)).unwrap();
        song.apply(&Edit::Clear(clip)).unwrap();
        let undone = history.undo(&mut song, Other::value);
        assert_eq!(undone.is_some(), content.is_none(), "{content:?}");
    }
}

#[test]
fn a_new_module_empties_the_history_only_if_a_lane_depends_on_it() {
    let slot = SlotIndex::new(0).unwrap();
    let lfo = PatchChange::Slot(slot, Some(Modulator::new(ModulatorKind::Lfo, Scope::Track)));
    let run = |lane_on: u8, is_removed: bool, is_undone: bool, changed: u8| {
        let (mut song, mut history) = (Song::new(), History::new());
        let mut patch = Patch::new();
        patch.apply(&lfo).unwrap();
        let rate = patch.parameter(Place::Slot(slot), 1).unwrap();
        let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
        let clip = id(lane_on, 0);
        history.apply(&mut song, &Edit::Seed(1)).unwrap();
        history.end_step(&song);
        let add = Edit::Lane(clip, lane(0), Some(settings));
        history.apply(&mut song, &add).unwrap();
        history.end_step(&song);
        if is_removed {
            let remove = Edit::Lane(clip, lane(0), None);
            history.apply(&mut song, &remove).unwrap();
        } else if is_undone {
            history.undo(&mut song, Other::value).unwrap();
        }
        let none = PatchChange::Slot(slot, None);
        song.change_patch(track(changed), &mut patch, &none)
            .unwrap();
        assert!(changed != lane_on || song.clip(clip).lane(lane(0)).is_none());
        let before = Snapshot::new(&song);
        let is_kept = history.undo(&mut song, Other::value).is_some();
        assert!(is_kept || Snapshot::new(&song) == before);
        is_kept
    };
    let (mut song, mut history) = (Song::new(), History::new());
    song.change_patch(track(1), &mut Patch::new(), &lfo)
        .unwrap();
    let later = Edit::Lane(id(1, 0), lane(0), Some(lane_settings(3)));
    history.apply(&mut song, &later).unwrap();
    history.end_step(&song);
    assert!(history.undo(&mut song, Other::value).is_some());
    assert!(history.redo(&mut song, Other::value).is_some());

    for (is_removed, is_undone) in [(false, false), (true, false), (false, true)] {
        assert!(!run(1, is_removed, is_undone, 1));
        assert!(run(1, is_removed, is_undone, 0));
    }
}

#[test]
fn a_module_in_another_place_empties_the_history_only_if_it_replaces_one() {
    let lfo = Some(Modulator::new(ModulatorKind::Lfo, Scope::Track));
    let [first, second] = [0, 1].map(|slot| SlotIndex::new(slot).unwrap());
    let run = |is_present: bool, is_replaced: bool| {
        let (mut song, mut history) = (Song::new(), History::new());
        let mut patch = Patch::new();
        patch.apply(&PatchChange::Slot(first, lfo)).unwrap();
        if is_replaced {
            patch.apply(&PatchChange::Slot(second, lfo)).unwrap();
        }
        let rate = patch.parameter(Place::Slot(first), 1).unwrap();
        let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
        let clip = id(1, 0);
        let add = Edit::Lane(clip, lane(0), Some(settings));
        history.apply(&mut song, &add).unwrap();
        history.end_step(&song);
        if !is_present {
            let remove = Edit::Lane(clip, lane(0), None);
            history.apply(&mut song, &remove).unwrap();
            history.end_step(&song);
        }
        let steps = Some(Modulator::new(ModulatorKind::Steps, Scope::Track));
        song.change_patch(track(1), &mut patch, &PatchChange::Slot(second, steps))
            .unwrap();
        let is_kept = history.undo(&mut song, Other::value).is_some();
        assert_eq!(
            song.clip(clip).lane(lane(0)).is_some(),
            is_present != is_kept
        );
        is_kept
    };
    assert!(run(true, true));
    assert!(run(true, false));
    assert!(run(false, false));
    assert!(!run(false, true));
}

#[test]
fn the_caller_gets_its_own_values_back() {
    let mut model = Model::new(Song::new());
    model.change_other(7, 1);
    model.change_other(7, 2);
    model.change_other(0x8000, 3);
    model.apply(&Edit::Seed(4)).unwrap();
    model.end_step();
    let mut keys = Vec::new();
    let changed = model.history.undo(&mut model.song, |other| {
        keys.push((other.key(), other.value()[0]));
        [9; 12]
    });
    assert_eq!(changed, Some(Changed::Other(7)));
    keys.sort_unstable();
    assert_eq!(keys, [(7, 0), (0x8000, 0)]);
    assert_eq!(model.song.seed(), 0);
    let mut values = Vec::new();
    model.history.redo(&mut model.song, |other| {
        values.push(other.value());
        [0; 12]
    });
    assert_eq!(values, [[9; 12]; 2]);
}

#[test]
fn a_full_step_takes_only_the_values_of_the_caller_that_it_holds() {
    let (mut song, mut history) = (Song::new(), History::new());
    let keys = |history: &mut History, song: &mut Song| {
        let mut keys = Vec::new();
        history.undo(song, |other| {
            keys.push(other.key());
            other.value()
        });
        keys.sort_unstable();
        keys
    };
    for key in 0..256 {
        history.record(&song, Other::new(key, [1; 12])).unwrap();
    }
    history.record(&song, Other::new(0, [2; 12])).unwrap();
    let another = history.record(&song, Other::new(256, [1; 12]));
    assert_eq!(another, Err(HistoryError::StepTooLarge));
    assert!(keys(&mut history, &mut song).into_iter().eq(0..256));
    assert_eq!(keys(&mut history, &mut song), []);
}

#[test]
fn notes_come_back_from_the_last_to_the_first_into_a_pool_that_is_almost_full() {
    let (mut song, mut history) = (full_song(), History::new());
    let before = Snapshot::new(&song);
    let notes: Vec<Note> = song.clip(id(0, 0)).notes().collect();
    for note in notes.iter().skip(112).rev() {
        let edit = Edit::RemoveNote(id(0, 0), note.step(), note.pitch());
        history.apply(&mut song, &edit).unwrap();
    }
    for number in 0..8 {
        let edit = Edit::Note(id(0, 1), note(number, 100, 0));
        history.apply(&mut song, &edit).unwrap();
    }
    let after = Snapshot::new(&song);
    assert_eq!(song.free_note_chunks(), 1);
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), before);
    assert!(history.redo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), after);
}

#[test]
fn a_playing_lane_follows_an_undo_of_its_settings_and_of_the_clip() {
    let clip = id(0, 0);
    let steps = StepCount::new(12).unwrap();
    let shorter = ClipSettings::new(steps, StepLength::Sixteenth);
    let edits = |settings: LaneSettings| {
        let held = LaneSettings::new(
            settings.parameter(),
            Interpolation::Hold,
            settings.phantom_step(),
        );
        [
            Edit::Lane(clip, lane(0), Some(held)),
            Edit::Settings(clip, shorter),
            Edit::Value(clip, lane(0), step(8), Some(value(30_000))),
        ]
    };
    for number in 0..3 {
        let (mut first, mut second) = (Stage::new(), Stage::new());
        let mut history = History::new();
        let slot = SlotIndex::new(0).unwrap();
        let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
        for stage in [&mut first, &mut second] {
            let change = PatchChange::Slot(slot, Some(lfo));
            stage.patches[0].apply(&change).unwrap();
        }
        let parameter = first.patches[0].parameter(Place::Slot(slot), 1).unwrap();
        let settings = LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap);
        for stage in [&mut first, &mut second] {
            stage.edit(Edit::Lane(clip, lane(0), Some(settings)));
            for (on_step, amount) in [(0, 0), (15, 32_768)] {
                let edit = Edit::Value(clip, lane(0), step(on_step), Some(value(amount)));
                stage.edit(edit);
            }
            stage.play(1);
            stage.blocks(200);
        }
        let old = second.song.clone();
        let edit = edits(settings)[number];
        history.apply(&mut first.song, &edit).unwrap();
        second.edit(edit);
        assert_eq!(first.blocks(20), second.blocks(20));
        history.undo(&mut first.song, Other::value).unwrap();
        second.song = old;
        let played = first.blocks(100);
        assert_ne!(played[0].segments, []);
        assert_eq!(played, second.blocks(100));
    }
}

#[test]
fn a_lane_takes_room_only_for_the_steps_with_values() {
    let (mut song, mut history) = (Song::new(), History::new());
    let clip = id(0, 0);
    for _ in 0..64 {
        for edit in [
            Edit::Lane(clip, lane(0), Some(lane_settings(3))),
            Edit::Value(clip, lane(0), step(40), Some(value(5))),
        ] {
            history.apply(&mut song, &edit).unwrap();
        }
        history.end_step(&song);
        let remove = Edit::Lane(clip, lane(0), None);
        history.apply(&mut song, &remove).unwrap();
        history.end_step(&song);
    }
    let undone = core::iter::from_fn(|| history.undo(&mut song, Other::value));
    assert_eq!(undone.count(), 128);
}

#[test]
fn a_tuning_takes_an_entry_only_for_the_half_that_changes() {
    let index = UserTuningIndex::new(0).unwrap();
    for changed in [0, 11] {
        let (mut song, mut history) = (Song::new(), History::new());
        for offset in 1..=256 {
            let mut offsets = [TuningOffset::ZERO; 12];
            offsets[changed] = TuningOffset::new(offset).unwrap();
            let edit = Edit::Tuning(index, Tuning::new(offsets));
            history.apply(&mut song, &edit).unwrap();
            history.end_step(&song);
        }
        let undone = core::iter::from_fn(|| history.undo(&mut song, Other::value));
        assert_eq!(undone.count(), 256);
    }
}

#[test]
fn an_undo_names_what_the_step_changed_first() {
    let (scene, tuning) = (
        SceneIndex::new(2).unwrap(),
        UserTuningIndex::new(3).unwrap(),
    );
    let mut high = [TuningOffset::ZERO; 12];
    high[11] = TuningOffset::new(1).unwrap();
    let cases = [
        (Edit::Seed(1), Changed::Seed),
        (
            Edit::Launch(scene, track(1), Launch::Stop),
            Changed::Scene(scene),
        ),
        (
            Edit::SceneMode(scene, Some((Key::C, Mode::Blues))),
            Changed::Scene(scene),
        ),
        (
            Edit::Tuning(tuning, Tuning::new(high)),
            Changed::Tuning(tuning),
        ),
        (Edit::Note(id(2, 1), note(0, 1, 1)), Changed::Clip(id(2, 1))),
    ];
    for (edit, changed) in cases {
        let (mut song, mut history) = (Song::new(), History::new());
        history.apply(&mut song, &edit).unwrap();
        history.apply(&mut song, &Edit::Seed(77)).unwrap();
        let undo = history.undo(&mut song, Other::value);
        assert_eq!(undo, Some(changed));
        let redo = history.redo(&mut song, Other::value);
        assert_eq!(redo, Some(changed));
    }
}

#[test]
fn an_undo_during_playback_sounds_as_if_the_old_song_had_come_back() {
    let mut random = Random::new(0x5eed_0102);
    let (mut first, mut second) = (Stage::new(), Stage::new());
    let mut history = History::new();
    for stage in [&mut first, &mut second] {
        for on in 0..2 {
            stage.add_notes(on, 0, (0..16).map(|step| note(step, 700, step % 3)));
        }
        stage.play(2);
    }
    let mut starts = 0;
    let mut play = |first: &mut Stage, second: &mut Stage, blocks: u32| {
        for _ in 0..blocks {
            assert_eq!(first.status(), second.status());
            let played = first.block();
            starts += played.iter().map(|track| track.starts.len()).sum::<usize>();
            assert_eq!(played, second.block());
        }
    };
    for _ in 0..600 {
        history.clear();
        for stage in [&mut first, &mut second] {
            for on in 0..2 {
                stage.add_notes(on, 0, (0..8).map(|step| note(2 * step, 700, step % 3)));
            }
        }
        let old = second.song.clone();
        for _ in 0..=random.below(6) {
            let edit = random_edit(&mut random);
            let result = history.apply(&mut first.song, &edit);
            assert_eq!(result, second.song.apply(&edit).map_err(HistoryError::Edit));
        }
        play(&mut first, &mut second, 1 + random.below(40));
        let new = second.song.clone();
        if history.undo(&mut first.song, Other::value).is_none() {
            continue;
        }
        second.song = old;
        play(&mut first, &mut second, 1 + random.below(40));
        history.redo(&mut first.song, Other::value).unwrap();
        second.song = new;
        play(&mut first, &mut second, 1 + random.below(40));
    }
    assert!(starts > 500, "{starts}");
}
