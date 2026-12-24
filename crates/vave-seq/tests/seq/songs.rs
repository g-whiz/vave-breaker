extern crate alloc;

use alloc::collections::BTreeMap;

use vave_mod::{Interpolation, LaneIndex, Norm, ParameterIndex};
use vave_seq::{
    CLIP_NOTES, ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Edit, EditError, Key,
    LANE_PAGES, LaneSettings, Launch, Level, Mode, NOTE_CHUNKS, NOTES_PER_CHUNK, Note, NoteLength,
    NoteNumber, PhantomStep, Pitch, STEP_NOTES, STEPS_PER_PAGE, SceneIndex, Song, StepCount,
    StepLength, TrackIndex, Tuning, TuningOffset, UserTuningIndex,
};

use crate::random::Random;

fn clip_ids() -> Vec<ClipId> {
    TrackIndex::all()
        .flat_map(|track| ClipIndex::all().map(move |clip| ClipId::new(track, clip)))
        .collect()
}

fn step(number: u8) -> ClipStep {
    ClipStep::new(number).unwrap()
}

fn lane(number: u8) -> LaneIndex {
    LaneIndex::new(number).unwrap()
}

fn pitch(number: u8) -> Pitch {
    Pitch::Note(NoteNumber::new(number).unwrap())
}

fn note(on_step: u8, number: u8) -> Note {
    Note::new(step(on_step), NoteLength::new(100).unwrap(), pitch(number))
}

fn lane_settings(parameter: u16) -> LaneSettings {
    let parameter = ParameterIndex::new(parameter).unwrap();
    LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap)
}

fn default_settings() -> ClipSettings {
    Song::new().clip(clip_ids()[0]).settings()
}

#[derive(Clone)]
struct LaneModel {
    settings: LaneSettings,
    values: BTreeMap<u8, Norm>,
}

impl LaneModel {
    fn pages(&self) -> usize {
        let mut pages: Vec<_> = self
            .values
            .keys()
            .map(|step| usize::from(*step) / STEPS_PER_PAGE)
            .collect();
        pages.dedup();
        pages.len()
    }
}

#[derive(Clone)]
struct ClipModel {
    settings: ClipSettings,
    notes: Vec<Note>,
    lanes: BTreeMap<u8, LaneModel>,
}

/// Holds the contents of a song without any limit but those that it checks.
struct Model {
    clips: Vec<ClipModel>,
}

impl Model {
    fn new() -> Self {
        let clip = ClipModel {
            settings: default_settings(),
            notes: Vec::new(),
            lanes: BTreeMap::new(),
        };
        Self {
            clips: vec![clip; clip_ids().len()],
        }
    }

    fn clip(&mut self, id: ClipId) -> &mut ClipModel {
        let position = clip_ids().iter().position(|other| *other == id).unwrap();
        &mut self.clips[position]
    }

    fn free_chunks(&self) -> usize {
        let taken: usize = self
            .clips
            .iter()
            .map(|clip| clip.notes.len().div_ceil(NOTES_PER_CHUNK))
            .sum();
        NOTE_CHUNKS - taken
    }

    fn free_pages(&self) -> usize {
        let lanes = self.clips.iter().flat_map(|clip| clip.lanes.values());
        LANE_PAGES - lanes.map(LaneModel::pages).sum::<usize>()
    }

    fn apply(&mut self, edit: &Edit) -> Result<(), EditError> {
        let (free_chunks, free_pages) = (self.free_chunks(), self.free_pages());
        match *edit {
            Edit::Reset => *self = Self::new(),
            Edit::Settings(id, settings) => self.clip(id).settings = settings,
            Edit::Clear(id) => *self.clip(id) = Self::new().clips.remove(0),
            Edit::Note(id, note) => {
                let notes = &mut self.clip(id).notes;
                let same = |other: &&mut Note| {
                    (other.step(), other.pitch()) == (note.step(), note.pitch())
                };
                if let Some(other) = notes.iter_mut().find(same) {
                    *other = note;
                    return Ok(());
                }
                let on_step = notes.iter().filter(|other| other.step() == note.step());
                if on_step.count() == STEP_NOTES {
                    return Err(EditError::StepFull);
                }
                if notes.len() == CLIP_NOTES {
                    return Err(EditError::ClipFull);
                }
                if notes.len().is_multiple_of(NOTES_PER_CHUNK) && free_chunks == 0 {
                    return Err(EditError::NotePoolFull);
                }
                notes.push(note);
            }
            Edit::RemoveNote(id, step, pitch) => self
                .clip(id)
                .notes
                .retain(|note| (note.step(), note.pitch()) != (step, pitch)),
            Edit::Split(id, step, pitch) => return self.split(id, step, pitch),
            Edit::Lane(id, lane, None) => {
                self.clip(id).lanes.remove(&lane.number());
            }
            Edit::Lane(id, lane, Some(settings)) => {
                let lanes = &mut self.clip(id).lanes;
                if lanes.iter().any(|(other, model)| {
                    *other != lane.number() && model.settings.parameter() == settings.parameter()
                }) {
                    return Err(EditError::AlreadyAutomated);
                }
                let values = BTreeMap::new();
                lanes
                    .entry(lane.number())
                    .or_insert(LaneModel { settings, values })
                    .settings = settings;
            }
            Edit::Value(id, lane, step, value) => {
                let model = self.clip(id).lanes.get_mut(&lane.number());
                let model = model.ok_or(EditError::NoLane)?;
                let pages = model.pages();
                let previous = model.values.clone();
                match value {
                    Some(value) => model.values.insert(step.number(), value),
                    None => model.values.remove(&step.number()),
                };
                if model.pages() > pages && free_pages == 0 {
                    model.values = previous;
                    return Err(EditError::LanePoolFull);
                }
            }
            _ => panic!("the model holds clips only"),
        }
        Ok(())
    }

    /// Follows each note step by step. The latest one that has started ends the
    /// others.
    fn split(&mut self, id: ClipId, step: ClipStep, pitch: Pitch) -> Result<(), EditError> {
        let clip = self.clip(id);
        let steps = clip.settings.steps().number();
        let step_length = clip.settings.step_length().pulses();
        let mut found = None;
        let is_audible = |note: &&Note| note.pitch() == pitch && note.step().number() < steps;
        for note in clip.notes.iter().filter(is_audible) {
            let mut rest = note.length().number().min(clip.settings.pulses());
            let (mut at, mut passed) = (note.step().number(), 0);
            for _ in 0..steps {
                if at == step.number() && found.is_none_or(|(_, best, _)| passed < best) {
                    found = Some((*note, passed, rest));
                }
                at = (at + 1) % steps;
                rest = rest.saturating_sub(step_length);
                passed += step_length;
            }
        }
        let Some((note, passed, rest)) = found.filter(|(_, passed, rest)| *passed > 0 && *rest > 0)
        else {
            return Err(EditError::NoNote);
        };
        let second = note.with_step(step);
        self.apply(&Edit::Note(
            id,
            second.with_length(NoteLength::new(rest).unwrap()),
        ))?;
        self.apply(&Edit::Note(
            id,
            note.with_length(NoteLength::new(passed).unwrap()),
        ))
    }

    fn assert_equal_room(&self, song: &Song) {
        assert_eq!(song.free_note_chunks() as usize, self.free_chunks());
        assert_eq!(song.free_lane_pages() as usize, self.free_pages());
    }

    fn assert_equals(&self, song: &Song) {
        self.assert_equal_room(song);
        for id in clip_ids() {
            self.assert_equals_in(song, id);
        }
    }

    fn assert_equals_in(&self, song: &Song, id: ClipId) {
        let position = clip_ids().iter().position(|other| *other == id).unwrap();
        let model = &self.clips[position];
        let clip = song.clip(id);
        assert_eq!(clip.settings(), model.settings);
        let sorted = |mut notes: Vec<Note>| {
            notes.sort_by_key(|note| note.to_bytes());
            notes
        };
        assert_eq!(sorted(clip.notes().collect()), sorted(model.notes.clone()));
        for index in LaneIndex::all() {
            let (lane, model) = (clip.lane(index), model.lanes.get(&index.number()));
            assert_eq!(lane.is_some(), model.is_some());
            let Some((lane, model)) = lane.zip(model) else {
                continue;
            };
            assert_eq!(lane.settings(), model.settings);
            for step in ClipStep::all() {
                let value = model.values.get(&step.number()).copied();
                assert_eq!(lane.value(step), value);
            }
        }
    }
}

fn random_settings(random: &mut Random) -> ClipSettings {
    ClipSettings::new(
        StepCount::new(1 + random.byte_below(64)).unwrap(),
        random.item(&[StepLength::Quarter, StepLength::ThirtySecondTriplet]),
        random.item(&[ClipSwing::Follows, ClipSwing::Ignores]),
    )
}

/// Makes an edit that a full song often refuses, on one of `clips` clips.
fn random_edit(random: &mut Random, clips: usize, removals: u32) -> (ClipId, Edit) {
    let id = clip_ids()[usize::from(random.byte_below(clips))];
    let index = lane(random.byte_below(8));
    let on_step = step(random.byte_below(64) * u8::from(random.below(8) > 0));
    let key = random.byte_below(12);
    let is_removal = random.below(100) < removals;
    let edit = match random.below(1000) {
        0 => Edit::Clear(id),
        1..10 => Edit::Settings(id, random_settings(random)),
        10..20 => Edit::Lane(id, index, None),
        20..100 => Edit::Lane(id, index, Some(lane_settings(random.byte_below(12).into()))),
        100..500 if is_removal => Edit::RemoveNote(id, on_step, pitch(key)),
        100..150 => Edit::Split(id, on_step, pitch(key)),
        150..500 => {
            let length = [100, 600, 5_000, 61_440];
            let length = NoteLength::new(random.item(&length)).unwrap();
            let level = Level::new(random.byte_below(129)).unwrap();
            let note = note(on_step.number(), key).with_length(length);
            Edit::Note(id, note.with_level(level))
        }
        _ if is_removal => Edit::Value(id, index, on_step, None),
        _ => Edit::Value(id, index, on_step, Some(random.norm())),
    };
    (id, edit)
}

#[test]
fn a_song_equals_a_simple_model_after_random_edits() {
    let mut random = Random::new(0x5eed_0005);
    let (mut song, mut model) = (Song::new(), Model::new());
    let mut refusals = BTreeMap::new();
    for round in 0..27_000_u32 {
        let clips = [1, 4, 16][(round / 1000 % 3) as usize];
        let removals = [10, 40, 70][(round / 3000 % 3) as usize];
        let (id, edit) = random_edit(&mut random, clips, removals);
        let result = song.apply(&edit);
        assert_eq!(result, model.apply(&edit), "{edit:?}");
        if let Err(error) = result {
            *refusals.entry(error.to_string()).or_insert(0) += 1;
        }
        model.assert_equal_room(&song);
        model.assert_equals_in(&song, id);
        if round % 50 == 0 {
            model.assert_equals(&song);
        }
    }
    assert_eq!(refusals.len(), 7, "{refusals:?}");
}

#[test]
fn room_that_a_clip_gives_back_serves_another_one() {
    let [first, second, ..] = clip_ids()[..] else {
        panic!("too few clips");
    };
    let mut song = Song::new();
    let mut taken = 0;
    'fill: for id in clip_ids() {
        for place in 0..128 {
            match song.apply(&Edit::Note(id, note(place % 64, place / 64))) {
                Ok(()) => taken += 1,
                Err(error) => {
                    assert_eq!(error, EditError::NotePoolFull);
                    break 'fill;
                }
            }
        }
    }
    assert_eq!((taken, song.free_note_chunks()), (512, 0));
    let last = clip_ids()[15];
    let edit = Edit::Note(last, note(0, 0));
    assert_eq!(song.apply(&edit), Err(EditError::NotePoolFull));
    assert_eq!(song.clip(last).notes().count(), 0);

    song.apply(&Edit::Clear(second)).unwrap();
    assert_eq!(song.free_note_chunks(), 16);
    song.apply(&edit).unwrap();
    assert_eq!(song.clip(first).notes().count(), 128);
}

#[test]
fn a_shorter_clip_keeps_what_lies_after_its_end() {
    let id = clip_ids()[0];
    let mut song = Song::new();
    song.apply(&Edit::Note(id, note(15, 60))).unwrap();
    let long = song.clip(id).settings();
    let short = ClipSettings::new(StepCount::new(1).unwrap(), long.step_length(), long.swing());
    assert_eq!((long.pulses(), short.pulses()), (3840, 240));
    song.apply(&Edit::Settings(id, short)).unwrap();
    assert!(song.clip(id).notes().eq([note(15, 60)]));
}

#[test]
fn scenes_tunings_and_the_seed_are_stored() {
    let mut song = Song::new();
    let scene = SceneIndex::new(3).unwrap();
    let launch = Launch::Start(ClipIndex::new(2).unwrap());
    let mode = Some((Key::new(4).unwrap(), Mode::Huzam));
    let tuning = Tuning::new([TuningOffset::new(-503).unwrap(); 12]);
    let user_tuning = UserTuningIndex::new(1).unwrap();
    for edit in [
        Edit::Launch(scene, TrackIndex::new(1).unwrap(), launch),
        Edit::Launch(scene, TrackIndex::new(2).unwrap(), Launch::Stop),
        Edit::SceneMode(scene, mode),
        Edit::Tuning(user_tuning, tuning),
        Edit::Seed(77),
    ] {
        song.apply(&edit).unwrap();
    }
    let launches = TrackIndex::all().map(|track| song.scene(scene).launch(track));
    assert!(launches.eq([Launch::Keep, launch, Launch::Stop, Launch::Keep]));
    assert_eq!(song.scene(scene).mode(), mode);
    assert_eq!(*song.tuning(user_tuning), tuning);
    assert_eq!(song.seed(), 77);

    song.apply(&Edit::Reset).unwrap();
    let empty = Song::new();
    assert_eq!(song.scene(scene), empty.scene(scene));
    assert_eq!(*song.tuning(user_tuning), Tuning::EQUAL);
    assert_eq!(song.seed(), 0);
}

#[test]
fn a_stored_song_is_the_same_after_reading() {
    let mut random = Random::new(0x5eed_0006);
    for _ in 0..20 {
        let mut song = Song::new();
        for _ in 0..3000 {
            let _refused = song.apply(&random_edit(&mut random, 16, 20).1).is_err();
        }
        let mut read = song.clone();
        read.apply(&Edit::Reset).unwrap();
        Model::new().assert_equals(&read);
        for id in clip_ids() {
            let clip = song.clip(id);
            read.apply(&Edit::Settings(id, clip.settings())).unwrap();
            for note in clip.notes() {
                let stored = Note::from_bytes(note.to_bytes()).unwrap();
                read.apply(&Edit::Note(id, stored)).unwrap();
            }
            for index in LaneIndex::all() {
                let Some(lane) = clip.lane(index) else {
                    continue;
                };
                let settings = Some(lane.settings());
                read.apply(&Edit::Lane(id, index, settings)).unwrap();
                for step in ClipStep::all() {
                    let value = lane.value(step);
                    read.apply(&Edit::Value(id, index, step, value)).unwrap();
                }
            }
            assert!(read.clip(id).notes().eq(clip.notes()));
        }
        assert_eq!(read.free_note_chunks(), song.free_note_chunks());
        assert_eq!(read.free_lane_pages(), song.free_lane_pages());
    }
}

#[test]
fn numbers_of_missing_items_are_refused() {
    assert!(TrackIndex::new(4).is_err());
    assert!(ClipIndex::new(4).is_err());
    assert!(SceneIndex::new(4).is_err());
    assert!(UserTuningIndex::new(4).is_err());
    assert!(ClipStep::new(64).is_err());
    assert!(StepCount::new(0).is_err());
    assert!(StepCount::new(65).is_err());
}
