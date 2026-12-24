use vave_dsp::limiter::Limiter;
use vave_engine::{MIXER, StereoBlock, TrackAudio, TrackReport};
use vave_mod::Norm;

use super::stage::{Stage, audio, track};
use crate::random::Random;

fn random_norm(random: &mut Random) -> Norm {
    match random.below(4) {
        0 => Norm::ZERO,
        1 => Norm::ONE,
        _ => Norm::new(u16::try_from(random.below(32_769)).unwrap()).unwrap(),
    }
}

fn random_audio(random: &mut Random) -> TrackAudio {
    let mut audio = TrackAudio::SILENT;
    let scale = [0.0, 1.0, 1000.0, f32::MAX][random.byte_below(4) as usize];
    let is_broken = random.below(20) == 0;
    for (_, mut tick) in audio.ticks_mut() {
        tick.set_sends([random_norm(random).to_f32(), random_norm(random).to_f32()]);
        for channel in tick.channels() {
            for sample in channel.iter_mut() {
                *sample = scale * (random_norm(random).to_f32() * 2.0 - 1.0);
            }
            if is_broken {
                channel[5] = f32::NAN;
            }
        }
    }
    audio
}

#[test]
fn random_sounds_changes_and_tempos_stay_within_the_ceiling() {
    let mut random = Random::new(77);
    let mut stage = Stage::new();
    let mut report = TrackReport::new();
    for _ in 0..4000 {
        let mut tracks = [(); 4].map(|()| random_audio(&mut random));
        for audio in &mut tracks {
            let _is_sound = audio.finish(&mut report);
        }
        let parameters = MIXER.parameters();
        let parameter = &parameters[random.byte_below(11) as usize];
        stage.set(parameter.number(), random_norm(&mut random));
        if random.below(8) == 0 {
            stage.set_tempo(20 + u16::from(random.byte_below(256)));
        }
        let on = random.below(2) == 0;
        let place = track(random.byte_below(4));
        stage.performance = match random.below(3) {
            0 => stage.performance.with_solo(place, on),
            1 => stage.performance.with_delay_throw(place, on),
            _ => stage.performance.with_reverb_throw(place, on),
        };
        let output = stage.render(tracks.each_ref());
        let samples = output.left().iter().chain(output.right());
        for sample in samples {
            assert!(sample.abs() <= Limiter::CEILING, "{sample}");
        }
    }
}

#[test]
fn a_send_that_is_not_finite_is_gone_after_the_next_tick() {
    let loudness =
        |block: &StereoBlock| block.left().iter().map(|sample| sample.abs()).sum::<f32>();
    let good = audio(|frame| if frame % 20 < 10 { 0.1 } else { -0.1 }, [0.5, 0.5]);
    for broken in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut stage = Stage::new();
        stage.warm_up();
        let mut faulty = good.clone();
        for (tick, mut audio) in faulty.ticks_mut() {
            if tick.number() == 1 {
                audio.set_sends([broken, broken]);
            }
        }
        stage.render([&good, &faulty, &good, &good]);
        for block in 0..1000 {
            let output = loudness(stage.render([&good; 4]));
            let (sum, delay, reverb, _) = stage.mixer.split();
            for bus in [sum.delay(), sum.reverb(), delay.output(), reverb.output()] {
                let samples = bus.left().iter().chain(bus.right());
                assert!(
                    samples.into_iter().all(|sample| sample.is_finite()),
                    "{broken} {block}"
                );
            }
            assert!(output > 1.0, "{broken} {block}: {output}");
        }
    }
}
