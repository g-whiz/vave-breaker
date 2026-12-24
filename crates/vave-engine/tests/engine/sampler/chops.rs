use vave_dsp::SAMPLE_RATE;
use vave_engine::{Recording, SampleFormat, chops::Chop};
use vave_mod::Norm;

use super::stage::{
    MIDDLE, PLAIN, Stage, TICK, assert_plays, chop, down, noise, number, parts, recording,
    reference, up,
};

/// The frames in which the shortest attack ends.
const ATTACK: usize = 45;

/// The frames before the end of a chop in which it can already fade.
const FADE: usize = 256 + TICK;

#[test]
fn a_note_starts_its_chop_at_the_exact_sample_in_its_recording() {
    let (first, second) = (noise(24), noise(30));
    let recordings = [recording(&first, 12_001, 1), recording(&second, 15_000, 3)];
    let chops = [
        chop(0, 0, 3000),
        chop(1, 0, 3000),
        chop(1, 1, 3000),
        chop(0, 504, 3000),
        chop(1, 505, 12_000),
        chop(1, 11_111, 15_000),
    ];
    for (number, chop) in (0..).zip(&chops) {
        let output = Stage::play(&recordings, &chops, &PLAIN, &[down(0, number)], 700);
        let recording = &recordings[usize::from(chop.recording())];
        let expected = reference(recording, chop.start(), 700);
        assert_plays(&output[ATTACK..700], &expected[ATTACK..]);
    }
}

#[test]
fn a_number_without_a_chop_is_silent_and_one_above_all_chops_is_lost() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let chops = parts(12_001, 5);
    for number in 0..128 {
        let mut stage = Stage::new(&recordings, &chops, &PLAIN);
        stage.press(&[down(0, number)]);
        stage.run(1);
        assert_eq!(stage.dropped, usize::from(number >= 16), "{number}");
        assert_eq!(stage.is_idle(), number >= 5);
    }
}

#[test]
fn a_chop_falls_to_silence_before_its_end_and_frees_its_voice() {
    let data = noise(40);
    let recordings = [recording(&data, 20_000, 1)];
    for speed in [0.5_f32, 1.0, 1.7, 4.0] {
        for (start, length) in [(0, 4000), (777, 4001), (1010, 4032), (3, 5555)] {
            for shift in [0, 1, 31, 100] {
                let recording = Recording::new(
                    SampleFormat::ThreeBit,
                    &data,
                    SAMPLE_RATE * speed,
                    20_000,
                    1,
                );
                let recordings = [recording.unwrap(), recordings[0]];
                let chop = chop(0, start, start + length);
                let mut stage = Stage::new(&recordings, &[chop], &PLAIN);
                stage.press(&[down(shift, 0)]);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    clippy::cast_precision_loss,
                    reason = "a chop has a few thousand frames"
                )]
                let frames = (length as f32 / speed) as usize;
                let end = usize::try_from(shift).unwrap() + frames;
                stage.run(u32::try_from(end + 200).unwrap());
                assert!(stage.is_idle());
                let output = &stage.audio[0];
                let last = output.iter().rposition(|sample| *sample != 0.0).unwrap();
                assert!(last <= end, "{last} {end}");
                assert!(last + TICK + 8 > end, "{last} {end}");
            }
        }
    }
}

#[test]
fn a_chop_keeps_its_level_until_its_fade_begins() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let output = Stage::play(
        &recordings,
        &[chop(0, 700, 4000)],
        &PLAIN,
        &[down(0, 0)],
        3300,
    );
    let expected = reference(&recordings[0], 700, 3300);
    assert_plays(&output[ATTACK..3300 - FADE], &expected[ATTACK..3300 - FADE]);
    let last = &output[3300 - 40..3300];
    assert!(last.iter().all(|sample| sample.abs() < 0.05));
}

#[test]
fn a_chop_never_plays_what_follows_it_even_if_its_pitch_rises() {
    let mut data = vec![0; 192 * 40];
    for block in data.as_chunks_mut::<192>().0.iter_mut().skip(10) {
        block[..2].copy_from_slice(&30_000_i16.to_le_bytes());
    }
    let recordings = [recording(&data, 505 * 40, 1)];
    let rises: [fn(u32) -> f32; 3] = [
        |frame| if frame < 3000 { -12.0 } else { 24.0 },
        |frame| {
            if (frame / 32).is_multiple_of(2) {
                -32.0
            } else {
                32.0
            }
        },
        |frame| f32::from(u16::try_from(frame.min(3200)).unwrap()) / 100.0,
    ];
    for rise in rises {
        for start in (0..3000).step_by(97) {
            let mut stage = Stage::new(&recordings, &[chop(0, start, 5050)], &PLAIN);
            stage.pitch = Some(Box::new(rise));
            stage.press(&[down(0, 0)]);
            stage.run(40_000);
            assert!(stage.is_idle());
            assert!(stage.audio[0].iter().all(|sample| *sample == 0.0));
        }
    }
}

#[test]
fn the_shortest_chop_sounds_at_every_speed() {
    let mut data = vec![0; 192 * 2];
    for block in data.as_chunks_mut::<192>().0 {
        block[..2].copy_from_slice(&30_000_i16.to_le_bytes());
    }
    for (speed, frames) in [(0.5, 512), (1.0, 256), (2.0, 128), (4.0, 64)] {
        let rate = SAMPLE_RATE * speed;
        let recording = Recording::new(SampleFormat::ThreeBit, &data, rate, 1010, 1).unwrap();
        let chops = [chop(0, 0, 256)];
        let output = Stage::play(&[recording], &chops, &PLAIN, &[down(0, 0)], 700);
        let loudest = output.iter().copied().fold(0.0, f32::max);
        println!("{speed}: {}", loudest / (MIDDLE * 30_000.0 / 32_768.0));
        assert!(loudest > 0.01);
        assert!(output[frames..].iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn a_chop_ends_with_its_recording() {
    let data = noise(24);
    let recordings = [recording(&data, 12_000, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 11_000, Chop::MAX_END)], &PLAIN);
    stage.press(&[down(0, 0)]);
    stage.run(890);
    assert!(!stage.is_idle());
    stage.run(1100);
    assert!(stage.is_idle());
    let (sounding, silent) = stage.audio[0].split_at(1000);
    assert!(sounding[600..].iter().any(|sample| *sample != 0.0));
    assert!(silent.iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_changed_chop_sounds_from_the_next_note_on() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let (before, after) = (chop(0, 100, 9000), chop(0, 12_345, 20_000));
    let presses = [down(0, 0), up(5000, 0), down(5100, 0)];
    let mut stage = Stage::new(&recordings, &[before], &PLAIN);
    stage.press(&presses);
    stage.run(1000);
    stage.sampler.chops_mut().set(0, Some(after)).unwrap();
    stage.run(9000);
    let first = Stage::play(&recordings, &[before], &PLAIN, &presses, 9000);
    let second = Stage::play(&recordings, &[after], &PLAIN, &[down(5100, 0)], 9000);
    assert_eq!(stage.audio[0][..5088], first[..5088]);
    let tail = 5100 + 256;
    assert_eq!(stage.audio[0][tail + 1500..], second[tail + 1500..]);
    stage.sampler.chops_mut().set(0, None).unwrap();
    stage.press(&[up(9100, 0), down(9200, 0)]);
    stage.run(9300);
    assert_eq!(stage.dropped, 0);
}

#[test]
fn a_chop_that_is_replaced_during_its_fade_does_not_get_louder() {
    let mut data = vec![0; 192 * 40];
    for block in data.as_chunks_mut::<192>().0 {
        block[..2].copy_from_slice(&30_000_i16.to_le_bytes());
    }
    let recordings = [recording(&data, 505 * 40, 1)];
    let chops = [chop(0, 0, 4000), chop(0, 0, 4000)];
    let quiet = super::stage::Press {
        frame: 3900,
        key: 1,
        note: Some((1, 1)),
    };
    let output = Stage::play(&recordings, &chops, &PLAIN, &[down(0, 0), quiet], 5000);
    assert!(
        output[3700..3990]
            .windows(2)
            .all(|pair| pair[1] < pair[0] + 1e-3)
    );
}

#[test]
fn the_parameters_of_a_chop_keep_moving_until_its_fade() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 0, 9000)], &PLAIN);
    stage.press(&[down(0, 0)]);
    stage.run(1000);
    stage.set(number::PAN, Norm::ZERO);
    stage.run(2000);
    assert!(
        stage.audio[1][1100..2000]
            .iter()
            .all(|sample| sample.abs() < 1e-6)
    );
}
