use vave_mod::{
    Interpolation, LaneIndex, Modulator, ModulatorKind, PARAMETERS, ParameterIndex, PatchChange,
    Place, Scope, SlotIndex,
};
use vave_seq::{
    CLIPS, ClipId, ClipSettings, ClipStep, ClipSwing, Command, Condition, Degree, Edit, Key,
    LaneSettings, Launch, LaunchQuantization, Level, LiveNote, MELODIC_EFFECTS, MidiChannel, Mode,
    Note, NoteLength, NoteNumber, NoteSource, PhantomStep, Pitch, RepeatLevel, Repeats, SceneIndex,
    StepCount, StepLength, Swing, SwingGrid, TRACKS, TrackIndex,
};

use crate::{
    random::Random,
    stage::{Stage, clip, track},
};

const OPERATIONS: u32 = 1_000;
const STEP_LENGTHS: [StepLength; 5] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::Sixteenth,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];
const QUANTIZATIONS: [LaunchQuantization; 4] = [
    LaunchQuantization::Off,
    LaunchQuantization::Sixteenth,
    LaunchQuantization::Quarter,
    LaunchQuantization::Bar,
];
const CONDITIONS: [Condition; 4] = [
    Condition::Always,
    Condition::NotFirstPass,
    Condition::Fill,
    Condition::NotFill,
];

fn pitch(random: &mut Random) -> Pitch {
    if random.below(2) == 0 {
        Pitch::Note(NoteNumber::new(48 + random.byte_below(24)).unwrap())
    } else {
        let degree = random.byte_below(24).cast_signed() - 12;
        Pitch::Degree(Degree::new(degree).unwrap())
    }
}

fn source(random: &mut Random) -> NoteSource {
    if random.below(2) == 0 {
        NoteSource::Key(random.byte_below(12))
    } else {
        let number = NoteNumber::new(random.byte_below(12)).unwrap();
        NoteSource::Midi(MidiChannel::new(random.byte_below(2)).unwrap(), number)
    }
}

fn launch(random: &mut Random) -> Launch {
    match random.below(6) {
        0 => Launch::Keep,
        1 => Launch::Stop,
        _ => Launch::Start(clip(random.byte_below(CLIPS))),
    }
}

fn clip_edit(random: &mut Random) -> Edit {
    let id = ClipId::new(
        track(random.byte_below(TRACKS)),
        clip(random.byte_below(CLIPS)),
    );
    let step = ClipStep::new(random.byte_below(16)).unwrap();
    let lane = LaneIndex::new(random.byte_below(8)).unwrap();
    match random.below(18) {
        0 => Edit::Clear(id),
        1 | 2 => {
            let steps = StepCount::new(1 + random.byte_below(16)).unwrap();
            let swing = random.item(&[ClipSwing::Follows, ClipSwing::Ignores]);
            let step_length = random.item(&STEP_LENGTHS);
            Edit::Settings(id, ClipSettings::new(steps, step_length, swing))
        }
        3 => {
            let parameter = u16::from(random.byte_below(PARAMETERS));
            let parameter = ParameterIndex::new(parameter).unwrap();
            let interpolation = Interpolation::Linear;
            let settings = LaneSettings::new(parameter, interpolation, PhantomStep::Wrap);
            Edit::Lane(id, lane, Some(settings))
        }
        4 => Edit::Lane(id, lane, None),
        5..8 => Edit::Value(id, lane, step, Some(random.norm())),
        8 => {
            let scene = SceneIndex::new(random.byte_below(4)).unwrap();
            Edit::Launch(scene, track(random.byte_below(TRACKS)), launch(random))
        }
        9 => {
            let scene = SceneIndex::new(random.byte_below(4)).unwrap();
            let key = Key::new(random.byte_below(12)).unwrap();
            Edit::SceneMode(scene, Some((key, random.item(Mode::ALL))))
        }
        10 | 11 => Edit::Split(id, step, pitch(random)),
        _ => {
            let length = [1, 5, 80, 240, 2_000, 61_440];
            let length = NoteLength::new(random.item(&length)).unwrap();
            let note = Note::new(step, length, pitch(random));
            let timing = random.word().to_le_bytes()[0].cast_signed();
            let repeats = Repeats::new(1 + random.byte_below(8), RepeatLevel::Falls).unwrap();
            let note = note
                .with_condition(random.item(&CONDITIONS))
                .with_micro_timing(random.item(&[0, timing]))
                .with_repeats(random.item(&[Repeats::ONCE, repeats]));
            Edit::Note(id, note)
        }
    }
}

fn command(random: &mut Random, stage: &Stage) -> Command {
    match random.below(16) {
        0..3 => Command::Start,
        3 => Command::Stop,
        4 | 5 => Command::Tempo(random.tempo()),
        6 => {
            let share = 50 + random.byte_below(26);
            let grid = random.item(&[SwingGrid::Eighth, SwingGrid::Sixteenth]);
            Command::Swing(Swing::new(grid, share).unwrap())
        }
        7 => {
            let key = Key::new(random.byte_below(12)).unwrap();
            Command::Mode(key, random.item(Mode::ALL))
        }
        8 => random.item(&[Command::PressFill, Command::ReleaseFill]),
        9 | 10 => Command::Quantization(random.item(&QUANTIZATIONS)),
        11 => {
            let scene = SceneIndex::new(random.byte_below(4)).unwrap();
            Command::Scene(scene, *stage.song.scene(scene))
        }
        12 => random.item(&[
            Command::CancelScene,
            Command::CancelLaunch(track(0)),
            Command::CancelLaunch(track(1)),
        ]),
        _ => Command::Launch(track(random.byte_below(TRACKS)), launch(random)),
    }
}

fn change_patch(random: &mut Random, stage: &mut Stage) {
    let on = random.byte_below(TRACKS);
    let change = if random.below(3) == 0 {
        let module = random.item(&[None, Some(&MELODIC_EFFECTS)]);
        PatchChange::Module(Place::NoteEffects, module)
    } else {
        let slot = SlotIndex::new(random.byte_below(4)).unwrap();
        let kind = random.item(&[ModulatorKind::Lfo, ModulatorKind::Steps]);
        PatchChange::Slot(slot, Some(Modulator::new(kind, Scope::Track)))
    };
    let patch = &mut stage.patches[usize::from(on)];
    stage.song.change_patch(track(on), patch, &change).unwrap();
}

fn operate(random: &mut Random, stage: &mut Stage) {
    let frame = random.below(140);
    match random.below(100) {
        0..30 => {
            let live = LiveNote::new(source(random), pitch(random), Level::FULL);
            let on = track(random.byte_below(TRACKS));
            let arrival = stage.arrival(frame);
            let _is_full = stage.sequencer.note_on(on, live, arrival).is_err();
        }
        30..50 => {
            let _is_full = stage.release(source(random), frame).is_err();
        }
        50..70 => {
            let edit = clip_edit(random);
            let _is_refused = stage.song.apply(&edit).is_err();
        }
        70..78 => {
            let command = command(random, stage);
            stage.sequencer.command(command);
        }
        78 => stage
            .sequencer
            .release_all(track(random.byte_below(TRACKS))),
        79 if random.below(8) == 0 => stage.sequencer.reset(),
        79..82 => change_patch(random, stage),
        82..84 => {
            stage.blocks(random.below(30));
        }
        _ => {
            stage.block();
        }
    }
}

/// Runs one random sequence. The stage checks each block, and the end checks that
/// nothing sounds or starts any more.
fn run(seed: u32) {
    let mut random = Random::new(seed.wrapping_mul(0x9e37_79b9));
    let mut stage = Stage::new();
    for _ in 0..OPERATIONS {
        operate(&mut random, &mut stage);
    }
    stage.sequencer.command(Command::Stop);
    if random.below(2) == 0 {
        stage.sequencer.command(Command::Stop);
    } else {
        stage.sequencer.reset();
        TrackIndex::all().for_each(|on| stage.sequencer.release_all(on));
    }
    stage.block();
    stage.block();
    assert_eq!(stage.sounding_count(), 0, "seed {seed}");
    for played in stage.blocks(100) {
        assert!(
            played.starts.is_empty() && played.ends.is_empty(),
            "seed {seed}"
        );
    }
}

fn run_all(count: u32) {
    let threads = 4;
    std::thread::scope(|scope| {
        for first in 0..threads {
            scope.spawn(move || (first..count).step_by(4).for_each(run));
        }
    });
}

#[test]
fn every_note_ends_once_in_random_sequences() {
    run_all(100);
}

#[test]
#[ignore = "takes minutes without optimization, and a recipe of its own runs it"]
fn every_note_ends_once_in_many_random_sequences() {
    run_all(10_000);
}
