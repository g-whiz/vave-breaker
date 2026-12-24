use core::f64::consts::TAU;

use vave_dsp::{SteadySine, TICK_FRAMES, sine};

use crate::support::random::Random;

#[test]
fn the_sine_stays_close_to_the_exact_one_over_a_whole_turn() {
    for phase in (0..=u32::MAX).step_by(65_521) {
        let exact = (f64::from(phase) / 4_294_967_296.0 * TAU).sin();
        let error = (f64::from(sine(phase)) - exact).abs();
        assert!(error < 1e-6, "the error at phase {phase} is {error}");
    }
}

#[test]
fn half_a_turn_negates_the_sine() {
    for phase in (0..1 << 31).step_by(65_521) {
        let sum = sine(phase) + sine(phase + (1 << 31));
        assert!(sum.abs() < 1e-6, "the sum at phase {phase} is {sum}");
    }
}

#[test]
fn the_sine_never_exceeds_full_scale() {
    for phase in (1 << 30) - 100_000..(1 << 30) + 100_000 {
        assert!(sine(phase) <= 1.0, "the sine at phase {phase} is too large");
    }
}

#[test]
fn a_steady_sine_stays_close_to_the_sine_for_a_tick() {
    let mut random = Random::new(1);
    for (highest, limit) in [
        (97_000_000, 0.000_02),
        (973_000_000, 0.000_05),
        (1_947_000_000, 0.000_3),
    ] {
        let mut largest = 0.0_f32;
        for _ in 0..100_000 {
            let mut phase = random.word();
            let increment = random.word() % highest;
            let mut steady = SteadySine::new(phase, increment);
            for _ in 0..TICK_FRAMES {
                largest = largest.max((steady.advance() - sine(phase)).abs());
                phase = phase.wrapping_add(increment);
            }
        }
        assert!(
            largest < limit,
            "up to an increment of {highest}: {largest}"
        );
    }
}
