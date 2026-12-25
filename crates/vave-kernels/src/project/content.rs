use vave_engine::{
    CHANNEL, DISTORTION, FILTER, MIXER, SAMPLER, SYNTHESIZER,
    chops::{Chop, Chops},
};
use vave_mod::{
    Connection, ConnectionIndex, InsertIndex, Interpolation, LaneIndex, Modulator, ModulatorKind,
    ModuleDescriptor, ParameterIndex, PatchChange, Place, Scope, SlotIndex, Source, StepIndex,
};
use vave_project::{Project, ProjectName, SharedModule};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Edit, Key, LaneSettings, Launch, MELODIC_EFFECTS, Mode, Note,
    OCTAVE, PhantomStep, SceneIndex, TrackIndex, Tuning, TuningOffset, UserTuningIndex,
};

use crate::{modulation::amount, random::Random};

/// How much a project holds. The first track has a sampler with all chops, and the others
/// have synthesizers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Content {
    name: &'static str,
    inserts: &'static [&'static ModuleDescriptor],
    has_note_effects_on_sampler: bool,
    slots: [ModulatorKind; 4],
    connections: usize,
    clips: usize,
    notes: u8,
    lanes: usize,
    /// The number of lanes with values, and how many each has.
    values: (usize, usize),
    tunings: usize,
}

/// Every list is full, and every slot and insert holds the module with the most bytes.
pub(crate) const LARGEST: Content = Content {
    name: "Largest",
    inserts: &[&FILTER, &FILTER, &FILTER],
    has_note_effects_on_sampler: true,
    slots: [ModulatorKind::Steps; 4],
    connections: 32,
    clips: 4,
    notes: 32,
    lanes: 8,
    values: (4, 16),
    tunings: 4,
};

/// What a user may make in an evening.
pub(crate) const USUAL: Content = Content {
    name: "Usual",
    inserts: &[&FILTER, &DISTORTION],
    has_note_effects_on_sampler: false,
    slots: [
        ModulatorKind::Lfo,
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Envelope,
    ],
    connections: 8,
    clips: 2,
    notes: 16,
    lanes: 2,
    values: (2, 8),
    tunings: 0,
};

/// A project that gets its content, and how much of it was refused.
struct Filling<'a> {
    project: &'a mut Project,
    random: &'a mut Random,
    refused: u32,
}

/// Fills an empty project and returns how many items it refused, which is none.
#[inline(never)]
pub(crate) fn fill(project: &mut Project, content: &Content, random: &mut Random) -> u32 {
    project.set_name(ProjectName::new(content.name).unwrap_or(ProjectName::EMPTY));
    let mut filling = Filling {
        project,
        random,
        refused: 0,
    };
    let seed = filling.random.word();
    filling.edit(&Edit::Seed(seed));
    filling.fill_tunings(content);
    filling.fill_mixer();
    for track in TrackIndex::all() {
        filling.fill_patch(track, content);
        for (index, scene) in ClipIndex::all().zip(SceneIndex::all()) {
            filling.edit(&Edit::Launch(scene, track, Launch::Start(index)));
        }
        for index in ClipIndex::all().take(content.clips) {
            filling.fill_clip(ClipId::new(track, index), content);
        }
    }
    filling.fill_chops();
    filling.refused
}

impl Filling<'_> {
    fn count(&mut self, is_taken: bool) {
        self.refused += u32::from(!is_taken);
    }

    fn edit(&mut self, edit: &Edit) {
        let is_taken = self.project.edit_song(edit).is_ok();
        self.count(is_taken);
    }

    fn change(&mut self, track: TrackIndex, change: &PatchChange) {
        let is_taken = self.project.change_patch(track, change).is_ok();
        self.count(is_taken);
    }

    #[inline(never)]
    fn fill_tunings(&mut self, content: &Content) {
        let mut offsets = [TuningOffset::ZERO; OCTAVE];
        for (entry, tenths) in offsets.iter_mut().zip((-600..).step_by(100)) {
            *entry = TuningOffset::new(tenths).unwrap_or(TuningOffset::ZERO);
        }
        for index in UserTuningIndex::all().take(content.tunings) {
            self.edit(&Edit::Tuning(index, Tuning::new(offsets)));
        }
        for scene in SceneIndex::all() {
            self.edit(&Edit::SceneMode(scene, Some((Key::C, Mode::Dorian))));
        }
    }

    #[inline(never)]
    fn fill_mixer(&mut self) {
        let mut mixer = SharedModule::new(&MIXER);
        if let Ok(mixer) = &mut mixer {
            for descriptor in MIXER.parameters() {
                let is_taken = mixer.set(descriptor.number(), self.random.norm()).is_ok();
                self.count(is_taken);
            }
        }
        if let (Ok(mixer), [place, ..]) = (mixer, self.project.shared_mut()) {
            *place = mixer;
        }
    }

    #[inline(never)]
    fn fill_patch(&mut self, track: TrackIndex, content: &Content) {
        let is_sampler = track.number() == 0;
        let instrument = if is_sampler { &SAMPLER } else { &SYNTHESIZER };
        self.add_module(track, Place::Instrument, instrument);
        if content.has_note_effects_on_sampler || !is_sampler {
            self.add_module(track, Place::NoteEffects, &MELODIC_EFFECTS);
        }
        self.add_module(track, Place::Channel, &CHANNEL);
        for (index, module) in InsertIndex::all().zip(content.inserts) {
            self.add_module(track, Place::Insert(index), module);
        }
        for (slot, kind) in SlotIndex::all().zip(content.slots) {
            let modulator = Modulator::new(kind, Scope::Track);
            self.change(track, &PatchChange::Slot(slot, Some(modulator)));
            self.set_values(track, Place::Slot(slot), kind.descriptor());
            if kind == ModulatorKind::Steps {
                for step in StepIndex::all() {
                    let step = PatchChange::Step(slot, step, amount(self.random));
                    self.change(track, &step);
                }
            }
        }
        for index in ConnectionIndex::all().take(content.connections) {
            let place = InsertIndex::all().next().map(Place::Insert);
            let target =
                place.and_then(|place| self.parameter(track, place, 2 + index.number() % 2));
            let source = SlotIndex::new(index.number() % 4).map(Source::Slot);
            if let (Some(target), Ok(source)) = (target, source) {
                let connection = Connection::new(source, target, amount(self.random));
                self.change(track, &PatchChange::Connection(index, Some(connection)));
            }
        }
    }

    fn add_module(&mut self, track: TrackIndex, place: Place, module: &'static ModuleDescriptor) {
        self.change(track, &PatchChange::Module(place, Some(module)));
        self.set_values(track, place, module);
    }

    fn set_values(&mut self, track: TrackIndex, place: Place, module: &ModuleDescriptor) {
        for descriptor in module.parameters() {
            if let Some(parameter) = self.parameter(track, place, descriptor.number()) {
                let value = self.random.norm();
                self.change(track, &PatchChange::Base(parameter, value));
            }
        }
    }

    fn parameter(&self, track: TrackIndex, place: Place, number: u8) -> Option<ParameterIndex> {
        let patch = self.project.patches().get(usize::from(track.number()))?;
        patch.parameter(place, number)
    }

    /// Gives each of the first 16 steps a note, and then a second one an octave higher.
    #[inline(never)]
    fn fill_clip(&mut self, clip: ClipId, content: &Content) {
        for number in 0..content.notes {
            let [step, pitch] = [number % 16, 36 + self.random.below(12) + 12 * (number / 16)];
            let note = [step, 240, 0, pitch, 0, 0, 100, 0, 0, 100, 0, 1];
            match Note::from_bytes(note) {
                Ok(note) => self.edit(&Edit::Note(clip, note)),
                Err(_) => self.count(false),
            }
        }
        let inserts = InsertIndex::all().map(Place::Insert);
        let targets = inserts.flat_map(|place| (0..4).map(move |number| (place, number)));
        let (filled, values) = content.values;
        let lanes = LaneIndex::all().zip(targets).take(content.lanes);
        for (position, (lane, (place, number))) in lanes.enumerate() {
            let Some(parameter) = self.parameter(clip.track(), place, number) else {
                self.count(false);
                continue;
            };
            let last = PhantomStep::Value(self.random.norm());
            let settings = LaneSettings::new(parameter, Interpolation::Smooth, last);
            self.edit(&Edit::Lane(clip, lane, Some(settings)));
            let values = if position < filled { values } else { 0 };
            for step in ClipStep::all().take(values) {
                let value = self.random.norm();
                self.edit(&Edit::Value(clip, lane, step, Some(value)));
            }
        }
    }

    #[inline(never)]
    fn fill_chops(&mut self) {
        let Some(track) = TrackIndex::all().next() else {
            return;
        };
        for number in (0..=u8::MAX).take(Chops::COUNT) {
            let start = self.random.word() >> 9;
            let end = start + Chop::MIN_SAMPLES + u32::from(self.random.below(255));
            match Chop::new(self.random.below(64), start, end) {
                Ok(chop) => {
                    let is_taken = self
                        .project
                        .chops_mut(track)
                        .set(number, Some(chop))
                        .is_ok();
                    self.count(is_taken);
                }
                Err(_) => self.count(false),
            }
        }
    }
}
