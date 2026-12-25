use vave_dsp::TICK_FRAMES;
use vave_engine::{
    CHANNEL, Fault, StereoBlock, TickAudio, TrackAudio, TrackReport,
    channel::Channel,
    mixer::{Mixer, Performance},
};
use vave_mod::{Norm, PatchChange, Place, SongPosition, TrackModulation};

const TICK: usize = TICK_FRAMES as usize;

fn modulation() -> TrackModulation {
    let mut modulation = TrackModulation::new();
    let change = PatchChange::Module(Place::Channel, Some(&CHANNEL));
    modulation.apply(&change).unwrap();
    modulation
}

fn set(modulation: &mut TrackModulation, number: u8, value: Norm) {
    let parameter = modulation.patch().parameter(Place::Channel, number);
    let change = PatchChange::Base(parameter.unwrap(), value);
    modulation.apply(&change).unwrap();
    modulation.tick(SongPosition::START);
}

/// Fills a tick with different constants on both sides and processes it.
fn process(channel: &mut Channel, modulation: &TrackModulation, tick: &mut TickAudio<'_>) {
    let [left, right] = tick.channels();
    left.fill(0.5);
    right.fill(-0.25);
    channel.process(modulation, tick);
}

fn assert_near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 2e-5, "{actual} {expected}");
}

#[test]
fn the_pan_lowers_only_the_other_side() {
    for (level, gain) in [
        (Norm::ZERO, 0.0),
        (Norm::HALF, 0.031_622_8),
        (Norm::ONE, 1.0),
    ] {
        for (steps, left, right) in [
            (0, 1.0, 0.0),
            (8192, 1.0, 0.5),
            (16_384, 1.0, 1.0),
            (24_576, 0.5, 1.0),
            (32_768, 0.0, 1.0),
        ] {
            let mut modulation = modulation();
            set(&mut modulation, 4, level);
            set(&mut modulation, 5, Norm::new(steps).unwrap());
            let mut channel = Channel::new(modulation.patch());
            let mut audio = TrackAudio::SILENT;
            for (_, mut tick) in audio.ticks_mut() {
                process(&mut channel, &modulation, &mut tick);
            }
            let [lefts, rights] = audio.channels();
            assert!(lefts.iter().chain(rights).all(|sample| sample.is_finite()));
            for (left_sample, right_sample) in lefts.iter().zip(rights) {
                assert_near(*left_sample, 0.5 * gain * left);
                assert_near(*right_sample, -0.25 * gain * right);
            }
        }
    }
}

#[test]
fn a_new_level_moves_in_a_straight_line_over_a_tick() {
    let mut modulation = modulation();
    set(&mut modulation, 4, Norm::ONE);
    let mut channel = Channel::new(modulation.patch());
    let mut audio = TrackAudio::SILENT;
    for (tick, mut audio) in audio.ticks_mut() {
        if tick.number() == 2 {
            set(&mut modulation, 4, Norm::ZERO);
        }
        process(&mut channel, &modulation, &mut audio);
    }
    let [left, _] = audio.channels();
    assert!(
        left[..2 * TICK]
            .iter()
            .all(|sample| (*sample - 0.5).abs() < 1e-6)
    );
    let ramp = left[2 * TICK..3 * TICK].iter().zip(1_u8..);
    for (sample, frame) in ramp {
        assert_near(
            *sample,
            0.5 - 0.5 * f32::from(frame) / f32::from(TICK_FRAMES),
        );
    }
    assert!(left[3 * TICK..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_track_without_a_channel_is_silent() {
    let modulation = TrackModulation::new();
    let mut channel = Channel::new(modulation.patch());
    let mut audio = TrackAudio::SILENT;
    for (_, mut tick) in audio.ticks_mut() {
        process(&mut channel, &modulation, &mut tick);
    }
    let [left, right] = audio.channels();
    assert!(left.iter().chain(right).all(|sample| *sample == 0.0));
}

#[test]
fn both_sends_reach_their_own_effect() {
    for (number, expected) in [(6, [0.25, 0.0]), (7, [0.0, 0.25])] {
        let mut modulation = modulation();
        set(&mut modulation, 4, Norm::HALF);
        set(&mut modulation, number, Norm::ONE);
        let mut channel = Channel::new(modulation.patch());
        let mut audio = TrackAudio::SILENT;
        for (_, mut tick) in audio.ticks_mut() {
            process(&mut channel, &modulation, &mut tick);
        }
        let mut mixer = Mixer::new();
        let (sum, ..) = mixer.split();
        let silent = &TrackAudio::SILENT;
        sum.run([silent, &audio, silent, silent], &Performance::NONE);
        let level = 0.031_622_8;
        assert_near(sum.dry().left()[127], 0.5 * level);
        assert_near(sum.delay().right()[127], -expected[0] * level);
        assert_near(sum.reverb().right()[127], -expected[1] * level);
    }
}

#[test]
fn a_finished_block_reports_its_peaks() {
    let mut audio = TrackAudio::SILENT;
    let mut report = TrackReport::new();
    assert_eq!(report.peaks(), [0.0; 2]);
    for (tick, mut audio) in audio.ticks_mut() {
        let [left, right] = audio.channels();
        left[7] = -0.5 * f32::from(tick.number());
        right[31] = 0.125;
    }
    assert!(audio.finish(&mut report));
    assert_eq!(report.peaks(), [1.5, 0.125]);
    let mut silent = TrackAudio::SILENT;
    assert!(silent.finish(&mut report));
    assert_eq!(report.peaks(), [0.0; 2]);
    assert_eq!(report.count(Fault::BrokenBlock), 0);
}

#[test]
fn a_block_with_a_sample_that_is_not_finite_becomes_silent_and_is_counted() {
    let mut report = TrackReport::new();
    let mut count = 0;
    for broken in [f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for place in 0..2 * StereoBlock::SILENT.left().len() {
            let mut audio = TrackAudio::SILENT;
            let mut samples = 0..;
            for (_, mut tick) in audio.ticks_mut() {
                tick.set_sends([1.0, 1.0]);
                for channel in tick.channels() {
                    for sample in channel {
                        let is_broken = samples.next() == Some(place);
                        *sample = if is_broken { broken } else { 0.5 };
                    }
                }
            }
            let mut loud = TrackAudio::SILENT;
            for (_, mut tick) in loud.ticks_mut() {
                for channel in tick.channels() {
                    channel.fill(0.75);
                }
            }
            assert!(loud.finish(&mut report));
            assert_eq!(report.peaks(), [0.75; 2]);
            assert!(!audio.finish(&mut report));
            count += 1;
            assert_eq!(report.count(Fault::BrokenBlock), count);
            assert_eq!(report.peaks(), [0.0; 2]);
            let [left, right] = audio.channels();
            assert!(left.iter().chain(right).all(|sample| *sample == 0.0));
        }
    }
}

#[test]
fn the_peaks_of_a_sound_that_has_died_away_are_zero() {
    let mut report = TrackReport::new();
    for (sample, expected) in [
        (1e-43, 0.0),
        (-1e-39, 0.0),
        (f32::MIN_POSITIVE, f32::MIN_POSITIVE),
        (-0.25, 0.25),
    ] {
        let mut audio = TrackAudio::SILENT;
        for (_, mut tick) in audio.ticks_mut() {
            tick.channels()[1].fill(sample);
        }
        assert!(audio.finish(&mut report));
        assert_eq!(report.peaks(), [0.0, expected]);
    }
}
