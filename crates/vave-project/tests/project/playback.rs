use vave_engine::{
    CHANNEL, COMPRESSOR, DISTORTION, EQ, FILTER, GATE, MIXER, RING_MODULATOR, Recording, SAMPLER,
    SYNTHESIZER, SampleFormat, TrackReport, chops::Chop, context::TickContext, sampler::Sampler,
    slot::InsertSlot, synthesizer::Synthesizer,
};
use vave_mod::{
    Connection, ConnectionIndex, InsertIndex, Interpolation, LaneIndex, Modulator, ModulatorKind,
    ModuleDescriptor, Norm, ParameterIndex, Patch, PatchChange, Place, Scope, Source, StepIndex,
    Sum, TICK_FRAMES, TrackModulation,
};
use vave_project::{CATALOGUE, Project, Settings, SharedModule, StoredCopy};
use vave_seq::{
    Balance, BlockOutput, ClipIndex, ClipSettings, ClipSwing, Command, Edit, Event, Key,
    LaneSettings, Launch, Level, MELODIC_EFFECTS, Mode, Note, NoteLength, NoteNumber, PhantomStep,
    Pitch, SceneIndex, Sequencer, StepCount, StepLength, SwingGrid, Tempo, TickIndex, TrackIndex,
};

use crate::{
    compare::places,
    projects::{add_module, change, clip, edit, insert, set_chop, slot, step},
    random::Random,
    raw::stored,
};

const SAMPLE_RATE: f32 = 24_000_000.0 / 544.0;
const TICK: usize = TICK_FRAMES as usize;
const ALL: [u8; 4] = [0, 1, 2, 3];
const MELODIC_TRACKS: [u8; 3] = [1, 2, 3];
/// More than a step of the clips.
const SHORT: usize = 24;
const LONG: usize = 700;

/// The parameters of the last insert that the lanes move, so their base values are not
/// heard.
const AUTOMATED: [u8; 2] = [1, 2];

fn recording_data() -> Vec<u8> {
    let mut random = Random::new(11);
    let mut data = vec![0; 192 * 16];
    data.fill_with(|| random.byte());
    for block in data.as_chunks_mut::<192>().0 {
        block[2] = random.byte_below(80);
    }
    data
}

/// An instrument as a track plays it.
enum Player {
    Sampler(Box<Sampler>),
    Synthesizer(Box<Synthesizer>),
    Empty,
}

/// A track that plays its part of a project.
struct Track {
    modulation: TrackModulation,
    instrument: Player,
    slots: Vec<InsertSlot>,
}

impl Track {
    fn new(project: &Project, track: TrackIndex) -> Self {
        let position = usize::from(track.number());
        let patch = &project.patches()[position];
        let mut modulation = TrackModulation::new();
        modulation.load(patch);
        let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
        let instrument = if kind == Some(SAMPLER.kind()) {
            let mut sampler = Box::new(Sampler::new(patch));
            sampler.chops_mut().clone_from(&project.chops()[position]);
            Player::Sampler(sampler)
        } else if kind == Some(SYNTHESIZER.kind()) {
            Player::Synthesizer(Box::new(Synthesizer::new(patch)))
        } else {
            Player::Empty
        };
        Self {
            modulation,
            instrument,
            slots: InsertIndex::all().map(InsertSlot::new).collect(),
        }
    }

    fn apply(&mut self, event: Event, recordings: &[Recording<'_>]) {
        let modulation = &mut self.modulation;
        match event {
            Event::NoteStart(start) => match &mut self.instrument {
                Player::Sampler(sampler) => {
                    sampler.note_on(start, recordings, modulation);
                }
                Player::Synthesizer(synthesizer) => {
                    synthesizer.note_on(start, modulation);
                }
                Player::Empty => {}
            },
            Event::NoteEnd(end) => match &mut self.instrument {
                Player::Sampler(sampler) => sampler.note_off(end, modulation),
                Player::Synthesizer(synthesizer) => synthesizer.note_off(end, modulation),
                Player::Empty => {}
            },
            Event::Patch(change) => modulation.apply(&change).unwrap(),
            Event::Jump(position) => modulation.set_position(position),
            Event::ClipStart(start) => modulation.start_clip(start.origin()),
            Event::Segment(lane, segment) => modulation.set_segment(lane, segment),
        }
    }

    /// Renders a tick, and appends its bits and those of every value that the channel and
    /// the modulators use.
    fn render(&mut self, recordings: &[Recording<'_>], tempo: f32, bits: &mut Vec<u32>) {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        let mut report = TrackReport::new();
        let context = TickContext::new(&self.modulation, recordings, tempo);
        match &mut self.instrument {
            Player::Sampler(sampler) => {
                sampler.render(&context, &mut report, &mut left, &mut right);
            }
            Player::Synthesizer(synthesizer) => {
                synthesizer.render(&context, &mut report, &mut left, &mut right);
            }
            Player::Empty => {}
        }
        for slot in &mut self.slots {
            slot.process(&context, &mut report, &mut left, &mut right);
        }
        match &mut self.instrument {
            Player::Sampler(sampler) => sampler.finish_tick(&mut self.modulation),
            Player::Synthesizer(synthesizer) => synthesizer.finish_tick(&mut self.modulation),
            Player::Empty => {}
        }
        bits.extend(left.iter().chain(&right).map(|sample| sample.to_bits()));
        let values = ParameterIndex::all().map(|index| self.modulation.track_value(index));
        bits.extend(values.map(f32::to_bits));
    }
}

/// Plays the first scene of a project from the start on these tracks.
fn play(project: &Project, blocks: usize, heard: &[u8]) -> Sound {
    let data = recording_data();
    let samples = 16 * 505;
    let recording = Recording::new(SampleFormat::ThreeBit, &data, SAMPLE_RATE, samples, 1);
    let recordings = [recording.unwrap()];
    let settings = project.settings();
    let tempo = f32::from(settings.tempo().hundredths()) / 6000.0 / SAMPLE_RATE;
    let mut sequencer = Sequencer::new();
    let first = SceneIndex::new(0).unwrap();
    let scene = *project.song().scene(first);
    for command in [
        Command::Tempo(settings.tempo()),
        Command::Swing(settings.swing()),
        Command::Mode(settings.key(), settings.mode()),
        Command::Quantization(settings.quantization()),
        Command::Scene(first, scene),
        Command::Start,
    ] {
        sequencer.command(command);
    }
    let mut tracks: Vec<_> = TrackIndex::all()
        .map(|track| (track, Track::new(project, track)))
        .collect();
    let mut output = BlockOutput::new();
    let mut bits: Sound = Default::default();
    for _ in 0..blocks {
        sequencer.next_block(project.song(), project.patches(), &mut output);
        for tick in TickIndex::all() {
            for ((index, track), bits) in tracks.iter_mut().zip(&mut bits) {
                if !heard.contains(&index.number()) {
                    continue;
                }
                for event in output.events(*index, tick) {
                    track.apply(event, &recordings);
                }
                track.modulation.tick(output.position(tick));
                track.render(&recordings, tempo, bits);
            }
        }
    }
    for shared in project.shared() {
        for descriptor in shared
            .module()
            .map_or(&[][..], |module| module.parameters())
        {
            let value = shared.value(descriptor.number()).unwrap();
            let value = descriptor.curve().apply(Sum::new(value.to_f32()));
            bits[4].push(value.to_bits());
        }
    }
    bits
}

/// The bits of each track, and of the values of the shared modules.
type Sound = [Vec<u32>; 5];

/// Saves a project and loads it with the catalogue of the firmware.
fn saved(project: &Project) -> Project {
    let bytes = stored(project);
    let mut loaded = Project::new();
    let copy = StoredCopy::read(&bytes).unwrap();
    copy.load(&CATALOGUE, &mut Patch::new(), &mut loaded)
        .unwrap();
    loaded
}

#[track_caller]
fn assert_plays_the_same(project: &Project, blocks: usize, heard: &[u8], case: &str) -> Sound {
    let loaded = saved(project);
    let (before, after) = (play(project, blocks, heard), play(&loaded, blocks, heard));
    for (place, (before, after)) in before.iter().zip(&after).enumerate() {
        let difference = before
            .iter()
            .zip(after)
            .position(|(one, other)| one != other);
        assert_eq!(difference, None, "{case}: part {place} differs");
    }
    before
}

/// The inserts of each track in the second and in the last place. The first place holds a
/// filter.
const SECOND_INSERTS: [&ModuleDescriptor; 4] = [&DISTORTION, &EQ, &COMPRESSOR, &RING_MODULATOR];
const LAST_INSERTS: [&ModuleDescriptor; 4] = [&FILTER, &FILTER, &FILTER, &GATE];

/// A sampler and three synthesizers with all inserts, all modulators, connections, and
/// lanes. The notes of a chord are not in the order in which a save stores them.
fn project() -> Project {
    let mut project = Project::new();
    *project.settings_mut() = Settings::new()
        .with_tempo(Tempo::new(17_250).unwrap())
        .with_swing(SwingGrid::Sixteenth, 58)
        .unwrap()
        .with_mode(Key::new(2).unwrap(), Mode::Dorian);
    edit(&mut project, Edit::Seed(0x5eed));
    project.shared_mut()[0] = SharedModule::new(&MIXER).unwrap();
    add_module(&mut project, 0, Place::Instrument, &SAMPLER);
    for (number, start) in (0..16).zip((0..).step_by(480)) {
        let chop = Chop::new(0, start, start + 800).unwrap();
        set_chop(&mut project, 0, number, chop);
    }
    for on in MELODIC_TRACKS {
        add_module(&mut project, on, Place::Instrument, &SYNTHESIZER);
        add_module(&mut project, on, Place::NoteEffects, &MELODIC_EFFECTS);
    }
    for on in 0..4 {
        add_module(&mut project, on, insert(0), &FILTER);
        add_module(&mut project, on, insert(1), SECOND_INSERTS[usize::from(on)]);
        add_module(&mut project, on, insert(2), LAST_INSERTS[usize::from(on)]);
        add_module(&mut project, on, Place::Channel, &CHANNEL);
        connect(&mut project, on);
        fill_clip(&mut project, on);
        let scene = SceneIndex::new(0).unwrap();
        let launch = Launch::Start(ClipIndex::new(0).unwrap());
        edit(&mut project, Edit::Launch(scene, track(on), launch));
    }
    project
}

fn track(number: u8) -> TrackIndex {
    TrackIndex::new(number).unwrap()
}

/// Adds the four kinds of modulators, and moves a parameter of a voice, of an insert, and
/// of the channel.
fn connect(project: &mut Project, on: u8) {
    let scopes = [Scope::Voice, Scope::Voice, Scope::Track, Scope::Track];
    for ((number, kind), scope) in (0..).zip(ModulatorKind::ALL).zip(scopes) {
        let modulator = Some(Modulator::new(kind, scope));
        change(project, on, PatchChange::Slot(slot(number), modulator));
    }
    let random = &mut Random::new(17);
    for index in StepIndex::all() {
        change(
            project,
            on,
            PatchChange::Step(slot(2), index, random.amount()),
        );
    }
    let targets = [
        (Place::Instrument, 1),
        (Place::Instrument, 4),
        (insert(0), 2),
        (insert(1), 1),
    ];
    for ((index, number), (place, target)) in ConnectionIndex::all().zip(0..).zip(targets) {
        let target = parameter(project, on, place, target);
        let connection = Connection::new(Source::Slot(slot(number)), target, random.amount());
        let connection = PatchChange::Connection(index, Some(connection));
        change(project, on, connection);
    }
}

fn parameter(project: &Project, on: u8, place: Place, number: u8) -> ParameterIndex {
    let patch = &project.patches()[usize::from(on)];
    patch.parameter(place, number).unwrap()
}

fn fill_clip(project: &mut Project, on: u8) {
    let id = clip(on, 0);
    let settings = ClipSettings::new(
        StepCount::new(16).unwrap(),
        StepLength::ThirtySecond,
        ClipSwing::Follows,
    );
    edit(project, Edit::Settings(id, settings));
    for number in 0..16 {
        for (key, pan) in [(0, -40), (7, 0), (4, 40)] {
            let pitch = if on == 0 {
                number
            } else {
                36 + 12 * on + key + number % 5
            };
            let pitch = Pitch::Note(NoteNumber::new(pitch).unwrap());
            let note = Note::new(step(number), NoteLength::new(400).unwrap(), pitch)
                .with_level(Level::new(100 + key).unwrap())
                .with_pan(Balance::new(pan).unwrap());
            edit(project, Edit::Note(id, note));
            if on == 0 {
                break;
            }
        }
    }
    let lanes = [
        (insert(2), AUTOMATED[0], Interpolation::Linear),
        (insert(2), AUTOMATED[1], Interpolation::Smooth),
    ];
    for (lane, (place, number, interpolation)) in LaneIndex::all().zip(lanes) {
        let target = parameter(project, on, place, number);
        let settings = LaneSettings::new(target, interpolation, PhantomStep::Wrap);
        edit(project, Edit::Lane(id, lane, Some(settings)));
        for (number, value) in [(0, Norm::ZERO), (1, Norm::ONE), (9, Norm::HALF)] {
            edit(project, Edit::Value(id, lane, step(number), Some(value)));
        }
    }
}

/// Returns each parameter of the tracks: its track, its place, and its number.
fn parameters(project: &Project) -> Vec<(u8, Place, u8)> {
    let mut parameters = Vec::new();
    for (on, patch) in (0..).zip(project.patches()) {
        for place in places() {
            let descriptors = patch
                .module(place)
                .map_or(&[][..], |module| module.parameters());
            let numbers = descriptors
                .iter()
                .map(|descriptor| (on, place, descriptor.number()));
            parameters.extend(numbers);
        }
    }
    parameters
}

fn set(project: &mut Project, (on, place, number): (u8, Place, u8), value: Norm) {
    let target = parameter(project, on, place, number);
    change(project, on, PatchChange::Base(target, value));
}

fn set_shared(project: &mut Project, mut value: impl FnMut() -> Norm) {
    let mixer = &mut project.shared_mut()[0];
    for descriptor in MIXER.parameters() {
        mixer.set(descriptor.number(), value()).unwrap();
    }
}

fn is_audible(bits: &[u32]) -> bool {
    let mut samples = bits.chunks(2 * TICK + ParameterIndex::all().count());
    samples.any(|tick| {
        tick[..2 * TICK]
            .iter()
            .any(|bits| f32::from_bits(*bits).abs() > 0.01)
    })
}

#[test]
fn every_track_of_the_project_sounds() {
    let sound = play(&project(), SHORT, &ALL);
    for (track, bits) in sound[..4].iter().enumerate() {
        assert!(is_audible(bits), "track {track}");
    }
}

/// Every parameter is once at each end while the others keep their defaults. The two ends
/// have to sound different, so that the comparison would show a lost value.
#[test]
fn each_parameter_at_its_ends_plays_the_same_after_a_load() {
    let mut project = project();
    let before = project.clone();
    let mut unheard = Vec::new();
    for (on, place, number) in parameters(&before) {
        if on > 1 {
            continue;
        }
        let sounds = [Norm::ZERO, Norm::ONE].map(|value| {
            set(&mut project, (on, place, number), value);
            let case = format!("track {on}, {place:?}, parameter {number} at {value:?}");
            assert_plays_the_same(&project, SHORT, &[on], &case)
        });
        if sounds[0] == sounds[1] {
            unheard.push((on, place, number));
        }
        project.clone_from(&before);
    }
    let automated = [0, 1].map(|on| AUTOMATED.map(|number| (on, insert(2), number)));
    assert_eq!(unheard, automated.as_flattened());
}

#[test]
fn all_parameters_at_an_end_play_the_same_after_a_load() {
    for value in [Norm::ZERO, Norm::ONE] {
        let mut project = project();
        for parameter in parameters(&project) {
            set(&mut project, parameter, value);
        }
        set_shared(&mut project, || value);
        assert_plays_the_same(&project, LONG, &ALL, &format!("{value:?}"));
    }
}

#[test]
fn random_parameters_play_the_same_after_a_load() {
    for seed in 0..6 {
        let random = &mut Random::new(seed);
        let mut project = project();
        for parameter in parameters(&project) {
            set(&mut project, parameter, random.norm());
        }
        set_shared(&mut project, || random.norm());
        assert_plays_the_same(&project, LONG, &ALL, &format!("seed {seed}"));
    }
}
