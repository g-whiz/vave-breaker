use core::{f64::consts::PI, ops::Range};

use vave_dsp::{
    Frequency,
    oscillator::{Oscillator, Shape, Width},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    spectrum::{Spectrum, amplitude},
    splits::assert_splits_change_nothing,
    stability::assert_stays_finite,
};

const HERTZ: f32 = 997.3;

fn frequency(hertz: f32) -> Frequency {
    Frequency::new(hertz).unwrap()
}

fn pulse(width: f32) -> Shape {
    Shape::Pulse(Width::new(width).unwrap())
}

fn random_shape(random: &mut Random) -> Shape {
    if random.word() >> 30 == 0 {
        Shape::Saw
    } else {
        pulse(random.between(0.05, 0.95))
    }
}

fn steady(shape: Shape) -> Vec<f32> {
    let mut signal = vec![0.0; 16_384 + 128];
    Oscillator::new(frequency(HERTZ)).render(shape, &mut signal);
    signal.split_off(128)
}

fn harmonics(below: f64) -> Vec<f64> {
    (0..=22_u8)
        .map(|n| f64::from(n) * f64::from(HERTZ))
        .take_while(|hertz| *hertz < below)
        .collect()
}

fn assert_aliases_are_low(shape: Shape) {
    let signal = steady(shape);
    let spectrum = Spectrum::new(&signal);
    let fundamental = amplitude(&signal, f64::from(HERTZ));
    let aliases = |band: Range<f64>| {
        decibels(spectrum.peak(band, &harmonics(SAMPLE_RATE / 2.0)) / fundamental)
    };
    let (low, high) = (aliases(0.0..5000.0), aliases(5000.0..10_000.0));
    assert!(low <= -60.0, "an alias below 5 kHz is at {low} dB");
    assert!(high <= -50.0, "an alias below 10 kHz is at {high} dB");
}

fn assert_harmonics(shape: Shape, expected: impl Fn(f64) -> f64) {
    let signal = steady(shape);
    for hertz in &harmonics(5000.0)[1..] {
        let n = (hertz / f64::from(HERTZ)).round();
        let error = decibels(amplitude(&signal, *hertz) / expected(n));
        assert!(error.abs() <= 0.5, "harmonic {n} is off by {error} dB");
    }
}

/// One sample of an oscillator with parameters of its own.
#[derive(Clone, Copy)]
struct Step {
    hertz: f32,
    shape: Shape,
}

/// Averages the plain waveform around each sample with a triangle that reaches to
/// the sample before and to the one after, which is what the correction stands for.
fn averaged(steps: &[Step]) -> Vec<f64> {
    const PARTS: u32 = 1024;
    let mut output = vec![0.0; steps.len() + 1];
    let mut phase = 0.0;
    for (place, step) in steps.iter().enumerate() {
        let increment = f64::from(step.hertz) / SAMPLE_RATE;
        for part in 0..PARTS {
            let time = (f64::from(part) + 0.5) / f64::from(PARTS);
            let turn = (phase + increment * time).fract();
            let value = match step.shape {
                Shape::Saw => 2.0 * turn - 1.0,
                Shape::Pulse(width) if turn < f64::from(width.value()) => 1.0,
                Shape::Pulse(_) => -1.0,
            };
            output[place] += value * (1.0 - time) / f64::from(PARTS);
            output[place + 1] += value * time / f64::from(PARTS);
        }
        phase = (phase + increment).fract();
    }
    output
}

/// Compares each sample with the averaged waveform. A change of the slope of a saw
/// is not spread, so it leaves a difference of a sixth of the change.
fn assert_follows(steps: &[Step], tolerance: f64) {
    let mut oscillator = Oscillator::new(frequency(1.0));
    for (place, (step, expected)) in steps.iter().zip(averaged(steps)).enumerate() {
        let mut sample = [0.0];
        oscillator.set(frequency(step.hertz));
        oscillator.render(step.shape, &mut sample);
        let error = f64::from(sample[0]) - expected;
        assert!(error.abs() <= tolerance, "sample {place} is off by {error}");
    }
}

#[test]
fn a_width_keeps_its_range() {
    assert_range(Width::new, Width::value, 0.05, 0.95);
}

#[test]
fn the_harmonics_of_a_saw_fall_with_their_number() {
    assert_harmonics(Shape::Saw, |n| 2.0 / (PI * n));
}

#[test]
fn the_harmonics_of_a_pulse_depend_on_its_width() {
    for width in [0.1, 0.3, 0.45] {
        assert_harmonics(pulse(width), |n| {
            4.0 / (PI * n) * (PI * n * f64::from(width)).sin().abs()
        });
    }
}

#[test]
fn the_aliases_of_a_saw_are_low() {
    assert_aliases_are_low(Shape::Saw);
}

#[test]
fn the_aliases_of_a_square_are_low() {
    assert_aliases_are_low(pulse(0.5));
}

#[test]
fn pitch_modulation_at_audio_rate_leaves_every_step_smooth() {
    for shape in [Shape::Saw, pulse(0.3)] {
        let steps: Vec<Step> = (0..4096_u16)
            .map(|frame| Step {
                hertz: 1600.0 + 1400.0 * (f32::from(frame) * 0.043).sin(),
                shape,
            })
            .collect();
        assert_follows(&steps, 0.013);
    }
}

#[test]
fn random_jumps_of_every_parameter_leave_every_step_smooth() {
    let mut random = Random::new(0x0dd);
    let steps: Vec<Step> = (0..10_000)
        .map(|_| Step {
            hertz: random.between(1.0, 20_000.0),
            shape: random_shape(&mut random),
        })
        .collect();
    assert_follows(&steps, 0.16);
}

#[test]
fn added_samples_are_those_that_are_written() {
    for shape in [Shape::Saw, pulse(0.3)] {
        let mut writing = Oscillator::new(frequency(HERTZ));
        let mut adding = writing;
        let (mut written, mut sum) = ([9.0; 101], [0.25; 101]);
        writing.render(shape, &mut written);
        adding.add(shape, &mut sum);
        assert_eq!(sum, written.map(|sample| 0.25 + sample));
    }
}

#[test]
fn splits_change_nothing() {
    for shape in [Shape::Saw, pulse(0.3)] {
        assert_splits_change_nothing(|| {
            let mut oscillator = Oscillator::new(frequency(HERTZ));
            move |left: &mut [f32], _: &mut [f32]| oscillator.render(shape, left)
        });
    }
}

#[test]
fn the_output_stays_finite_while_every_parameter_jumps() {
    let mut oscillator = Oscillator::new(frequency(440.0));
    assert_stays_finite(|random, left, _| {
        oscillator.set(frequency(random.between(1.0, 20_000.0)));
        oscillator.render(random_shape(random), left);
        assert!(left.iter().all(|sample| sample.abs() <= 1.5));
    });
}

#[test]
fn the_state_fits_its_limit() {
    let size = size_of::<Oscillator>();
    assert!(size <= 32, "the state has {size} bytes");
}

#[test]
fn a_phase_starts_the_same_wave_at_a_later_place() {
    let frequency = frequency(vave_dsp::SAMPLE_RATE / 64.0);
    for shape in [Shape::Saw, Shape::Pulse(Width::new(0.3).unwrap())] {
        let (mut early, mut late) = ([0.0; 128], [0.0; 128]);
        Oscillator::new(frequency).render(shape, &mut early);
        Oscillator::with_phase(frequency, 1 << 30).render(shape, &mut late);
        for (early, late) in early[17..].iter().zip(&late[1..]) {
            assert!((early - late).abs() < 1e-3, "{early} {late}");
        }
    }
}
