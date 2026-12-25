use vave_engine::{Recording, SampleFormat};
use vave_mod::Norm;

use super::stage::{NOISE, Stage, constant, hit, largest, memory, number, sound};

const FRAMES: usize = 4000;

fn play(entry: u8, frame: usize) -> Vec<f32> {
    let data = [SampleFormat::ThreeBit, SampleFormat::FourBit]
        .map(|format| (format, constant(format, 9000, 9)));
    let recordings = data
        .each_ref()
        .map(|(format, data)| Recording::new(*format, data, 32_000.0, 4545, 1).unwrap());
    let mut memory = memory();
    let mut stage = Stage::new(&mut memory).with_recordings(&recordings);
    if entry <= NOISE {
        stage.set(5, number::SAMPLE, sound(entry));
        stage.set(5, number::SWEEP, Norm::ZERO);
    } else {
        stage.select(5, entry);
    }
    stage.play(&[hit(frame, 5)]);
    stage.run(frame + FRAMES);
    let [left, _] = stage.audio;
    left
}

/// A hit ends with a tick and leaves the rest to the ring-down, so the last frames near -80 dB
/// can differ.
#[test]
fn a_hit_sounds_the_same_from_any_frame_on() {
    for entry in [0, 1, 2].into_iter().chain(NOISE..81) {
        let expected = play(entry, 0);
        assert!(expected[..FRAMES].iter().any(|sample| *sample != 0.0));
        for frame in [1, 13, 31, 32, 100, 127, 128, 1000] {
            let shifted = play(entry, frame);
            assert!(shifted[..frame].iter().all(|sample| *sample == 0.0));
            let sound = &shifted[frame..][..FRAMES];
            let pairs = || sound.iter().zip(&expected);
            let end = pairs().position(|(actual, expected)| actual.to_bits() != expected.to_bits());
            let end = end.unwrap_or(FRAMES);
            assert!(largest(&expected[end..]) < 0.000_2, "{entry}, {frame}");
            let errors = pairs().map(|(actual, expected)| (actual - expected).abs());
            assert!(errors.fold(0.0, f32::max) < 0.000_1, "{entry}, {frame}");
        }
    }
}
