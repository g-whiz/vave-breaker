use core::f64::consts::TAU;

use vave_dsp::TICK_FRAMES;
use vave_engine::{
    CHANNEL, Fault, StereoBlock, TickAudio, TrackAudio, TrackReport,
    channel::Channel,
    mixer::{Mixer, Performance},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, Interpolation, Lane, LaneIndex, MacroIndex, Modulator,
    ModulatorKind, Norm, NoteValues, ParameterIndex, PatchChange, Place, Scope, Segment, SlotIndex,
    SongPosition, Source, TrackModulation, VoiceIndex,
};

use crate::clicks::{SAMPLE_RATE, WINDOW, click, to_f64};

const TICK: usize = TICK_FRAMES as usize;
const LEVEL: u8 = 4;
const PAN: u8 = 5;

fn modulation() -> TrackModulation {
    let mut modulation = TrackModulation::new();
    let change = PatchChange::Module(Place::Channel, Some(&CHANNEL));
    modulation.apply(&change).unwrap();
    modulation
}

fn set(modulation: &mut TrackModulation, number: u8, value: Norm) {
    let parameter = modulation.patch().parameter(Place::Channel, number);
    let change = PatchChange::Base(parameter.unwrap(), value);
    modulation.apply(&change).unwrap();
    modulation.tick(SongPosition::START);
}

/// Fills a tick with different constants on both sides and processes it.
fn process(channel: &mut Channel, modulation: &TrackModulation, tick: &mut TickAudio<'_>) {
    let [left, right] = tick.channels();
    left.fill(0.5);
    right.fill(-0.25);
    channel.process(modulation, tick);
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 2e-5, "{actual} {expected}");
}

#[test]
fn the_pan_lowers_only_the_other_side() {
    for (level, gain) in [
        (Norm::ZERO, 0.0),
        (Norm::HALF, 0.031_622_8),
        (Norm::ONE, 1.0),
    ] {
        for (steps, left, right) in [
            (0, 1.0, 0.0),
            (8192, 1.0, 0.5),
            (16_384, 1.0, 1.0),
            (24_576, 0.5, 1.0),
            (32_768, 0.0, 1.0),
        ] {
            let mut modulation = modulation();
            set(&mut modulation, 4, level);
            set(&mut modulation, 5, Norm::new(steps).unwrap());
            let mut channel = Channel::new(modulation.patch());
            let mut audio = TrackAudio::SILENT;
            for (_, mut tick) in audio.ticks_mut() {
                process(&mut channel, &modulation, &mut tick);
            }
            let [lefts, rights] = audio.channels();
            assert!(lefts.iter().chain(rights).all(|sample| sample.is_finite()));
            for (left_sample, right_sample) in lefts.iter().zip(rights) {
                assert_near(*left_sample, 0.5 * gain * left);
                assert_near(*right_sample, -0.25 * gain * right);
            }
        }
    }
}

/// Plays blocks of ones and returns the gains of both sides after `ticks` ticks, of which
/// each starts with `change`.
fn gains(
    ticks: usize,
    modulation: &mut TrackModulation,
    mut change: impl FnMut(usize, &mut TrackModulation),
) -> [Vec<f32>; 2] {
    let mut channel = Channel::new(modulation.patch());
    let mut gains = [Vec::new(), Vec::new()];
    for block in 0..ticks.div_ceil(4) {
        let mut audio = TrackAudio::SILENT;
        for ((_, mut audio), tick) in audio.ticks_mut().zip(4 * block..) {
            change(tick, modulation);
            modulation.tick(SongPosition::START);
            audio.channels().into_iter().for_each(|side| side.fill(1.0));
            channel.process(modulation, &mut audio);
        }
        for (gains, side) in gains.iter_mut().zip(audio.channels()) {
            gains.extend(side);
        }
    }
    gains
}

fn set_base(modulation: &mut TrackModulation, number: u8, value: Norm) {
    let parameter = modulation.patch().parameter(Place::Channel, number);
    let change = PatchChange::Base(parameter.unwrap(), value);
    modulation.apply(&change).unwrap();
}

/// Checks that gains follow straight lines through points, which are a frame and a gain.
fn assert_lines(gains: &[f32], points: &[(u16, f32)]) {
    for (&(start, from), &(end, to)) in points.iter().zip(&points[1..]) {
        for frame in start..end {
            let share = f32::from(frame + 1 - start) / f32::from(end - start);
            assert_near(gains[usize::from(frame)], from + share * (to - from));
        }
    }
}

#[test]
fn a_turned_level_and_pan_move_in_a_straight_line_over_a_block() {
    for (number, start, end, sides) in [
        (LEVEL, Norm::ONE, Norm::ZERO, [(1.0, 0.0), (1.0, 0.0)]),
        (PAN, Norm::ZERO, Norm::ONE, [(1.0, 0.0), (0.0, 1.0)]),
    ] {
        let mut modulation = modulation();
        set_base(&mut modulation, LEVEL, Norm::ONE);
        set_base(&mut modulation, number, start);
        let gains = gains(8, &mut modulation, |tick, modulation| {
            if tick == 2 {
                set_base(modulation, number, end);
            }
        });
        for (gains, (from, to)) in gains.iter().zip(sides) {
            assert_lines(gains, &[(0, from), (64, from), (192, to), (256, to)]);
        }
    }
}

#[test]
fn a_level_that_changes_on_the_way_goes_on_from_where_it_is() {
    let mut modulation = modulation();
    set_base(&mut modulation, LEVEL, Norm::ONE);
    let gains = gains(8, &mut modulation, |tick, modulation| match tick {
        1 => set_base(modulation, LEVEL, Norm::ZERO),
        3 => set_base(modulation, LEVEL, Norm::ONE),
        _ => {}
    });
    let points = [(0, 1.0), (32, 1.0), (96, 0.5), (224, 1.0), (256, 1.0)];
    assert_lines(&gains[0], &points);
}

#[test]
fn a_lane_reaches_its_level_in_each_tick_and_a_resting_lane_does_not_shorten_a_turn() {
    let mut modulation = modulation();
    let [lane, other] = [0, 1].map(|lane| LaneIndex::new(lane).unwrap());
    for (lane, number) in [(lane, LEVEL), (other, PAN)] {
        let parameter = modulation.patch().parameter(Place::Channel, number);
        let change = PatchChange::Lane(lane, Some(Lane::new(parameter.unwrap())));
        modulation.apply(&change).unwrap();
    }
    set_base(&mut modulation, LEVEL, Norm::ONE);
    let gains = gains(8, &mut modulation, |tick, modulation| {
        let hold = |value| Some(Segment::new(value, value, Interpolation::Hold, 0, 0));
        match tick {
            0 => modulation.set_segment(other, hold(Norm::HALF)),
            1 => modulation.set_segment(lane, hold(Norm::ZERO)),
            2 => modulation.set_segment(lane, hold(Norm::ONE)),
            3 => modulation.set_segment(lane, None),
            4 => set_base(modulation, LEVEL, Norm::ZERO),
            _ => {}
        }
    });
    let points = [
        (0, 1.0),
        (32, 1.0),
        (64, 0.0),
        (96, 1.0),
        (128, 1.0),
        (256, 0.0),
    ];
    assert_lines(&gains[0], &points);
}

#[test]
fn a_lane_that_starts_during_a_turn_reaches_its_value_in_its_first_tick() {
    let mut modulation = modulation();
    let lane = LaneIndex::new(1).unwrap();
    let level = parameter(&modulation, LEVEL);
    let change = PatchChange::Lane(lane, Some(Lane::new(level)));
    modulation.apply(&change).unwrap();
    set_base(&mut modulation, LEVEL, Norm::ONE);
    let gains = gains(8, &mut modulation, |tick, modulation| match tick {
        1 => set_base(modulation, LEVEL, Norm::ZERO),
        2 => {
            let end = Segment::new(Norm::ZERO, Norm::ZERO, Interpolation::Hold, 0, 0);
            modulation.set_segment(lane, Some(end));
        }
        _ => {}
    });
    let points = [(0, 1.0), (32, 1.0), (64, 0.75), (96, 0.0), (256, 0.0)];
    assert_lines(&gains[0], &points);
}

#[test]
fn a_modulated_level_takes_a_tick_and_does_not_shorten_a_turn_of_the_pan() {
    let steps = Source::Slot(SlotIndex::new(0).unwrap());
    let [modulated, resting] = [Amount::new(-Amount::ONE.steps()).unwrap(), Amount::ZERO];
    for (amount, end) in [(modulated, 224), (resting, 320)] {
        let mut modulation = modulation();
        let change = Modulator::new(ModulatorKind::Steps, Scope::Track);
        let change = PatchChange::Slot(SlotIndex::new(0).unwrap(), Some(change));
        modulation.apply(&change).unwrap();
        let level = parameter(&modulation, LEVEL);
        connect(&mut modulation, Connection::new(steps, level, amount));
        set_base(&mut modulation, LEVEL, Norm::ONE);
        set_base(&mut modulation, PAN, Norm::ZERO);
        let [left, right] = gains(12, &mut modulation, |tick, modulation| match tick {
            1 => set_base(modulation, PAN, Norm::ONE),
            6 => set_base(modulation, LEVEL, Norm::ZERO),
            _ => {}
        });
        assert_lines(&left, &[(0, 1.0), (32, 1.0), (160, 0.0), (384, 0.0)]);
        let points = [
            (0, 0.0),
            (32, 0.0),
            (160, 1.0),
            (192, 1.0),
            (end, 0.0),
            (384, 0.0),
        ];
        assert_lines(&right, &points);
    }
}

#[test]
fn a_modulated_pan_takes_a_tick() {
    let mut modulation = modulation();
    let slot = SlotIndex::new(0).unwrap();
    let steps = Modulator::new(ModulatorKind::Steps, Scope::Track);
    modulation
        .apply(&PatchChange::Slot(slot, Some(steps)))
        .unwrap();
    let pan = parameter(&modulation, PAN);
    connect(
        &mut modulation,
        Connection::new(Source::Slot(slot), pan, Amount::ONE),
    );
    set_base(&mut modulation, LEVEL, Norm::ONE);
    set_base(&mut modulation, PAN, Norm::ZERO);
    let [left, right] = gains(4, &mut modulation, |tick, modulation| {
        if tick == 1 {
            set_base(modulation, PAN, Norm::ONE);
        }
    });
    assert_lines(&left, &[(0, 1.0), (32, 1.0), (64, 0.0), (128, 0.0)]);
    assert_lines(&right, &[(0, 0.0), (32, 0.0), (64, 1.0), (128, 1.0)]);
}

#[test]
fn a_turned_macro_moves_the_level_over_a_block() {
    let mut modulation = modulation();
    let level = parameter(&modulation, LEVEL);
    let source = Source::Macro(MacroIndex::new(0).unwrap());
    let amount = Amount::new(-Amount::ONE.steps()).unwrap();
    connect(&mut modulation, Connection::new(source, level, amount));
    set_base(&mut modulation, LEVEL, Norm::ONE);
    let gains = gains(8, &mut modulation, |tick, modulation| {
        if tick == 2 {
            set_base(modulation, 0, Norm::ONE);
        }
    });
    let points = [(0, 1.0), (64, 1.0), (192, 0.0), (256, 0.0)];
    assert_lines(&gains[0], &points);
}

/// Plays the pan from one side to the other with a lane on macro 1, which reaches the pan
/// through `connection`.
fn gains_of_an_automated_macro(connection: Connection, segment: Segment) -> [Vec<f32>; 2] {
    let mut modulation = modulation();
    let lane = LaneIndex::new(0).unwrap();
    let change = PatchChange::Lane(lane, Some(Lane::new(parameter(&modulation, 0))));
    modulation.apply(&change).unwrap();
    connect(&mut modulation, connection);
    set_base(&mut modulation, 1, Norm::ONE);
    set_base(&mut modulation, LEVEL, Norm::ONE);
    set_base(&mut modulation, PAN, Norm::ZERO);
    gains(8, &mut modulation, |tick, modulation| {
        if tick == 1 {
            modulation.set_segment(lane, Some(segment));
        }
    })
}

/// Returns two connections to the pan. Macro 1 is the source of the first one and scales the
/// second one, whose source is macro 2.
fn connections_of_a_macro() -> [Connection; 2] {
    let pan = parameter(&modulation(), PAN);
    let [first, second] = [0, 1].map(|number| Source::Macro(MacroIndex::new(number).unwrap()));
    [
        Connection::new(first, pan, Amount::ONE),
        Connection::new(second, pan, Amount::ONE).scaled_by(first),
    ]
}

#[test]
fn a_ramp_of_an_automated_macro_does_not_trail() {
    for connection in connections_of_a_macro() {
        let ramp = Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Linear, 0, 1 << 30);
        let [left, right] = gains_of_an_automated_macro(connection, ramp);
        assert_lines(&left, &[(0, 1.0), (128, 1.0), (192, 0.0), (256, 0.0)]);
        assert_lines(&right, &[(0, 0.0), (64, 0.0), (128, 1.0), (256, 1.0)]);
    }
}

#[test]
fn a_jump_of_an_automated_macro_takes_a_tick() {
    for connection in connections_of_a_macro() {
        let jump = Segment::new(Norm::ONE, Norm::ONE, Interpolation::Hold, 0, 0);
        let [left, right] = gains_of_an_automated_macro(connection, jump);
        assert_lines(&left, &[(0, 1.0), (32, 1.0), (64, 0.0), (256, 0.0)]);
        assert_lines(&right, &[(0, 0.0), (32, 0.0), (64, 1.0), (256, 1.0)]);
    }
}

#[test]
fn a_level_and_a_pan_that_turn_together_move_in_a_line_over_each_tick() {
    let mut modulation = modulation();
    set_base(&mut modulation, LEVEL, Norm::ZERO);
    set_base(&mut modulation, PAN, Norm::ZERO);
    let [left, right] = gains(8, &mut modulation, |tick, modulation| match tick {
        1 => set_base(modulation, LEVEL, Norm::ONE),
        3 => set_base(modulation, PAN, Norm::ONE),
        _ => {}
    });
    let points = [
        (0, 0.0),
        (32, 0.0),
        (96, 0.5),
        (128, 0.562_5),
        (160, 0.5),
        (224, 0.0),
        (256, 0.0),
    ];
    assert_lines(&left, &points);
    let points = [
        (0, 0.0),
        (96, 0.0),
        (128, 0.187_5),
        (160, 0.5),
        (224, 1.0),
        (256, 1.0),
    ];
    assert_lines(&right, &points);
}

#[test]
fn a_note_that_sets_the_level_is_there_in_its_first_tick() {
    let mut modulation = modulation();
    let level = parameter(&modulation, LEVEL);
    connect(
        &mut modulation,
        Connection::new(Source::NoteLevel, level, Amount::ONE),
    );
    set_base(&mut modulation, LEVEL, Norm::ZERO);
    let voice = VoiceIndex::new(0).unwrap();
    let gains = gains(12, &mut modulation, |tick, modulation| match tick {
        2 => modulation.note_on(voice, &NoteValues::new(0, 60.0, Norm::ONE)),
        5 => modulation.note_on(voice, &NoteValues::new(1, 60.0, Norm::ZERO)),
        6 => set_base(modulation, LEVEL, Norm::ONE),
        _ => {}
    });
    let points = [
        (0, 0.0),
        (64, 0.0),
        (96, 1.0),
        (160, 1.0),
        (192, 0.0),
        (320, 1.0),
        (384, 1.0),
    ];
    assert_lines(&gains[0], &points);
}

fn parameter(modulation: &TrackModulation, number: u8) -> ParameterIndex {
    let parameter = modulation.patch().parameter(Place::Channel, number);
    parameter.unwrap()
}

fn connect(modulation: &mut TrackModulation, connection: Connection) {
    let place = ConnectionIndex::new(0).unwrap();
    let change = PatchChange::Connection(place, Some(connection));
    modulation.apply(&change).unwrap();
}

/// Returns the loudest click of a change at frame 1024 of the measure, on either side.
fn click_of(number: u8, from: Norm, to: Norm) -> f64 {
    let mut loudest = f64::NEG_INFINITY;
    let gains = |is_changed: bool| {
        let mut modulation = modulation();
        set_base(&mut modulation, number, from);
        gains(WINDOW / TICK, &mut modulation, |tick, modulation| {
            if is_changed && tick == WINDOW / TICK / 2 {
                set_base(modulation, number, to);
            }
        })
    };
    let (still, changed) = (gains(false), gains(true));
    for hertz in [40.0, 55.0] {
        for phase in 0..32 {
            let play = |gains: &[f32]| -> Vec<f64> {
                let tone = (0..).map(|frame| {
                    let turns = hertz / SAMPLE_RATE * to_f64(frame) + f64::from(phase) / 32.0;
                    (TAU * turns).sin()
                });
                let samples = gains.iter().zip(tone);
                samples
                    .map(|(gain, tone)| f64::from(*gain) * tone)
                    .collect()
            };
            for (still, changed) in still.iter().zip(&changed) {
                loudest = loudest.max(click(&play(still), &play(changed)));
            }
        }
    }
    loudest
}

#[test]
fn a_turned_level_and_pan_click_no_more_than_this() {
    let decibels = |steps: u16| Norm::new((u32::from(steps) * 32_768 / 60).try_into().unwrap());
    let level = |steps| decibels(steps).unwrap();
    let pan = |percent: u32| Norm::new((percent * 32_768 / 200).try_into().unwrap()).unwrap();
    for (name, number, from, to, limit) in [
        ("level up by 1 dB", LEVEL, level(50), level(51), -59.0),
        ("level down by 1 dB", LEVEL, level(60), level(59), -59.0),
        ("level down by 2 dB", LEVEL, level(60), level(58), -53.2),
        ("level to nothing", LEVEL, level(60), level(0), -37.3),
        ("pan by 1%", PAN, pan(100), pan(101), -80.3),
        ("pan by 10%", PAN, pan(100), pan(110), -59.9),
        ("pan to the right", PAN, pan(100), pan(200), -37.3),
        ("pan across", PAN, pan(0), pan(200), -35.5),
    ] {
        let click = click_of(number, from, to);
        assert!(click < limit, "{name}: {click:.1} dB");
    }
}

#[test]
fn a_track_without_a_channel_is_silent() {
    let modulation = TrackModulation::new();
    let mut channel = Channel::new(modulation.patch());
    let mut audio = TrackAudio::SILENT;
    for (_, mut tick) in audio.ticks_mut() {
        process(&mut channel, &modulation, &mut tick);
    }
    let [left, right] = audio.channels();
    assert!(left.iter().chain(right).all(|sample| *sample == 0.0));
}

#[test]
fn both_sends_reach_their_own_effect() {
    for (number, expected) in [(6, [0.25, 0.0]), (7, [0.0, 0.25])] {
        let mut modulation = modulation();
        set(&mut modulation, 4, Norm::HALF);
        set(&mut modulation, number, Norm::ONE);
        let mut channel = Channel::new(modulation.patch());
        let mut audio = TrackAudio::SILENT;
        for (_, mut tick) in audio.ticks_mut() {
            process(&mut channel, &modulation, &mut tick);
        }
        let mut mixer = Mixer::new();
        let (sum, ..) = mixer.split();
        let silent = &TrackAudio::SILENT;
        sum.run([silent, &audio, silent, silent], &Performance::NONE);
        let level = 0.031_622_8;
        assert_near(sum.dry().left()[127], 0.5 * level);
        assert_near(sum.delay().right()[127], -expected[0] * level);
        assert_near(sum.reverb().right()[127], -expected[1] * level);
    }
}

#[test]
fn a_finished_block_reports_its_peaks() {
    let mut audio = TrackAudio::SILENT;
    let mut report = TrackReport::new();
    assert_eq!(report.peaks(), [0.0; 2]);
    for (tick, mut audio) in audio.ticks_mut() {
        let [left, right] = audio.channels();
        left[7] = -0.5 * f32::from(tick.number());
        right[31] = 0.125;
    }
    assert!(audio.finish(&mut report));
    assert_eq!(report.peaks(), [1.5, 0.125]);
    let mut silent = TrackAudio::SILENT;
    assert!(silent.finish(&mut report));
    assert_eq!(report.peaks(), [0.0; 2]);
    assert_eq!(report.count(Fault::BrokenBlock), 0);
}

#[test]
fn a_block_with_a_sample_that_is_not_finite_becomes_silent_and_is_counted() {
    let mut report = TrackReport::new();
    let mut count = 0;
    for broken in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for place in 0..2 * StereoBlock::SILENT.left().len() {
            let mut audio = TrackAudio::SILENT;
            let mut samples = 0..;
            for (_, mut tick) in audio.ticks_mut() {
                tick.set_sends([1.0, 1.0]);
                for channel in tick.channels() {
                    for sample in channel {
                        let is_broken = samples.next() == Some(place);
                        *sample = if is_broken { broken } else { 0.5 };
                    }
                }
            }
            let mut loud = TrackAudio::SILENT;
            for (_, mut tick) in loud.ticks_mut() {
                for channel in tick.channels() {
                    channel.fill(0.75);
                }
            }
            assert!(loud.finish(&mut report));
            assert_eq!(report.peaks(), [0.75; 2]);
            assert!(!audio.finish(&mut report));
            count += 1;
            assert_eq!(report.count(Fault::BrokenBlock), count);
            assert_eq!(report.peaks(), [0.0; 2]);
            let [left, right] = audio.channels();
            assert!(left.iter().chain(right).all(|sample| *sample == 0.0));
        }
    }
}

#[test]
fn the_peaks_of_a_sound_that_has_died_away_are_zero() {
    let mut report = TrackReport::new();
    for (sample, expected) in [
        (1e-43, 0.0),
        (-1e-39, 0.0),
        (f32::MIN_POSITIVE, f32::MIN_POSITIVE),
        (-0.25, 0.25),
    ] {
        let mut audio = TrackAudio::SILENT;
        for (_, mut tick) in audio.ticks_mut() {
            tick.channels()[1].fill(sample);
        }
        assert!(audio.finish(&mut report));
        assert_eq!(report.peaks(), [0.0, expected]);
    }
}
