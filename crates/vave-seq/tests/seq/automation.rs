use vave_mod::{
    Interpolation, Lane, LaneIndex, Modulator, ModulatorKind, Norm, ParameterIndex, PatchChange,
    Place, Scope, SlotIndex, TICK_FRAMES, TrackModulation,
};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, ClipId, ClipSettings, ClipStep, ClipSwing, Clock, Command, Degree,
    Edit, Event, Frames, Key, LaneSettings, Launch, LaunchQuantization, Level, LiveNote, Mode,
    Note, NoteLength, NoteSource, PhantomStep, Pitch, SceneIndex, SongTime, StepCount, StepLength,
    Swing, SwingGrid, TICKS, Tempo, TickIndex,
};

use crate::{
    random::Random,
    stage::{Stage, clip, note, track},
};

fn lane(number: u8) -> LaneIndex {
    LaneIndex::new(number).unwrap()
}

/// Puts an LFO on track 0 and returns its rate and its division, of which the
/// second one has choices.
fn lfo(stage: &mut Stage) -> [ParameterIndex; 2] {
    let slot = SlotIndex::new(0).unwrap();
    let modulator = Modulator::new(ModulatorKind::Lfo, Scope::Track);
    let patch = &mut stage.patches[0];
    patch
        .apply(&PatchChange::Slot(slot, Some(modulator)))
        .unwrap();
    [1, 2].map(|number| patch.parameter(Place::Slot(slot), number).unwrap())
}

fn add_lane(
    stage: &mut Stage,
    place: u8,
    index: u8,
    parameter: ParameterIndex,
    values: &[(u8, u16)],
) {
    let id = ClipId::new(track(0), clip(place));
    let settings = LaneSettings::new(parameter, Interpolation::Linear, PhantomStep::Wrap);
    stage.edit(Edit::Lane(id, lane(index), Some(settings)));
    for (step, value) in values {
        let step = ClipStep::new(*step).unwrap();
        let value = Some(Norm::new(*value).unwrap());
        stage.edit(Edit::Value(id, lane(index), step, value));
    }
}

/// Follows the lanes of track 0 in the engine and returns the values of a lane at
/// the end of each tick.
struct Engine {
    modulation: Box<TrackModulation>,
    output: BlockOutput,
}

impl Engine {
    fn new(stage: &Stage) -> Self {
        let mut modulation = Box::new(TrackModulation::new());
        for slot in SlotIndex::all() {
            let modulator = stage.patches[0].slot(slot);
            modulation
                .apply(&PatchChange::Slot(slot, modulator))
                .unwrap();
        }
        Self {
            modulation,
            output: BlockOutput::new(),
        }
    }

    /// Loads the patch of the stage, in which only the lane `automated` moves a
    /// parameter.
    fn load(&mut self, stage: &mut Stage, parameter: ParameterIndex, automated: Option<u8>) {
        let removals = LaneIndex::all().map(|index| PatchChange::Lane(index, None));
        let addition =
            automated.map(|index| PatchChange::Lane(lane(index), Some(Lane::new(parameter))));
        for change in removals.chain(addition) {
            stage.patches[0].apply(&change).unwrap();
        }
        self.modulation.load(&stage.patches[0]);
        stage.sequencer.resend_lanes(track(0));
    }

    fn block(&mut self, stage: &mut Stage, parameter: ParameterIndex) -> Vec<f32> {
        let output = &mut self.output;
        stage
            .sequencer
            .next_block(&stage.song, &stage.patches, output);
        for change in output.patch_changes(track(0)) {
            stage.patches[0].apply(&change).unwrap();
        }
        stage.frame += u32::from(BLOCK_FRAMES);
        TickIndex::all()
            .map(|tick| {
                for event in output.events(track(0), tick) {
                    match event {
                        Event::Patch(change) => self.modulation.apply(&change).unwrap(),
                        Event::Jump(position) => self.modulation.set_position(position),
                        Event::ClipStart(start) => self.modulation.start_clip(start.origin()),
                        Event::Segment(lane, segment) => {
                            self.modulation.set_segment(lane, segment);
                        }
                        Event::NoteEnd(_) | Event::NoteStart(_) => {}
                    }
                }
                self.modulation.tick(output.position(tick));
                self.modulation.track_value(parameter)
            })
            .collect()
    }
}

fn rate_at(norm: f64) -> f64 {
    0.01 * (11.965_784 * norm).exp2()
}

#[test]
fn an_engine_that_applies_the_events_follows_the_lane_through_a_tempo_change() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 0), (8, 32_768)]);
    let mut engine = Engine::new(&stage);
    stage.play(1);
    let mut pulses = 0.0;
    for block in 0..3_000 {
        let tempo = [12_000, 30_000, 7_777][block / 100 % 3];
        let command = Command::Tempo(Tempo::new(tempo).unwrap());
        if block % 100 == 0 {
            stage.sequencer.command(command);
        }
        for value in engine.block(&mut stage, rate) {
            pulses += f64::from(TICK_FRAMES) * 17.0 * f64::from(tempo) / 4_687_500.0;
            let half: f64 = pulses / 1_920.0;
            let phase = half.fract();
            let norm = if half.floor() % 2.0 == 0.0 {
                phase
            } else {
                1.0 - phase
            };
            let expected = rate_at(norm);
            let error = (f64::from(value) / expected - 1.0).abs();
            assert!(error < 0.01, "block {block}: {value} not {expected}");
        }
    }
}

#[test]
fn a_new_clip_brings_its_lanes_before_its_segments() {
    let mut stage = Stage::new();
    let [rate, division] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 100)]);
    add_lane(&mut stage, 1, 3, rate, &[(0, 200), (3, 300)]);
    add_lane(&mut stage, 1, 0, division, &[(0, 400)]);
    stage.play(1);
    let [first, ..] = stage.block();
    assert_eq!(first.patch_changes.len(), 1 + 8 + 1);
    assert_eq!(first.segments.len(), 1);
    stage.launch(0, 1);
    let [played, ..] = stage.blocks(690);
    assert_eq!(played.patch_changes.len(), 8 + 2);
    assert_eq!(played.clip_starts.len(), 1);
    let lanes: Vec<Option<ParameterIndex>> = LaneIndex::all()
        .map(|index| stage.patches[0].lane(index).map(Lane::parameter))
        .collect();
    assert_eq!(lanes[..4], [Some(division), None, None, Some(rate)]);
}

#[test]
fn a_lane_without_values_and_a_stop_give_the_parameter_back() {
    let mut stage = Stage::new();
    let [rate, division] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 100)]);
    add_lane(&mut stage, 0, 1, division, &[]);
    stage.play(1);
    let [played, ..] = stage.block();
    let is_moving = |segments: &[vave_seq::LaneSegment]| -> Vec<bool> {
        segments
            .iter()
            .map(|segment| segment.segment().is_some())
            .collect()
    };
    assert_eq!(is_moving(&played.segments), [true, false]);
    stage.sequencer.command(Command::Stop);
    let [played, ..] = stage.blocks(3);
    assert_eq!(is_moving(&played.segments), [false, false]);
}

#[test]
fn a_track_that_stops_clears_its_lanes() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 100)]);
    stage.play(1);
    stage.block();
    let stop = Command::Launch(track(0), Launch::Stop);
    stage.sequencer.command(stop);
    let [played, ..] = stage.blocks(700);
    let last = played.segments.last().unwrap();
    assert_eq!(last.segment(), None);
    assert_eq!(stage.sequencer.clip(track(0)), None);
}

#[test]
fn a_lane_of_choices_holds_its_value() {
    let mut stage = Stage::new();
    let [_, division] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, division, &[(0, 0), (8, 32_768)]);
    stage.play(1);
    let [played, ..] = stage.blocks(690);
    let values = played.segments.iter().map(|segment| {
        let mut segment = segment.segment().unwrap();
        let first = segment.value();
        segment.advance();
        assert_eq!(segment.value(), first);
        first
    });
    assert_eq!(values.collect::<Vec<_>>(), [0.0, 1.0, 0.0]);
}

#[test]
fn a_value_drawn_during_playback_is_heard_at_its_step() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 0)]);
    let mut engine = Engine::new(&stage);
    stage.play(1);
    for _ in 0..100 {
        engine.block(&mut stage, rate);
    }
    add_lane(&mut stage, 0, 0, rate, &[(4, 32_768)]);
    let [mut last, mut largest] = [0.0_f32; 2];
    for _ in 0..80 {
        last = *engine.block(&mut stage, rate).last().unwrap();
        largest = largest.max(last);
    }
    assert!(largest > 39.0);
    assert!(last < 40.0);
}

#[test]
fn an_edit_of_the_value_that_sounds_is_heard_in_the_next_block() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 0)]);
    add_lane(&mut stage, 1, 0, rate, &[(0, 0)]);
    stage.play(1);
    stage.blocks(100);
    add_lane(&mut stage, 1, 0, rate, &[(0, 1)]);
    assert_eq!(stage.block()[0].segments, []);
    add_lane(&mut stage, 0, 0, rate, &[(0, 32_768)]);
    let [played, ..] = stage.block();
    assert_eq!(played.segments.len(), 1);
    assert_eq!(played.segments[0].segment().unwrap().value(), 1.0);
    let step = ClipStep::new(0).unwrap();
    stage.edit(Edit::Value(
        ClipId::new(track(0), clip(0)),
        lane(0),
        step,
        None,
    ));
    assert_eq!(stage.block()[0].segments[0].segment(), None);
    assert_eq!(stage.blocks(300)[0].segments, []);
}

/// Plays with random edits, launches, tempos, and swings, and compares the engine
/// in each tick with the movement that the song gives for the same time.
fn follow(seed: u32) {
    let mut random = Random::new(seed);
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    let ids = [0, 1].map(|place| ClipId::new(track(0), clip(place)));
    for id in ids {
        let settings = LaneSettings::new(rate, Interpolation::Linear, PhantomStep::Wrap);
        stage.edit(Edit::Lane(id, lane(0), Some(settings)));
        let step = ClipStep::new(random.byte_below(16)).unwrap();
        stage.edit(Edit::Value(id, lane(0), step, Some(random.norm())));
    }
    let mut engine = Engine::new(&stage);
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.play(1);
    let mut clock = Clock::new(Tempo::new(12_000).unwrap());
    let mut time = SongTime::START;
    let mut swing = Swing::STRAIGHT;
    let mut playing = (ids[0], SongTime::START);
    for block in 0..2_000 {
        match random.below(24) {
            0 => {
                let tempo = random.tempo();
                clock.set_tempo(tempo);
                stage.sequencer.command(Command::Tempo(tempo));
            }
            1 | 2 => {
                let grid = random.item(&[SwingGrid::Eighth, SwingGrid::Sixteenth]);
                swing = Swing::new(grid, 50 + random.byte_below(26)).unwrap();
                stage.sequencer.command(Command::Swing(swing));
            }
            3 => stage.launch(0, random.byte_below(2)),
            4 | 5 => {
                let step = ClipStep::new(random.byte_below(16)).unwrap();
                let id = random.item(&ids);
                stage.edit(Edit::Value(id, lane(0), step, Some(random.norm())));
            }
            6 => {
                let steps = StepCount::new(1 + random.byte_below(16)).unwrap();
                let lengths = [StepLength::Sixteenth, StepLength::ThirtySecondTriplet];
                let settings = ClipSettings::new(steps, random.item(&lengths), ClipSwing::Follows);
                stage.edit(Edit::Settings(playing.0, settings));
            }
            7 | 8 => engine.load(&mut stage, rate, random.item(&[None, Some(0), Some(3)])),
            _ => {}
        }
        let values = engine.block(&mut stage, rate);
        let times = clock.next_block();
        for (index, value) in TickIndex::all().zip(values) {
            for event in engine.output.events(track(0), index) {
                if let Event::ClipStart(start) = event {
                    let origin = start.origin();
                    let pulse = (u64::from(origin.fraction()) * 960 + (1 << 31)) >> 32;
                    let pulses = 960 * origin.quarter_notes() + u32::try_from(pulse).unwrap();
                    let origin = SongTime::START.plus(pulses);
                    let place = stage.sequencer.clip(track(0)).unwrap();
                    playing = (ClipId::new(track(0), place), origin);
                }
            }
            let tick = times.tick(time, index);
            let view = stage.song.clip(playing.0).lane(lane(0)).unwrap();
            let Some(span) = view.span(playing.1, swing, tick) else {
                continue;
            };
            let expected = rate_at(span.segment(tick).value().into());
            let error = (f64::from(value) / expected - 1.0).abs();
            assert!(
                error < 0.01,
                "seed {seed}, block {block}: {value} not {expected}"
            );
        }
        time = time.plus(times.pulses());
    }
}

#[test]
fn the_engine_follows_the_lanes_through_random_changes() {
    (1..40_u32).for_each(|seed| follow(seed.wrapping_mul(0x9e37_79b9)));
}

/// Plays a clip, launches another one, stops the track, and returns the value of
/// each tick. The engine loads the patch in the block and with the lane of `load`.
/// The launch lies in block 43 at 120 BPM and in block 37 at 137 BPM.
fn play_with_load(
    tempo: u16,
    keyframes: &[(u8, u16)],
    load: Option<(usize, Option<u8>)>,
) -> Vec<f32> {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, keyframes);
    add_lane(&mut stage, 1, 3, rate, &[(0, 30_000)]);
    let mut engine = Engine::new(&stage);
    let tempo = Command::Tempo(Tempo::new(tempo).unwrap());
    let sixteenth = Command::Quantization(LaunchQuantization::Sixteenth);
    stage.sequencer.command(tempo);
    stage.sequencer.command(sixteenth);
    stage.play(1);
    let mut values = Vec::new();
    for block in 0..90 {
        match block {
            10 => stage.launch(0, 1),
            50 => stage
                .sequencer
                .command(Command::Launch(track(0), Launch::Stop)),
            _ => {}
        }
        if let Some((_, automated)) = load.filter(|(at, _)| *at == block) {
            engine.load(&mut stage, rate, automated);
        }
        values.extend(engine.block(&mut stage, rate));
    }
    values
}

#[test]
fn a_load_in_any_block_leaves_the_movements_of_the_lanes_as_they_are() {
    for (tempo, launch) in [(12_000, 43 * TICKS), (13_700, 37 * TICKS + 2)] {
        for keyframes in [&[(0, 20_000)][..], &[(0, 20_000), (3, 5_000)][..]] {
            let expected = play_with_load(tempo, keyframes, None);
            assert!(expected[launch] > 1.5 * expected[launch - 1]);
            for load in 1..90 {
                for automated in [None, Some(0), Some(3)] {
                    let values = play_with_load(tempo, keyframes, Some((load, automated)));
                    for (tick, (value, expected)) in values.iter().zip(&expected).enumerate() {
                        assert!(
                            (value / expected - 1.0).abs() < 1e-4,
                            "load in block {load}, tick {tick}: {value} not {expected}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn lanes_go_out_again_only_once_and_only_on_their_track() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 100)]);
    stage.play(2);
    stage.blocks(10);
    stage.sequencer.resend_lanes(track(1));
    assert_eq!(stage.block()[0].segments, []);
    stage.sequencer.resend_lanes(track(0));
    let [played, ..] = stage.block();
    assert_eq!((played.segments.len(), played.patch_changes.len()), (1, 0));
    assert_eq!(stage.block()[0].segments, []);
}

#[test]
fn a_reset_ends_the_automation_whatever_command_follows() {
    let scene = *Stage::new().song.scene(SceneIndex::new(0).unwrap());
    let commands = [
        Command::Start,
        Command::Stop,
        Command::Tempo(Tempo::MAX),
        Command::Swing(Swing::new(SwingGrid::Eighth, 60).unwrap()),
        Command::Mode(Key::C, Mode::Major),
        Command::PressFill,
        Command::ReleaseFill,
        Command::Quantization(LaunchQuantization::Off),
        Command::Launch(track(0), Launch::Start(clip(1))),
        Command::Launch(track(0), Launch::Stop),
        Command::Scene(SceneIndex::new(0).unwrap(), scene),
    ];
    for command in commands {
        for then_starts in [false, true] {
            let mut stage = Stage::new();
            let [rate, _] = lfo(&mut stage);
            add_lane(&mut stage, 0, 0, rate, &[(0, 32_768)]);
            let mut engine = Engine::new(&stage);
            let base = engine.block(&mut stage, rate)[TICKS - 1];
            stage.play(1);
            assert!(engine.block(&mut stage, rate)[TICKS - 1] > 2.0 * base);
            stage.sequencer.reset();
            stage.sequencer.command(command);
            if then_starts {
                stage.sequencer.command(Command::Start);
            }
            assert_eq!(engine.block(&mut stage, rate), [base; TICKS], "{command:?}");
        }
    }
}

#[test]
fn a_step_just_before_a_launch_keeps_its_own_values() {
    for gap in 0..60 {
        let mut stage = Stage::new();
        stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
        let mode = stage.patches[0].parameter(Place::NoteEffects, 1).unwrap();
        let choice = |entry| Norm::for_choice(entry, 19).steps();
        let values: Vec<(u8, u16)> = (0..16).map(|step| (step, choice(2 + step % 2))).collect();
        add_lane(&mut stage, 0, 0, mode, &values);
        let third = Pitch::Degree(Degree::new(2).unwrap());
        let length = NoteLength::new(20).unwrap();
        let notes = (0..16).map(|step| Note::new(ClipStep::new(step).unwrap(), length, third));
        stage.add_notes(0, 0, notes);
        let off = Command::Quantization(LaunchQuantization::Off);
        stage.sequencer.command(off);
        stage.sequencer.command(Command::Start);
        stage.blocks(gap);
        stage.launch(0, 0);
        stage.blocks(100);
        let sixteenth = Command::Quantization(LaunchQuantization::Sixteenth);
        stage.sequencer.command(sixteenth);
        stage.launch(0, 1);
        let [played, ..] = stage.blocks(60);
        let [first, second] = [64, 63];
        for pair in played.numbers().windows(2) {
            assert_eq!(pair[0] + pair[1], first + second, "gap {gap}");
        }
    }
}

#[test]
fn a_lane_added_during_playback_plays() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    stage.play(1);
    stage.blocks(10);
    add_lane(&mut stage, 0, 5, rate, &[(0, 32_768)]);
    let [played, ..] = stage.block();
    assert_eq!(played.patch_changes.len(), 9);
    assert_eq!(played.segments[0].segment().unwrap().value(), 1.0);
    let [played, ..] = stage.block();
    assert_eq!(played.patch_changes, []);
}

#[test]
fn a_value_on_a_step_counts_for_the_note_effects_of_its_notes() {
    let mut stage = Stage::new();
    stage.sequencer.command(Command::Mode(Key::C, Mode::Major));
    let mode = stage.patches[0].parameter(Place::NoteEffects, 1).unwrap();
    let choice = |entry| Norm::for_choice(entry, 19).steps();
    add_lane(&mut stage, 0, 0, mode, &[(0, choice(2)), (4, choice(3))]);
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let length = NoteLength::new(100).unwrap();
    let notes = [0, 3, 4, 15].map(|step| Note::new(ClipStep::new(step).unwrap(), length, third));
    stage.add_notes(0, 0, notes);
    stage.play(1);
    let [played, ..] = stage.blocks(690);
    assert_eq!(played.numbers(), [64, 64, 63, 63, 64]);
    stage.sequencer.command(Command::Stop);
    stage.block();
    stage.press(0, NoteSource::Key(0), 63, 0).unwrap();
    assert_eq!(stage.block()[0].numbers(), [62]);
}

#[test]
fn a_new_module_takes_its_lanes_along_in_every_clip_of_the_track() {
    let mut stage = Stage::new();
    let [rate, division] = lfo(&mut stage);
    let mode = stage.patches[0].parameter(Place::NoteEffects, 1).unwrap();
    for place in 0..4 {
        add_lane(&mut stage, place, 1, rate, &[(0, 1), (20, 2)]);
        add_lane(&mut stage, place, 2, division, &[(0, 1)]);
        add_lane(&mut stage, place, 3, mode, &[(0, 1)]);
    }
    let other = ClipId::new(track(1), clip(0));
    let settings = LaneSettings::new(rate, Interpolation::Hold, PhantomStep::Wrap);
    stage.edit(Edit::Lane(other, lane(1), Some(settings)));
    let used = stage.song.free_lane_pages();

    let slot = SlotIndex::new(0).unwrap();
    let mut change = |modulator| {
        let change = PatchChange::Slot(slot, modulator);
        stage
            .song
            .change_patch(track(0), &mut stage.patches[0], &change)
    };
    let voices = Modulator::new(ModulatorKind::Lfo, Scope::Voice);
    change(Some(voices)).unwrap();
    let refused = PatchChange::Module(Place::Slot(slot), None);
    assert!(
        stage
            .song
            .change_patch(track(0), &mut stage.patches[0], &refused)
            .is_err()
    );
    assert_eq!(stage.song.free_lane_pages(), used);

    let steps = Modulator::new(ModulatorKind::Steps, Scope::Track);
    let change = PatchChange::Slot(slot, Some(steps));
    stage
        .song
        .change_patch(track(0), &mut stage.patches[0], &change)
        .unwrap();
    assert_eq!(stage.song.free_lane_pages(), used + 4 * 3);
    for place in 0..4 {
        let view = stage.song.clip(ClipId::new(track(0), clip(place)));
        let kept: Vec<bool> = LaneIndex::all()
            .map(|lane| view.lane(lane).is_some())
            .collect();
        assert_eq!(kept[..5], [false, false, false, true, false]);
    }
    assert!(stage.song.clip(other).lane(lane(1)).is_some());

    let no_effects = PatchChange::Module(Place::NoteEffects, None);
    stage
        .song
        .change_patch(track(0), &mut stage.patches[0], &no_effects)
        .unwrap();
    assert_eq!(stage.song.free_lane_pages(), used + 4 * 4);
    for place in 0..4 {
        let view = stage.song.clip(ClipId::new(track(0), clip(place)));
        assert!(LaneIndex::all().all(|lane| view.lane(lane).is_none()));
    }
}

#[test]
fn the_seed_goes_out_at_a_start_and_after_a_change() {
    let mut stage = Stage::new();
    let seeds = |stage: &mut Stage| -> Vec<PatchChange> { stage.block()[2].patch_changes.clone() };
    let seed = |project| PatchChange::Seed { project, track: 2 };
    assert_eq!(seeds(&mut stage), [seed(0)]);
    assert_eq!(seeds(&mut stage), []);
    stage.edit(Edit::Seed(77));
    assert_eq!(seeds(&mut stage), [seed(77)]);
    assert_eq!(seeds(&mut stage), []);
    stage.sequencer.command(Command::Start);
    assert_eq!(seeds(&mut stage), [seed(77)]);
}

#[test]
fn a_launch_inside_a_swung_pair_sends_at_most_two_segments_for_a_lane() {
    let mut stage = Stage::new();
    let [rate, _] = lfo(&mut stage);
    add_lane(&mut stage, 0, 0, rate, &[(0, 0), (1, 32_768)]);
    add_lane(&mut stage, 1, 0, rate, &[(0, 32_768), (1, 0)]);
    stage.add_notes(0, 1, [note(0, 50, 60)]);
    let swing = Swing::new(SwingGrid::Sixteenth, 51).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    let quantization = LaunchQuantization::Off;
    stage.sequencer.command(Command::Quantization(quantization));
    stage.play(1);
    for block in 0..2_000 {
        if block % 7 == 0 {
            stage.launch(0, u8::from(block % 14 == 0));
        }
        let [played, ..] = stage.block();
        assert!(played.segments.len() <= 2);
    }
}

#[test]
fn a_live_note_before_the_delayed_first_step_hears_the_end_of_the_clip() {
    let mut stage = Stage::new();
    let mode = stage.patches[0].parameter(Place::NoteEffects, 1).unwrap();
    let choice = |entry| Norm::for_choice(entry, 19).steps();
    add_lane(&mut stage, 0, 0, mode, &[(0, choice(2)), (15, choice(3))]);
    let swing = Swing::new(SwingGrid::Sixteenth, 75).unwrap();
    stage.sequencer.command(Command::Swing(swing));
    let off = Command::Quantization(LaunchQuantization::Off);
    stage.sequencer.command(off);
    stage.sequencer.command(Command::Start);
    stage.blocks(20);
    stage.launch(0, 0);
    let third = Pitch::Degree(Degree::new(2).unwrap());
    let play = |stage: &mut Stage| {
        let live = LiveNote::new(NoteSource::Key(0), third, Level::FULL);
        let arrival = Frames::new(stage.arrival(100).number());
        stage.sequencer.note_on(track(0), live, arrival).unwrap();
        stage.block()[0].numbers()
    };
    assert_eq!(play(&mut stage), [63]);
    stage.blocks(40);
    assert_eq!(play(&mut stage), [64]);
}

#[test]
fn a_step_before_the_first_value_plays_with_the_value_of_its_phantom_step() {
    let phantom_steps = [
        (PhantomStep::Wrap, 64),
        (PhantomStep::Hold, 63),
        (PhantomStep::Value(Norm::ZERO), 63),
    ];
    for (phantom_step, expected) in phantom_steps {
        let mut stage = Stage::new();
        let mode = stage.patches[0].parameter(Place::NoteEffects, 1).unwrap();
        let choice = |entry| Norm::for_choice(entry, 19).steps();
        let values = [(4, choice(3)), (6, choice(1)), (8, choice(2))];
        add_lane(&mut stage, 0, 0, mode, &values);
        let settings = LaneSettings::new(mode, Interpolation::Hold, phantom_step);
        let id = ClipId::new(track(0), clip(0));
        stage.edit(Edit::Lane(id, lane(0), Some(settings)));
        let third = Pitch::Degree(Degree::new(2).unwrap());
        let length = NoteLength::new(100).unwrap();
        let first_step = ClipStep::new(0).unwrap();
        stage.add_notes(0, 0, [Note::new(first_step, length, third)]);
        stage.play(1);
        assert_eq!(stage.block()[0].numbers(), [expected], "{phantom_step:?}");
    }
}
