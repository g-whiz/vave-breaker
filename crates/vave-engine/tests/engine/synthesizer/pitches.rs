use core::f64::consts::TAU;

use vave_mod::{Norm, PatchChange, Place};

use crate::clicks::SAMPLE_RATE;

use super::stage::{Stage, down, number, plain, share};

/// Returns how far the fundamental of `samples` lies above `hertz`, in cents.
///
/// The phase of the tone against a sine of `hertz` moves between two windows, which gives
/// the difference of the two frequencies.
pub(super) fn cents_above(samples: &[f32], hertz: f64) -> f64 {
    let window = samples.len() / 2;
    let phase = |start: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, sample) in (0_u32..).zip(&samples[start..start + window]) {
            let place = f64::from(place);
            let weight = 0.5 - 0.5 * (TAU * place / to_f64(window)).cos();
            let angle = TAU * (hertz * (to_f64(start) + place) / SAMPLE_RATE).fract();
            real += weight * f64::from(*sample) * angle.cos();
            imaginary += weight * f64::from(*sample) * angle.sin();
        }
        (-imaginary).atan2(real)
    };
    let mut turns = (phase(window) - phase(0)) / TAU;
    turns -= turns.round();
    let difference = turns * SAMPLE_RATE / to_f64(window);
    1200.0 * (1.0 + difference / hertz).log2()
}

/// Returns the size of the sine of `hertz` in `samples`.
pub(super) fn size_of_tone(samples: &[f32], hertz: f64) -> f64 {
    let (mut real, mut imaginary, mut weights) = (0.0, 0.0, 0.0);
    for (place, sample) in (0_u32..).zip(samples) {
        let place = f64::from(place);
        let weight = 0.5 - 0.5 * (TAU * place / to_f64(samples.len())).cos();
        let angle = TAU * (hertz * place / SAMPLE_RATE).fract();
        real += weight * f64::from(*sample) * angle.cos();
        imaginary += weight * f64::from(*sample) * angle.sin();
        weights += weight;
    }
    2.0 * real.hypot(imaginary) / weights
}

fn to_f64(frames: usize) -> f64 {
    f64::from(u32::try_from(frames).unwrap())
}

pub(super) fn hertz(semitones: f64) -> f64 {
    440.0 * ((semitones - 69.0) / 12.0).exp2()
}

fn assert_pitch(samples: &[f32], semitones: f64) {
    let samples = &samples[4000..];
    let cents = cents_above(samples, hertz(semitones));
    assert!(cents.abs() < 0.05, "{cents} cents at {semitones}");
}

#[test]
fn the_measure_finds_a_wrong_pitch() {
    let tone = Stage::play(&plain(), &[down(0, 0, 57, 128)], 44_100);
    let cents = cents_above(&tone[4000..], hertz(57.01));
    assert!((cents + 1.0).abs() < 0.05, "{cents}");
}

#[test]
fn every_note_has_its_exact_pitch() {
    for number in (0..=127).step_by(7).chain([127]) {
        let length = if number < 24 { 6 * 44_100 } else { 44_100 };
        let tone = Stage::play(&plain(), &[down(0, 0, number, 128)], length);
        assert_pitch(&tone, number.into());
    }
}

#[test]
fn a_pitch_beyond_the_range_of_an_oscillator_is_limited() {
    let mut settings = plain();
    settings.push((number::PITCH, Norm::ONE));
    let high = Stage::play(&settings, &[down(0, 0, 127, 128)], 44_100);
    let cents = cents_above(&high[4000..], 20_000.0);
    assert!(cents.abs() < 0.05, "{cents}");
}

#[test]
fn the_parameters_move_both_oscillators_and_the_interval_only_the_second() {
    for (mix, expected) in [(Norm::ZERO, 57.0), (Norm::ONE, 64.0)] {
        let mut settings = plain();
        settings.extend([
            (number::MIX, mix),
            (number::PITCH, share(0.5 - 3.0 / 64.0)),
            (number::INTERVAL, share(0.5 + 7.0 / 48.0)),
        ]);
        let tone = Stage::play(&settings, &[down(0, 0, 60, 128)], 44_100);
        let cents = cents_above(&tone[4000..], hertz(expected));
        assert!(cents.abs() < 0.1, "{cents} cents at {expected}");
    }
}

#[test]
fn a_held_note_returns_to_its_exact_pitch_after_a_move() {
    let cases = [(number::PITCH, Norm::ZERO), (number::INTERVAL, Norm::ONE)];
    for (moved, mix) in cases {
        let mut settings = plain();
        settings.push((number::MIX, mix));
        let mut stage = Stage::new(&settings);
        stage.press(&[down(0, 0, 57, 128)]);
        stage.run(4_000);
        stage.set(moved, share(0.6));
        stage.run(48_100);
        let away = size_of_tone(&stage.audio[0][8_000..], hertz(57.0));
        assert!(away < 0.01, "the old pitch still has a size of {away}");
        stage.set(moved, Norm::HALF);
        let back = stage.audio[0].len();
        stage.run(96_200);
        assert_pitch(&stage.audio[0][back..], 57.0);
    }
}

#[test]
fn a_tuning_moves_the_pitch_by_a_quarter_tone() {
    let mut stage = Stage::new(&plain());
    let patch = stage.modulation.patch();
    let tuning = patch.parameter(Place::NoteEffects, 3).unwrap();
    let rast = Norm::for_choice(1, 10);
    stage.apply(PatchChange::Base(tuning, rast));
    stage.press(&[down(0, 0, 64, 128)]);
    stage.run(44_100);
    assert_pitch(&stage.audio[0], 63.5);
}
