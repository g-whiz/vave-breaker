use core::f64::consts::TAU;

use vave_dsp::{
    Frequency, TICK_FRAMES,
    ring_modulator::{Mix, RingModulator},
};

use crate::support::{
    SAMPLE_RATE,
    random::Random,
    range::assert_range,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = TICK_FRAMES as usize;

#[test]
fn a_mix_keeps_its_range() {
    assert_range(Mix::new, Mix::value, 0.0, 1.0);
}

fn setting(hertz: f32, mix: f32) -> (Frequency, Mix) {
    (Frequency::new(hertz).unwrap(), Mix::new(mix).unwrap())
}

fn modulator(hertz: f32, mix: f32) -> RingModulator {
    let (frequency, mix) = setting(hertz, mix);
    RingModulator::new(frequency, mix)
}

fn set(kernel: &mut RingModulator, hertz: f32, mix: f32) {
    let (frequency, mix) = setting(hertz, mix);
    kernel.set(frequency, mix);
}

/// Compares a modulator with the formula in 64 bits, over 8 ticks from its start. The
/// parameters change at the third one.
#[test]
fn a_ring_modulator_follows_its_model() {
    let mut random = Random::new(0x5164);
    let mut largest = 0.0_f64;
    for _ in 0..5_000 {
        let mut hertz = 2.0_f32.powf(random.between(0.0, 14.0));
        let (first, second) = (random.between(0.0, 1.0), random.between(0.0, 1.0));
        let mut kernel = modulator(hertz, first);
        let mut turns = 0.0;
        for tick in 0..8 {
            if tick == 2 {
                hertz = 2.0_f32.powf(random.between(0.0, 14.0));
                set(&mut kernel, hertz, second);
            }
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            random.fill(&mut left);
            random.fill(&mut right);
            let inputs = [left, right];
            kernel.process(&mut left, &mut right);
            for frame in 0..TICK {
                turns += f64::from(hertz) / SAMPLE_RATE;
                let passed = f64::from(u32::try_from(frame + 1).unwrap()) / f64::from(TICK_FRAMES);
                let way = match tick {
                    0 | 1 => 0.0,
                    2 => passed,
                    _ => 1.0,
                };
                let mix = f64::from(first) + f64::from(second - first) * way;
                let gain = 1.0 - mix + mix * (TAU * turns).sin();
                for (output, input) in [left, right].iter().zip(&inputs) {
                    let error = f64::from(output[frame]) - gain * f64::from(input[frame]);
                    largest = largest.max(error.abs());
                }
            }
        }
    }
    println!("the largest error is {largest:e}");
    assert!(largest < 1e-4, "{largest:e}");
}

#[test]
fn a_mix_of_0_changes_nothing() {
    let mut kernel = modulator(1000.0, 0.0);
    let mut random = Random::new(3);
    for _ in 0..100 {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        random.fill(&mut left);
        random.fill(&mut right);
        let input = (left, right);
        kernel.process(&mut left, &mut right);
        assert_eq!((left, right), input);
    }
}

#[test]
fn a_new_frequency_goes_on_from_the_phase() {
    let mut kernel = modulator(20.0, 1.0);
    let mut before = 0.0;
    for hertz in [20.0, 200.0, 3.0, 100.0] {
        set(&mut kernel, hertz, 1.0);
        for _ in 0..20 {
            let (mut left, mut right) = ([1.0; TICK], [1.0; TICK]);
            kernel.process(&mut left, &mut right);
            for sample in left {
                assert!((sample - before).abs() < 0.03, "from {before} to {sample}");
                before = sample;
            }
        }
    }
}

#[test]
fn a_ring_modulator_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut kernel = modulator(700.0, 0.0);
        set(&mut kernel, 1234.0, 0.7);
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn a_ring_modulator_stays_finite_and_silence_stays_silent() {
    let mut kernel = modulator(1.0, 1.0);
    assert_stays_finite(|random, left, right| {
        set(
            &mut kernel,
            random.between(1.0, 20_000.0),
            random.between(0.0, 1.0),
        );
        kernel.process(left, right);
        assert!(
            left.iter()
                .chain(&*right)
                .all(|sample| sample.abs() <= 1.000_001)
        );
    });
    assert_falls_to(0.0, 0, |left, right| kernel.process(left, right));
}

#[test]
fn the_state_of_a_ring_modulator_is_small() {
    assert!(size_of::<RingModulator>() <= 32);
}
