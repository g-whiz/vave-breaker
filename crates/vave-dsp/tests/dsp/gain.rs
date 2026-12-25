use core::f64::consts::TAU;

use vave_dsp::{FadeOut, Ramp, StereoGain, TICK_FRAMES};

use crate::support::{
    SAMPLE_RATE, decibels, random::Random, spectrum::Spectrum, splits::assert_splits_change_nothing,
};

const TICK: usize = TICK_FRAMES as usize;

/// Multiplies `samples` by a gain that moves from `from` to `to` in one tick.
fn faded(samples: &[f32], from: f32, to: f32) -> Vec<f32> {
    let mut ramp = Ramp::new(from);
    ramp.set_target(to, TICK_FRAMES);
    samples
        .iter()
        .map(|sample| sample * ramp.advance())
        .collect()
}

fn random_block(random: &mut Random) -> [f32; 100] {
    let mut block = [0.0; 100];
    random.fill(&mut block);
    block
}

#[test]
fn each_channel_gets_the_input_times_its_ramp() {
    let mut random = Random::new(5);
    let (input, before) = (random_block(&mut random), random_block(&mut random));
    let mut gain = StereoGain::new(0.2, 0.9);
    gain.set(0.7, 0.0);
    let expected = [faded(&input, 0.2, 0.7), faded(&input, 0.9, 0.0)];

    let (mut left, mut right) = ([9.0; 100], [9.0; 100]);
    gain.clone().render(&input, &mut left, &mut right);
    assert_eq!([&left[..], &right], expected);

    let (mut left, mut right) = (before, before);
    gain.clone().add(&input, &mut left, &mut right);
    for (sum, expected) in [left, right].iter().zip(&expected) {
        for ((sum, before), expected) in sum.iter().zip(before).zip(expected) {
            assert_eq!(sum.to_bits(), (before + expected).to_bits());
        }
    }

    let (mut left, mut right) = (input, input);
    gain.process(&mut left, &mut right);
    assert_eq!([&left[..], &right], expected);
}

#[test]
fn the_gain_of_a_fade_is_the_present_one_of_each_channel() {
    let mut fade = StereoGain::new(0.2, 0.9).fade_out();
    for _ in 0..FadeOut::FRAMES / TICK {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        fade.gain().add(&[1.0; TICK], &mut left, &mut right);
        let present = [left[TICK - 1], right[TICK - 1]];
        assert_eq!([left, right], present.map(|gain| [gain; TICK]));

        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        fade.add(&[1.0; TICK], &mut left, &mut right);
        assert!(left[0] < present[0] && right[0] < present[1]);
        assert!(present[0] - left[0] < 0.02 && present[1] - right[0] < 0.02);
    }
}

#[test]
fn frames_that_only_some_slices_have_stay_as_they_are() {
    let mut gain = StereoGain::new(1.0, 1.0);
    let (mut left, mut right) = ([5.0; 6], [5.0; 9]);
    gain.render(&[1.0; 7], &mut left, &mut right);
    assert_eq!(left, [1.0; 6]);
    assert_eq!(right, [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 5.0, 5.0, 5.0]);

    StereoGain::new(2.0, 3.0).process(&mut left, &mut right);
    assert_eq!(left, [2.0; 6]);
    assert_eq!(right, [3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 5.0, 5.0, 5.0]);
}

#[test]
fn a_split_during_a_change_changes_nothing() {
    assert_splits_change_nothing(|| {
        let mut gain = StereoGain::new(0.0, 1.0);
        gain.set(1.0, 0.3);
        move |left: &mut [f32], right: &mut [f32]| gain.process(left, right)
    });
}

#[test]
fn slices_that_end_during_a_change_get_the_same_gains() {
    let mut random = Random::new(6);
    let (input, before) = (random_block(&mut random), random_block(&mut random));
    let expected = [faded(&input, 0.2, 0.7), faded(&input, 0.9, 0.0)];
    let sums = expected.each_ref().map(|channel| {
        before
            .iter()
            .zip(channel)
            .map(|(a, b)| a + b)
            .collect::<Vec<_>>()
    });
    for length in [1, 2, 3, 5, 7, 13, 31, 33] {
        let mut writing = StereoGain::new(0.2, 0.9);
        writing.set(0.7, 0.0);
        let mut adding = writing;
        let mut written = [[9.0; 100]; 2];
        let mut added = [before; 2];
        for (place, input) in input.chunks(length).enumerate() {
            let range = place * length..place * length + input.len();
            let [left, right] = &mut written;
            writing.render(input, &mut left[range.clone()], &mut right[range.clone()]);
            let [left, right] = &mut added;
            adding.add(input, &mut left[range.clone()], &mut right[range]);
        }
        assert_eq!(written.map(Vec::from), expected, "slices of {length}");
        assert_eq!(added.map(Vec::from), sums, "slices of {length}");
    }
}

/// Fades a constant 1 from the gains of `gain` and returns the left channel.
fn faded_out(gain: &StereoGain) -> Vec<f32> {
    let mut fade = gain.fade_out();
    let mut levels = Vec::new();
    while !fade.is_over() {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        fade.add(&[1.0; TICK], &mut left, &mut right);
        levels.extend(left);
    }
    levels
}

#[test]
fn a_fade_starts_at_the_present_gain_and_falls_to_zero() {
    let mut gain = StereoGain::new(0.0, 1.0);
    gain.set(1.0, 0.0);
    let (mut left, mut right) = ([0.0; TICK / 2], [0.0; TICK / 2]);
    gain.render(&[1.0; TICK / 2], &mut left, &mut right);
    let levels = faded_out(&gain);
    assert_eq!(levels.len(), FadeOut::FRAMES);
    assert!((0.495..0.5).contains(&levels[0]), "{}", levels[0]);
    assert!(levels.is_sorted_by(|one, next| one > next));
    assert_eq!(levels.last(), Some(&0.0));

    let mut fade = gain.fade_out();
    let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
    for _ in 0..FadeOut::FRAMES / TICK {
        fade.add(&[1.0; TICK], &mut left, &mut right);
    }
    assert!(fade.is_over());
    (left, right) = ([3.0; TICK], [4.0; TICK]);
    fade.add(&[1.0; TICK], &mut left, &mut right);
    assert_eq!((left, right), ([3.0; TICK], [4.0; TICK]));
}

/// Returns the power from 500 Hz to 2 kHz of a full-scale sine of 55 Hz that ends at
/// its peak with a fade, relative to that of the sine.
#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn click(fade: &[f32]) -> f64 {
    let levels = [1.0; 2048].iter().chain(fade).chain(&[0.0; 4096]);
    let signal: Vec<f32> = (-2048..2048)
        .zip(levels)
        .map(|(frame, level)| level * (TAU * 55.0 / SAMPLE_RATE * f64::from(frame)).cos() as f32)
        .collect();
    let power = Spectrum::new(&signal).power(500.0..2000.0, &[]);
    0.5 * decibels(power / 0.5)
}

#[test]
fn a_loud_low_tone_clicks_far_less_than_with_a_straight_line() {
    let short: Vec<f32> = (1..=32_u8).map(|n| 1.0 - f32::from(n) / 32.0).collect();
    let [level, short] = [faded_out(&StereoGain::new(1.0, 1.0)), short].map(|fade| click(&fade));
    println!("{level:.1} dB, and {short:.1} dB for a straight line over 32 frames");
    assert!(level < -55.0, "the click has {level} dB");
    assert!(short > -30.0, "the short fade makes only {short} dB");
}

#[test]
fn a_scaled_gain_goes_on_to_its_scaled_target_in_the_same_time() {
    let mut plain = StereoGain::new(0.0, 1.0);
    plain.set(1.0, 0.25);
    let mut scaled = plain;
    let render = |gain: &mut StereoGain, input: f32, frames: usize| {
        let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
        gain.render(&vec![input; frames], &mut left, &mut right);
        (left, right)
    };
    assert_eq!(render(&mut plain, 1.0, 13), render(&mut scaled, 1.0, 13));
    scaled.scale(4.0);
    assert_eq!(render(&mut plain, 4.0, 40), render(&mut scaled, 1.0, 40));
}

#[test]
fn a_fade_that_has_to_end_early_falls_in_the_frames_that_are_left() {
    for (frames, calls) in [
        (0, 1),
        (31, 1),
        (32, 1),
        (95, 2),
        (160, 5),
        (255, 7),
        (256, 8),
        (900, 8),
    ] {
        let mut fade = StereoGain::new(1.0, 1.0).fade_out();
        let mut output = Vec::new();
        for call in 0..calls {
            assert!(!fade.is_over(), "{frames}");
            fade.end_within(frames - (32 * call).min(frames));
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            fade.add(&[1.0; TICK], &mut left, &mut right);
            output.extend(left);
        }
        assert!(fade.is_over(), "{frames}");
        assert!(output.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(output.last().unwrap().abs() < 1e-6);
        let largest = output.windows(2).map(|pair| pair[0] - pair[1]);
        assert!(largest.fold(0.0, f32::max) < 0.15 / f32::from(u8::try_from(calls).unwrap()));
    }
}
