use core::{f64::consts::TAU, ops::Range};

use vave_dsp::{SAMPLE_RATE, decoder::STEP_SIZES};
use vave_engine::{
    Recording, SampleFormat,
    overload::{Cycles, Sharing, TrackLoad, plan},
};

use super::stage::{PLAIN, Press, Stage, chop, down, parts, recording, up};

pub(crate) const WINDOW: usize = 2048;
/// The frame at which the event begins, in the middle of the window.
const EVENT: u32 = 2048;
/// The length of the sound in frames, up to the end of the window.
const LENGTH: usize = EVENT as usize + WINDOW / 2;

/// The largest speed. A low tone then has so many samples in a cycle that the noise of
/// 3 bits lies far below a click.
const SPEED: u16 = 4;

pub(crate) const PHASES: usize = 16;

/// The most energy that the end of a replaced chop may put between 500 Hz and 2 kHz, in
/// decibels relative to all energy.
pub(crate) const REPLACED: f64 = -54.5;
const RELEASED: f64 = -44.5;

/// The same for a chop that a plan ends in the ring-down, measured with sines.
const STOPPED: f64 = -49.5;

/// The same for a release that begins with the fade at the end of a chop.
const RELEASED_AT_THE_END: f64 = -43.5;

/// Returns the energy that an event adds from 500 Hz to 2 kHz, in decibels relative to all
/// energy of the sound with the event. A Hann window weights both.
pub(crate) fn click(without: &[f64], with: &[f64]) -> f64 {
    let added: Vec<f64> = without.iter().zip(with).map(|(a, b)| a - b).collect();
    decibels(energies(&added).0, energies(with).1)
}

fn decibels(part: f64, all: f64) -> f64 {
    10.0 * (part / all).log10()
}

/// Returns the energy from 500 Hz to 2 kHz, and all energy.
fn energies(signal: &[f64]) -> (f64, f64) {
    let circle: Vec<f64> = (0..WINDOW)
        .map(|place| (TAU * to_f64(place) / to_f64(WINDOW)).cos())
        .collect();
    let weighted: Vec<f64> = signal
        .iter()
        .zip(&circle)
        .map(|(sample, cosine)| sample * (0.5 - 0.5 * cosine))
        .collect();
    let energy = |bin: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, sample) in weighted.iter().enumerate() {
            real += sample * circle[place * bin % WINDOW];
            imaginary += sample * circle[(place * bin + WINDOW / 4) % WINDOW];
        }
        real * real + imaginary * imaginary
    };
    let band: Range<f64> = 500.0..2000.0;
    let bin_width = f64::from(SAMPLE_RATE) / to_f64(WINDOW);
    let of_band: f64 = (0..=WINDOW / 2)
        .filter(|bin| band.contains(&(to_f64(*bin) * bin_width)))
        .map(energy)
        .sum();
    let squares: f64 = weighted.iter().map(|sample| sample * sample).sum();
    let all = 0.5 * (to_f64(WINDOW) * squares + energy(0) + energy(WINDOW / 2));
    (of_band, all)
}

fn to_f64(number: usize) -> f64 {
    f64::from(u32::try_from(number).unwrap())
}

/// Returns a sine whose event comes at `phase`, in parts of half a turn. As many samples of
/// silence follow it, which are the second chop.
fn sine(hertz: f64, phase: usize) -> Vec<u8> {
    tone(hertz, phase, SPEED)
}

fn tone(hertz: f64, phase: usize, speed: u16) -> Vec<u8> {
    let step = hertz / (f64::from(SAMPLE_RATE) * f64::from(speed));
    let event = f64::from(EVENT) * f64::from(speed);
    let half = to_f64(phase) / to_f64(2 * PHASES);
    let length = LENGTH.next_multiple_of(505) * usize::from(speed.max(3));
    let samples: Vec<i32> = (0..length)
        .map(|place| (TAU * (step * (to_f64(place) - event) + half)).sin())
        .map(|sample| {
            #[expect(clippy::cast_possible_truncation, reason = "the product has 16 bits")]
            let sample = (0.9 * 32_768.0 * sample) as i32;
            sample
        })
        .collect();
    let mut data: Vec<u8> = samples.chunks(505).flat_map(encode).collect();
    data.resize(2 * data.len(), 0);
    data
}

/// Encodes a block and takes for each sample the code that comes nearest to it.
fn encode(samples: &[i32]) -> Vec<u8> {
    let (mut sample, mut index) = (samples[0], 0_usize);
    let first = (samples[1] - sample).unsigned_abs();
    while index < 88 && u32::from(STEP_SIZES[index]) < first {
        index += 1;
    }
    let mut block = sample.to_le_bytes()[..2].to_vec();
    block.push(u8::try_from(index).unwrap());
    let codes: Vec<u32> = samples[1..]
        .iter()
        .map(|wanted| {
            let step = i32::from(STEP_SIZES[index]);
            let sizes = [0, step >> 1, step, step + (step >> 1)].map(|size| size + (step >> 3));
            let distance = wanted - sample;
            let error = |code: &usize| (sizes[*code] - distance.abs()).abs();
            let code = (0..4).min_by_key(error).unwrap();
            sample += sizes[code] * if distance < 0 { -1 } else { 1 };
            index = [
                index.saturating_sub(1),
                index.saturating_sub(1),
                index + 2,
                index + 6,
            ][code]
                .min(88);
            u32::from(distance < 0) << 2 | u32::try_from(code).unwrap()
        })
        .collect();
    for group in codes.chunks(8) {
        let codes = group.iter().rev().fold(0, |codes, code| codes << 3 | code);
        block.extend(&codes.to_le_bytes()[..3]);
    }
    block
}

/// Returns the sound of `presses` in the window around the event.
fn window(data: &[u8], presses: &[Press]) -> Vec<f64> {
    let samples = u32::try_from(data.len() / 192 * 505).unwrap();
    let rate = SAMPLE_RATE * f32::from(SPEED);
    let recording = Recording::new(SampleFormat::ThreeBit, data, rate, samples, 1).unwrap();
    let frames = u32::try_from(LENGTH).unwrap();
    let sound = Stage::play(&[recording], &parts(samples, 2), &PLAIN, presses, frames);
    let part = &sound[LENGTH - WINDOW..LENGTH];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

/// Returns the sound in the window if a plan ends the chop at the event.
fn window_with_plan(data: &[u8]) -> Vec<f64> {
    let samples = u32::try_from(data.len() / 192 * 505).unwrap();
    let rate = SAMPLE_RATE * f32::from(SPEED);
    let recording = Recording::new(SampleFormat::ThreeBit, data, rate, samples, 1).unwrap();
    let mut stage = Stage::new(&[recording], &parts(samples, 2), &PLAIN);
    stage.press(&[down(0, 0)]);
    stage.run(EVENT);
    let loads = stage.sampler.voice_loads(Cycles::new(30_000));
    let track = TrackLoad::new(Sharing::Single, Cycles::ZERO).with_voices(loads);
    let [plan] = plan(&[track], Cycles::ZERO).tracks();
    stage.sampler.follow_plan(plan, &mut stage.modulation);
    stage.run(u32::try_from(LENGTH).unwrap());
    let part = &stage.audio[0][LENGTH - WINDOW..LENGTH];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

/// Returns the loudest click of `event` for sines of 40 and 55 Hz at all phases.
fn worst_click(event: impl Fn(&[u8], &[f64]) -> Vec<f64>) -> f64 {
    let mut worst = f64::NEG_INFINITY;
    for hertz in [40.0, 55.0] {
        for phase in 0..PHASES {
            let data = sine(hertz, phase);
            let held = window(&data, &[down(0, 0)]);
            worst = worst.max(click(&held, &event(&data, &held)));
        }
    }
    worst
}

#[test]
fn the_noise_of_the_format_lies_far_below_a_click() {
    for hertz in [40.0, 55.0] {
        let held = window(&sine(hertz, 0), &[down(0, 0)]);
        let (of_band, all) = energies(&held);
        assert!(decibels(of_band, all) < REPLACED - 10.0);
    }
}

#[test]
fn a_chop_that_a_plan_ends_clicks_far_less_than_a_cut() {
    let worst = worst_click(|data, _| window_with_plan(data));
    let cut = worst_click(|_, held| {
        let (before, _) = held.split_at(WINDOW / 2);
        before.iter().copied().chain([0.0; WINDOW / 2]).collect()
    });
    assert!(worst < STOPPED, "{worst} dB");
    assert!(worst < cut - 18.0, "{worst} dB beside {cut} dB");
}

#[test]
fn a_replaced_chop_clicks_no_more_than_its_fade_may() {
    let worst = worst_click(|data, _| window(data, &[down(0, 0), down(EVENT, 1)]));
    assert!(worst < REPLACED, "{worst} dB");
    assert!(worst > REPLACED - 2.0, "{worst} dB");
}

#[test]
fn a_released_chop_clicks_no_more_than_the_shortest_release_may() {
    let worst = worst_click(|data, _| window(data, &[down(0, 0), up(EVENT, 0)]));
    assert!(worst < RELEASED, "{worst} dB");
    assert!(worst > RELEASED - 2.0, "{worst} dB");
}

#[test]
fn a_linear_fade_over_a_tick_fails_both_limits() {
    let worst = worst_click(|_, held| {
        let mut faded = held.to_vec();
        for (passed, sample) in faded[WINDOW / 2..].iter_mut().enumerate() {
            *sample *= (1.0 - to_f64(passed + 1) / 32.0).max(0.0);
        }
        faded
    });
    assert!(worst > RELEASED + 10.0, "{worst} dB");
}

/// The pitch in semitones for a time in milliseconds after the event.
type Rise = fn(f32) -> f32;

/// Returns the sound of a chop that plays a tone at its original speed, in the window around
/// the event, at which its fade begins.
fn ending(data: &[u8], rise: Rise, ends: bool, others: &[Press]) -> Vec<f64> {
    let semitones = move |frame: u32| rise(milliseconds_after_event(frame));
    let samples = u32::try_from(data.len() / 192 * 505).unwrap();
    let ticks = (0..EVENT).step_by(32);
    let place: f32 = ticks.map(|frame| 32.0 * speed(semitones(frame))).sum();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a place in a recording of a few thousand samples"
    )]
    let end = (place + 287.0 * speed(semitones(EVENT))) as u32;
    let chops = [chop(0, 0, if ends { end } else { samples })];
    let mut stage = Stage::new(&[recording(data, samples, 1)], &chops, &PLAIN);
    stage.pitch = Some(Box::new(semitones));
    stage.press(&[down(0, 0)]);
    stage.press(others);
    stage.run(u32::try_from(LENGTH).unwrap());
    let part = &stage.audio[0][LENGTH - WINDOW..LENGTH];
    part.iter().map(|sample| f64::from(*sample)).collect()
}

fn milliseconds_after_event(frame: u32) -> f32 {
    let frames = i16::try_from(frame).unwrap() - i16::try_from(EVENT).unwrap();
    f32::from(frames) * 1000.0 / SAMPLE_RATE
}

fn speed(semitones: f32) -> f32 {
    (semitones / 12.0).exp2()
}

/// Calls `measure` with tones of 40 and 55 Hz at all phases, and returns its largest result.
fn worst_tone(measure: impl Fn(&[u8]) -> f64) -> f64 {
    let tones = [40.0, 55.0]
        .into_iter()
        .flat_map(|hertz| (0..PHASES).map(move |phase| tone(hertz, phase, 1)));
    tones
        .map(|data| measure(&data))
        .fold(f64::NEG_INFINITY, f64::max)
}

#[test]
fn the_end_of_a_chop_clicks_no_more_than_its_fade_may() {
    let worst = worst_tone(|data| {
        let held = ending(data, |_| 0.0, false, &[]);
        click(&held, &ending(data, |_| 0.0, true, &[]))
    });
    assert!(worst < REPLACED, "{worst} dB");
    assert!(worst > REPLACED - 2.0, "{worst} dB");
}

#[test]
fn a_release_during_the_fade_at_the_end_of_a_chop_clicks_little_more_than_alone() {
    let mut loudest = f64::NEG_INFINITY;
    for frame in (EVENT - 64..EVENT + 256).step_by(16) {
        let worst = worst_tone(|data| {
            let held = ending(data, |_| 0.0, false, &[]);
            click(&held, &ending(data, |_| 0.0, true, &[up(frame, 0)]))
        });
        println!("{worst:.1} dB for a release at {frame}");
        loudest = loudest.max(worst);
    }
    assert!(loudest < RELEASED_AT_THE_END, "{loudest} dB");
    assert!(loudest > RELEASED_AT_THE_END - 2.0, "{loudest} dB");
}

/// The comparison with the sound that goes on fails here, because that one holds the click of
/// the pitch itself. The limit applies to the sound that ends, and is 0.5 dB higher, because
/// the fastest rise ends at 220 Hz, whose own fade lies nearer to the band. It holds for these
/// curves only.
#[test]
fn the_end_of_a_chop_does_not_click_while_its_pitch_rises() {
    let rises: [(&str, Rise); 8] = [
        ("12 semitones in 100 ms", |ms| {
            (0.12 * ms + 6.0).clamp(0.0, 12.0)
        }),
        ("12 semitones in 20 ms", |ms| {
            (0.6 * ms + 6.0).clamp(0.0, 12.0)
        }),
        ("12 semitones in 20 ms from the fade on", |ms| {
            (0.6 * ms).clamp(0.0, 12.0)
        }),
        ("12 semitones in 5 ms from the fade on", |ms| {
            (2.4 * ms).clamp(0.0, 12.0)
        }),
        ("24 semitones in 20 ms", |ms| {
            (1.2 * ms + 12.0).clamp(0.0, 24.0)
        }),
        ("24 semitones in 5 ms from the fade on", |ms| {
            (4.8 * ms).clamp(0.0, 24.0)
        }),
        (
            "a jump of 12 semitones",
            |ms| if ms > 1.0 { 12.0 } else { 0.0 },
        ),
        (
            "a jump of 24 semitones",
            |ms| if ms > 1.0 { 24.0 } else { 0.0 },
        ),
    ];
    for (name, rise) in rises {
        let worst = worst_tone(|data| {
            let (of_band, all) = energies(&ending(data, rise, true, &[]));
            decibels(of_band, all)
        });
        println!("{worst:.1} dB for {name}");
        assert!(worst < REPLACED + 0.5, "{worst} dB for {name}");
    }
}
