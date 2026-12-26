use core::f64::consts::TAU;

use vave_dsp::dc_blocker::DcBlocker;

use crate::support::{
    SAMPLE_RATE, decibels, random::Random, response::Response,
    splits::assert_splits_change_nothing, stability::assert_stays_finite,
};

/// Returns the output for a tone of the size 1 on both channels.
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn filtered_tone(hertz: f64, frames: u32) -> Vec<f32> {
    let mut left: Vec<f32> = (0..frames)
        .map(|frame| (TAU * hertz / SAMPLE_RATE * f64::from(frame)).sin() as f32)
        .collect();
    let mut right = left.clone();
    DcBlocker::new().process(&mut left, &mut right);
    assert_eq!(left, right);
    left
}

#[test]
fn the_gain_is_that_of_a_first_order_high_pass_at_5_hz() {
    let mut blocker = DcBlocker::new();
    let response = Response::of(1500, |left, right| blocker.process(left, right));
    response.assert_matches(|hertz| -decibels((5.0 / hertz).hypot(1.0)), 0.01);
    assert!((response.decibels(5.0) + 3.01).abs() < 0.01);
}

#[test]
fn bass_keeps_its_level_and_nearly_its_phase() {
    for (hertz, loss, degrees) in [(30.0, 0.13, 9.6), (40.0, 0.08, 7.3), (60.0, 0.04, 4.9)] {
        let frames = 88_235;
        let output = filtered_tone(hertz, 2 * frames);
        let (mut sine, mut cosine) = (0.0, 0.0);
        for (frame, sample) in (0..).zip(&output).skip(88_235) {
            let (sin, cos) = (TAU * hertz / SAMPLE_RATE * f64::from(frame)).sin_cos();
            sine += f64::from(*sample) * sin;
            cosine += f64::from(*sample) * cos;
        }
        let level = decibels(2.0 / f64::from(frames) * sine.hypot(cosine));
        let phase = cosine.atan2(sine).to_degrees();
        assert!((-loss..0.0).contains(&level), "{hertz}: {level} dB");
        assert!((0.0..degrees).contains(&phase), "{hertz}: {phase} degrees");
    }
}

#[test]
fn an_offset_falls_to_a_hundredth_in_150_ms_on_each_side() {
    let (mut left, mut right) = (vec![0.5; 44_118], vec![-0.25; 44_118]);
    DcBlocker::new().process(&mut left, &mut right);
    assert!((left[0] - 0.5).abs() < 1e-6 && (right[0] + 0.25).abs() < 1e-6);
    assert!(left[6617] < 0.005 && right[6617] > -0.002_5);
    assert!(left[2205] > 0.1 && right[2205] < -0.05);
    assert!(left[44_117].abs() < 5e-5 && right[44_117].abs() < 2.5e-5);
}

#[test]
fn every_split_gives_the_same_bits() {
    assert_splits_change_nothing(|| {
        let mut blocker = DcBlocker::new();
        move |left: &mut [f32], right: &mut [f32]| blocker.process(left, right)
    });
}

#[test]
fn the_frames_that_only_one_slice_has_stay_as_they_are() {
    for is_left_longer in [true, false] {
        let (mut long, mut short) = ([0.5; 40], [-0.25; 20]);
        let mut blocker = DcBlocker::new();
        if is_left_longer {
            blocker.process(&mut long, &mut short);
        } else {
            blocker.process(&mut short, &mut long);
        }
        let (mut expected_long, mut expected_short) = ([0.5; 20], [-0.25; 20]);
        DcBlocker::new().process(&mut expected_long, &mut expected_short);
        assert_eq!(long[..20], expected_long);
        assert_eq!(long[20..], [0.5; 20]);
        assert_eq!(short, expected_short);
    }
}

#[test]
fn the_filter_works_again_in_the_slice_after_a_broken_one_on_either_side() {
    let mut random = Random::new(5);
    for broken in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        1e8,
        -5e4,
    ] {
        for is_left in [true, false] {
            let mut blocker = DcBlocker::new();
            let (mut bad, mut good) = ([0.0; 4], [0.0; 4]);
            bad[0] = broken;
            let (left, right) = if is_left {
                (&mut bad, &mut good)
            } else {
                (&mut good, &mut bad)
            };
            blocker.process(left, right);
            let mut left = [0.0; 128];
            random.fill(&mut left);
            let mut right = left.map(|sample| -sample);
            let (mut expected_left, mut expected_right) = (left, right);
            blocker.process(&mut left, &mut right);
            DcBlocker::new().process(&mut expected_left, &mut expected_right);
            assert_eq!((left, right), (expected_left, expected_right), "{broken}");
        }
    }
}

#[test]
fn an_offset_up_to_the_largest_one_is_removed() {
    for (offset, is_removed) in [(31.0, true), (-31.0, true), (33.0, false), (-33.0, false)] {
        let mut blocker = DcBlocker::new();
        let mut last = [0.0; 2];
        for _ in 0..500 {
            let (mut left, mut right) = ([offset; 128], [offset; 128]);
            blocker.process(&mut left, &mut right);
            last = [left[127], right[127]];
        }
        for last in last {
            assert_eq!(last.abs() < 0.01, is_removed, "{offset}: {last}");
        }
    }
}

#[test]
fn silence_follows_the_end_of_a_sound() {
    let mut blocker = DcBlocker::new();
    blocker.process(&mut vec![0.5; 5000], &mut vec![-0.5; 5000]);
    for _ in 0..700 {
        blocker.process(&mut [0.0; 128], &mut [0.0; 128]);
    }
    let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
    blocker.process(&mut left, &mut right);
    assert!(left.iter().chain(&right).all(|sample| *sample == 0.0));
}

#[test]
fn the_output_stays_finite() {
    let mut blocker = DcBlocker::new();
    assert_stays_finite(|_, left, right| blocker.process(left, right));
}
