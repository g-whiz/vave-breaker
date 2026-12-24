use vave_dsp::SAMPLE_RATE;
use vave_engine::{Recording, SampleFormat};
use vave_mod::Norm;

use super::stage::{
    PLAIN, Stage, assert_plays, chop, down, noise, number, parts, recording, reference,
};

/// Returns blocks whose samples all have the same value.
fn constant(blocks: usize) -> Vec<u8> {
    let mut data = vec![0; 192 * blocks];
    for block in data.as_chunks_mut::<192>().0 {
        block[..2].copy_from_slice(&16_384_i16.to_le_bytes());
    }
    data
}

/// Returns the number of frames that a whole recording plays.
fn length(recording: Recording<'_>, settings: &[(u8, Norm)], beats_per_minute: f32) -> f32 {
    let mut settings = settings.to_vec();
    settings.extend(PLAIN);
    let whole = chop(0, 0, recording.samples());
    let mut stage = Stage::new(&[recording], &[whole], &settings);
    stage.quarter_notes_per_frame = beats_per_minute / 60.0 / SAMPLE_RATE;
    stage.press(&[down(0, 0)]);
    while stage.audio[0].is_empty() || !stage.is_idle() {
        let frames = u32::try_from(stage.audio[0].len() + 1).unwrap();
        stage.run(frames);
    }
    let last = stage.audio[0].iter().rposition(|sample| *sample != 0.0);
    #[expect(clippy::cast_precision_loss, reason = "a test plays a few seconds")]
    let frames = last.unwrap() as f32;
    frames + 1.0
}

#[track_caller]
fn assert_near(value: f32, expected: f32) {
    assert!((value / expected - 1.0).abs() < 0.001, "{value} {expected}");
}

#[test]
fn a_recording_that_follows_the_tempo_lasts_its_bars() {
    let data = constant(90);
    let settings = [(number::SPEED, Norm::ONE)];
    for bars in 1..=3 {
        let samples = 505 * 90 - 17;
        let recording =
            Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, samples, bars).unwrap();
        for tempo in [60.0, 120.0, 180.0] {
            let expected = f32::from(bars) * 4.0 * 60.0 / tempo * SAMPLE_RATE;
            assert_near(length(recording, &settings, tempo), expected);
        }
    }
}

#[test]
fn a_recording_that_keeps_its_pitch_lasts_as_long_at_any_tempo() {
    let data = constant(90);
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 45_000, 1).unwrap();
    for tempo in [0.0, 60.0, 180.0] {
        let expected = 45_000.0 / 22_050.0 * SAMPLE_RATE;
        assert_near(length(recording, &[], tempo), expected);
    }
}

#[test]
fn the_pitch_changes_the_speed() {
    let data = constant(90);
    let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 45_000, 1).unwrap();
    let original = length(recording, &[], 0.0);
    let octave = Norm::new(16_384 + 6144).unwrap();
    assert_near(
        length(recording, &[(number::PITCH, octave)], 0.0),
        original / 2.0,
    );
}

#[test]
fn chops_in_their_order_keep_the_timing_of_the_recording() {
    let data = noise(24);
    let recordings = [recording(&data, 12_000, 1)];
    let mut stage = Stage::new(&recordings, &parts(12_000, 4), &PLAIN);
    stage.press(&[down(0, 0), down(3000, 1), down(6000, 2)]);
    stage.run(8000);
    let expected = reference(&recordings[0], 0, 8000);
    for start in [0, 3000, 6000] {
        let sounds_alone = start + 48..(start + 3000 - 288).min(8000);
        assert_plays(
            &stage.audio[0][sounds_alone.clone()],
            &expected[sounds_alone],
        );
    }
}
