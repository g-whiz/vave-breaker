use vave_engine::chops::{Chop, Chops};
use vave_mod::{
    Access, Connection, ConnectionIndex, InsertIndex, Interpolation, LaneIndex, MacroIndex,
    Modulator, ModulatorKind, ModuleDescriptor, Norm, PatchChange, Place, Scope, SlotIndex, Source,
    StepIndex,
};
use vave_project::{Project, ProjectName, Settings, SharedModule};
use vave_seq::{
    Balance, Chance, ClipId, ClipIndex, ClipSettings, ClipStep, ClipSwing, Condition, Degree, Edit,
    FineOffset, Key, LaneSettings, Launch, LaunchQuantization, Level, MELODIC_EFFECTS, Mode, Note,
    NoteLength, NoteNumber, PassCycle, PhantomStep, Pitch, SceneIndex, StepCount, StepLength,
    SwingGrid, Tempo, TrackIndex, Tuning, TuningOffset, UserTuningIndex,
};

use crate::{
    compare::places,
    modules::{CHANNEL, FILTER, KIT, MIXER, MUTE, RHYTHM, SAMPLER, SYNTHESIZER},
    random::Random,
    raw::{body_of, stored},
};

pub(crate) fn track(number: u8) -> TrackIndex {
    TrackIndex::new(number).unwrap()
}

pub(crate) fn clip(on: u8, place: u8) -> ClipId {
    ClipId::new(track(on), ClipIndex::new(place).unwrap())
}

pub(crate) fn slot(number: u8) -> SlotIndex {
    SlotIndex::new(number).unwrap()
}

pub(crate) fn step(number: u8) -> ClipStep {
    ClipStep::new(number).unwrap()
}

pub(crate) fn note(on: u8, number: u8) -> Note {
    let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
    Note::new(step(on), NoteLength::new(240).unwrap(), pitch)
}

pub(crate) fn insert(number: u8) -> Place {
    Place::Insert(InsertIndex::new(number).unwrap())
}

pub(crate) fn change(project: &mut Project, on: u8, change: PatchChange) {
    project.change_patch(track(on), &change).unwrap();
}

pub(crate) fn edit(project: &mut Project, edit: Edit) {
    project.edit_song(&edit).unwrap();
}

pub(crate) fn add_module(
    project: &mut Project,
    on: u8,
    place: Place,
    module: &'static ModuleDescriptor,
) {
    change(project, on, PatchChange::Module(place, Some(module)));
}

/// Gives every parameter of the tracks and of the shared modules a random value.
fn set_values(project: &mut Project, random: &mut Random) {
    for on in 0..4 {
        for place in places() {
            let patch = &project.patches()[usize::from(on)];
            let descriptors = patch
                .module(place)
                .map_or(&[][..], |module| module.parameters());
            for descriptor in descriptors {
                let patch = &project.patches()[usize::from(on)];
                let parameter = patch.parameter(place, descriptor.number()).unwrap();
                change(project, on, PatchChange::Base(parameter, random.norm()));
            }
        }
    }
    for shared in project.shared_mut() {
        for descriptor in shared
            .module()
            .map_or(&[][..], |module| module.parameters())
        {
            shared.set(descriptor.number(), random.norm()).unwrap();
        }
    }
}

pub(crate) fn set_chop(project: &mut Project, on: u8, number: u8, chop: Chop) {
    project
        .chops_mut(track(on))
        .set(number, Some(chop))
        .unwrap();
}

/// Sets every chop, the first and the last one to the limits of their values.
pub(crate) fn fill_chops(project: &mut Project, on: u8) {
    let count = u8::try_from(Chops::COUNT).unwrap();
    for number in 0..count {
        let start = u32::from(number) * 70_000;
        let chop = Chop::new(4 * number, start, start + 1_000);
        set_chop(project, on, number, chop.unwrap());
    }
    let last = Chop::new(63, Chop::MAX_END - Chop::MIN_SAMPLES, Chop::MAX_END);
    set_chop(project, on, count - 1, last.unwrap());
    set_chop(project, on, 0, Chop::new(0, 0, Chop::MIN_SAMPLES).unwrap());
}

fn random_chop(random: &mut Random) -> Chop {
    let start = random.below(1 << 23);
    let end = start + Chop::MIN_SAMPLES + random.below(1 << 23);
    Chop::new(random.byte_below(64), start, end.min(Chop::MAX_END)).unwrap()
}

fn set_steps(project: &mut Project, on: u8, number: u8, random: &mut Random) {
    for index in StepIndex::all() {
        let value = PatchChange::Step(slot(number), index, random.amount());
        change(project, on, value);
    }
}

fn random_tuning(random: &mut Random) -> Tuning {
    Tuning::new(core::array::from_fn(|_| {
        let tenths = i32::try_from(random.below(24_001)).unwrap() - 12_000;
        TuningOffset::new(i16::try_from(tenths).unwrap()).unwrap()
    }))
}

/// Every list is full, and every module is the largest one of its place.
pub(crate) fn largest() -> Project {
    let mut project = Project::new();
    let random = &mut Random::new(3);
    project.set_name(ProjectName::new("Largest of 4").unwrap());
    project
        .shared_mut()
        .fill(SharedModule::new(&MIXER).unwrap());
    for index in UserTuningIndex::all() {
        edit(&mut project, Edit::Tuning(index, random_tuning(random)));
    }
    for scene in SceneIndex::all() {
        let mode = Some((Key::new(11).unwrap(), Mode::Saba));
        edit(&mut project, Edit::SceneMode(scene, mode));
    }
    for on in 0..4 {
        add_module(&mut project, on, Place::Instrument, &SYNTHESIZER);
        for number in 0..3 {
            add_module(&mut project, on, insert(number), &FILTER);
        }
        add_module(&mut project, on, Place::NoteEffects, &RHYTHM);
        add_module(&mut project, on, Place::Channel, &CHANNEL);
        for number in 0..4 {
            let steps = Modulator::new(ModulatorKind::Steps, Scope::Voice);
            change(
                &mut project,
                on,
                PatchChange::Slot(slot(number), Some(steps)),
            );
            set_steps(&mut project, on, number, random);
        }
        fill_connections(&mut project, on, random);
        for place in 0..4 {
            fill_clip(&mut project, clip(on, place), random);
        }
    }
    set_values(&mut project, random);
    project
}

fn fill_connections(project: &mut Project, on: u8, random: &mut Random) {
    for index in ConnectionIndex::all() {
        let patch = &project.patches()[usize::from(on)];
        let source = if index.number() < 16 {
            Source::Slot(slot(index.number() % 4))
        } else {
            Source::Macro(MacroIndex::new(index.number() % 4).unwrap())
        };
        let target = patch.parameter(Place::Instrument, 8 * index.number() % 128 % 120);
        let connection = Connection::new(source, target.unwrap(), random.amount())
            .scaled_by(Source::Macro(MacroIndex::new(0).unwrap()));
        let connection = PatchChange::Connection(index, Some(connection));
        change(project, on, connection);
    }
}

/// Adds 32 notes, and 8 lanes of which 4 have a page of values.
fn fill_clip(project: &mut Project, id: ClipId, random: &mut Random) {
    for number in 0..32 {
        let pitch = Pitch::Degree(Degree::new(i8::try_from(number).unwrap()).unwrap());
        let on = step(63 - number / 8);
        let note = Note::new(on, NoteLength::new(61_440).unwrap(), pitch);
        edit(project, Edit::Note(id, note));
    }
    for lane in LaneIndex::all() {
        let patch = &project.patches()[usize::from(id.track().number())];
        let parameter = patch.parameter(insert(0), lane.number() % 7 + lane.number() / 7 * 8);
        let own = PhantomStep::Value(random.norm());
        let settings = LaneSettings::new(parameter.unwrap(), Interpolation::Smooth, own);
        edit(project, Edit::Lane(id, lane, Some(settings)));
        if lane.number() < 4 {
            for on in 0..16 {
                let value = Edit::Value(id, lane, step(48 + on), Some(random.norm()));
                edit(project, value);
            }
        }
    }
}

/// A project with a bit of everything.
pub(crate) fn typical() -> Project {
    let mut project = Project::new();
    let random = &mut Random::new(4);
    project.set_name(ProjectName::new("Harbour").unwrap());
    *project.settings_mut() = Settings::new()
        .with_tempo(Tempo::new(9_050).unwrap())
        .with_swing(SwingGrid::Eighth, 62)
        .unwrap()
        .with_mode(Key::new(2).unwrap(), Mode::Bayati)
        .with_quantization(LaunchQuantization::TwoBars);
    project.shared_mut()[0] = SharedModule::new(&MIXER).unwrap();
    edit(&mut project, Edit::Seed(0x1234_5678));
    let last = UserTuningIndex::new(3).unwrap();
    edit(&mut project, Edit::Tuning(last, random_tuning(random)));
    for (on, instrument) in (0..).zip([&SAMPLER, &KIT, &SYNTHESIZER, &KIT]) {
        add_module(&mut project, on, Place::Instrument, instrument);
        add_module(&mut project, on, insert(0), &FILTER);
        add_module(&mut project, on, insert(2), &MUTE);
        add_module(&mut project, on, Place::Channel, &CHANNEL);
        for (number, kind) in (0..).zip(ModulatorKind::ALL) {
            let modulator = Modulator::new(kind, Scope::Track);
            change(
                &mut project,
                on,
                PatchChange::Slot(slot(number), Some(modulator)),
            );
        }
        set_steps(&mut project, on, 2, random);
        for number in 0..8 {
            let patch = &project.patches()[usize::from(on)];
            let target = patch.parameter(insert(0), number % 3).unwrap();
            let source = Source::Slot(slot(number % 4));
            let connection = Connection::new(source, target, random.amount());
            let index = ConnectionIndex::new(4 * number).unwrap();
            change(
                &mut project,
                on,
                PatchChange::Connection(index, Some(connection)),
            );
        }
        for place in [0, 3] {
            let id = clip(on, place);
            for number in 0..16 {
                edit(&mut project, Edit::Note(id, note(15 - number, 40 + number)));
            }
            add_lane(&mut project, id, random);
        }
    }
    for number in [1, 2, 9] {
        set_chop(
            &mut project,
            0,
            number,
            random_chop(&mut Random::new(number.into())),
        );
    }
    add_module(&mut project, 2, Place::NoteEffects, &MELODIC_EFFECTS);
    let settings = ClipSettings::new(
        StepCount::new(12).unwrap(),
        StepLength::EighthTriplet,
        ClipSwing::Ignores,
    );
    edit(&mut project, Edit::Settings(clip(2, 1), settings));
    for scene in SceneIndex::all() {
        for on in TrackIndex::all() {
            let start = Launch::Start(ClipIndex::new(scene.number()).unwrap());
            edit(&mut project, Edit::Launch(scene, on, start));
        }
    }
    set_values(&mut project, random);
    project
}

fn add_lane(project: &mut Project, id: ClipId, random: &mut Random) {
    let patch = &project.patches()[usize::from(id.track().number())];
    let parameter = patch.parameter(insert(0), 3).unwrap();
    let settings = LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap);
    let lane = LaneIndex::new(5).unwrap();
    edit(project, Edit::Lane(id, lane, Some(settings)));
    for on in [0, 7, 40] {
        edit(
            project,
            Edit::Value(id, lane, step(on), Some(random.norm())),
        );
    }
}

/// A project with every code of the lists, places, notes, and lanes, as far as one
/// project has room for them.
pub(crate) fn varied() -> Project {
    let mut project = Project::new();
    let random = &mut Random::new(5);
    project.set_name(ProjectName::new("~ Varied ! 1").unwrap());
    *project.settings_mut() = Settings::new()
        .with_swing(SwingGrid::Eighth, 75)
        .unwrap()
        .with_mode(Key::new(11).unwrap(), Mode::Phrygian)
        .with_quantization(LaunchQuantization::Sixteenth);
    project.shared_mut()[7] = SharedModule::new(&MUTE).unwrap();
    let instruments = [&SYNTHESIZER, &KIT, &SAMPLER, &KIT];
    for (on, instrument) in (0..).zip(instruments) {
        add_module(&mut project, on, Place::Instrument, instrument);
        for number in 0..3 {
            add_module(&mut project, on, insert(number), &FILTER);
        }
        add_module(&mut project, on, Place::NoteEffects, &MELODIC_EFFECTS);
        add_module(&mut project, on, Place::Channel, &CHANNEL);
        for (number, kind) in (0..).zip(ModulatorKind::ALL) {
            let scope = [Scope::Voice, Scope::Track][usize::from(number + on) % 2];
            let modulator = PatchChange::Slot(slot(number), Some(Modulator::new(kind, scope)));
            change(&mut project, on, modulator);
        }
        set_steps(&mut project, on, 2, random);
        connect_every_source(&mut project, on, random);
        for place in 0..4 {
            vary_clip(&mut project, on, place, random);
        }
    }
    fill_chops(&mut project, 2);
    let modes = [Mode::Dorian, Mode::Blues, Mode::Rast];
    for (scene, mode) in SceneIndex::all().zip(modes) {
        let key = Key::new(5 + scene.number()).unwrap();
        edit(&mut project, Edit::SceneMode(scene, Some((key, mode))));
    }
    let clips = ClipIndex::all().map(Launch::Start);
    let launches: Vec<_> = [Launch::Stop, Launch::Keep]
        .into_iter()
        .chain(clips)
        .collect();
    let mut launches = launches.iter().cycle();
    for scene in SceneIndex::all() {
        for on in TrackIndex::all() {
            let launch = *launches.next().unwrap();
            edit(&mut project, Edit::Launch(scene, on, launch));
        }
    }
    set_values(&mut project, random);
    project
}

/// Connects each source once as the source and once as the scaling, to parameters in
/// every place that a source can reach.
fn connect_every_source(project: &mut Project, on: u8, random: &mut Random) {
    let notes = [Source::NoteLevel, Source::KeyTracking, Source::NoteRandom];
    let macros = MacroIndex::all().map(Source::Macro);
    let slots = SlotIndex::all().map(Source::Slot);
    let sources: Vec<_> = notes.into_iter().chain(macros).chain(slots).collect();
    let places = [
        Place::Instrument,
        insert(0),
        insert(1),
        insert(2),
        Place::Channel,
    ];
    for (index, source) in ConnectionIndex::all().zip(&sources) {
        let number = usize::from(index.number());
        let patch = &project.patches()[usize::from(on)];
        let target = patch.parameter(places[number % 5], 6).unwrap();
        let connection = Connection::new(*source, target, random.amount());
        let connection = connection.scaled_by(sources[(number + 1) % sources.len()]);
        let connection = PatchChange::Connection(index, Some(connection));
        change(project, on, connection);
    }
}

/// Fills a clip whose settings, notes, and lanes differ from those of the others.
fn vary_clip(project: &mut Project, on: u8, place: u8, random: &mut Random) {
    let id = clip(on, place);
    let number = usize::from(4 * on + place);
    let settings = ClipSettings::new(
        StepCount::new(4 * on + place + 1).unwrap(),
        STEP_LENGTHS[number % 7],
        [ClipSwing::Ignores, ClipSwing::Follows][number % 2],
    );
    edit(project, Edit::Settings(id, settings));
    for condition in conditions(PassCycle::new(3, 8).unwrap()) {
        let note = random_note(random).with_condition(condition);
        edit(project, Edit::Note(id, note));
    }
    let places = [
        Place::Instrument,
        insert(0),
        insert(1),
        insert(2),
        Place::NoteEffects,
        Place::Channel,
        Place::Slot(slot(0)),
        Place::Slot(slot(3)),
    ];
    let phantoms = [
        PhantomStep::Wrap,
        PhantomStep::Hold,
        PhantomStep::Value(random.norm()),
    ];
    for (lane, target) in LaneIndex::all().zip(places) {
        let number = usize::from(lane.number());
        let patch = &project.patches()[usize::from(on)];
        let parameter = patch.parameter(target, 0).unwrap();
        let (interpolation, phantom) = (INTERPOLATIONS[number % 3], phantoms[number / 3]);
        let settings = LaneSettings::new(parameter, interpolation, phantom);
        edit(project, Edit::Lane(id, lane, Some(settings)));
        if lane.number() % 4 == place {
            let value = Some(random.norm());
            edit(
                project,
                Edit::Value(id, lane, step(random.byte_below(64)), value),
            );
        }
    }
}

pub(crate) const STEP_LENGTHS: [StepLength; 7] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::EighthTriplet,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];

pub(crate) const INTERPOLATIONS: [Interpolation; 3] = [
    Interpolation::Hold,
    Interpolation::Linear,
    Interpolation::Smooth,
];

const fn conditions(cycle: PassCycle) -> [Condition; 6] {
    [
        Condition::Always,
        Condition::FirstPass,
        Condition::NotFirstPass,
        Condition::Cycle(cycle),
        Condition::Fill,
        Condition::NotFill,
    ]
}

/// A random valid project, of which some are almost empty and some full.
pub(crate) fn random(seed: u32) -> Project {
    let random = &mut Random::new(seed);
    let mut project = Project::new();
    let share = random.below(101);
    let length = random.place(13);
    let name: String = (0..length)
        .map(|_| char::from(33 + random.byte_below(94)))
        .collect();
    project.set_name(ProjectName::new(&name).unwrap());
    *project.settings_mut() = Settings::new()
        .with_tempo(Tempo::new(2_000 + u16::from(random.byte()) * 109).unwrap())
        .with_swing(
            random.item(&[SwingGrid::Eighth, SwingGrid::Sixteenth]),
            50 + random.byte_below(26),
        )
        .unwrap()
        .with_mode(random_key(random), random.item(Mode::ALL))
        .with_quantization(random.item(&[
            LaunchQuantization::Off,
            LaunchQuantization::Sixteenth,
            LaunchQuantization::Quarter,
            LaunchQuantization::Bar,
            LaunchQuantization::TwoBars,
            LaunchQuantization::FourBars,
        ]));
    edit(&mut project, Edit::Seed(random.word()));
    for shared in project.shared_mut() {
        if random.chance(share) {
            *shared = SharedModule::new(random.item(&[&MIXER, &MUTE])).unwrap();
        }
    }
    for index in UserTuningIndex::all().filter(|_| random.chance(share)) {
        let random = &mut Random::new(seed ^ u32::from(index.number()));
        edit(&mut project, Edit::Tuning(index, random_tuning(random)));
    }
    for scene in SceneIndex::all() {
        for on in TrackIndex::all() {
            let start = Launch::Start(ClipIndex::new(random.byte_below(4)).unwrap());
            let launch = random.item(&[Launch::Keep, Launch::Stop, start]);
            edit(&mut project, Edit::Launch(scene, on, launch));
        }
        if random.chance(share) {
            let mode = Some((random_key(random), random.item(Mode::ALL)));
            edit(&mut project, Edit::SceneMode(scene, mode));
        }
    }
    let instruments = [&SAMPLER, &KIT, &SYNTHESIZER, &KIT];
    for (on, instrument) in (0..).zip(instruments) {
        random_track(&mut project, on, instrument, share, random);
    }
    set_values(&mut project, random);
    for on in 0..4 {
        for place in 0..4 {
            if random.chance(share) {
                random_clip(&mut project, clip(on, place), share, random);
            }
        }
    }
    project
}

fn random_key(random: &mut Random) -> Key {
    Key::new(random.byte_below(12)).unwrap()
}

fn random_track(
    project: &mut Project,
    on: u8,
    instrument: &'static ModuleDescriptor,
    share: u32,
    random: &mut Random,
) {
    if random.chance(share) {
        add_module(project, on, Place::Instrument, instrument);
        if instrument == &SAMPLER {
            for number in 0..16 {
                if random.chance(share) {
                    set_chop(project, on, number, random_chop(random));
                }
            }
        }
    }
    for number in 0..3 {
        if random.chance(share) {
            let module = random.item(&[&FILTER, &MUTE]);
            add_module(project, on, insert(number), module);
        }
    }
    if random.chance(share) {
        let module = random.item(&[&RHYTHM, &MELODIC_EFFECTS]);
        add_module(project, on, Place::NoteEffects, module);
    }
    if random.chance(share) {
        add_module(project, on, Place::Channel, &CHANNEL);
    }
    for number in 0..4 {
        if random.chance(share) {
            let kind = random.item(&ModulatorKind::ALL);
            let modulator = Modulator::new(kind, random.item(&[Scope::Track, Scope::Voice]));
            change(
                project,
                on,
                PatchChange::Slot(slot(number), Some(modulator)),
            );
            if kind == ModulatorKind::Steps {
                set_steps(project, on, number, random);
            }
        }
    }
    for index in ConnectionIndex::all() {
        let patch = &project.patches()[usize::from(on)];
        let Some(target) = patch.parameter(random.item(&places()), random.byte_below(12)) else {
            continue;
        };
        let connection = Connection::new(random_source(random), target, random.amount());
        let connection = if random.chance(50) {
            connection.scaled_by(random_source(random))
        } else {
            connection
        };
        let connection = PatchChange::Connection(index, Some(connection));
        let _is_taken = project.change_patch(track(on), &connection).is_ok();
    }
}

fn random_source(random: &mut Random) -> Source {
    let macro_source = Source::Macro(MacroIndex::new(random.byte_below(4)).unwrap());
    let slot = Source::Slot(slot(random.byte_below(4)));
    random.item(&[
        Source::NoteLevel,
        Source::KeyTracking,
        Source::NoteRandom,
        macro_source,
        slot,
        slot,
    ])
}

fn random_clip(project: &mut Project, id: ClipId, share: u32, random: &mut Random) {
    let settings = ClipSettings::new(
        StepCount::new(1 + random.byte_below(64)).unwrap(),
        random.item(&STEP_LENGTHS),
        random.item(&[ClipSwing::Follows, ClipSwing::Ignores]),
    );
    edit(project, Edit::Settings(id, settings));
    for _ in 0..random.below(1 + share) {
        let note = random_note(random);
        let _is_taken = project.edit_song(&Edit::Note(id, note)).is_ok();
    }
    for lane in LaneIndex::all() {
        let patch = &project.patches()[usize::from(id.track().number())];
        let parameter = patch.parameter(random.item(&places()), random.byte_below(36));
        let parameter = parameter.filter(|parameter| {
            let descriptor = patch.descriptor(*parameter).unwrap();
            descriptor.access() != Access::Fixed
        });
        let Some(parameter) = parameter else {
            continue;
        };
        let value = PhantomStep::Value(random.norm());
        let settings = LaneSettings::new(
            parameter,
            random.item(&INTERPOLATIONS),
            random.item(&[PhantomStep::Wrap, PhantomStep::Hold, value]),
        );
        if project
            .edit_song(&Edit::Lane(id, lane, Some(settings)))
            .is_err()
        {
            continue;
        }
        for _ in 0..random.below(20) {
            let value = Some(random.norm());
            let value = Edit::Value(id, lane, step(random.byte_below(64)), value);
            let _is_taken = project.edit_song(&value).is_ok();
        }
    }
}

fn random_note(random: &mut Random) -> Note {
    let pitch = if random.chance(50) {
        Pitch::Note(NoteNumber::new(random.byte_below(128)).unwrap())
    } else {
        Pitch::Degree(Degree::new(random.byte_below(128).cast_signed() - 64).unwrap())
    };
    let passes = 2 + random.byte_below(7);
    let cycle = PassCycle::new(1 + random.byte_below(passes.into()), passes).unwrap();
    let conditions = conditions(cycle);
    let length = 1 + random.below(61_440);
    let length = NoteLength::new(u16::try_from(length).unwrap()).unwrap();
    let balance = |random: &mut Random| {
        Balance::new(random.byte_below(129).wrapping_sub(64).cast_signed()).unwrap()
    };
    Note::new(step(random.byte_below(64)), length, pitch)
        .with_fine_offset(
            FineOffset::new(random.byte_below(201).wrapping_sub(100).cast_signed()).unwrap(),
        )
        .with_level(Level::new(random.byte_below(129)).unwrap())
        .with_pan(balance(random))
        .with_engine_value(balance(random))
        .with_chance(Chance::new(1 + random.byte_below(100)).unwrap())
        .with_condition(random.item(&conditions))
}

/// More bytes than any note adds to a body, with the start of its clip.
const NOTE_LIMIT: usize = 32;

/// Returns a project whose body has the given number of bytes. Full lanes and notes fill
/// it, and a tuning and the values of the first lane give every remainder.
pub(crate) fn with_length(length: usize) -> Project {
    let write_length = |project: &Project| body_of(&stored(project)).len();
    let clips = (0..4).flat_map(|on| (0..4).map(move |place| clip(on, place)));
    let notes = || (0..64).flat_map(|on| (60..64).map(move |number| note(on, number)));
    let notes: Vec<_> = clips
        .flat_map(|clip| notes().map(move |note| Edit::Note(clip, note)))
        .collect();
    let variants = (0..6).flat_map(|values| [false, true].map(|has_tuning| (values, has_tuning)));
    let mut found = variants.filter_map(|(values, has_tuning)| {
        let mut project = Project::new();
        add_module(&mut project, 0, Place::Instrument, &KIT);
        let lanes = (0..4).flat_map(|place| LaneIndex::all().map(move |lane| (place, lane)));
        for (number, (place, lane)) in lanes.take(16).enumerate() {
            let id = clip(0, place);
            let is_short = number == 0;
            if !is_short && write_length(&project) + 5_000 > length {
                break;
            }
            let parameter = project.patches()[0].parameter(Place::Instrument, lane.number());
            let (hold, wrap) = (Interpolation::Hold, PhantomStep::Wrap);
            let settings = LaneSettings::new(parameter.unwrap(), hold, wrap);
            edit(&mut project, Edit::Lane(id, lane, Some(settings)));
            for number in 0..if is_short { values } else { 64 } {
                let value = Some(Norm::ZERO);
                edit(&mut project, Edit::Value(id, lane, step(number), value));
            }
        }
        if has_tuning {
            let tuning = random_tuning(&mut Random::new(1));
            edit(
                &mut project,
                Edit::Tuning(UserTuningIndex::new(0).unwrap(), tuning),
            );
        }
        let mut notes = notes.iter();
        let mut present = write_length(&project);
        while present < length {
            for _ in 0..(length - present).div_ceil(NOTE_LIMIT) {
                let _is_taken = project.edit_song(notes.next()?).is_ok();
            }
            present = write_length(&project);
        }
        (present == length).then_some(project)
    });
    found.next().unwrap()
}
