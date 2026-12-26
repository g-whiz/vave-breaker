use core::array;

use vave_dsp::{
    SAMPLE_RATE,
    dc_blocker::DcBlocker,
    delay::{Delay, Feedback, Time},
    limiter::Limiter,
    reverb::{Decay, Reverb},
};
use vave_engine::{
    MIXER, StereoBlock, TrackAudio,
    mixer::{DELAY_SAMPLES, Mixer, MixerChange, MixerError},
};
use vave_mod::Norm;
use vave_seq::TRACKS;

use super::stage::{BLOCK, Stage, audio};

const SILENT: [&TrackAudio; TRACKS] = [&TrackAudio::SILENT; TRACKS];

fn to_f32(number: usize) -> f32 {
    f32::from(u16::try_from(number).unwrap())
}

/// Returns the frame of the loudest sample of the first repeat of an impulse.
fn first_repeat(stage: &mut Stage) -> usize {
    stage.set(2, Norm::ZERO);
    stage.set(5, Norm::ZERO);
    for _ in 0..700 {
        stage.render(SILENT);
    }
    let impulse = audio(|frame| if frame == 0 { 0.5 } else { 0.0 }, [1.0, 0.0]);
    let [first, second, third, _] = SILENT;
    let mut output = stage
        .render([first, second, third, &impulse])
        .left()
        .to_vec();
    while output.len() <= DELAY_SAMPLES {
        output.extend(stage.render(SILENT).left());
    }
    let repeats = output.iter().enumerate().skip(1);
    let loudest = repeats.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
    loudest.unwrap().0
}

#[test]
fn the_delay_repeats_at_the_length_of_its_note() {
    let quarter_notes = [
        0.125,
        1.0 / 6.0,
        0.25,
        1.0 / 3.0,
        0.375,
        0.5,
        2.0 / 3.0,
        0.75,
        1.0,
        2.0,
    ];
    for tempo in [20, 120, 173, 300] {
        for (choice, quarter_notes) in (1..).zip(quarter_notes) {
            let mut stage = Stage::new();
            stage.set_tempo(tempo);
            stage.set(0, Norm::for_choice(choice, 11));
            let mut expected = quarter_notes * 60.0 * SAMPLE_RATE / f32::from(tempo);
            while expected > 44_100.0 {
                expected *= 0.5;
            }
            let actual = to_f32(first_repeat(&mut stage));
            assert!(
                (actual - expected).abs() < 2.0,
                "{tempo} {choice}: {actual} {expected}"
            );
        }
    }
}

#[test]
fn the_free_time_follows_no_tempo() {
    for (value, seconds) in [
        (Norm::ZERO, 0.002),
        (Norm::HALF, 0.044_7),
        (Norm::ONE, 0.999_6),
    ] {
        for tempo in [60, 240] {
            let mut stage = Stage::new();
            stage.set_tempo(tempo);
            stage.set(0, Norm::ZERO);
            stage.set(1, value);
            let actual = to_f32(first_repeat(&mut stage));
            assert!((actual / SAMPLE_RATE - seconds).abs() < 0.001 * seconds + 0.000_05);
        }
    }
}

#[test]
fn a_steady_tempo_leaves_the_time_of_the_delay_at_rest() {
    let feedback = Feedback::new(0.4).unwrap();
    let time = Time::new(0.75 * 60.0 * SAMPLE_RATE / 173.0).unwrap();
    let mut kernel = Delay::new(time, feedback);
    let mut line = vec![0; DELAY_SAMPLES];
    let mut stage = Stage::new();
    stage.set_tempo(173);
    stage.set(5, Norm::ZERO);
    stage.warm_up();
    let [first, second, third, _] = SILENT;
    stage.render([first, second, third, &audio(|_| 0.0, [1.0, 0.0])]);
    let mut blocker = DcBlocker::new();
    let mut largest = 0.0_f32;
    for block in 0..400 {
        let sine = |frame| (0.05 * to_f32(block * BLOCK + frame)).sin() * 0.125;
        let input = audio(sine, [1.0, 0.0]);
        let output = stage.render([first, second, third, &input]).left().to_vec();
        let [left, right] = input.channels();
        let (mut left, mut right) = (left.to_vec(), right.to_vec());
        kernel.process(&mut left, &mut right, &mut line);
        for (repeat, dry) in left.iter_mut().zip(input.channels()[0]) {
            *repeat += dry;
        }
        blocker.process(&mut left, &mut right);
        for (output, expected) in output.iter().zip(&left) {
            largest = largest.max((output - expected).abs());
        }
    }
    assert!(largest < 1e-4, "{largest}");
}

#[test]
fn the_output_rises_at_the_start_and_then_follows_its_level() {
    let input = audio(|_| 0.125, [0.0, 0.0]);
    let mut stage = Stage::new();
    let mut output = Vec::new();
    for _ in 0..40 {
        output.extend(stage.render([&input; TRACKS]).left());
    }
    stage.set(6, Norm::HALF);
    output.extend(stage.render([&input; TRACKS]).left());
    let mut expected: Vec<f32> = (0..output.len())
        .map(|frame| {
            let fall = to_f32(frame.saturating_sub(40 * BLOCK - 1)) / to_f32(BLOCK);
            let rise = (to_f32(frame + 1) / 4096.0).min(1.0);
            0.5 * rise * (1.0 - fall * (1.0 - 0.031_622_8))
        })
        .collect();
    let mut other = expected.clone();
    DcBlocker::new().process(&mut expected, &mut other);
    for (frame, (sample, expected)) in output.iter().zip(&expected).enumerate() {
        assert!(
            (sample - expected).abs() < 1e-5,
            "{frame}: {sample} {expected}"
        );
    }
}

#[test]
fn every_number_of_the_table_is_known_and_no_other() {
    let mut mixer = Mixer::new();
    for number in 0..=u8::MAX {
        let is_known = MIXER
            .parameters()
            .iter()
            .any(|entry| entry.number() == number);
        let result = mixer.apply(MixerChange::new(number, Norm::HALF));
        assert_eq!(result.is_ok(), is_known, "{number}");
        if !is_known {
            assert_eq!(result, Err(MixerError::UnknownParameter));
        }
    }
}

#[test]
fn a_new_mixer_has_the_defaults_of_the_table() {
    let mut plain = Stage::new();
    let mut set = Stage::new();
    for parameter in MIXER.parameters() {
        set.set(parameter.number(), parameter.default_value());
    }
    let input = audio(|frame| (0.1 * to_f32(frame)).sin(), [0.5, 0.5]);
    for _ in 0..200 {
        let expected = plain.render([&input; TRACKS]).left().to_vec();
        assert_eq!(set.render([&input; TRACKS]).left()[..], expected);
    }
}

#[test]
fn both_orders_of_the_effects_give_the_same_bits() {
    let input = audio(|frame| (0.1 * to_f32(frame)).sin(), [0.5, 0.5]);
    let mut whole = Stage::new();
    let events = vave_seq::BlockOutput::new();
    let mut mixer = Mixer::new();
    let mut delay: Box<[i16; DELAY_SAMPLES]> = vec![0; DELAY_SAMPLES].try_into().unwrap();
    let mut reverb: Box<[i16; Reverb::LINE_SAMPLES]> =
        vec![0; Reverb::LINE_SAMPLES].try_into().unwrap();
    let mut output = StereoBlock::SILENT;
    for _ in 0..200 {
        let expected = whole.render([&input; TRACKS]).clone();
        let (sum, delay_send, reverb_send, master) = mixer.split();
        sum.run([&input; TRACKS], &whole.performance);
        reverb_send.run(sum.reverb(), &mut reverb);
        delay_send.run(sum.delay(), &events, &mut delay);
        master.run(
            sum.dry(),
            delay_send.output(),
            reverb_send.output(),
            &mut output,
        );
        assert_eq!(output.left(), expected.left());
        assert_eq!(output.right(), expected.right());
    }
    assert!(
        output
            .left()
            .iter()
            .all(|sample| sample.abs() <= Limiter::CEILING)
    );
}

/// Returns a block whose sides play tones of different heights at the level `level`.
fn different_sides(block: usize, level: f32) -> TrackAudio {
    let mut audio = TrackAudio::SILENT;
    let mut frame = block * BLOCK;
    for (_, mut tick) in audio.ticks_mut() {
        tick.set_sends([0.5, 0.25]);
        let [left, right] = tick.channels();
        for (left, right) in left.iter_mut().zip(right) {
            *left = level * (0.05 * to_f32(frame)).sin();
            *right = level * (0.13 * to_f32(frame)).cos();
            frame += 1;
        }
    }
    audio
}

#[test]
fn a_level_of_an_effect_moves_in_a_straight_line_over_a_block() {
    for number in [3, 5] {
        let (mut plain, mut turned) = (Stage::new(), Stage::new());
        plain.set(0, Norm::ZERO);
        turned.set(0, Norm::ZERO);
        let mut present = 1.0;
        let mut largest = 0.0_f32;
        for block in 0..400 {
            let level = match block {
                100 => Some((Norm::HALF, 0.031_622_8)),
                101 => Some((Norm::ZERO, 0.0)),
                200 => Some((Norm::ONE, 1.0)),
                _ => None,
            };
            let mut end = present;
            if let Some((value, level)) = level {
                turned.set(number, value);
                end = level;
            }
            let input = different_sides(block, 0.25);
            plain.render([&input; TRACKS]);
            turned.render([&input; TRACKS]);
            let outputs = [&mut plain, &mut turned].map(|stage| {
                let (_, delay, reverb, _) = stage.mixer.split();
                if number == 3 {
                    delay.output().clone()
                } else {
                    reverb.output().clone()
                }
            });
            let [plain, turned] = &outputs;
            for (plain, turned) in [
                (plain.left(), turned.left()),
                (plain.right(), turned.right()),
            ] {
                for ((plain, turned), frame) in plain.iter().zip(turned).zip(1..) {
                    let gain = present + (end - present) * to_f32(frame) / to_f32(BLOCK);
                    largest = largest.max(plain.abs());
                    let expected = gain * plain;
                    assert!(
                        (turned - expected).abs() < 1e-5,
                        "{number} {block} {frame}: {turned} {expected}"
                    );
                }
            }
            present = end;
        }
        assert!(largest > 0.05, "{number}: {largest}");
    }
}

#[test]
fn the_reverb_follows_its_decay_and_returns_a_quarter_of_its_echoes() {
    let mut kernel = Reverb::new(Decay::new(0.2).unwrap());
    let mut line = vec![0; Reverb::LINE_SAMPLES];
    let mut stage = Stage::new();
    stage.set(4, Norm::ZERO);
    let mut largest = 0.0_f32;
    for block in 0..400 {
        for (start, value, seconds) in [(100, Norm::ONE, 20.0), (300, Norm::HALF, 2.0)] {
            if block == start {
                stage.set(4, value);
                kernel.set(Decay::new(seconds).unwrap());
            }
        }
        stage.render([&different_sides(block, 0.25); TRACKS]);
        let (sum, _, reverb, _) = stage.mixer.split();
        let input = sum.reverb();
        let (mut left, mut right) = (input.left().to_vec(), input.right().to_vec());
        kernel.process(&mut left, &mut right, &mut line);
        let output = reverb.output();
        let echoes = left.iter().chain(&right);
        for (output, echo) in output.left().iter().chain(output.right()).zip(echoes) {
            largest = largest.max(echo.abs());
            assert!(
                (output - 0.25 * echo).abs() < 1e-4,
                "{block}: {output} {echo}"
            );
        }
    }
    assert!(largest > 0.2, "{largest}");
}

#[test]
fn the_master_adds_the_tracks_and_both_effects_on_each_side() {
    let mut stage = Stage::new();
    stage.set(0, Norm::ZERO);
    stage.warm_up();
    let mut peaks = [0.0_f32; 2];
    let mut blocker = DcBlocker::new();
    for block in 0..200 {
        let output = stage
            .render([&different_sides(block, 0.04); TRACKS])
            .clone();
        let (sum, delay, reverb, _) = stage.mixer.split();
        let inputs = [sum.dry(), delay.output(), reverb.output()];
        let add = |side: fn(&StereoBlock) -> &[f32; BLOCK]| {
            let [dry, delay, reverb] = inputs.map(side);
            array::from_fn(|frame| dry[frame] + delay[frame] + reverb[frame])
        };
        let mut expected: [[f32; BLOCK]; 2] = [add(StereoBlock::left), add(StereoBlock::right)];
        let [left, right] = &mut expected;
        blocker.process(left, right);
        let echoes = [reverb.output().left(), reverb.output().right()];
        for (peak, echoes) in peaks.iter_mut().zip(echoes) {
            *peak = echoes.iter().fold(*peak, |peak, echo| peak.max(echo.abs()));
        }
        for (output, expected) in [output.left(), output.right()].into_iter().zip(&expected) {
            for (sample, expected) in output.iter().zip(expected) {
                assert!(
                    (sample - expected).abs() < 1e-6,
                    "{block}: {sample} {expected}"
                );
            }
        }
    }
    assert!(peaks.iter().all(|peak| *peak > 0.005), "{peaks:?}");
}

#[test]
fn the_level_of_the_mix_acts_ahead_of_the_limiter() {
    let input = audio(|frame| if frame % 2 == 0 { 1.0 } else { -1.0 }, [0.0, 0.0]);
    let mut stage = Stage::new();
    stage.set(6, Norm::HALF);
    stage.warm_up();
    let output = stage.render([&input; TRACKS]);
    for sample in output.left() {
        assert!((sample.abs() - 4.0 * 0.031_622_8).abs() < 1e-4, "{sample}");
    }
}

#[test]
fn an_offset_takes_no_headroom_from_the_mix() {
    let tone = |block: usize, offset: f32| {
        let sine = |frame| (0.01 * to_f32(block * BLOCK + frame)).sin() * 0.7 + offset;
        audio(sine, [0.0, 0.0])
    };
    let play = |offset: f32| {
        let mut stage = Stage::new();
        stage.warm_up();
        let [first, second, third, _] = SILENT;
        let mut last = Vec::new();
        for block in 0..400 {
            let output = stage.render([first, second, third, &tone(block, offset)]);
            if block >= 300 {
                last.extend_from_slice(output.left());
            }
        }
        last
    };
    let (clean, shifted) = (play(0.0), play(0.5));
    assert!(clean.iter().any(|sample| *sample > 0.69));
    for (clean, shifted) in clean.iter().zip(&shifted) {
        assert!((clean - shifted).abs() < 0.001, "{clean} {shifted}");
    }
}
