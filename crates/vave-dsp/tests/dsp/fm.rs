use core::f64::consts::{PI, TAU};

use vave_dsp::{
    Frequency,
    fm::{Feedback, FmPair, Index, Ratio},
};

use crate::support::{
    SAMPLE_RATE, decibels, random::Random, range::assert_range, spectrum::amplitude,
    splits::assert_splits_change_nothing, stability::assert_stays_finite,
};

fn frequency(hertz: f32) -> Frequency {
    Frequency::new(hertz).unwrap()
}

fn ratio(value: f32) -> Ratio {
    Ratio::new(value).unwrap()
}

fn index(radians: f32) -> Index {
    Index::new(radians).unwrap()
}

fn feedback(radians: f32) -> Feedback {
    Feedback::new(radians).unwrap()
}

/// The Bessel function of the first kind, from its integral over half a turn.
fn bessel(order: i32, x: f64) -> f64 {
    (0..1000)
        .map(|step| {
            let angle = PI * (f64::from(step) + 0.5) / 1000.0;
            (f64::from(order) * angle - x * angle.sin()).cos() / 1000.0
        })
        .sum()
}

/// Returns the amplitude of a sideband for a ratio of 0.125.
fn level(signal: &[f32], carrier: f64, sideband: i32) -> f64 {
    amplitude(signal, carrier * (1.0 + 0.125 * f64::from(sideband)))
}

#[test]
fn a_feedback_keeps_its_range() {
    assert_range(Feedback::new, Feedback::radians, 0.0, 1.0);
}

#[test]
fn an_index_keeps_its_range() {
    assert_range(Index::new, Index::radians, 0.0, 10.0);
}

#[test]
fn a_ratio_keeps_its_range() {
    assert_range(Ratio::new, Ratio::value, 0.125, 16.0);
}

#[test]
fn the_sidebands_follow_the_bessel_functions() {
    for depth in [0.5, 2.0, 5.0] {
        let mut signal = vec![0.0; 16_384];
        FmPair::new(frequency(5000.0), ratio(0.125), index(depth), feedback(0.0))
            .render(&mut signal);
        for sideband in -5..=5 {
            let expected = bessel(sideband, f64::from(depth)).abs();
            if decibels(expected) <= -60.0 {
                continue;
            }
            let error = decibels(level(&signal, 5000.0, sideband) / expected);
            assert!(
                error.abs() <= 0.1,
                "index {depth}, sideband {sideband}: off by {error} dB"
            );
        }
    }
}

#[test]
fn feedback_gives_the_modulator_the_overtones_of_its_equation() {
    for depth in [0.5, 0.8] {
        let mut signal = vec![0.0; 16_384];
        FmPair::new(
            frequency(1000.0),
            ratio(0.125),
            index(0.01),
            feedback(depth),
        )
        .render(&mut signal);
        for sideband in 1..=3 {
            let order = f64::from(sideband);
            let expected =
                0.01 * bessel(sideband, order * f64::from(depth)) / (order * f64::from(depth));
            let error = decibels(level(&signal, 1000.0, sideband) / expected);
            assert!(
                error.abs() <= 0.2,
                "feedback {depth}, overtone {sideband}: off by {error} dB"
            );
        }
    }
}

#[test]
fn pitch_modulation_at_audio_rate_keeps_the_phase() {
    let mut random = Random::new(0xf0);
    let mut pair = FmPair::new(frequency(1.0), ratio(1.0), index(0.0), feedback(0.0));
    let mut turn = 0.0;
    for place in 0..8192 {
        let hertz = random.between(1.0, 20_000.0);
        let mut sample = [0.0];
        pair.set(
            frequency(hertz),
            ratio(random.between(0.125, 16.0)),
            index(0.0),
            feedback(0.0),
        );
        pair.render(&mut sample);
        let error = f64::from(sample[0]) - (TAU * turn).sin();
        assert!(error.abs() < 0.001, "sample {place} is off by {error}");
        turn = (turn + f64::from(hertz) / SAMPLE_RATE).fract();
    }
}

#[test]
fn the_modulator_runs_at_20000_hz_at_most() {
    let render = |ratio| {
        let mut pair = FmPair::new(frequency(10_000.0), ratio, index(2.0), feedback(0.5));
        let mut samples = [0.0; 1000];
        pair.render(&mut samples);
        samples.map(f32::to_bits)
    };
    assert_eq!(render(ratio(16.0)), render(ratio(2.0)));
    assert_ne!(render(ratio(2.0)), render(ratio(1.9)));
}

#[test]
fn a_jump_of_the_index_or_the_feedback_does_not_click() {
    let mut random = Random::new(0xc11c);
    let mut pair = FmPair::new(frequency(20.0), ratio(1.0), index(0.0), feedback(0.0));
    let mut last = 0.0_f32;
    for _ in 0..2000 {
        let mut samples = [0.0; 100];
        pair.set(
            frequency(20.0),
            ratio(1.0),
            index(random.between(0.0, 10.0)),
            feedback(random.between(0.0, 1.0)),
        );
        pair.render(&mut samples);
        for sample in samples {
            let step = (sample - last).abs();
            assert!(step < 0.7, "the output jumps by {step}");
            last = sample;
        }
    }
}

#[test]
fn repeating_the_same_parameters_does_not_hold_up_a_change() {
    let set = |pair: &mut FmPair| {
        pair.set(frequency(300.0), ratio(3.0), index(7.0), feedback(0.6));
    };
    let new = || FmPair::new(frequency(200.0), ratio(1.0), index(0.0), feedback(0.0));
    let (mut once, mut often) = (new(), new());
    let (mut expected, mut output) = ([0.0; 100], [0.0; 100]);
    set(&mut once);
    once.render(&mut expected);
    for sample in output.chunks_mut(1) {
        set(&mut often);
        often.render(sample);
    }
    assert_eq!(output.map(f32::to_bits), expected.map(f32::to_bits));
}

#[test]
fn splits_change_nothing() {
    assert_splits_change_nothing(|| {
        let mut pair = FmPair::new(frequency(220.0), ratio(2.0), index(1.0), feedback(0.0));
        pair.set(frequency(330.0), ratio(3.0), index(5.0), feedback(0.7));
        move |left: &mut [f32], _: &mut [f32]| pair.render(left)
    });
}

#[test]
fn the_output_stays_finite_while_every_parameter_jumps() {
    let mut pair = FmPair::new(frequency(440.0), ratio(1.0), index(1.0), feedback(0.0));
    assert_stays_finite(|random, left, _| {
        pair.set(
            frequency(random.between(1.0, 20_000.0)),
            ratio(random.between(0.125, 16.0)),
            index(random.between(0.0, 10.0)),
            feedback(random.between(0.0, 1.0)),
        );
        pair.render(left);
        assert!(left.iter().all(|sample| sample.abs() <= 1.001));
    });
}

#[test]
fn the_state_fits_its_limit() {
    let size = size_of::<FmPair>();
    assert!(size <= 48, "the state has {size} bytes");
}

#[test]
fn added_samples_are_those_that_are_written() {
    let mut writing = FmPair::new(frequency(300.0), ratio(2.0), index(1.0), feedback(0.2));
    writing.set(frequency(300.0), ratio(2.0), index(4.0), feedback(0.9));
    let mut adding = writing;
    let (mut written, mut sum) = ([9.0; 101], [0.25; 101]);
    writing.render(&mut written);
    adding.add(&mut sum);
    assert_eq!(sum, written.map(|sample| 0.25 + sample));
}

/// Returns the step of a phase in each sample, where 2 to the power of 32 is one
/// turn. The rounding is that of the pair, because a pitch that differs in the last
/// digit is soon at another phase.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a pitch is positive and at most half the sample rate"
)]
fn phase_step(hertz: f32) -> u32 {
    (hertz * (1.0 / SAMPLE_RATE as f32) * 4_294_967_296.0) as u32
}

/// Returns the largest error of the first 65,536 samples against the equation of the
/// pair in `f64`.
fn largest_error(hertz: f32, times: f32, depth: f32, own_depth: f32) -> f64 {
    let mut pair = FmPair::new(
        frequency(hertz),
        ratio(times),
        index(depth),
        feedback(own_depth),
    );
    let mut samples = vec![0.0; 65_536];
    pair.render(&mut samples);
    let steps = [hertz, (hertz * times).min(20_000.0)].map(phase_step);
    let mut modulator = 0.0;
    (0_u32..)
        .zip(samples)
        .map(|(place, sample)| {
            let [carrier, own] =
                steps.map(|step| TAU * f64::from(place.wrapping_mul(step)) / 4_294_967_296.0);
            modulator = (own + f64::from(own_depth) * modulator).sin();
            let expected = (carrier + f64::from(depth) * modulator).sin();
            (f64::from(sample) - expected).abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_sine_without_modulation_stays_close_to_the_exact_one() {
    for hertz in [20.0, 86.7, 1000.0, 5528.9, 20_000.0] {
        let error = largest_error(hertz, 1.0, 0.0, 0.0);
        assert!(error < 7e-5, "{hertz} Hz: off by {error}");
    }
}

#[test]
fn the_deepest_modulation_follows_its_equation() {
    for (own_depth, limit) in [(0.0, 9e-4), (0.5, 1.7e-3), (1.0, 8.5e-3)] {
        for hertz in [55.0, 86.7, 205.1, 1000.0, 5528.9] {
            for times in [0.5, 1.0, 1.41, 3.0] {
                let error = largest_error(hertz, times, 10.0, own_depth);
                assert!(
                    error < limit,
                    "{hertz} Hz, ratio {times}, feedback {own_depth}: off by {error}"
                );
            }
        }
    }
}
