use vave_mod::{Norm, VOICES};

use super::stage::{Press, Stage, down, number, plain, seconds};

fn chord(frame: u32) -> Vec<Press> {
    (0..4)
        .map(|key| down(frame, key, 40 + 5 * key, 128))
        .collect()
}

/// Returns the sum of the notes that sound alone, from `start` on.
fn sum_of_notes(settings: &[(u8, Norm)], notes: &[Press], start: usize, end: u32) -> Vec<f32> {
    let mut sum = vec![0.0; usize::try_from(end).unwrap() - start];
    for note in notes {
        let alone = Stage::play(settings, &[*note], end);
        for (sum, sample) in sum.iter_mut().zip(&alone[start..]) {
            *sum += sample;
        }
    }
    sum
}

fn assert_equal(sound: &[f32], expected: &[f32]) {
    for (sample, expected) in sound.iter().zip(expected) {
        assert!((sample - expected).abs() < 1e-5, "{sample} {expected}");
    }
}

#[test]
fn a_lower_limit_leaves_the_newest_notes() {
    let presses = chord(0);
    for limit in 0..=u8::try_from(VOICES).unwrap() {
        for is_parameter in [false, true] {
            if is_parameter && limit == 0 {
                continue;
            }
            let mut settings = plain();
            settings.push((number::RELEASE, Norm::ONE));
            let mut stage = Stage::new(&settings);
            stage.press(&presses);
            stage.run(1024);
            if is_parameter {
                stage.set(number::VOICES, Norm::for_choice(limit - 1, 4));
            } else {
                stage.synthesizer.limit_voices(limit, &mut stage.modulation);
            }
            stage.run(6400);
            let left = &presses[VOICES - usize::from(limit)..];
            let start = 1024 + 32 + 1850;
            let expected = sum_of_notes(&settings, left, start, 6400);
            assert_equal(&stage.audio[0][start..], &expected);
        }
    }
}

#[test]
fn the_end_of_a_note_does_not_slow_the_end_of_a_voice_that_is_too_many() {
    let mut settings = plain();
    settings.push((number::RELEASE, Norm::ONE));
    for end in [1025, 1100, 1500] {
        let mut stage = Stage::new(&settings);
        stage.press(&[down(0, 0, 45, 128), super::stage::up(end, 0)]);
        stage.run(1024);
        stage.synthesizer.limit_voices(0, &mut stage.modulation);
        stage.run(6400);
        assert!(
            stage.audio[0][1024..1100]
                .iter()
                .any(|sample| *sample != 0.0)
        );
        let rest = &stage.audio[0][1024 + 32 + 1850..];
        assert!(rest.iter().all(|sample| *sample == 0.0), "end at {end}");
    }
}

#[test]
fn notes_do_not_raise_the_number_of_voices_above_the_limit() {
    let mut stage = Stage::new(&plain());
    stage.press(&chord(0));
    stage.run(1024);
    stage.synthesizer.limit_voices(1, &mut stage.modulation);
    let line: Vec<_> = (0..20)
        .map(|step| down(1024 + 320 * u32::from(step), 10 + step, 45 + step, 128))
        .collect();
    stage.press(&line);
    stage.run(9600);
    let mut mono = plain();
    mono.push((number::VOICES, Norm::for_choice(0, 4)));
    let alone = Stage::play(&mono, &line[19..], 9600);
    let peak = |samples: &[f32]| super::stage::largest(&samples[9000..]);
    assert!((peak(&stage.audio[0]) - peak(&alone)).abs() < 0.05);
    assert_eq!(stage.dropped, 0);
}

#[test]
fn a_higher_limit_lets_all_voices_sound_again() {
    let mut stage = Stage::new(&plain());
    stage.synthesizer.limit_voices(1, &mut stage.modulation);
    stage.synthesizer.limit_voices(4, &mut stage.modulation);
    stage.press(&chord(0));
    stage.run(4000);
    let expected = sum_of_notes(&plain(), &chord(0), 0, 4000);
    assert_equal(&stage.audio[0], &expected);
}

#[test]
fn a_chord_that_is_too_large_loses_notes_and_reports_them() {
    let mut settings = plain();
    settings.push((number::VOICES, Norm::for_choice(1, 4)));
    let mut stage = Stage::new(&settings);
    stage.press(&chord(7));
    stage.run(2000);
    assert_eq!(stage.dropped, 2);
    let expected = sum_of_notes(&settings, &chord(7)[..2], 0, 2000);
    assert_equal(&stage.audio[0], &expected);
}

#[test]
fn a_released_voice_is_taken_over_before_a_held_one() {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(1, 4)),
        (number::RELEASE, seconds(5.0, 10.0)),
    ]);
    let presses = [
        down(0, 0, 40, 128),
        down(100, 1, 52, 128),
        super::stage::up(1000, 1),
        down(2000, 2, 64, 128),
    ];
    let mut stage = Stage::new(&settings);
    stage.press(&presses);
    stage.run(20_000);
    let held = Stage::play(&settings, &presses[..1], 20_000);
    let rest: Vec<f32> = stage.audio[0]
        .iter()
        .zip(&held)
        .map(|(all, held)| all - held)
        .collect();
    let mut mono = settings;
    mono.push((number::VOICES, Norm::for_choice(0, 4)));
    let line = Stage::play(&mono, &presses[1..], 20_000);
    assert_equal(&rest, &line);
}

#[test]
fn a_note_on_a_voice_that_was_too_many_has_its_own_release() {
    let mut settings = plain();
    settings.push((number::RELEASE, Norm::ONE));
    let mut stage = Stage::new(&settings);
    stage.press(&chord(0));
    stage.run(1024);
    stage.synthesizer.limit_voices(0, &mut stage.modulation);
    stage.synthesizer.limit_voices(4, &mut stage.modulation);
    stage.press(&[down(1100, 9, 60, 128), super::stage::up(6400, 9)]);
    stage.run(20_000);
    assert!(super::stage::largest(&stage.audio[0][19_000..]) > 0.1);
}

#[test]
fn a_connected_note_on_a_released_voice_starts_its_envelope() {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(1, 4)),
        (number::RETRIGGER, Norm::for_choice(1, 2)),
        (number::RELEASE, seconds(1.0, 10.0)),
    ]);
    let presses = [
        down(0, 0, 40, 128),
        down(100, 1, 52, 128),
        super::stage::up(1000, 0),
        down(12_000, 2, 64, 128),
    ];
    let sound = Stage::play(&settings, &presses, 24_000);
    let held = Stage::play(&settings, &presses[1..2], 24_000);
    let rest: Vec<f32> = sound
        .iter()
        .zip(&held)
        .map(|(all, held)| all - held)
        .collect();
    assert!(super::stage::largest(&rest[20_000..]) > 0.5);
}
