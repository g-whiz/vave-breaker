use vave_engine::{Recording, SAMPLER, SampleFormat, chops::Chop};
use vave_mod::Norm;

use super::stage::{Press, Stage, noise};
use crate::random::Random;

#[test]
fn random_notes_settings_and_tempos_stay_finite_and_end() {
    let (long, short) = (noise(24), noise(1));
    let rates = [1.0, 22_050.0, f32::MAX];
    let mut recordings = Vec::new();
    for (index, rate) in rates.into_iter().enumerate() {
        let bars = u8::try_from(index + 1).unwrap();
        recordings.push(Recording::new(SampleFormat::ThreeBit, &long, rate, 12_120, bars).unwrap());
        recordings.push(Recording::new(SampleFormat::ThreeBit, &short, rate, 1, 4).unwrap());
    }
    let mut random = Random::new(3);
    let mut stage = Stage::new(&recordings, &[], &[]);
    let mut frame = 0;
    for _ in 0..1500 {
        frame = u32::try_from(stage.audio[0].len()).unwrap();
        for parameter in SAMPLER.parameters() {
            if random.below(4) == 0 {
                let value = Norm::new(u16::try_from(random.below(32_769)).unwrap()).unwrap();
                stage.set(parameter.number(), value);
            }
        }
        let start = random.below(13_000);
        let end = start + 256 + random.below(13_000) / [1, 10, 100][random.byte_below(3) as usize];
        let chop = Chop::new(random.byte_below(8), start, end).unwrap();
        let chops = stage.sampler.chops_mut();
        chops.set(random.byte_below(16), Some(chop)).unwrap();
        stage.quarter_notes_per_frame =
            [0.0, 1e-9, 5e-5, 1.0, f32::MAX][random.byte_below(5) as usize];
        let key = random.byte_below(4);
        let note = (random.below(3) != 0).then(|| (random.byte_below(18), random.byte_below(129)));
        let frame = frame + random.below(128);
        stage.press(&[Press { frame, key, note }]);
        stage.run(frame + 1);
    }
    let releases = (0..4).map(|key| Press {
        frame: frame + 200,
        key,
        note: None,
    });
    stage.press(&releases.collect::<Vec<_>>());
    stage.run(frame + 100_000);
    let [left, right] = &stage.audio;
    assert!(left.iter().chain(right).all(|sample| sample.abs() < 2.0));
    assert!(left.iter().any(|sample| *sample != 0.0));
    assert!(stage.is_idle());
}
