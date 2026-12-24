use vave_dsp::{FadeOut, SAMPLE_RATE, StereoGain, TICK_FRAMES};
use vave_engine::{Recording, SampleFormat, chops::Chop};
use vave_mod::Norm;

use super::stage::{
    MIDDLE, PLAIN, Press, Stage, TICK, assert_plays, chop, down, noise, number, recording,
    reference, up,
};

const FADE: u32 = 256;

/// Returns chops that start at the sixteenths of 12,001 samples and end with them.
fn whole() -> Vec<Chop> {
    (0..16)
        .map(|number| chop(0, 12_001 * number / 16, 12_001))
        .collect()
}

#[test]
fn a_note_sounds_the_same_from_any_frame_on() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let chops = whole();
    let first = Stage::play(
        &recordings,
        &chops,
        &PLAIN,
        &[down(0, 5), up(1000, 5)],
        4000,
    );
    for shift in 1..256 {
        let presses = [down(shift, 5), up(1000 + shift, 5)];
        let output = Stage::play(&recordings, &chops, &PLAIN, &presses, 4000);
        let shift = usize::try_from(shift).unwrap();
        assert!(output[..shift].iter().all(|sample| *sample == 0.0));
        assert_eq!(output[shift..4000], first[..4000 - shift], "{shift}");
    }
}

#[test]
fn a_replaced_chop_fades_out_beside_the_new_one() {
    assert_eq!(usize::try_from(FADE), Ok(FadeOut::FRAMES));
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let chops = whole();
    let old = Stage::play(&recordings, &chops, &PLAIN, &[down(0, 2)], 4000);
    for start in [1000, 1007, 1023, 1024] {
        let new = Stage::play(&recordings, &chops, &PLAIN, &[down(start, 9)], 4000);
        let output = Stage::play(
            &recordings,
            &chops,
            &PLAIN,
            &[down(0, 2), down(start, 9)],
            4000,
        );
        let tick = usize::try_from(start).unwrap() / TICK * TICK;
        assert_eq!(output[..tick], old[..tick]);

        let samples = reference(&recordings[0], 12_001 * 2 / 16, 4000);
        let mut fade = StereoGain::new(MIDDLE, MIDDLE).fade_out();
        for first in (tick..tick + 2 * FadeOut::FRAMES).step_by(TICK) {
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            let input = samples[first..first + TICK].try_into().unwrap();
            fade.add(input, &mut left, &mut right);
            for (place, tail) in left.into_iter().enumerate() {
                let sample = output[first + place];
                let expected = new[first + place] + tail;
                assert!((sample - expected).abs() < 1e-6, "{start} {first} {place}");
            }
        }
        assert_eq!(
            output[tick + FadeOut::FRAMES..],
            new[tick + FadeOut::FRAMES..]
        );
    }
}

#[test]
fn a_chop_is_kept_until_it_is_one_fade_old() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let chops = whole();
    let alone = Stage::play(&recordings, &chops, &PLAIN, &[down(7, 2)], 2000);
    for (second, dropped) in [(7, 1), (8, 1), (7 + FADE - 1, 1), (7 + FADE, 0)] {
        let mut stage = Stage::new(&recordings, &chops, &PLAIN);
        stage.press(&[down(7, 2), down(second, 9)]);
        stage.run(2000);
        assert_eq!(stage.dropped, dropped, "{second}");
        assert_eq!(stage.audio[0] == alone, dropped == 1, "{second}");
    }
}

#[test]
fn a_repeat_of_the_same_number_ends_the_sounding_chop_even_if_it_starts_none() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let repeat = |number, level| Press {
        frame: 100,
        key: 20,
        note: Some((number, level)),
    };
    let play = |presses: &[Press]| {
        let mut stage = Stage::new(&recordings, &whole(), &PLAIN);
        stage.press(presses);
        stage.run(4000);
        (stage.dropped, stage.audio)
    };
    let (_, alone) = play(&[down(0, 5)]);
    let (_, released) = play(&[down(0, 5), up(100, 5)]);
    assert_ne!(alone, released);
    assert_eq!(play(&[down(0, 5), repeat(5, 128)]), (1, released.clone()));
    assert_eq!(play(&[down(0, 5), repeat(5, 0)]), (0, released));
    assert_eq!(play(&[down(0, 5), repeat(6, 128)]), (1, alone.clone()));
    assert_eq!(play(&[down(0, 5), repeat(6, 0)]), (0, alone));
}

#[test]
fn a_note_without_a_recording_leaves_the_sounding_chop_alone() {
    let data = noise(24);
    let four_bit = Recording::new(SampleFormat::FourBit, &[0; 256], SAMPLE_RATE, 505, 1).unwrap();
    let recordings = [recording(&data, 12_001, 1), four_bit];
    let chops = whole();
    let alone = Stage::play(&recordings, &chops, &PLAIN, &[down(0, 2)], 4000);
    let late = chop(0, 12_001, 13_000);
    for (other, dropped) in [
        (None, 0),
        (Some(chop(1, 0, 505)), 1),
        (Some(chop(2, 0, 505)), 1),
        (Some(late), 1),
    ] {
        let mut stage = Stage::new(&recordings, &chops, &PLAIN);
        stage.sampler.chops_mut().set(9, other).unwrap();
        stage.press(&[down(0, 2), down(1100, 9)]);
        stage.run(4000);
        assert_eq!(stage.dropped, dropped, "{other:?}");
        assert_eq!(stage.audio[0], alone);
        assert_eq!(stage.silent_recordings(), 0);
    }
}

#[test]
fn a_note_at_level_0_that_could_not_play_anyway_is_not_lost() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    for (number, level, dropped) in [(9, 0, 0), (9, 1, 1), (16, 0, 0), (16, 1, 1), (127, 0, 0)] {
        let mut stage = Stage::new(&recordings, &whole(), &PLAIN);
        let missing = Some(chop(1, 0, 505));
        stage.sampler.chops_mut().set(9, missing).unwrap();
        stage.press(&[Press {
            frame: 0,
            key: 1,
            note: Some((number, level)),
        }]);
        stage.run(100);
        assert_eq!(stage.dropped, dropped, "{number} {level}");
        assert!(stage.is_idle());
    }
}

#[test]
fn a_released_chop_falls_to_silence_and_frees_its_voice() {
    let data = noise(48);
    let recordings = [recording(&data, 24_000, 1)];
    let mut stage = Stage::new(&recordings, &[chop(0, 1500, 24_000)], &PLAIN);
    stage.press(&[down(0, 0), up(1003, 0)]);
    stage.run(1004);
    assert!(!stage.is_idle());
    stage.run(6000);
    assert!(stage.is_idle());
    let expected = reference(&recordings[0], 1500, 6000);
    let output = &stage.audio[0];
    assert_plays(&output[45..1003], &expected[45..1003]);
    let released = output.iter().zip(&expected).skip(1003);
    let shares = released
        .filter(|(_, expected)| expected.abs() > 0.05)
        .map(|(output, expected)| output / (MIDDLE * expected));
    let shares: Vec<f32> = shares.collect();
    assert!(shares[0] > 0.99 && shares[0] < 1.0);
    assert!(shares.windows(2).all(|pair| pair[1] < pair[0] + 1e-4));
    assert!(output[1003 + 3000..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_note_that_ends_in_the_tick_of_its_start_is_released() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &whole(), &PLAIN);
    stage.press(&[down(3, 1), up(9, 1)]);
    stage.run(4000);
    assert!(stage.is_idle());
    assert!(stage.audio[0][3..32].iter().any(|sample| *sample != 0.0));
}

#[test]
fn the_level_and_the_pan_of_a_chop_set_its_gains() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let press = |level| Press {
        frame: 0,
        key: 1,
        note: Some((1, level)),
    };
    let loud = Stage::play(&recordings, &whole(), &PLAIN, &[press(128)], 500);
    let quiet = Stage::play(&recordings, &whole(), &PLAIN, &[press(64)], 500);
    for (loud, quiet) in loud.iter().zip(quiet) {
        assert!((loud * 0.25 - quiet).abs() < 1e-6);
    }
    let silent = Stage::play(&recordings, &whole(), &PLAIN, &[press(0)], 500);
    assert!(silent.iter().all(|sample| *sample == 0.0));

    let mut settings = PLAIN.to_vec();
    settings.push((number::PAN, Norm::ZERO));
    let mut stage = Stage::new(&recordings, &whole(), &settings);
    stage.press(&[press(128)]);
    stage.run(500);
    let [left, right] = &stage.audio;
    for ((left, right), middle) in left.iter().zip(right).zip(loud) {
        assert!((MIDDLE * left - middle).abs() < 1e-5 && right.abs() < 1e-6);
    }
}

#[test]
fn a_recording_that_is_gone_before_its_tick_is_silent_and_counted() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &whole(), &PLAIN);
    stage.loses_recordings = true;
    stage.press(&[down(0, 1)]);
    stage.run(1000);
    assert!(stage.is_idle());
    assert_eq!(stage.dropped, 0);
    assert_eq!(stage.silent_recordings(), 1);
    assert!(stage.audio[0].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_chop_whose_recording_disappears_falls_silent_and_is_not_counted() {
    let data = noise(24);
    let recordings = [recording(&data, 12_001, 1)];
    let mut stage = Stage::new(&recordings, &whole(), &PLAIN);
    stage.press(&[down(0, 1)]);
    stage.run(1000);
    stage.recordings.clear();
    stage.run(2000);
    assert!(stage.is_idle());
    assert_eq!(stage.silent_recordings(), 0);
    assert!(stage.audio[0][1024..].iter().all(|sample| *sample == 0.0));
    assert_eq!(usize::from(TICK_FRAMES), TICK);
}
