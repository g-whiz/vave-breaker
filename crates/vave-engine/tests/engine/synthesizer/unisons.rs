use vave_engine::voices::{Placement, Previous};
use vave_mod::{Norm, VOICES, VoiceIndex};
use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};

use super::{
    pitches::{cents_above, hertz, size_of_tone},
    stage::{Stage, down, largest, number, plain, share, up},
};

fn unison(voices: u8, detune: f64, spread: f64) -> Vec<(u8, Norm)> {
    let mut settings = plain();
    settings.extend([
        (number::VOICES, Norm::for_choice(voices - 1, 4)),
        (number::UNISON, Norm::ONE),
        (number::DETUNE, share(detune.sqrt())),
        (number::SPREAD, share(spread)),
    ]);
    settings
}

fn power(samples: &[f32]) -> f64 {
    let sum: f64 = samples
        .iter()
        .map(|sample| f64::from(sample * sample))
        .sum();
    sum / f64::from(u32::try_from(samples.len()).unwrap())
}

#[test]
fn the_outer_voices_lie_apart_by_the_detuning_and_the_spread() {
    let mut stage = Stage::new(&unison(2, 0.25, 1.0));
    stage.press(&[down(0, 0, 57, 128)]);
    stage.run(44_100);
    for (samples, semitones) in stage.audio.iter().zip([56.75, 57.25]) {
        let cents = cents_above(&samples[4000..], hertz(semitones));
        assert!(cents.abs() < 0.1, "{cents} cents at {semitones}");
        let [own, other] = [semitones, 114.0 - semitones]
            .map(|semitones| size_of_tone(&samples[4000..], hertz(semitones)));
        assert!(
            own > 0.3 && other < 1e-3,
            "{own} and {other} at {semitones}"
        );
    }
}

#[test]
fn a_note_of_fewer_voices_gives_each_its_new_place() {
    let mut stage = Stage::new(&unison(4, 0.25, 1.0));
    stage.press(&[down(0, 0, 57, 128), up(5000, 0), down(5000, 1, 57, 128)]);
    stage.run(4096);
    stage.set(number::VOICES, Norm::for_choice(1, 4));
    stage.run(48_000);
    for (samples, semitones) in stage.audio.iter().zip([56.75, 57.25]) {
        let [own, other] = [semitones, 114.0 - semitones]
            .map(|semitones| size_of_tone(&samples[8000..], hertz(semitones)));
        assert!(
            own > 0.3 && other < 1e-3,
            "{own} and {other} at {semitones}"
        );
    }
}

#[test]
fn a_note_in_unison_reports_its_first_voice() {
    let settings = unison(4, 0.3, 1.0);
    let mut stage = Stage::new(&settings);
    let number = NoteNumber::new(48).unwrap();
    let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
    let note = NoteStart::new(Frame::new(0).unwrap(), NoteId::new(0), number, pitch, 0);
    let placement = stage.synthesizer.note_on(note, &mut stage.modulation);
    let voice = VoiceIndex::new(0).unwrap();
    let previous = Previous::Nothing;
    assert_eq!(placement, Placement::Started { voice, previous });
}

#[test]
fn one_voice_sounds_as_without_unison() {
    let mut settings = plain();
    settings.push((number::VOICES, Norm::for_choice(0, 4)));
    let notes = [down(3, 0, 50, 100), up(900, 0), down(1200, 1, 62, 70)];
    let plain = Stage::play(&settings, &notes, 4000);
    assert_eq!(Stage::play(&unison(1, 1.0, 1.0), &notes, 4000), plain);
}

/// Checks the power of the whole sound and of its fundamental against one voice, in the
/// first `frames` of a note.
fn assert_power(mix: Norm, frames: u32, limits: [f64; 2]) {
    for note in [33, 45, 57, 69] {
        let presses = [down(0, 0, note, 128)];
        let play = |voices, detune| {
            let mut settings = unison(voices, detune, 0.0);
            settings.push((number::MIX, mix));
            settings.push((number::INTERVAL, share(0.5 + 0.11 / 48.0)));
            Stage::play(&settings, &presses, frames)
        };
        let one = play(1, 0.0);
        for voices in 2..=4 {
            for detune in [0.05, 0.16, 0.3] {
                let many = play(voices, detune);
                let tone = |samples: &[f32]| band_power(samples, hertz(note.into()));
                let whole = 10.0 * (power(&many) / power(&one)).log10();
                let fundamental = 10.0 * (tone(&many) / tone(&one)).log10();
                assert!(whole.abs() < limits[0], "{whole} dB with {voices} voices");
                assert!(
                    fundamental.abs() < limits[1],
                    "{fundamental} dB with {voices} voices"
                );
            }
        }
    }
}

/// Returns the mean power of the fundamental over short windows, which are too short to
/// tell the detuned voices apart.
fn band_power(samples: &[f32], hertz: f64) -> f64 {
    let step = 256;
    let window = 2048;
    let count = (samples.len() - window) / step + 1;
    (0..count)
        .map(|part| size_of_tone(&samples[part * step..part * step + window], hertz).powi(2))
        .sum::<f64>()
        / f64::from(u32::try_from(count).unwrap())
}

#[test]
fn the_number_of_voices_hardly_changes_the_power() {
    for mix in [Norm::ZERO, Norm::HALF] {
        assert_power(mix, 4_410, [1.6, 2.4]);
        assert_power(mix, 88_200, [1.6, 2.4]);
    }
}

#[test]
fn the_voices_do_not_start_in_phase() {
    let note = [down(0, 0, 45, 128)];
    let one = largest(&Stage::play(&plain(), &note, 800)[100..]);
    let four = largest(&Stage::play(&unison(4, 0.0, 0.0), &note, 800)[100..]);
    assert!(four < 1.5 * one, "{four} beside {one}");
}

#[test]
fn a_note_takes_all_voices_and_its_end_releases_them() {
    let settings = unison(4, 0.3, 1.0);
    let line = [
        down(0, 0, 45, 128),
        down(4000, 1, 52, 90),
        up(4500, 0),
        up(8000, 1),
    ];
    let mut stage = Stage::new(&settings);
    stage.press(&line);
    stage.run(12_000);
    assert_eq!(stage.dropped, 0);
    for samples in &stage.audio {
        assert!(samples[7000..8000].iter().any(|sample| *sample != 0.0));
        assert!(samples[8000 + 1900..].iter().all(|sample| *sample == 0.0));
    }
    let high = cents_above(&stage.audio[0][5000..8000], hertz(51.9));
    assert!(high.abs() < 60.0, "{high} cents");
}

#[test]
fn a_second_note_in_the_same_tick_is_one_lost_note() {
    let mut stage = Stage::new(&unison(4, 0.3, 1.0));
    stage.press(&[down(0, 0, 45, 128), down(9, 1, 52, 128)]);
    stage.run(4000);
    assert_eq!(stage.dropped, 1);
}

#[test]
fn a_note_sounds_the_same_from_every_frame() {
    let settings = unison(4, 0.3, 0.8);
    let expected = Stage::play(&settings, &[down(0, 0, 50, 100)], 2048);
    for shift in [1, 31, 32, 77, 127] {
        let sound = Stage::play(&settings, &[down(shift, 0, 50, 100)], 2048 + 128);
        let start = usize::try_from(shift).unwrap();
        assert_eq!(sound[start..start + 2048], expected, "{shift} frames later");
    }
}

#[test]
fn a_lower_limit_leaves_some_voices_of_the_note() {
    let mut stage = Stage::new(&unison(4, 0.3, 0.0));
    stage.press(&[down(0, 0, 45, 128)]);
    stage.run(4096);
    stage.synthesizer.limit_voices(1, &mut stage.modulation);
    stage.run(30_000);
    let rest = power(&stage.audio[0][8000..]);
    let one = power(&Stage::play(&plain(), &[down(0, 0, 45, 128)], 30_000)[8000..]);
    let voices = f64::from(u32::try_from(VOICES).unwrap());
    let share = rest * voices / one;
    assert!((share - 1.0).abs() < 0.05, "{share}");
}
