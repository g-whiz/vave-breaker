use vave_dsp::{
    SAMPLE_RATE,
    decoder::Speed,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    three_bit::Decoder,
};
use vave_engine::{Recording, SampleFormat, chops::Chop};

use super::stage::{MIDDLE, PLAIN, Stage, TICK, chop, down, noise, recording};

/// The gains of a fade at the ends of its parts, from the first one on.
const FADE: [f32; 8] = [
    0.961_939_8,
    0.853_553_4,
    0.691_341_7,
    0.5,
    0.308_658_3,
    0.146_446_6,
    0.038_060_2,
    0.0,
];

/// Asserts that a chop from the start of `recording` on, which starts at frame `start`, sounds
/// as `ticks` say. Each of them is the speed in a tick and the gain at its end.
#[track_caller]
fn assert_ends_as(stage: &Stage<'_>, start: usize, ticks: &[(f32, f32)]) {
    let mut decoder = Decoder::new(Speed::MIN);
    decoder.start_at(0);
    let mut envelope = Envelope::new(Attack::MIN, Decay::MIN, Sustain::MAX, Release::MIN);
    envelope.start();
    let mut gain = 1.0;
    for (tick, (speed, end)) in ticks.iter().enumerate() {
        decoder.set(Speed::new(*speed).unwrap());
        let mut samples = [0.0; TICK];
        let sounding = &mut samples[if tick == 0 { start } else { 0 }..];
        stage.recordings[0]
            .render_three_bit(&mut decoder, sounding)
            .unwrap();
        envelope.process(sounding);
        let step = (end - gain) / 32.0;
        for (place, sample) in samples.iter().enumerate() {
            gain += step;
            let frame = tick * TICK + place;
            let output = stage.audio[0][frame];
            let expected = MIDDLE * gain * sample;
            assert!(
                (output - expected).abs() < 1e-4,
                "{frame}: {output} is not {expected}"
            );
        }
        gain = *end;
    }
    let rest = &stage.audio[0][ticks.len() * TICK..];
    assert!(rest.iter().all(|sample| *sample == 0.0));
}

/// Returns a stage that plays the first `samples` samples at `speed` from frame `start` on.
fn play(data: &[u8], samples: u32, speed: f32, start: u32) -> Stage<'_> {
    let rate = SAMPLE_RATE * speed;
    let recording = Recording::new(SampleFormat::ThreeBit, data, rate, 5050, 1).unwrap();
    let mut stage = Stage::new(&[recording], &[chop(0, 0, samples)], &PLAIN);
    stage.press(&[down(start, 0)]);
    stage
}

#[test]
fn the_end_of_a_chop_is_exact_to_a_sample_while_its_pitch_moves() {
    let data = noise(10);
    let rises: [fn(u32) -> f32; 3] = [
        |frame| if frame < 2900 { 0.0 } else { 24.0 },
        |frame| {
            if (frame / 32).is_multiple_of(3) {
                -5.0
            } else {
                19.0
            }
        },
        |frame| f32::from(u16::try_from(frame.min(3000)).unwrap()) / 200.0,
    ];
    let play = |recording, end, rise| {
        let mut stage = Stage::new(&[recording], &[chop(0, 100, end)], &PLAIN);
        stage.pitch = Some(Box::new(rise));
        stage.press(&[down(7, 0)]);
        stage.run(5000);
        assert!(stage.is_idle());
        stage.audio
    };
    let mut differences = 0;
    for rise in rises {
        for end in 3101..3140 {
            let blocks = usize::try_from(end).unwrap().div_ceil(505);
            let shorter = recording(&data[..192 * blocks], end, 1);
            let of_recording = play(shorter, Chop::MAX_END, rise);
            let of_chop = play(recording(&data, 5050, 1), end, rise);
            assert_eq!(of_chop, of_recording, "{end}");
            let sooner = play(recording(&data, 5050, 1), end - 1, rise);
            differences += usize::from(sooner != of_chop);
        }
    }
    assert!(differences > 30, "{differences}");
}

/// Code 0 of a block belongs to its second sample, so the header stays as it is.
#[test]
fn what_follows_the_end_of_a_chop_changes_no_bit() {
    let first = noise(10);
    for end in [1011, 1100, 1514, 1515, 1516, 2020] {
        let mut second = first.clone();
        for sample in end..5050 {
            let (block, place) = (sample / 505, sample % 505);
            if place > 0 {
                let bit = 3 * (place - 1) + 2;
                second[192 * block + 3 + bit / 8] ^= 1 << (bit % 8);
            }
        }
        for semitones in [-12.0_f32, 0.0, 17.0] {
            let play = |data| {
                let end = u32::try_from(end).unwrap();
                let mut stage = Stage::new(&[recording(data, 5050, 1)], &[chop(0, 3, end)], &PLAIN);
                stage.pitch = Some(Box::new(move |frame| {
                    if (frame / 32).is_multiple_of(5) {
                        semitones
                    } else {
                        0.0
                    }
                }));
                stage.press(&[down(11, 0)]);
                stage.run(4096);
                stage.audio
            };
            assert_eq!(play(&first), play(&second), "{end} {semitones}");
        }
    }
}

#[test]
fn the_fade_begins_so_late_that_it_ends_with_the_chop() {
    let data = noise(10);
    let mut stage = play(&data, 257, 1.0, 31);
    stage.run(512);
    let mut ticks = vec![(1.0, 1.0)];
    ticks.extend(FADE.map(|gain| (1.0, gain)));
    assert_ends_as(&stage, 31, &ticks);

    let mut stage = play(&data, 256, 1.0, 31);
    stage.run(256);
    assert!(stage.is_idle());
    stage.run(512);
    assert_ends_as(&stage, 31, &FADE.map(|gain| (1.0, gain)));
}

/// One sample more leaves one frame more in the first tick, which is enough for another tick.
#[test]
fn a_chop_that_is_shorter_than_its_fade_skips_points_of_the_curve() {
    let data = noise(10);
    let mut stage = play(&data, 256, 4.0, 31);
    stage.run(256);
    assert_ends_as(&stage, 31, &[(4.0, FADE[3]), (4.0, 0.0)]);
    let mut stage = play(&data, 257, 4.0, 31);
    stage.run(256);
    assert_ends_as(&stage, 31, &[(4.0, FADE[2]), (4.0, FADE[5]), (4.0, 0.0)]);
}

#[test]
fn a_chop_frees_its_voice_in_the_tick_in_which_its_fade_ends() {
    let data = noise(10);
    let mut stage = play(&data, 280, 1.0, 0);
    stage.run(256);
    assert!(stage.is_idle());
    let ticks = FADE.map(|gain| (1.0, gain));
    stage.run(512);
    assert_ends_as(&stage, 0, &ticks);
}

/// The fade begins at once and has 256 frames. It ends 31 samples before the chop, which a
/// rise can catch up.
#[test]
fn a_rise_of_the_pitch_may_use_up_the_samples_in_the_rest_of_the_fade() {
    let data = noise(10);
    for (jump, rest) in [(4_u8, 158.0), (7, 62.0)] {
        let mut stage = play(&data, 287, 1.0, 0);
        let first = u32::from(jump) * 32;
        stage.pitch = Some(Box::new(
            move |frame| {
                if frame < first { 0.0 } else { 24.0 }
            },
        ));
        stage.run(512);
        let limited = rest / (256.0 - f32::from(jump) * 32.0);
        let speeds = (0..8).map(|tick| if tick < jump { 1.0 } else { limited });
        let ticks: Vec<_> = speeds.zip(FADE).collect();
        assert_ends_as(&stage, 0, &ticks);
    }
}
