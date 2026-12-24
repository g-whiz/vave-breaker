extern crate alloc;

use alloc::collections::BTreeMap;

use vave_mod::{
    Interpolation, LaneIndex, Modulator, ModulatorKind, Norm, ParameterIndex, Patch, PatchChange,
    Place, Scope, SlotIndex,
};
use vave_seq::{
    CLIP_NOTES, Changed, ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Edit, EditError,
    History, Key, LaneSettings, Launch, Level, MELODIC_EFFECTS, Mode, Note, NoteLength, NoteNumber,
    Other, PhantomStep, Pitch, SceneIndex, Song, StepCount, StepLength, TrackIndex, Tuning,
    TuningOffset, UserTuningIndex,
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
            Edit::Lane(_, _, None) => 13,
            _ => 2,
        };
        self.make_room(size);
        let before = self.snapshot();
        let mut plain = self.song.clone();
        let result = self.history.apply(&mut self.song, edit);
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
        self.make_room(1);
        let before = self.snapshot();
        let previous = set_other(&mut self.others, key, value);
        self.history
            .record(&self.song, Other::new(key, [previous; 12]));
        self.grow(before, 1, true);
    }

    /// Ends a step that could become too large for the history.
    fn make_room(&mut self, size: usize) {
        let open = self.open.as_ref().map_or(0, |open| open.size);
        if open + size + 2 > ENTRIES {
            self.end_step();
        }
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
        1..4 => {
            let steps = StepCount::new(1 + random.byte_below(64)).unwrap();
            let length = random.item(&[StepLength::Eighth, StepLength::Sixteenth]);
            Edit::Settings(clip, ClipSettings::new(steps, length, ClipSwing::Follows))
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
    for run in 0..32 {
        let is_full = run % 2 == 0;
        let mut model = Model::new(if is_full { full_song() } else { Song::new() });
        for _ in 0..600 {
            match random.below(40) {
                0..6 => model.end_step(),
                6..12 => undone += u32::from(model.undo()),
                12..16 => redone += u32::from(model.redo()),
                16 => {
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
    }
    assert!(undone > 2_000 && redone > 500, "{undone} {redone}");
    assert!(losses > 3, "{losses}");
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
    let settings = ClipSettings::new(
        StepCount::new(64).unwrap(),
        StepLength::Eighth,
        ClipSwing::Follows,
    );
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
fn a_gesture_that_is_too_large_becomes_several_steps() {
    let mut song = full_song();
    let mut history = History::new();
    let full = Snapshot::new(&song);
    history.apply(&mut song, &Edit::Seed(1)).unwrap();
    history.apply(&mut song, &Edit::Clear(id(0, 0))).unwrap();
    let first = Snapshot::new(&song);
    history.apply(&mut song, &Edit::Clear(id(1, 0))).unwrap();
    history.end_step(&song);
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), first);
    assert_eq!(history.undo(&mut song, Other::value), None);

    let (mut song, mut history) = (full_song(), History::new());
    let mut states = vec![full];
    for number in 0..300_u16 {
        let on = u8::try_from(number / 128).unwrap();
        let place = u8::try_from(number % 128).unwrap();
        let louder = note(place % 64, 100, place / 64).with_level(Level::new(9).unwrap());
        history
            .apply(&mut song, &Edit::Note(id(on, 0), louder))
            .unwrap();
        states.push(Snapshot::new(&song));
    }
    let mut steps = 0;
    while history.undo(&mut song, Other::value).is_some() {
        assert!(states.contains(&Snapshot::new(&song)));
        steps += 1;
    }
    assert!(steps >= 1, "{steps}");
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
    let cases: [(bool, Change<'_>); 7] = [
        (true, &|_, _, _| {}),
        (true, &|song, _, patch| {
            song.change_patch(track(0), patch, &base).unwrap();
        }),
        (true, &|song, _, _| {
            let no_lane = Edit::Value(id(0, 0), lane(0), step(0), None);
            song.apply(&no_lane).unwrap_err();
        }),
        (false, &|song, _, patch| {
            song.change_patch(track(0), patch, &effects).unwrap();
        }),
        (false, &|song, _, _| song.apply(&Edit::Seed(9)).unwrap()),
        (false, &|song, history, _| {
            history.apply(song, &Edit::Reset).unwrap();
        }),
        (false, &|_, history, _| history.clear()),
    ];
    for (case, (is_kept, change)) in cases.iter().enumerate() {
        for ends in [false, true] {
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
            let redo = history.redo(&mut song, Other::value);
            assert_eq!(redo.is_some(), *is_kept && ends, "{case}");
            let undo = history.undo(&mut song, Other::value);
            assert_eq!(undo.is_some(), *is_kept, "{case}");
            if !is_kept {
                assert_eq!(Snapshot::new(&song), before);
            }
        }
    }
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
fn a_value_of_the_caller_finds_room_when_the_step_is_full() {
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
        history.record(&song, Other::new(key, [1; 12]));
    }
    assert!(keys(&mut history, &mut song).into_iter().eq(0..256));
    assert_eq!(keys(&mut history, &mut song), []);

    for key in 0..=256 {
        history.record(&song, Other::new(key, [1; 12]));
    }
    history.record(&song, Other::new(256, [2; 12]));
    assert_eq!(keys(&mut history, &mut song), [256]);
    assert_eq!(keys(&mut history, &mut song), []);
}

#[test]
fn a_step_holds_256_notes() {
    let (mut song, mut history) = (full_song(), History::new());
    let before = Snapshot::new(&song);
    for number in 0..=255 {
        let louder = note(number % 64, 100, (number / 64) % 2).with_level(Level::new(9).unwrap());
        let edit = Edit::Note(id(number / 128, 0), louder);
        history.apply(&mut song, &edit).unwrap();
    }
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), before);
}

#[test]
fn a_clear_that_starts_a_new_step_keeps_the_notes_that_the_old_step_has() {
    let (mut song, mut history) = (full_song(), History::new());
    let louder = |place: u8| {
        let note = note(place % 64, 100, place / 64);
        note.with_level(Level::new(9).unwrap())
    };
    for (on, count) in [(0, 100), (1, 128)] {
        for place in 0..count {
            let edit = Edit::Note(id(on, 0), louder(place));
            history.apply(&mut song, &edit).unwrap();
        }
    }
    let before = Snapshot::new(&song);
    history.apply(&mut song, &Edit::Clear(id(0, 0))).unwrap();
    assert!(history.undo(&mut song, Other::value).is_some());
    assert_eq!(Snapshot::new(&song), before);
    assert_eq!(history.undo(&mut song, Other::value), None);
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
    let shorter = ClipSettings::new(steps, StepLength::Sixteenth, ClipSwing::Follows);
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
            assert_eq!(result, second.song.apply(&edit));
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
