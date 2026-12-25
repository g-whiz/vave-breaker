use vave_engine::{Recording, SampleFormat};
use vave_mod::Norm;

use super::stage::{
    Hit, NOISE, PITCH, Stage, constant, decay, hit, largest, memory, number, render, sound,
};

const FORMATS: [SampleFormat; 2] = [SampleFormat::ThreeBit, SampleFormat::FourBit];

/// Lets only the recording or the noise sound.
fn sample_only(stage: &mut Stage<'_>, entry: u8) {
    stage.set(0, number::SAMPLE, sound(entry));
    stage.set(0, number::TONE_LEVEL, Norm::ZERO);
    stage.set(0, number::SAMPLE_DECAY, decay(4.0));
}

/// Returns the frames for which a recording of 2,525 samples sounds.
fn length(format: SampleFormat, sample_rate: f32, pitch: i8, offset: i8) -> usize {
    let data = constant(format, 16_000, 5);
    let recording = Recording::new(format, &data, sample_rate, 2525, 1).unwrap();
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory).with_recordings(&[recording]);
    sample_only(&mut stage, 1);
    stage.play(&[Hit {
        pitch,
        offset,
        ..hit(0, 0)
    }]);
    stage.run(20_000);
    let [left, _] = &stage.audio;
    assert!((left[10] - 0.5_f32.sqrt() * 16_000.0 / 32_768.0).abs() < 0.02);
    assert_eq!(stage.silent_recordings(), 0);
    left.iter().rposition(|sample| *sample != 0.0).unwrap() + 1
}

#[test]
fn a_recording_plays_at_its_rate_and_follows_the_note() {
    for format in FORMATS {
        for (sample_rate, pitch, offset, expected) in [
            (44_117.6, 0, 0, 2525.0),
            (22_058.8, 0, 0, 5050.0),
            (44_117.6, 12, 0, 1262.5),
            (44_117.6, -12, 0, 5050.0),
            (44_117.6, 0, 100, 2525.0 / 1.059_463),
        ] {
            #[expect(clippy::cast_precision_loss, reason = "a test has few frames")]
            let length = length(format, sample_rate, pitch, offset) as f32;
            assert!((length - expected).abs() < 6.0, "{length} for {expected}");
        }
    }
}

#[test]
fn a_hit_follows_the_sample_rate_of_a_new_recording() {
    for format in FORMATS {
        let data = constant(format, 16_000, 5);
        let [first, second] = [44_117.6, 22_058.8]
            .map(|sample_rate| Recording::new(format, &data, sample_rate, 2525, 1).unwrap());
        let mut memory = memory();
        let mut stage = Stage::new(&mut memory).with_recordings(&[first]);
        sample_only(&mut stage, 1);
        stage.play(&[hit(0, 0)]);
        stage.run(1280);
        stage.replace_recordings(&[second]);
        stage.run(8000);
        let last = stage.audio[0].iter().rposition(|sample| *sample != 0.0);
        let length = last.unwrap() + 1;
        let expected = 1280 + 2 * (2525 - 1280);
        assert!(length.abs_diff(expected) < 6, "{length} for {expected}");
    }
}

#[test]
fn recordings_of_both_formats_sound_together() {
    let data = FORMATS.map(|format| (format, constant(format, 16_000, 5)));
    let recordings = data
        .each_ref()
        .map(|(format, data)| Recording::new(*format, data, 44_117.6, 2525, 1).unwrap());
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory).with_recordings(&recordings);
    for hit_number in 0..2 {
        stage.set(hit_number, number::SAMPLE, sound(1 + hit_number));
        stage.set(hit_number, number::TONE_LEVEL, Norm::ZERO);
        stage.play(&[hit(0, hit_number)]);
    }
    stage.run(320);
    assert!((stage.audio[0][5] - 2.0 * 0.5_f32.sqrt() * 16_000.0 / 32_768.0).abs() < 0.02);
}

#[test]
fn a_missing_recording_counts_once_and_leaves_the_tone() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.set(0, number::SAMPLE, sound(7));
    stage.play(&[hit(3, 0)]);
    stage.run(30_000);
    assert_eq!(stage.silent_recordings(), 1);
    let [tone, _] = render(|_| {}, &[hit(3, 0)], 30_000);
    assert_eq!(stage.audio[0], tone);
    assert!(largest(&tone) > 0.5);
}

#[test]
fn a_hit_without_a_sample_ends_with_its_tone() {
    let set_up = |stage: &mut Stage<'_>| {
        stage.set(0, number::DECAY, decay(0.05));
        stage.set(0, number::SAMPLE_DECAY, decay(4.0));
    };
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    set_up(&mut stage);
    for number in 0..4 {
        stage.set(number, number::DECAY, decay(0.05));
        stage.play(&[hit(0, number), hit(6400, number + 4)]);
    }
    stage.run(6432);
    for placement in &stage.placements[4..] {
        let expected = vave_engine::voices::Previous::Nothing;
        assert!(matches!(
            placement,
            vave_engine::voices::Placement::Started { previous, .. } if *previous == expected
        ));
    }
}

#[test]
fn the_noise_differs_from_note_to_note() {
    let set_up = |stage: &mut Stage<'_>| sample_only(stage, NOISE);
    let play = |count| render(set_up, &[Hit { count, ..hit(0, 0) }], 640);
    assert_eq!(play(5), play(5));
    assert_ne!(play(5), play(6));
}

#[test]
fn the_tone_falls_from_the_start_of_its_sweep_to_its_frequency() {
    let set_up = |stage: &mut Stage<'_>| {
        stage.set(0, number::DECAY, decay(4.0));
        stage.set(0, number::SWEEP, Norm::ONE);
        stage.set(0, number::SWEEP_TIME, Norm::saturating(14_654));
        stage.set(0, number::TONE_FREQUENCY, Norm::saturating(6492));
    };
    let [tone, _] = render(set_up, &[hit(0, 0)], 44_118);
    let crossings = |samples: &[f32]| {
        let pairs = samples.windows(2);
        pairs.filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count()
    };
    assert!((5..=8).contains(&crossings(&tone[..441])));
    assert!((29..=31).contains(&crossings(&tone[22_059..])));
}

#[test]
fn the_pitch_of_the_kit_moves_every_part_of_a_hit() {
    let play = |pitch: u16, semitones: i8, entry: u8| {
        let set_up = move |stage: &mut Stage<'_>| {
            if entry > NOISE {
                stage.select(0, entry);
            } else {
                stage.set(0, number::SAMPLE, sound(entry));
            }
            stage.set_number(PITCH, Norm::saturating(pitch));
        };
        let note = Hit {
            pitch: semitones,
            ..hit(0, 0)
        };
        render(set_up, &[note], 3200)
    };
    for entry in [0].into_iter().chain(NOISE..81) {
        let parameter = play(16_384 + 5 * 512, 0, entry);
        assert_eq!(parameter, play(16_384, 5, entry), "{entry}");
        assert_ne!(parameter, play(16_384, 0, entry), "{entry}");
    }
}

#[test]
fn the_pitch_and_the_sample_pitch_add_up_for_noise() {
    let play = |sample_pitch: u16, pitch: i8| {
        let set_up = move |stage: &mut Stage<'_>| {
            sample_only(stage, NOISE);
            stage.set(0, number::SAMPLE_PITCH, Norm::saturating(sample_pitch));
        };
        render(set_up, &[Hit { pitch, ..hit(0, 0) }], 640)
    };
    assert_eq!(play(16_384 + 7 * 512, 0), play(16_384, 7));
    assert_eq!(play(32_768, 10), play(32_768, 0));
}

#[test]
fn a_hit_sounds_on_after_the_end_of_its_note() {
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory);
    stage.play(&[hit(0, 0)]);
    stage.run(640);
    stage.end_note(0);
    stage.run(6400);
    let [expected, _] = render(|_| {}, &[hit(0, 0)], 6400);
    assert_eq!(stage.audio[0], expected);
}
