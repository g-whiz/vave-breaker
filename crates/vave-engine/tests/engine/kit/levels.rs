use vave_mod::Norm;

use super::stage::{KICK_808, NOISE, Stage, decay, hit, number, render, sound};

const FRAMES: usize = 2560;

fn assert_scaled(actual: &[f32], expected: &[f32], factor: f32) {
    for (actual, expected) in actual.iter().zip(expected) {
        assert!((actual - expected * factor).abs() < 0.000_01);
    }
}

#[test]
fn the_level_and_the_pan_of_a_hit_scale_every_sound() {
    for entry in [0, NOISE, KICK_808] {
        let select = |stage: &mut Stage<'_>| {
            if entry > NOISE {
                stage.select(0, entry);
            } else {
                stage.set(0, number::SAMPLE, sound(entry));
            }
        };
        let middle = render(select, &[hit(0, 0)], FRAMES);
        assert_eq!(middle[0], middle[1]);
        let mut soft = hit(0, 0);
        soft.level = 64;
        assert_scaled(&render(select, &[soft], FRAMES)[0], &middle[0], 0.25);
        let quiet = |stage: &mut Stage<'_>| {
            select(stage);
            stage.set(0, number::LEVEL, Norm::saturating(21_845));
        };
        assert_scaled(&render(quiet, &[hit(0, 0)], FRAMES)[0], &middle[0], 0.1);
        let right = |stage: &mut Stage<'_>| {
            select(stage);
            stage.set(0, number::PAN, Norm::ONE);
        };
        let audio = render(right, &[hit(0, 0)], FRAMES);
        assert!(audio[0].iter().all(|sample| *sample == 0.0));
        assert_scaled(&audio[1], &middle[1], core::f32::consts::SQRT_2);
        let mut panned = hit(0, 0);
        panned.pan = 64;
        assert_eq!(render(select, &[panned], FRAMES), audio);
    }
}

#[test]
fn both_parts_add_up() {
    let part = |levels: [Norm; 2], decays: [f32; 2]| {
        let set_up = move |stage: &mut Stage<'_>| {
            stage.set(0, number::SAMPLE, sound(NOISE));
            stage.set(0, number::TONE_LEVEL, levels[0]);
            stage.set(0, number::SAMPLE_LEVEL, levels[1]);
            stage.set(0, number::DECAY, decay(decays[0]));
            stage.set(0, number::SAMPLE_DECAY, decay(decays[1]));
        };
        let [left, _] = render(set_up, &[hit(0, 0)], 30_000);
        left
    };
    let decays = [0.05, 0.3];
    let both = part([Norm::ONE; 2], decays);
    let tone = part([Norm::ONE, Norm::ZERO], decays);
    let noise = part([Norm::ZERO, Norm::ONE], decays);
    for ((both, tone), noise) in both.iter().zip(&tone).zip(&noise) {
        assert!((both - tone - noise).abs() < 0.000_2);
    }
    let last = |samples: &[f32]| samples.iter().rposition(|sample| *sample != 0.0).unwrap();
    let end = |seconds: f32| seconds * 44_117.6 * 4.0 / 3.0;
    assert_eq!(last(&both), last(&noise));
    #[expect(clippy::cast_precision_loss, reason = "a test has few frames")]
    for (samples, seconds) in [(&tone, 0.05), (&noise, 0.3)] {
        let ring_down = 1280.0;
        let end = end(seconds);
        assert!((end - 200.0..end + 200.0 + ring_down).contains(&(last(samples) as f32)));
    }
}
