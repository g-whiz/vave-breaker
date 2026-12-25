use core::f32::consts::TAU;

use vave_dsp::{FadeOut, SAMPLE_RATE, Switch};
use vave_engine::{
    StereoBlock, TrackAudio,
    mixer::{Mixer, MixerChange, Performance, Sum},
};
use vave_mod::Norm;
use vave_seq::TRACKS;

use super::stage::{BLOCK, Stage, audio, track};
use crate::sampler::clicks::{PHASES, REPLACED, WINDOW, click};

/// The block at whose start the event lies, in the middle of the window.
const EVENT: usize = WINDOW / 2 / BLOCK;

/// The block at whose start a rising gain begins, so that it ends in the middle of the window.
/// It is the mirror image of a falling one that begins at [`EVENT`].
const RISE: usize = EVENT - FadeOut::FRAMES / BLOCK;

/// What happens at the start of each block.
type Event<'a> = &'a dyn Fn(usize, &mut Mixer, &mut Performance);
type Bus = fn(&Sum) -> &StereoBlock;

/// Returns a block of a sine that has `phase` in the middle of the window.
fn sine(hertz: f32, phase: f32, block: usize, sends: [f32; 2]) -> TrackAudio {
    let sample = |frame: usize| {
        let place = i16::try_from(block * BLOCK + frame).unwrap() - 1024;
        (TAU * (hertz / SAMPLE_RATE * f32::from(place) + phase)).sin()
    };
    audio(sample, sends)
}

/// Returns the left channel of a bus while the first track plays a sine and the others
/// nothing.
fn play(
    hertz: f32,
    phase: f32,
    sends: impl Fn(usize) -> [f32; 2],
    bus: Bus,
    event: impl Fn(usize, &mut Mixer, &mut Performance),
) -> Vec<f64> {
    let (mut mixer, mut performance) = (Mixer::new(), Performance::NONE);
    let mut output = Vec::new();
    for block in 0..WINDOW / BLOCK {
        event(block, &mut mixer, &mut performance);
        let first = sine(hertz, phase, block, sends(block));
        let (sum, ..) = mixer.split();
        sum.run(tracks(&first), &performance);
        output.extend(bus(sum).left().iter().map(|sample| f64::from(*sample)));
    }
    output
}

const fn tracks(first: &TrackAudio) -> [&TrackAudio; TRACKS] {
    let silent = &TrackAudio::SILENT;
    [first, silent, silent, silent]
}

fn worst(click_at: impl Fn(f32, f32) -> f64) -> f64 {
    let phases = (0..PHASES).map(|phase| f32::from(u8::try_from(phase).unwrap()) / 32.0);
    let tones = phases.flat_map(|phase| [(40.0, phase), (55.0, phase)]);
    tones
        .map(|(hertz, phase)| click_at(hertz, phase))
        .fold(f64::NEG_INFINITY, f64::max)
}

fn mute(mixer: &mut Mixer, value: Norm) {
    mixer.apply(MixerChange::new(8, value)).unwrap();
}

#[test]
fn a_mute_a_solo_and_a_throw_do_not_click() {
    let nothing = |_: usize, _: &mut Mixer, _: &mut Performance| ();
    let mute_on = |block: usize, mixer: &mut Mixer, _: &mut Performance| {
        if block == EVENT {
            mute(mixer, Norm::ONE);
        }
    };
    let always_mute = |block: usize, mixer: &mut Mixer, _: &mut Performance| {
        if block == 0 {
            mute(mixer, Norm::ONE);
        }
    };
    let mute_off = |block: usize, mixer: &mut Mixer, _: &mut Performance| {
        if block == 0 {
            mute(mixer, Norm::ONE);
        } else if block == RISE {
            mute(mixer, Norm::ZERO);
        }
    };
    let other_solo = |block: usize, _: &mut Mixer, performance: &mut Performance| {
        *performance = performance.with_solo(track(1), block >= EVENT);
    };
    let throw = |block: usize, _: &mut Mixer, performance: &mut Performance| {
        *performance = performance
            .with_delay_throw(track(0), block >= EVENT)
            .with_reverb_throw(track(0), block >= EVENT);
    };
    let cases: [(&str, Bus, Event<'_>, Event<'_>); 8] = [
        ("mute", Sum::dry, &nothing, &mute_on),
        ("mute of the delay", Sum::delay, &nothing, &mute_on),
        ("end of a mute", Sum::dry, &always_mute, &mute_off),
        (
            "end of a mute of the delay",
            Sum::delay,
            &always_mute,
            &mute_off,
        ),
        ("solo of another track", Sum::dry, &nothing, &other_solo),
        (
            "solo of another track in the reverb",
            Sum::reverb,
            &nothing,
            &other_solo,
        ),
        ("throw to the delay", Sum::delay, &nothing, &throw),
        ("throw to the reverb", Sum::reverb, &nothing, &throw),
    ];
    let sends = |_| [0.25, 0.25];
    for (name, bus, without, event) in cases {
        let loudest = worst(|hertz, phase| {
            let before = play(hertz, phase, sends, bus, without);
            click(&before, &play(hertz, phase, sends, bus, event))
        });
        println!("{name}: {loudest:.1} dB");
        assert!(loudest < REPLACED, "{name}: {loudest} dB");
    }
    let sudden = worst(|hertz, phase| {
        let sends = |last| move |block| [if block < EVENT { 1.0 } else { last }, 0.0];
        let before = play(hertz, phase, sends(1.0), Sum::delay, nothing);
        click(
            &before,
            &play(hertz, phase, sends(0.0), Sum::delay, nothing),
        )
    });
    assert!(
        sudden > REPLACED + 20.0,
        "{sudden} dB for a straight line over a tick"
    );
}

/// Returns the loudest click of `blocks` blocks in a row in which the level of the mix moves
/// by `step` decibels each, starting from `from` decibels.
fn click_of_a_turn(from: f32, step: f32, blocks: usize) -> f64 {
    let level = |steps: usize| {
        let decibels = from + step * f32::from(u8::try_from(steps).unwrap());
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the level lies within the range of the parameter"
        )]
        let norm = ((60.0 + decibels) / 60.0 * 32_768.0) as u16;
        Norm::new(norm).unwrap()
    };
    worst(|hertz, phase| {
        let play = |is_turned: bool| {
            let mut stage = Stage::new();
            stage.set(6, level(0));
            stage.warm_up();
            let mut output = Vec::new();
            for block in 0..WINDOW / BLOCK {
                if is_turned {
                    stage.set(6, level((block + 1).saturating_sub(EVENT).min(blocks)));
                }
                let first = sine(hertz, phase, block, [0.0; 2]);
                let block = stage.render(tracks(&first));
                output.extend(block.left().iter().map(|sample| f64::from(*sample)));
            }
            output
        };
        click(&play(false), &play(true))
    })
}

#[test]
fn a_turned_level_of_the_mix_does_not_click() {
    let one_step = [(-6.0, -1.0, 1), (-7.0, 1.0, 1), (-40.0, 1.0, 1)];
    let slow = [(-6.0, -0.1, 8), (-6.8, 0.1, 8)];
    let fast = [(-6.0, -1.5, 8), (-18.0, 1.5, 8)];
    for (from, step, blocks) in one_step.into_iter().chain(slow).chain(fast) {
        let loudest = click_of_a_turn(from, step, blocks);
        println!("{loudest:.1} dB for {blocks} steps of {step} dB from {from} dB");
        assert!(
            loudest < REPLACED,
            "{loudest} dB for {blocks} steps of {step} dB"
        );
    }
}

#[test]
fn a_mute_and_its_end_move_only_their_track_among_four() {
    const PART: usize = Switch::POINT_FRAMES as usize;
    let levels = [1.0, 2.0, 4.0, 8.0].map(|level| audio(|_| level, [0.5, 0.25]));
    let tracks = [&levels[0], &levels[1], &levels[2], &levels[3]];
    let (mut mixer, mut curve) = (Mixer::new(), Switch::new(true));
    let mut present = 1.0;
    for block in 0..12 {
        if block == 1 || block == 5 {
            let is_heard = block == 5;
            mute(&mut mixer, if is_heard { Norm::ZERO } else { Norm::ONE });
            curve.set(is_heard);
        }
        let (sum, ..) = mixer.split();
        sum.run(tracks, &Performance::NONE);
        let parts = |bus: &StereoBlock| bus.left().as_chunks::<PART>().0.to_vec();
        let (dry, delay, reverb) = (parts(sum.dry()), parts(sum.delay()), parts(sum.reverb()));
        for ((dry, delay), reverb) in dry.iter().zip(&delay).zip(&reverb) {
            let end = curve.advance();
            for (frame, count) in (1..=Switch::POINT_FRAMES).enumerate() {
                let share = f32::from(count) / f32::from(Switch::POINT_FRAMES);
                let expected = 14.0 + present + (end - present) * share;
                for (sample, send) in [(dry, 1.0), (delay, 0.5), (reverb, 0.25)] {
                    let sample = sample[frame];
                    assert!(
                        (sample - send * expected).abs() < 1e-5,
                        "{block} {count}: {sample} {expected}"
                    );
                }
            }
            present = end;
        }
    }
}

/// Returns the last samples of the three buses after all movements have ended. Track n sends
/// the constant 2 to the power of n.
fn rest(mixer: &mut Mixer, performance: &Performance) -> [f32; 3] {
    let levels = [1.0, 2.0, 4.0, 8.0].map(|level| audio(|_| level, [0.5, 0.25]));
    let tracks = [&levels[0], &levels[1], &levels[2], &levels[3]];
    let (sum, ..) = mixer.split();
    for _ in 0..4 * FadeOut::FRAMES / BLOCK {
        sum.run(tracks, performance);
    }
    [sum.dry(), sum.delay(), sum.reverb()].map(|bus| bus.left()[BLOCK - 1])
}

#[test]
fn a_track_is_heard_if_it_is_not_mute_and_no_other_one_is_solo_alone() {
    let mut mixer = Mixer::new();
    for mutes in 0..16_u8 {
        for solos in 0..16_u8 {
            let mut performance = Performance::NONE;
            for number in 0..4 {
                let is = |bits: u8| bits >> number & 1 == 1;
                let value = if is(mutes) { Norm::ONE } else { Norm::ZERO };
                mixer.apply(MixerChange::new(8 + number, value)).unwrap();
                performance = performance.with_solo(track(number), is(solos));
            }
            let heard = !mutes & if solos == 0 { 15 } else { solos };
            let expected = f32::from(heard);
            assert_eq!(
                rest(&mut mixer, &performance),
                [expected, 0.5 * expected, 0.25 * expected],
                "{mutes:04b} {solos:04b}"
            );
        }
    }
}

#[test]
fn a_throw_sends_only_its_track_and_only_to_its_effect_at_full_level() {
    let mut mixer = Mixer::new();
    for number in 0..4 {
        let level = f32::from(1_u8 << number);
        let delay = Performance::NONE.with_delay_throw(track(number), true);
        assert_eq!(rest(&mut mixer, &delay), [15.0, 7.5 + 0.5 * level, 3.75]);
        let reverb = Performance::NONE.with_reverb_throw(track(number), true);
        let expected = [15.0, 7.5, 3.75 + 0.75 * level];
        assert_eq!(rest(&mut mixer, &reverb), expected);
    }
    mute(&mut mixer, Norm::ONE);
    let of_mute = Performance::NONE.with_delay_throw(track(0), true);
    assert_eq!(rest(&mut mixer, &of_mute), [14.0, 7.0, 3.5]);
}

#[test]
fn a_track_that_starts_mute_is_never_heard() {
    let mut mixer = Mixer::new();
    mute(&mut mixer, Norm::ONE);
    let loud = audio(|_| 1.0, [1.0, 1.0]);
    let (sum, ..) = mixer.split();
    sum.run(tracks(&loud), &Performance::NONE);
    for bus in [sum.dry(), sum.delay(), sum.reverb()] {
        assert!(bus.left().iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn a_send_moves_in_a_straight_line_over_each_tick() {
    let mut mixer = Mixer::new();
    let mut loud = audio(|_| 1.0, [0.0, 0.0]);
    let (sum, ..) = mixer.split();
    let ends = [0.5, 0.25, 1.0, 0.0];
    for ((_, mut tick), end) in loud.ticks_mut().zip(ends) {
        tick.set_sends([end, 0.0]);
    }
    for mut last in [ends[0], ends[3]] {
        sum.run(tracks(&loud), &Performance::NONE);
        let ticks = sum.delay().left().chunks(BLOCK / ends.len());
        for (tick, end) in ticks.zip(ends) {
            let step = (end - last) / f32::from(u8::try_from(tick.len()).unwrap());
            for (sample, frame) in tick.iter().zip(1_u8..) {
                let expected = last + step * f32::from(frame);
                assert!((sample - expected).abs() < 1e-5, "{sample} {expected}");
            }
            last = end;
        }
    }
}

#[test]
fn the_effects_ring_on_after_a_mute_and_a_solo() {
    let loud = audio(|frame| if frame % 50 < 25 { 0.5 } else { -0.5 }, [1.0, 1.0]);
    for is_solo in [false, true] {
        let mut stage = Stage::new();
        stage.warm_up();
        for _ in 0..200 {
            stage.render(tracks(&loud));
        }
        if is_solo {
            stage.performance = stage.performance.with_solo(track(3), true);
        } else {
            mute(&mut stage.mixer, Norm::ONE);
        }
        let mut levels = Vec::new();
        for _ in 0..300 {
            let block = stage.render(tracks(&loud));
            levels.push(
                block
                    .left()
                    .iter()
                    .map(|sample| sample.abs())
                    .fold(0.0, f32::max),
            );
        }
        assert!(levels[3..200].iter().all(|level| *level > 0.02));
        assert!(levels[280] < levels[10]);
    }
}
