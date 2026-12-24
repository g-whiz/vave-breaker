use vave_dsp::{
    Frequency,
    filter::{Cutoff, Filter, Output, Resonance},
    oscillator::{Oscillator, Shape},
};
use vave_mod::Norm;

use super::stage::{Press, Stage, TICK, down, frames, number, plain, up};

const START: u32 = 4096;

/// Renders a saw through an open filter, whose pitch follows `semitones`, which gets the
/// number of the tick.
#[expect(clippy::cast_possible_truncation, reason = "a frequency is an f32")]
fn reference(length: usize, semitones: impl Fn(u32) -> f64) -> Vec<f32> {
    let hertz = |tick| {
        let hertz = 440.0 * ((semitones(tick) - 69.0) / 12.0).exp2();
        Frequency::new(hertz as f32).unwrap()
    };
    let mut oscillator = Oscillator::new(hertz(0));
    let flat = Resonance::new(0.7).unwrap();
    let mut filter = Filter::new(Output::Low, Cutoff::MAX, flat);
    let mut samples = vec![0.0; length];
    for (tick, samples) in (0..).zip(samples.chunks_mut(TICK)) {
        oscillator.set(hertz(tick));
        oscillator.render(Shape::Saw, samples);
        filter.process_mono(samples);
    }
    samples
}

/// Compares the sound of one voice with a pitch for each tick.
fn assert_glide(sound: &[f32], semitones: impl Fn(u32) -> f64) {
    let expected = reference(sound.len(), semitones);
    let gain = 0.5_f32.sqrt();
    for (frame, (sample, expected)) in sound.iter().zip(expected).enumerate().skip(64) {
        let expected = gain * expected;
        assert!(
            (sample - expected).abs() < 0.05,
            "{sample} and not {expected} in frame {frame}"
        );
    }
}

/// Two settings of the glide time, and the seconds that they stand for.
const SHORT: (Norm, f64) = (Norm::saturating(4634), time(4634.0));
const LONG: (Norm, f64) = (Norm::saturating(6554), time(6554.0));

const fn time(steps: f64) -> f64 {
    let share = steps / 32_768.0;
    5.0 * share * share
}

/// Settings for one voice that glides and never starts its envelope again.
fn gliding(time: Norm, curve: u8) -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(0, 4)),
        (number::RETRIGGER, Norm::for_choice(1, 2)),
        (number::GLIDE_TIME, time),
        (number::GLIDE_CURVE, Norm::for_choice(curve, 2)),
    ]);
    settings
}

fn overlapping(first: u8, second: u8) -> [Press; 3] {
    [
        down(0, 0, first, 128),
        down(START, 1, second, 128),
        up(START + 40, 0),
    ]
}

/// Returns the part of a glide over `time` seconds that has passed at the end of a tick.
fn progress(tick: u32, time: f64) -> f64 {
    let passed = f64::from((tick + 1) * 32) - f64::from(START);
    (passed / frames(time)).clamp(0.0, 1.0)
}

#[test]
fn both_curves_lead_from_one_pitch_to_the_other_in_the_set_time() {
    let settling = |x: f64| ((-8.0 * x).exp2() - 1.0 / 256.0) / (1.0 - 1.0 / 256.0);
    let curves: [(u8, &dyn Fn(f64) -> f64); 2] = [(0, &|x| 1.0 - x), (1, &settling)];
    for (choice, rest) in curves {
        for (from, to) in [(45, 57), (57, 50)] {
            let sound = Stage::play(&gliding(SHORT.0, choice), &overlapping(from, to), 12_000);
            assert_glide(&sound, |tick| {
                let (from, to) = (f64::from(from), f64::from(to));
                to + (from - to) * rest(progress(tick, SHORT.1))
            });
        }
    }
}

#[test]
fn a_glide_without_time_starts_at_its_own_pitch() {
    let sound = Stage::play(&gliding(Norm::ZERO, 0), &overlapping(45, 57), 8192);
    assert_glide(&sound, |tick| if tick < START / 32 { 45.0 } else { 57.0 });
}

#[test]
fn a_new_time_goes_on_from_the_present_pitch() {
    let mut stage = Stage::new(&gliding(LONG.0, 0));
    stage.press(&overlapping(45, 57));
    stage.run(START + 3840);
    stage.set(number::GLIDE_TIME, SHORT.0);
    stage.run(14_000);
    assert_glide(&stage.audio[0], |tick| {
        let first = f64::from(((tick + 1) * 32).clamp(START, START + 3840) - START);
        let second = f64::from(((tick + 1) * 32).max(START + 3840) - START - 3840);
        let progress = first / frames(LONG.1) + second / frames(SHORT.1);
        45.0 + 12.0 * progress.min(1.0)
    });
}

#[test]
fn a_takeover_during_a_glide_goes_on_from_the_present_pitch() {
    let mut stage = Stage::new(&gliding(LONG.0, 0));
    stage.press(&overlapping(45, 57));
    let second = START + 3840;
    stage.press(&[down(second, 2, 50, 128), up(second + 9, 1)]);
    stage.run(18_000);
    let reached = 45.0 + 12.0 * 3840.0 / frames(LONG.1);
    assert_glide(&stage.audio[0], |tick| {
        if (tick + 1) * 32 <= second {
            45.0 + 12.0 * progress(tick, LONG.1)
        } else {
            let passed = f64::from((tick + 1) * 32 - second) / frames(LONG.1);
            reached + (50.0 - reached) * passed.min(1.0)
        }
    });
}

#[test]
fn a_note_after_a_rest_glides_only_if_it_may() {
    for (choice, glides) in [(0, true), (1, false)] {
        let mut settings = gliding(SHORT.0, 0);
        settings.push((number::GLIDE_WHEN, Norm::for_choice(choice, 2)));
        let presses = [down(0, 0, 45, 128), up(1000, 0), down(START, 1, 57, 128)];
        let sound = Stage::play(&settings, &presses, 10_000);
        assert_glide(&sound[START as usize..], |tick| {
            let rest = 1.0 - progress(tick + START / 32, SHORT.1);
            57.0 - if glides { 12.0 * rest } else { 0.0 }
        });
    }
}
