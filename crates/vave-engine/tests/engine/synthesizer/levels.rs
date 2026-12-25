use vave_mod::Norm;
use vave_seq::{Balance, ClipStep, Note, NoteLength, NoteNumber, Pitch, RepeatLevel, Repeats};

use super::{
    pitches::{hertz, size_of_tone},
    stage::{Press, Stage, down, frames, largest, number, plain, seconds, share, up},
};

/// Returns the level of the envelope for each frame, or `None` where the tone is too near
/// to 0 to tell.
fn envelope(settings: &[(u8, Norm)], presses: &[Press], length: u32) -> Vec<Option<f64>> {
    let shaped = Stage::play(settings, presses, length);
    let held = Stage::play(&plain(), &presses[..1], length);
    let levels = shaped.iter().zip(&held).enumerate();
    levels
        .map(|(frame, (shaped, held))| {
            let is_clear = frame > 60 && held.abs() > 0.2;
            is_clear.then(|| f64::from(*shaped) / f64::from(*held))
        })
        .collect()
}

fn assert_levels(levels: &[Option<f64>], expected: impl Fn(f64) -> f64) {
    let mut count = 0;
    for (frame, level) in (1_u32..).zip(levels) {
        let expected = expected(f64::from(frame));
        if let Some(level) = level {
            assert!(
                (level - expected).abs() < 0.004,
                "{level} and not {expected} after {frame} frames"
            );
            count += 1;
        }
    }
    assert!(count > levels.len() / 2, "{count} of {}", levels.len());
}

#[test]
fn the_envelope_takes_the_set_times() {
    let (attack, decay, release) = (0.1, 0.4, 0.2);
    let mut settings = plain();
    settings.extend([
        (number::ATTACK, seconds(attack, 10.0)),
        (number::DECAY, seconds(decay, 10.0)),
        (number::SUSTAIN, Norm::HALF),
        (number::RELEASE, seconds(release, 10.0)),
    ]);
    let end = 26_000;
    let levels = envelope(&settings, &[down(0, 0, 45, 128), up(end, 0)], 40_000);
    let fall = |passed: f64, time: f64| 10_f64.powf(-3.0 * passed / frames(time));
    assert_levels(&levels, |frame| {
        if frame <= frames(attack) {
            frame / frames(attack)
        } else if frame <= f64::from(end) {
            0.5 + 0.5 * fall(frame - frames(attack), decay)
        } else {
            0.5 * fall(frame - f64::from(end), release)
        }
    });
}

#[test]
fn half_the_level_of_a_note_is_a_quarter_of_the_gain() {
    let loud = Stage::play(&plain(), &[down(5, 0, 45, 128)], 2000);
    let quiet = Stage::play(&plain(), &[down(5, 0, 45, 64)], 2000);
    for (loud, quiet) in loud.iter().zip(quiet) {
        assert!((0.25 * loud - quiet).abs() < 1e-6);
    }
}

#[test]
fn the_pan_moves_the_voice_with_the_same_power() {
    for (pan, gains) in [
        (0.0, [1.0, 0.0]),
        (0.5, [0.5_f32.sqrt(); 2]),
        (1.0, [0.0, 1.0]),
    ] {
        let mut settings = plain();
        settings.push((number::PAN, share(pan)));
        let mut stage = Stage::new(&settings);
        stage.press(&[down(0, 0, 45, 128)]);
        stage.run(2000);
        for (left, right) in stage.audio[0].iter().zip(&stage.audio[1]) {
            assert!((left * gains[1] - right * gains[0]).abs() < 1e-6);
        }
    }
}

#[test]
fn the_pan_of_a_note_moves_its_voice_also_in_a_takeover() {
    let mut settings = plain();
    settings.push((number::PAN, Norm::HALF));
    settings.push((number::VOICES, Norm::for_choice(0, 4)));
    let mut stage = Stage::new(&settings);
    stage.note_pan = Balance::new(-64).unwrap();
    stage.press(&[down(0, 0, 45, 128)]);
    stage.run(4096);
    stage.note_pan = Balance::new(64).unwrap();
    stage.press(&[down(5000, 1, 45, 128)]);
    stage.run(9000);
    let [left, right] = &stage.audio;
    assert!(largest(&left[100..5000]) > 0.9 && largest(&right[..5000]) < 1e-6);
    assert!(largest(&right[5300..]) > 0.9 && largest(&left[5300..]) < 1e-6);
}

#[test]
fn a_note_takes_over_the_quieter_of_two_released_voices() {
    let mut settings = plain();
    settings.push((number::VOICES, Norm::for_choice(1, 4)));
    settings.push((number::RELEASE, Norm::ONE));
    let presses = [
        down(0, 0, 40, 128),
        down(100, 1, 47, 30),
        up(1000, 0),
        up(1000, 1),
        down(2000, 2, 64, 128),
    ];
    let sound = Stage::play(&settings, &presses, 24_000);
    let loud = Stage::play(&settings, &[presses[0], presses[2]], 24_000);
    let size = |samples: &[f32]| size_of_tone(&samples[8000..], hertz(40.0));
    assert!((size(&sound) / size(&loud) - 1.0).abs() < 0.05);
}

#[test]
fn a_released_voice_becomes_exactly_silent_and_stays_so() {
    let mut settings = plain();
    settings.push((number::RESONANCE, Norm::ONE));
    let presses: Vec<_> = (0..4)
        .map(|key| down(u32::from(key) * 50, key, 30 + 7 * key, 128))
        .chain((0..4).map(|key| up(4000 + u32::from(key), key)))
        .collect();
    let sound = Stage::play(&settings, &presses, 12_000);
    assert!(sound[3990..4000].iter().any(|sample| *sample != 0.0));
    let end = 4003 + 1900;
    assert!(sound[end..].iter().all(|sample| sample.to_bits() == 0));
}

#[test]
fn a_note_that_ends_in_the_tick_of_its_start_sounds_and_ends() {
    let sound = Stage::play(&plain(), &[down(3, 0, 60, 128), up(9, 0)], 4000);
    assert!(sound[..3].iter().all(|sample| *sample == 0.0));
    assert!(sound[4..40].iter().any(|sample| *sample != 0.0));
    assert!(sound[2000..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_decay_to_silence_frees_the_voice_of_a_held_note() {
    let mut settings = plain();
    settings.extend([
        (number::SUSTAIN, Norm::ZERO),
        (number::DECAY, seconds(0.05, 10.0)),
        (number::VOICES, Norm::for_choice(1, 4)),
    ]);
    let presses = [
        down(0, 0, 40, 128),
        down(0, 1, 47, 128),
        down(8000, 2, 60, 128),
    ];
    let mut stage = Stage::new(&settings);
    stage.press(&presses);
    stage.run(8000);
    assert!(
        stage.audio[0][6000..8000]
            .iter()
            .all(|sample| *sample == 0.0)
    );
    stage.run(9000);
    assert!(stage.audio[0][8000..].iter().any(|sample| *sample != 0.0));
}

#[test]
fn a_connected_note_keeps_the_envelope_only_without_a_retrigger() {
    for (choice, is_legato) in [(0, false), (1, true)] {
        for (end, is_connected) in [(8040, true), (8000, true), (7900, false)] {
            let mut settings = plain();
            settings.extend([
                (number::VOICES, Norm::for_choice(0, 4)),
                (number::RETRIGGER, Norm::for_choice(choice, 2)),
                (number::ATTACK, seconds(0.05, 10.0)),
                (number::DECAY, seconds(0.05, 10.0)),
                (number::SUSTAIN, share(0.1)),
                (number::RELEASE, seconds(1.0, 10.0)),
            ]);
            let mut presses = [down(0, 0, 60, 128), up(end, 0), down(8000, 1, 60, 128)];
            presses.sort_by_key(|press| press.frame);
            let sound = Stage::play(&settings, &presses, 12_000);
            let peak = largest(&sound[8000..]);
            let keeps_on = is_legato && is_connected;
            assert_eq!(peak < 0.1, keeps_on, "{peak} for {choice} and {end}");
        }
    }
}

#[test]
fn every_repeat_of_a_note_starts_the_envelope_again() {
    const SIXTEENTH: usize = 5_513;
    let pitch = Pitch::Note(NoteNumber::new(57).unwrap());
    let length = NoteLength::new(960).unwrap();
    let note = Note::new(ClipStep::new(0).unwrap(), length, pitch)
        .with_repeats(Repeats::new(4, RepeatLevel::Stays).unwrap());
    for (voices, retrigger) in [(0, 0), (0, 1), (3, 0), (3, 1)] {
        let play = |sustain| {
            let mut settings = plain();
            settings.extend([
                (number::ATTACK, seconds(0.002, 10.0)),
                (number::DECAY, seconds(0.06, 10.0)),
                (number::SUSTAIN, sustain),
                (number::VOICES, Norm::for_choice(voices, 4)),
                (number::RETRIGGER, Norm::for_choice(retrigger, 2)),
            ]);
            let mut stage = Stage::new(&settings);
            stage.start_clip_with(note);
            stage.run(22_052);
            let [left, _] = stage.audio;
            left
        };
        let parts = |audio: &[f32]| {
            let parts = (0..4).map(|repeat| repeat * SIXTEENTH).map(|start| {
                let end = start + SIXTEENTH;
                let attack = largest(&audio[start + 100..start + 600]);
                (attack, largest(&audio[end - 600..end - 10]))
            });
            parts.collect::<Vec<_>>()
        };
        for (attack, before_next) in parts(&play(Norm::ZERO)) {
            assert!(attack > 0.4, "{voices} {retrigger}: {attack}");
            assert!(before_next < 0.01, "{voices} {retrigger}: {before_next}");
        }
        for (_, before_next) in parts(&play(Norm::ONE)) {
            assert!(before_next > 0.4, "{voices} {retrigger}: {before_next}");
        }
    }
}
