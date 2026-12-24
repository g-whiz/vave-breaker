use core::num::NonZeroU32;

use vave_engine::chops::{Chop, Chops};
use vave_mod::{
    Connection, ConnectionIndex, Interpolation, LaneIndex, Modulator, ModulatorKind,
    ModuleDescriptor, ParameterIndex, Patch, PatchChange, Place, Scope, SlotIndex, Source,
    StepIndex,
};
use vave_project::{
    Catalogue, Instrument, LoadError, ModuleLists, PLACE_BYTES, Project, ProjectName, ProjectSlot,
    StoredCopy, write_copy,
};
use vave_seq::{
    ClipId, ClipIndex, ClipStep, Edit, LaneSettings, Launch, MELODIC_EFFECTS, Note, OCTAVE,
    PhantomStep, SceneIndex, TrackIndex, Tuning, TuningOffset, UserTuningIndex,
};

use crate::{
    Digest, Event, Memory,
    modulation::{CHANNEL, INSTRUMENT, amount},
    random::Random,
};

static CATALOGUE: Catalogue = {
    const INSTRUMENTS: &[Instrument] = &[Instrument::new(&INSTRUMENT, 4).with_chops()];
    const NOTE_EFFECTS: &[&ModuleDescriptor] = &[&MELODIC_EFFECTS];
    const CHANNELS: &[&ModuleDescriptor] = &[&CHANNEL];
    let lists = ModuleLists::new()
        .with_instruments(INSTRUMENTS)
        .with_note_effects(NOTE_EFFECTS)
        .with_channels(CHANNELS);
    match Catalogue::new(lists) {
        Ok(catalogue) => catalogue,
        Err(_) => panic!("the lists have a fault"),
    }
};

const SEQUENCE: NonZeroU32 = NonZeroU32::MIN.saturating_add(76);

const DAMAGED_COPIES: u32 = 20;
const CORRECTED_COPIES: u32 = 80;

/// The first byte of the body in a copy, and the places of its length and checksum
/// and of the checksum of the header.
const BODY: usize = 512;
const LENGTH: usize = 12;
const BODY_CRC: usize = 16;
const HEADER_CRC: usize = 36;

/// A project and the bytes of its copy.
#[derive(Clone, Debug)]
pub(crate) struct State {
    project: Project,
    scratch: Patch,
    copy: [u8; PLACE_BYTES],
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            project: Project::new(),
            scratch: Patch::new(),
            copy: [0; PLACE_BYTES],
        }
    }

    /// Writes the copy and emits a digest of its bytes.
    fn save(&mut self, emit: &mut dyn FnMut(u32)) {
        let is_written = ProjectSlot::new(3)
            .is_ok_and(|slot| write_copy(&self.project, slot, SEQUENCE, &mut self.copy));
        emit(u32::from(is_written));
        let mut digest = Digest::new();
        let (words, _) = self.copy.as_chunks::<4>();
        for word in words {
            digest.add(u32::from_le_bytes(*word));
        }
        emit(digest.value());
    }

    /// Changes a byte of the body and both checksums, and emits the result of a check.
    /// Then it puts the old bytes back.
    fn check_corrected(&mut self, length: u32, random: &mut Random, emit: &mut dyn FnMut(u32)) {
        let place = random.word() % length.max(1);
        let place = BODY + usize::try_from(place).unwrap_or(0);
        let header: Option<[u8; HEADER_CRC + 4]> = self.copy.first_chunk().copied();
        let Some(entry) = self.copy.get_mut(place) else {
            return;
        };
        let byte = core::mem::replace(entry, random.word().to_le_bytes()[0]);
        let length = usize::try_from(length).unwrap_or(0);
        let body = self.copy.get(BODY..).and_then(|body| body.get(..length));
        self.put(BODY_CRC, crc(body.unwrap_or_default()));
        self.put(
            HEADER_CRC,
            crc(self.copy.get(..HEADER_CRC).unwrap_or_default()),
        );
        let copy = StoredCopy::read(&self.copy);
        let result = copy.map(|copy| copy.check(&CATALOGUE, &mut self.scratch));
        emit(result.map_or(u32::MAX, result_word));
        if let Some(entry) = self.copy.get_mut(place) {
            *entry = byte;
        }
        if let (Some(entry), Some(header)) = (self.copy.first_chunk_mut(), header) {
            *entry = header;
        }
    }

    fn put(&mut self, place: usize, word: u32) {
        if let Some(entry) = self.copy.get_mut(place..).and_then(<[u8]>::first_chunk_mut) {
            *entry = word.to_le_bytes();
        }
    }

    /// Replaces the project with the one of the copy, and emits the result.
    fn load(&mut self, emit: &mut dyn FnMut(u32)) {
        let result = StoredCopy::read(&self.copy)
            .map(|copy| copy.load(&CATALOGUE, &mut self.scratch, &mut self.project));
        emit(result.map_or(u32::MAX, result_word));
    }
}

/// Returns the CRC-32 of zlib.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            crc >> 1 ^ 0xedb8_8320 & (crc & 1).wrapping_neg()
        })
    })
}

/// Returns 0 for a success, and the section and the offset of a fault.
fn result_word(result: Result<(), LoadError>) -> u32 {
    match result.map_err(LoadError::place) {
        Ok(()) => 0,
        Err(None) => 1,
        Err(Some((section, offset))) => u32::from(section) << 16 | u32::from(offset),
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

/// Saves a project, loads the copy, and saves the project again. Then it checks
/// copies with a wrong bit, which their checksums show, and copies with a wrong byte
/// and corrected checksums, which only the checks of the records can refuse.
pub(crate) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let state: &mut State = memory.start().state;
    let emit = &mut |word| emit(Event::Result(word));
    let mut random = Random::new();
    fill(&mut state.project, &mut random, emit);
    state.save(emit);
    state.load(emit);
    state.save(emit);
    for _ in 0..DAMAGED_COPIES {
        let place = usize::from(random.below(255)) * 16 + usize::from(random.below(16));
        let Some(entry) = state.copy.get_mut(place) else {
            continue;
        };
        let byte = *entry;
        *entry ^= 1 << random.below(8);
        let copy = StoredCopy::read(&state.copy);
        let result = copy.map(|copy| copy.check(&CATALOGUE, &mut state.scratch));
        emit(result.map_or(u32::MAX, result_word));
        if let Some(entry) = state.copy.get_mut(place) {
            *entry = byte;
        }
    }
    let length = state.copy.get(LENGTH..).and_then(<[u8]>::first_chunk);
    let length = length.map_or(0, |bytes| u32::from_le_bytes(*bytes));
    for _ in 0..CORRECTED_COPIES {
        state.check_corrected(length, &mut random, emit);
    }
    state.load(emit);
}

/// Fills the lists of the project. The project refuses some items, on the device
/// the same ones as on the host.
fn fill(project: &mut Project, random: &mut Random, emit: &mut dyn FnMut(u32)) {
    project.set_name(ProjectName::new("Device check").unwrap_or(ProjectName::EMPTY));
    let mut refused = 0;
    let mut count = |is_taken: bool| refused += u32::from(!is_taken);
    count(project.edit_song(&Edit::Reset).is_ok());
    count(project.edit_song(&Edit::Seed(random.word())).is_ok());
    let mut offsets = [TuningOffset::ZERO; OCTAVE];
    for (entry, tenths) in offsets.iter_mut().zip((-600..).step_by(100)) {
        *entry = TuningOffset::new(tenths).unwrap_or(TuningOffset::ZERO);
    }
    if let Some(index) = UserTuningIndex::all().last() {
        count(
            project
                .edit_song(&Edit::Tuning(index, Tuning::new(offsets)))
                .is_ok(),
        );
    }
    for track in TrackIndex::all() {
        fill_patch(project, track, random, &mut count);
        for number in (0..=u8::MAX).take(Chops::COUNT) {
            let start = random.word() >> 9;
            let end = start + Chop::MIN_SAMPLES + u32::from(random.below(255));
            let chop = Chop::new(random.below(64), start, end);
            let chops = project.chops_mut(track);
            count(chop.is_ok_and(|chop| chops.set(number, Some(chop)).is_ok()));
        }
        for (index, scene) in ClipIndex::all().zip(SceneIndex::all()) {
            let launch = Edit::Launch(scene, track, Launch::Start(index));
            count(project.edit_song(&launch).is_ok());
            let clip = ClipId::new(track, index);
            for step in ClipStep::all() {
                let pitch = random.below(128);
                let note = [step.number(), 240, 0, pitch, 0, 0, 100, 0, 0, 100, 0, 1];
                let note = Note::from_bytes(note).map(|note| Edit::Note(clip, note));
                count(note.is_ok_and(|note| project.edit_song(&note).is_ok()));
            }
            for lane in LaneIndex::all() {
                let parameter = parameter(project, track, Place::Instrument, lane.number());
                let Some(parameter) = parameter else {
                    continue;
                };
                let last = PhantomStep::Value(random.norm());
                let settings = LaneSettings::new(parameter, Interpolation::Smooth, last);
                count(
                    project
                        .edit_song(&Edit::Lane(clip, lane, Some(settings)))
                        .is_ok(),
                );
                for step in ClipStep::all().step_by(5) {
                    let value = Edit::Value(clip, lane, step, Some(random.norm()));
                    count(project.edit_song(&value).is_ok());
                }
            }
        }
    }
    emit(refused);
}

fn fill_patch(
    project: &mut Project,
    track: TrackIndex,
    random: &mut Random,
    count: &mut dyn FnMut(bool),
) {
    let modules = [
        (Place::Instrument, &INSTRUMENT),
        (Place::NoteEffects, &MELODIC_EFFECTS),
        (Place::Channel, &CHANNEL),
    ];
    for (place, module) in modules {
        count(
            project
                .change_patch(track, &PatchChange::Module(place, Some(module)))
                .is_ok(),
        );
        set_values((project, track), place, module, random, count);
    }
    for (number, kind) in (0..).zip(ModulatorKind::ALL) {
        let Ok(slot) = SlotIndex::new(number) else {
            continue;
        };
        let modulator = Modulator::new(kind, Scope::Voice);
        count(
            project
                .change_patch(track, &PatchChange::Slot(slot, Some(modulator)))
                .is_ok(),
        );
        set_values(
            (project, track),
            Place::Slot(slot),
            kind.descriptor(),
            random,
            count,
        );
        for step in StepIndex::all() {
            let step = PatchChange::Step(slot, step, amount(random));
            count(project.change_patch(track, &step).is_ok());
        }
    }
    for index in ConnectionIndex::all() {
        let target = parameter(project, track, Place::Instrument, random.below(6));
        let source = SlotIndex::new(random.below(4)).map(Source::Slot);
        let (Some(target), Ok(source)) = (target, source) else {
            continue;
        };
        let connection = Connection::new(source, target, amount(random));
        let connection = PatchChange::Connection(index, Some(connection));
        count(project.change_patch(track, &connection).is_ok());
    }
}

fn set_values(
    (project, track): (&mut Project, TrackIndex),
    place: Place,
    module: &ModuleDescriptor,
    random: &mut Random,
    count: &mut dyn FnMut(bool),
) {
    for descriptor in module.parameters() {
        if let Some(parameter) = parameter(project, track, place, descriptor.number()) {
            let base = PatchChange::Base(parameter, random.norm());
            count(project.change_patch(track, &base).is_ok());
        }
    }
}

fn parameter(
    project: &Project,
    track: TrackIndex,
    place: Place,
    number: u8,
) -> Option<ParameterIndex> {
    let patch = project.patches().get(usize::from(track.number()))?;
    patch.parameter(place, number)
}
