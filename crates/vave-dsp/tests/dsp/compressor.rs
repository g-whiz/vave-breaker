use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

#[test]
fn an_attack_keeps_its_range() {
    assert_range(Attack::new, Attack::milliseconds, 1.0, 200.0);
}

#[test]
fn a_knee_keeps_its_range() {
    assert_range(Knee::new, Knee::decibels, 0.0, 24.0);
}

#[test]
fn a_makeup_gain_keeps_its_range() {
    assert_range(Makeup::new, Makeup::decibels, 0.0, 24.0);
}

#[test]
fn a_ratio_keeps_its_range() {
    assert_range(Ratio::new, Ratio::value, 1.0, 20.0);
}

#[test]
fn a_release_keeps_its_range() {
    assert_range(Release::new, Release::milliseconds, 10.0, 2_000.0);
}

#[test]
fn a_threshold_keeps_its_range() {
    assert_range(Threshold::new, Threshold::decibels, -60.0, 0.0);
}

type Setting = (Threshold, Ratio, Knee, Attack, Release, Makeup);

/// Takes the values in the order of the parameters of `Compressor::new`.
fn setting(values: [f32; 6]) -> Setting {
    let [threshold, ratio, knee, attack, release, makeup] = values;
    (
        Threshold::new(threshold).unwrap(),
        Ratio::new(ratio).unwrap(),
        Knee::new(knee).unwrap(),
        Attack::new(attack).unwrap(),
        Release::new(release).unwrap(),
        Makeup::new(makeup).unwrap(),
    )
}

fn compressor(values: [f32; 6]) -> Compressor {
    let (threshold, ratio, knee, attack, release, makeup) = setting(values);
    Compressor::new(threshold, ratio, knee, attack, release, makeup)
}

fn set(kernel: &mut Compressor, values: [f32; 6]) {
    let (threshold, ratio, knee, attack, release, makeup) = setting(values);
    kernel.set(threshold, ratio, knee, attack, release, makeup);
}

/// Feeds `frames` frames of the constant `level` on both channels and returns
/// the gain of each frame in decibels.
fn gains(kernel: &mut Compressor, level: f32, frames: usize) -> Vec<f64> {
    let (mut left, mut right) = (vec![level; frames], vec![-level; frames]);
    kernel.process(&mut left, &mut right);
    left.into_iter()
        .zip(right)
        .map(|(left, right)| {
            assert_eq!(left.to_bits(), (-right).to_bits());
            decibels(f64::from(left) / f64::from(level))
        })
        .collect()
}

#[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
fn amplitude(level: f32) -> f32 {
    10.0_f64.powf(f64::from(level) / 20.0) as f32
}

/// The output level of the soft knee, as the three cases of the static curve.
fn static_curve(input: f64, threshold: f64, ratio: f64, knee: f64) -> f64 {
    let over = input - threshold;
    if 2.0 * over < -knee {
        input
    } else if 2.0 * over.abs() <= knee && knee > 0.0 {
        input + (1.0 / ratio - 1.0) * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        threshold + over / ratio
    }
}

#[test]
fn constant_inputs_follow_the_static_curve() {
    let mut largest = 0.0_f64;
    for threshold in [-60.0, -30.0, -12.5, 0.0] {
        for ratio in [1.0, 2.0, 4.0, 20.0] {
            for knee in [0.0, 0.5, 12.0, 24.0] {
                for step in 0..=20_u8 {
                    let level = -60.0 + 3.0 * f32::from(step);
                    let mut kernel = compressor([threshold, ratio, knee, 1.0, 100.0, 6.0]);
                    let gain = gains(&mut kernel, amplitude(level), 1024)[1023];
                    let [input, threshold, ratio, knee] =
                        [level, threshold, ratio, knee].map(f64::from);
                    let expected = static_curve(input, threshold, ratio, knee) + 6.0;
                    let error = (input + gain - expected).abs();
                    largest = largest.max(error);
                    assert!(
                        error < 0.1,
                        "{input} dB gives {} dB instead of {expected} dB",
                        input + gain
                    );
                }
            }
        }
    }
    println!("the largest error is {largest:.5} dB");
}

#[test]
fn the_slowest_release_ends_on_the_static_curve() {
    let mut kernel = compressor([-60.0, 20.0, 0.0, 1.0, 2000.0, 0.0]);
    gains(&mut kernel, 1.0, 4096);
    let gain = gains(&mut kernel, amplitude(-50.0), 1_200_000)[1_199_999];
    assert!((gain + 9.5).abs() < 0.1, "the gain is {gain} dB");
}

/// Returns the frame, with a fraction, at which `progress` reaches `share`.
fn crossing(progress: &[f64], share: f64) -> f64 {
    let place = progress.iter().position(|value| *value >= share).unwrap();
    let before = if place == 0 { 0.0 } else { progress[place - 1] };
    f64::from(u32::try_from(place).unwrap()) + (share - before) / (progress[place] - before)
}

/// Checks the time that the gain takes for a change, where `kernel` gets the
/// level `from` until its gain rests and then the level `to`.
///
/// The change starts at each place within a group of 8 frames. The time constant
/// is the time in which the remaining way shrinks to 1/e of itself. The whole
/// change to 63% also holds the wait for the next group.
fn assert_time(values: [f32; 6], from: f32, to: f32, milliseconds: f32) {
    let expected = f64::from(milliseconds) * SAMPLE_RATE / 1000.0;
    for offset in 0..8 {
        let mut kernel = compressor(values);
        let start = *gains(&mut kernel, amplitude(from), 80_000 + offset)
            .last()
            .unwrap();
        let settled = gains(&mut kernel.clone(), amplitude(to), 1_000_000);
        let way = settled.last().unwrap() - start;
        let progress: Vec<f64> = settled.iter().map(|gain| (gain - start) / way).collect();
        let share = 1.0 - (-1.0_f64).exp();
        let constant = crossing(&progress, 1.0 - 0.8 * (1.0 - share)) - crossing(&progress, 0.2);
        let whole = crossing(&progress, share);
        println!(
            "{milliseconds} ms, offset {offset}: constant {:+.2}%, whole {:+.2}%",
            100.0 * (constant / expected - 1.0),
            100.0 * (whole / expected - 1.0)
        );
        assert!(
            (constant / expected - 1.0).abs() < 0.05,
            "{milliseconds} ms take {constant} frames instead of {expected}"
        );
        assert!(
            whole > 0.95 * expected && whole < 1.05 * expected + 7.0,
            "{milliseconds} ms take {whole} frames instead of {expected}"
        );
    }
}

#[test]
fn an_attack_takes_its_time() {
    for attack in [1.0, 5.0, 30.0, 200.0] {
        let values = [-40.0, 4.0, 6.0, attack, 10.0, 0.0];
        assert_time(values, -60.0, 0.0, attack);
    }
}

#[test]
fn a_release_takes_its_time() {
    for release in [10.0, 100.0, 2000.0] {
        let values = [-40.0, 4.0, 6.0, 1.0, release, 0.0];
        assert_time(values, 0.0, -60.0, release);
    }
}

#[test]
fn both_channels_share_the_gain_of_the_louder_one() {
    let mut kernel = compressor([-20.0, 20.0, 0.0, 1.0, 100.0, 0.0]);
    let (mut left, mut right) = ([0.01; 1024], [1.0; 1024]);
    kernel.process(&mut left, &mut right);
    assert!((decibels(f64::from(right[1023])) + 19.0).abs() < 0.1);
    assert!((left[1023] - 0.01 * right[1023]).abs() < 1e-7);
}

#[test]
fn a_single_peak_is_found_at_every_place() {
    for place in 0..16 {
        let mut kernel = compressor([-20.0, 20.0, 0.0, 1.0, 100.0, 0.0]);
        let (mut left, mut right) = ([0.01; 32], [0.01; 32]);
        left[place] = 1.0;
        kernel.process(&mut left, &mut right);
        assert!(right[31] < 0.0098, "a peak at {place} gives {}", right[31]);
    }
}

#[test]
fn new_parameters_set_in_without_a_jump() {
    let mut kernel = compressor([0.0, 1.0, 0.0, 1.0, 10.0, 0.0]);
    let mut before = *gains(&mut kernel, 0.5, 100).last().unwrap();
    for values in [
        [0.0, 1.0, 0.0, 1.0, 10.0, 24.0],
        [-40.0, 20.0, 0.0, 30.0, 10.0, 24.0],
        [0.0, 1.0, 24.0, 1.0, 30.0, 0.0],
    ] {
        set(&mut kernel, values);
        for gain in gains(&mut kernel, 0.5, 20_000) {
            assert!(
                (gain - before).abs() < 1.5,
                "the gain jumps from {before} dB to {gain} dB"
            );
            before = gain;
        }
    }
}

fn random_values(random: &mut Random) -> [f32; 6] {
    [
        random.between(-60.0, 0.0),
        random.between(1.0, 20.0),
        random.between(0.0, 24.0),
        random.between(1.0, 200.0),
        random.between(10.0, 2000.0),
        random.between(0.0, 24.0),
    ]
}

/// Computes the output of a compressor with 64 bits, frame by frame from its description.
/// `values` returns the parameters of each tick.
fn model(input: &[[f32; 2]], values: impl Fn(usize) -> [f32; 6]) -> Vec<[f64; 2]> {
    const GROUPS_PER_MILLISECOND: f64 = SAMPLE_RATE / 8000.0;
    let (mut peak, mut reduction) = (0.0_f64, 0.0_f64);
    let mut makeup = f64::from(values(0)[5]);
    let mut from = 10.0_f64.powf(makeup / 20.0);
    let mut to = from;
    let frames = input.iter().enumerate();
    frames
        .map(|(frame, input)| {
            let input = input.map(f64::from);
            peak = peak.max(input[0].abs()).max(input[1].abs());
            if frame.is_multiple_of(8) {
                let [threshold, ratio, knee, attack, release, goal] =
                    values(frame / 32).map(f64::from);
                let left = u32::try_from(4 - frame / 8 % 4).unwrap();
                makeup += (goal - makeup) / f64::from(left);
                let level = 20.0 * peak.max(1e-30).log10();
                let goal = level - static_curve(level, threshold, ratio, knee);
                let time = if goal > reduction { attack } else { release };
                reduction += (goal - reduction) / (time * GROUPS_PER_MILLISECOND + 0.5);
                (from, to) = (to, 10.0_f64.powf((makeup - reduction) / 20.0));
                peak = 0.0;
            }
            let step = f64::from(u32::try_from(frame % 8 + 1).unwrap()) / 8.0;
            input.map(|sample| sample * (from + (to - from) * step))
        })
        .collect()
}

#[test]
fn a_compressor_follows_its_model_while_its_parameters_move() {
    const TICKS: usize = 40_000;
    let mut random = Random::new(0xc0de);
    let settings: Vec<_> = (0..=TICKS / 50)
        .map(|_| random_values(&mut random))
        .collect();
    let values = |tick: usize| settings[tick / 50];
    let mut kernel = compressor(values(0));
    let (mut left, mut right) = (vec![0.0; 32 * TICKS], vec![0.0; 32 * TICKS]);
    random.fill(&mut left);
    random.fill(&mut right);
    for (left, right) in left.chunks_mut(640).zip(right.chunks_mut(640)) {
        let loudness = amplitude(random.between(-60.0, 0.0));
        left.iter_mut()
            .chain(right)
            .for_each(|sample| *sample *= loudness);
    }
    let input: Vec<_> = left
        .iter()
        .zip(&right)
        .map(|(left, right)| [*left, *right])
        .collect();
    let ticks = left.chunks_mut(32).zip(right.chunks_mut(32));
    for (tick, (left, right)) in ticks.enumerate() {
        set(&mut kernel, values(tick));
        kernel.process(left, right);
    }
    let mut largest = 0.0_f64;
    for ((left, right), expected) in left.iter().zip(&right).zip(model(&input, values)) {
        for (output, expected) in [left, right].into_iter().zip(expected) {
            largest = largest.max((f64::from(*output) - expected).abs());
        }
    }
    println!("the largest error is {largest:e}");
    assert!(largest < 2e-5, "{largest:e}");
}

#[test]
fn a_compressor_starts_with_the_reduction_of_the_first_samples() {
    let values = [-40.0, 4.0, 0.0, 200.0, 2000.0, 24.0];
    for (level, expected) in [(0.0, -6.0), (-20.0, 9.0), (-50.0, 24.0)] {
        for is_left in [false, true] {
            let mut kernel = compressor(values);
            let (mut hit, other) = ([0.0; 32], [0.0; 32]);
            hit[31] = -amplitude(level);
            if is_left {
                kernel.start_from(&hit, &other);
            } else {
                kernel.start_from(&other, &hit);
            }
            for gain in gains(&mut kernel, amplitude(level), 1000) {
                assert!((gain - expected).abs() < 0.01, "{gain} and not {expected}");
            }
        }
    }
}

#[test]
fn a_compressor_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut kernel = compressor([-40.0, 4.0, 6.0, 1.0, 10.0, 0.0]);
        set(&mut kernel, [-30.0, 8.0, 12.0, 2.0, 20.0, 12.0]);
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn a_compressor_stays_finite_and_falls_silent() {
    let mut kernel = compressor([-40.0, 4.0, 6.0, 1.0, 10.0, 0.0]);
    assert_stays_finite(|random, left, right| {
        set(&mut kernel, random_values(random));
        kernel.process(left, right);
        assert!(left.iter().chain(&*right).all(|sample| sample.abs() < 16.0));
    });
    assert_falls_to(0.0, 1, |left, right| kernel.process(left, right));
}

#[test]
fn a_compressor_recovers_after_an_extreme_input() {
    let mut kernel = compressor([-40.0, 4.0, 6.0, 1.0, 10.0, 0.0]);
    gains(&mut kernel, 1e30, 1000);
    let gain = *gains(&mut kernel, 0.001, 20_000).last().unwrap();
    assert!(gain.abs() < 0.01, "the gain is {gain} dB");
}

#[test]
fn the_state_of_a_compressor_is_small() {
    assert!(size_of::<Compressor>() <= 64);
}
