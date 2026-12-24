use vave_dsp::Crossfade;
use vave_mod::{Norm, TICK_FRAMES};
use vave_seq::Balance;

use crate::clicks::{LIMIT, WINDOW, click, to_f64};

use super::stage::{Press, Stage, cutoff, down, number, plain, share, up};

const EVENT: u32 = 16_384;
const TICK: usize = TICK_FRAMES as usize;

/// Settings for a low saw through a low-pass that leaves little above its first harmonics.
fn settings() -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(0, 4)),
        (number::CUTOFF, cutoff(40.0)),
        (number::RESONANCE, share((2.0_f64 / 0.5).log2() / 6.321_928)),
    ]);
    settings
}

/// Returns the sound of `presses` in the window around the event.
fn window(presses: &[Press]) -> Vec<f64> {
    let middle = usize::try_from(EVENT).unwrap();
    let sound = Stage::play(&settings(), presses, EVENT + 2048);
    let half = WINDOW / 2;
    let part = &sound[middle - half..middle + half];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

/// Calls `test` with the start of a note for 8 phases of a cycle of 40 and of 55 Hz.
fn for_each_phase(mut test: impl FnMut(u8, u32)) {
    for (number, period) in [(28, 1070), (33, 802)] {
        for step in 0..8 {
            test(number, step * period / 8);
        }
    }
}

#[test]
fn a_release_clicks_no_more_than_the_shortest_one_may() {
    for_each_phase(|number, start| {
        let note = down(start, 0, number, 128);
        let held = window(&[note]);
        let released = window(&[note, up(EVENT, 0)]);
        let click = click(&held, &released);
        assert!(click < LIMIT, "{click} dB for {number} from {start}");
    });
}

#[test]
fn a_takeover_by_a_quieter_note_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        for level in [32, 64, 120] {
            let note = down(start, 0, number, 128);
            let held = window(&[note]);
            let taken = window(&[note, up(EVENT - 1, 0), down(EVENT, 1, number, level)]);
            let click = click(&held, &taken);
            assert!(click < LIMIT, "{click} dB for {number} at {level}");
        }
    });
}

#[test]
fn a_takeover_that_moves_the_voice_to_the_side_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        for is_unison in [false, true] {
            let play = |is_taken: bool| {
                let mut settings = settings();
                settings.push((number::PAN, Norm::HALF));
                if is_unison {
                    settings.extend([
                        (number::UNISON, Norm::ONE),
                        (number::SPREAD, Norm::ONE),
                        (number::VOICES, Norm::for_choice(1, 4)),
                        (number::DETUNE, Norm::ZERO),
                    ]);
                }
                let mut stage = Stage::new(&settings);
                stage.press(&[down(start, 0, number, 128)]);
                stage.run(EVENT - 128);
                if is_taken {
                    stage.note_pan = Balance::new(-64).unwrap();
                    stage.press(&[up(EVENT - 1, 0), down(EVENT, 1, number, 128)]);
                }
                stage.run(EVENT + 2048);
                let middle = usize::try_from(EVENT).unwrap();
                stage.audio.map(|samples| {
                    let part = &samples[middle - WINDOW / 2..middle + WINDOW / 2];
                    part.iter()
                        .map(|sample| f64::from(*sample))
                        .collect::<Vec<_>>()
                })
            };
            let (held, taken) = (play(false), play(true));
            for (held, taken) in held.iter().zip(&taken) {
                let click = click(held, taken);
                assert!(
                    click < LIMIT,
                    "{click} dB for {number}, unison is {is_unison}"
                );
            }
        }
    });
}

#[test]
fn a_voice_that_is_too_many_clicks_no_more_than_a_release() {
    for_each_phase(|number, start| {
        let mut settings = settings();
        settings.push((number::RELEASE, Norm::ONE));
        let play = |is_limited: bool| {
            let mut stage = Stage::new(&settings);
            stage.press(&[down(start, 0, number, 128)]);
            stage.run(EVENT);
            if is_limited {
                stage.synthesizer.limit_voices(0, &mut stage.modulation);
            }
            stage.run(EVENT + 2048);
            let middle = usize::try_from(EVENT).unwrap();
            let part = &stage.audio[0][middle - WINDOW / 2..middle + WINDOW / 2];
            part.iter()
                .map(|sample| f64::from(*sample))
                .collect::<Vec<_>>()
        };
        let click = click(&play(false), &play(true));
        assert!(click < LIMIT, "{click} dB for {number} from {start}");
    });
}

/// The harmonics of the saw differ in each output of the filter, so the energy between
/// 500 Hz and 2 kHz also changes without a click. The test compares samples instead.
#[test]
fn a_change_of_the_filter_during_a_note_is_a_crossfade() {
    const START: usize = 8192;
    let play = |old: u8, new: u8| {
        let mut settings = settings();
        settings.push((number::FILTER, Norm::for_choice(old, 3)));
        let mut stage = Stage::new(&settings);
        stage.press(&[down(0, 0, 33, 128)]);
        stage.run(8192);
        stage.set(number::FILTER, Norm::for_choice(new, 3));
        stage.run(8192 + 512);
        stage.audio[0].clone()
    };
    for (old, new) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
        let (before, after, changed) = (play(old, old), play(new, new), play(old, new));
        let mut fade = Crossfade::new();
        for start in (START..START + 512).step_by(TICK) {
            let tick =
                |sound: &[f32]| -> [f32; TICK] { sound[start..start + TICK].try_into().unwrap() };
            let mut wanted = tick(&after);
            fade.process(&[tick(&before); 2], &mut wanted, &mut [0.0; TICK]);
            for (sample, wanted) in tick(&changed).iter().zip(wanted) {
                assert!((sample - wanted).abs() < 1e-5, "{sample} and not {wanted}");
            }
        }
    }
}

#[test]
fn a_linear_fade_over_a_tick_fails_the_limit() {
    let mut worst = f64::NEG_INFINITY;
    for_each_phase(|number, start| {
        let held = window(&[down(start, 0, number, 128)]);
        let mut faded = held.clone();
        for (passed, sample) in faded[WINDOW / 2..].iter_mut().enumerate() {
            *sample *= (1.0 - to_f64(passed + 1) / 32.0).max(0.0);
        }
        worst = worst.max(click(&held, &faded));
    });
    assert!(worst > LIMIT + 10.0, "{worst} dB");
}

#[test]
fn a_note_starts_and_a_takeover_goes_on_without_a_jump() {
    let largest_step = |samples: &[f32]| {
        let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f32::max)
    };
    let held = Stage::play(&settings(), &[down(0, 0, 40, 128)], 8192);
    assert!(held[..2].iter().all(|sample| sample.abs() < 1e-4));
    let usual = largest_step(&held[4096..]);
    for (number, level) in [(40, 128), (40, 9), (52, 30), (28, 128)] {
        let presses = [
            down(0, 0, 40, 128),
            up(6000, 0),
            down(6011, 1, number, level),
        ];
        let sound = Stage::play(&settings(), &presses, 8192);
        let step = largest_step(&sound[5990..6100]);
        assert!(step < 1.5 * usual, "{step} beside {usual}");
    }
}
