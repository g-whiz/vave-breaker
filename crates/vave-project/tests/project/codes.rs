//! Pins every code of the format with literal numbers. The writer and the reader share
//! their tables, so a round trip does not notice two codes that change places.

use vave_mod::{
    Amount, Connection, ConnectionIndex, InsertIndex, Interpolation, LaneIndex, MacroIndex,
    Modulator, ModulatorKind, PatchChange, Place, Scope, Source,
};
use vave_project::Project;
use vave_seq::{
    ClipIndex, ClipSettings, ClipSwing, Edit, Key, LaneSettings, Launch, LaunchQuantization,
    MELODIC_EFFECTS, Mode, PhantomStep, SceneIndex, StepCount, StepLength, SwingGrid, TrackIndex,
};

use crate::{
    modules::{CHANNEL, FILTER, SYNTHESIZER},
    projects::{add_module, change, clip, edit, slot},
    raw::{body_of, load, stored},
};

/// Returns the content of a section, after a check that the project loads.
pub(crate) fn section(project: &Project, code: u8) -> Vec<u8> {
    let bytes = stored(project);
    load(&bytes).unwrap();
    let mut rest = body_of(&bytes);
    while let [found, _, low, high, content @ ..] = rest {
        let (content, others) = content.split_at(u16::from_le_bytes([*low, *high]).into());
        if *found == code {
            return content.to_vec();
        }
        rest = others;
    }
    panic!("no section {code:#04x}");
}

/// A project whose first track has a module in every place.
fn full_track() -> Project {
    let mut project = Project::new();
    add_module(&mut project, 0, Place::Instrument, &SYNTHESIZER);
    for insert in InsertIndex::all() {
        add_module(&mut project, 0, Place::Insert(insert), &FILTER);
    }
    add_module(&mut project, 0, Place::NoteEffects, &MELODIC_EFFECTS);
    add_module(&mut project, 0, Place::Channel, &CHANNEL);
    for number in 0..4 {
        let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
        change(&mut project, 0, PatchChange::Slot(slot(number), Some(lfo)));
    }
    project
}

const MODES: [Mode; 18] = [
    Mode::Chromatic,
    Mode::Major,
    Mode::NaturalMinor,
    Mode::HarmonicMinor,
    Mode::MelodicMinor,
    Mode::Dorian,
    Mode::Phrygian,
    Mode::Lydian,
    Mode::Mixolydian,
    Mode::Locrian,
    Mode::MajorPentatonic,
    Mode::MinorPentatonic,
    Mode::Blues,
    Mode::Rast,
    Mode::Bayati,
    Mode::Sikah,
    Mode::Huzam,
    Mode::Saba,
];

#[test]
fn modes_and_keys_have_their_codes() {
    assert_eq!(Mode::ALL, MODES);
    for (code, mode) in (0..).zip(MODES) {
        let mut project = Project::new();
        let semitones = code % 12;
        let key = Key::new(semitones).unwrap();
        *project.settings_mut() = project.settings().with_mode(key, mode);
        let scene = SceneIndex::new(1).unwrap();
        edit(&mut project, Edit::SceneMode(scene, Some((key, mode))));
        assert_eq!(section(&project, 1)[4..6], [semitones, code]);
        let scene = [1, 0, 0, 0, 0, semitones + 1, code];
        assert_eq!(section(&project, 4), scene);
    }
}

#[test]
fn quantizations_have_their_codes() {
    let quantizations = [
        LaunchQuantization::Off,
        LaunchQuantization::Sixteenth,
        LaunchQuantization::Quarter,
        LaunchQuantization::Bar,
        LaunchQuantization::TwoBars,
        LaunchQuantization::FourBars,
    ];
    for (code, quantization) in (0..).zip(quantizations) {
        let mut project = Project::new();
        *project.settings_mut() = project.settings().with_quantization(quantization);
        assert_eq!(section(&project, 1)[6], code);
    }
}

#[test]
fn swing_grids_have_their_codes() {
    for (code, grid) in [(0, SwingGrid::Eighth), (1, SwingGrid::Sixteenth)] {
        let mut project = Project::new();
        *project.settings_mut() = project.settings().with_swing(grid, 61).unwrap();
        assert_eq!(section(&project, 1)[2..4], [code, 61]);
    }
}

#[test]
fn launches_have_their_codes() {
    let start = |number| Launch::Start(ClipIndex::new(number).unwrap());
    let launches = [
        (0x01, Launch::Stop),
        (0x10, start(0)),
        (0x11, start(1)),
        (0x12, start(2)),
        (0x13, start(3)),
    ];
    for (code, launch) in launches {
        let mut project = Project::new();
        let scene = SceneIndex::new(0).unwrap();
        edit(
            &mut project,
            Edit::Launch(scene, TrackIndex::new(2).unwrap(), launch),
        );
        assert_eq!(section(&project, 4), [0, 0, 0, code, 0, 0, 0]);
    }
}

#[test]
fn step_lengths_and_the_swing_of_a_clip_have_their_codes() {
    let lengths = [
        StepLength::Quarter,
        StepLength::Eighth,
        StepLength::EighthTriplet,
        StepLength::Sixteenth,
        StepLength::SixteenthTriplet,
        StepLength::ThirtySecond,
        StepLength::ThirtySecondTriplet,
    ];
    for (code, length) in (0..).zip(lengths) {
        for (swing_code, swing) in [(0, ClipSwing::Follows), (1, ClipSwing::Ignores)] {
            let mut project = Project::new();
            let settings = ClipSettings::new(StepCount::new(9).unwrap(), length, swing);
            edit(&mut project, Edit::Settings(clip(0, 2), settings));
            assert_eq!(section(&project, 0x14), [2, 9, code, swing_code, 0, 0]);
        }
    }
}

#[test]
fn a_clip_that_differs_only_in_its_swing_is_stored() {
    let mut project = Project::new();
    let new = project.song().clip(clip(0, 0)).settings();
    let settings = ClipSettings::new(new.steps(), new.step_length(), ClipSwing::Ignores);
    edit(&mut project, Edit::Settings(clip(0, 0), settings));
    assert_eq!(section(&project, 0x14), [0, 16, 3, 1, 0, 0]);
}

#[test]
fn sources_have_their_codes() {
    let macros = |number| Source::Macro(MacroIndex::new(number).unwrap());
    let sources = [
        (0x01, Source::NoteLevel),
        (0x02, Source::KeyTracking),
        (0x03, Source::NoteRandom),
        (0x10, macros(0)),
        (0x11, macros(1)),
        (0x12, macros(2)),
        (0x13, macros(3)),
        (0x20, Source::Slot(slot(0))),
        (0x21, Source::Slot(slot(1))),
        (0x22, Source::Slot(slot(2))),
        (0x23, Source::Slot(slot(3))),
    ];
    for (code, source) in sources {
        let mut project = full_track();
        let target = project.patches()[0]
            .parameter(Place::Instrument, 5)
            .unwrap();
        let connection = Connection::new(source, target, Amount::new(0x0102).unwrap());
        for (index, connection) in ConnectionIndex::all().zip([
            connection,
            Connection::new(macros(0), target, Amount::new(-2).unwrap()).scaled_by(source),
        ]) {
            change(
                &mut project,
                0,
                PatchChange::Connection(index, Some(connection)),
            );
        }
        let first = [0, code, 0, 0, 5, 0x02, 0x01];
        let second = [1, 0x10, code, 0, 5, 0xfe, 0xff];
        assert_eq!(section(&project, 0x13), [first, second].as_flattened());
    }
}

#[test]
fn places_interpolations_and_phantom_steps_have_their_codes() {
    let insert = |number| Place::Insert(InsertIndex::new(number).unwrap());
    let places = [
        (0x00, Place::Instrument),
        (0x01, insert(0)),
        (0x02, insert(1)),
        (0x03, insert(2)),
        (0x04, Place::NoteEffects),
        (0x05, Place::Channel),
        (0x20, Place::Slot(slot(0))),
        (0x21, Place::Slot(slot(1))),
        (0x22, Place::Slot(slot(2))),
        (0x23, Place::Slot(slot(3))),
    ];
    let interpolations = [
        (0, Interpolation::Hold),
        (1, Interpolation::Linear),
        (2, Interpolation::Smooth),
    ];
    for (place_code, place) in places {
        for (code, interpolation) in interpolations {
            let mut project = full_track();
            let parameter = project.patches()[0].parameter(place, 1).unwrap();
            let own = PhantomStep::Value(vave_mod::Norm::ZERO);
            let phantoms = [(0, PhantomStep::Wrap), (1, PhantomStep::Hold), (2, own)];
            for (phantom_code, phantom) in phantoms {
                let settings = LaneSettings::new(parameter, interpolation, phantom);
                let lane = Edit::Lane(clip(0, 0), LaneIndex::new(6).unwrap(), Some(settings));
                edit(&mut project, lane);
                let mut expected = vec![0, 16, 3, 0, 0, 1, 6, place_code, 1, code, phantom_code];
                expected.extend([0; 10]);
                assert_eq!(section(&project, 0x14), expected);
            }
        }
    }
}

#[test]
fn modules_have_the_codes_of_their_places() {
    let content = section(&full_track(), 0x11);
    let mut rest = &content[..];
    let mut modules = Vec::new();
    while let [place, kind, count, others @ ..] = rest {
        modules.push((*place, *kind));
        rest = &others[2 * usize::from(*count)..];
    }
    assert_eq!(modules, [(0, 0), (1, 3), (2, 3), (3, 3), (4, 0), (5, 0)]);
}

#[test]
fn modulators_and_scopes_have_their_codes() {
    let kinds = [
        ModulatorKind::Lfo,
        ModulatorKind::Envelope,
        ModulatorKind::Steps,
        ModulatorKind::Random,
    ];
    for (code, kind) in (0..).zip(kinds) {
        for (scope_code, scope) in [(0, Scope::Track), (1, Scope::Voice)] {
            let mut project = Project::new();
            let modulator = Some(Modulator::new(kind, scope));
            change(&mut project, 0, PatchChange::Slot(slot(3), modulator));
            assert_eq!(section(&project, 0x12)[..3], [3, code, scope_code]);
        }
    }
}
