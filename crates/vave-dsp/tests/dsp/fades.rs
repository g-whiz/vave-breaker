use core::{f64::consts::TAU, ops::Range};

use vave_dsp::{
    FadeOut, RangeError, StereoGain, TICK_FRAMES,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
    filter::{Cutoff, Filter, Output, Resonance},
};

use crate::support::SAMPLE_RATE;

const TICK: usize = TICK_FRAMES as usize;
const WINDOW: u16 = 2048;

/// The most energy that may lie in the band of a click, in decibels relative to all
/// energy.
const LIMIT: f64 = -60.0;

/// The parts of a turn at which a sine is when its fade begins. The other half of the
/// turn gives the same energies.
fn phases() -> impl Iterator<Item = f64> {
    (0..16_u8).map(|step| f64::from(step) / 32.0)
}

fn tone(hertz: f64, start: f64, frame: i32) -> f64 {
    (TAU * (hertz / SAMPLE_RATE * f64::from(frame) + start)).sin()
}

/// The energies of an event relative to all energy, in decibels.
#[derive(Clone, Copy, Debug)]
struct Shares {
    /// From 500 Hz to 2 kHz.
    click: f64,
    /// Above 2 kHz.
    above: f64,
}

/// Measures `signal`, which gives the sample of each frame, counted from the middle of a
/// Hann window.
fn shares(signal: impl Fn(i32) -> f64) -> Shares {
    let length = usize::from(WINDOW);
    let circle: Vec<f64> = (0..WINDOW)
        .map(|place| (TAU * f64::from(place) / f64::from(WINDOW)).cos())
        .collect();
    let weighted: Vec<f64> = (-i32::from(WINDOW / 2)..)
        .zip(&circle)
        .map(|(frame, cos)| signal(frame) * (0.5 - 0.5 * cos))
        .collect();
    let energy = |bin: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, sample) in weighted.iter().enumerate() {
            real += sample * circle[place * bin % length];
            imaginary += sample * circle[(place * bin + length / 4) % length];
        }
        real * real + imaginary * imaginary
    };
    let sum = |band: Range<f64>| -> f64 {
        (0..=WINDOW / 2)
            .filter(|bin| band.contains(&(f64::from(*bin) * SAMPLE_RATE / f64::from(WINDOW))))
            .map(|bin| energy(bin.into()))
            .sum()
    };
    let squares: f64 = weighted.iter().map(|sample| sample * sample).sum();
    let all = 0.5 * (f64::from(WINDOW) * squares + energy(0) + energy(length / 2));
    let click = sum(500.0..2000.0);
    let above = all - sum(0.0..500.0) - click;
    Shares {
        click: 10.0 * (click / all).log10(),
        above: 10.0 * (above / all).log10(),
    }
}

/// Returns the largest shares over all phases of a sine that `event` changes, where
/// `event` gets the phase.
fn worst(event: impl Fn(f64) -> Shares) -> Shares {
    let none = Shares {
        click: f64::NEG_INFINITY,
        above: f64::NEG_INFINITY,
    };
    phases().map(event).fold(none, |worst, shares| Shares {
        click: worst.click.max(shares.click),
        above: worst.above.max(shares.above),
    })
}

/// Returns the level at `frame`, where `levels` begin with frame 1.
fn level_at(levels: &[f64], frame: i32) -> f64 {
    usize::try_from(frame - 1).map_or(1.0, |place| levels.get(place).copied().unwrap_or(0.0))
}

/// Measures a full-scale sine that fades along `levels`.
fn faded(hertz: f64, start: f64, levels: &[f64]) -> Shares {
    shares(|frame| tone(hertz, start, frame) * level_at(levels, frame))
}

/// Prints the shares of a fade, and returns the largest click of the two lowest sines.
fn click(name: &str, levels: &[f64]) -> f64 {
    let tones = [40.0, 55.0, 110.0, 200.0];
    let shares = tones.map(|hertz| worst(|start| faded(hertz, start, levels)));
    let clicks = shares.map(|shares| shares.click);
    let above = shares.map(|shares| shares.above);
    println!("{name}: {clicks:.1?} dB at {tones:?} Hz, and {above:.1?} dB above 2 kHz");
    clicks[0].max(clicks[1])
}

fn linear(frames: u16) -> Vec<f64> {
    (1..=frames)
        .map(|frame| 1.0 - f64::from(frame) / f64::from(frames))
        .collect()
}

/// Returns half a cosine that is drawn in straight parts of `part` frames.
fn half_cosine(frames: u16, part: u16) -> Vec<f64> {
    let curve = |frame: u16| 0.5 + 0.5 * (0.5 * TAU * f64::from(frame) / f64::from(frames)).cos();
    (1..=frames)
        .map(|frame| {
            let start = (frame - 1) / part * part;
            let (from, to) = (curve(start), curve(start + part));
            from + (to - from) * f64::from(frame - start) / f64::from(part)
        })
        .collect()
}

fn fade_out() -> Vec<f64> {
    let mut fade = StereoGain::new(1.0, 1.0).fade_out();
    let mut levels = Vec::new();
    while !fade.is_over() {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        fade.add(&[1.0; TICK], &mut left, &mut right);
        levels.extend(left.map(f64::from));
    }
    levels
}

/// Returns the levels of a note that is released at a level of 1.
fn released(release: Release) -> Vec<f64> {
    let mut envelope = Envelope::new(Attack::MIN, Decay::MIN, Sustain::MAX, release);
    envelope.start();
    envelope.process(&mut [1.0; 128]);
    assert_eq!(envelope.level().to_bits(), 1.0_f32.to_bits());
    envelope.release();
    let mut levels = [1.0; WINDOW as usize / 2];
    envelope.process(&mut levels);
    levels.map(f64::from).into()
}

#[test]
fn the_measure_repeats_known_values() {
    for (levels, known) in [
        (linear(32), -23.3),
        (linear(128), -39.1),
        (linear(441), -51.3),
        (half_cosine(441, 1), -69.4),
    ] {
        let level = faded(55.0, 0.25, &levels).click;
        assert!((level - known).abs() < 1.0, "{level} dB and not {known} dB");
    }
}

#[test]
fn a_fade_along_half_a_cosine_needs_384_frames_in_parts_of_32() {
    let [clicks, coarse] = [32, 64].map(|part| {
        [256, 384, 448].map(|frames| {
            let name = format!("half a cosine over {frames} frames in parts of {part}");
            click(&name, &half_cosine(frames, part))
        })
    });
    assert!(clicks[0] > LIMIT);
    assert!(clicks[1..].iter().all(|click| *click < LIMIT));
    assert!(coarse.iter().all(|click| *click > LIMIT));

    let kernel = fade_out();
    assert_eq!(kernel.len(), FadeOut::FRAMES);
    let click = click("the fade of the crate", &kernel);
    assert!((click - clicks[0]).abs() < 0.1, "{click} dB");
}

#[test]
fn the_shortest_release_follows_from_its_click() {
    let releases = [0.03, 0.04, 0.06, 0.08, 0.1].map(|seconds| Release::new(seconds).unwrap());
    let clicks = releases.map(|release| click(&format!("{release:?}"), &released(release)));
    let quiet = releases
        .iter()
        .zip(clicks)
        .find(|(_, click)| *click < LIMIT)
        .map(|(release, _)| *release);
    assert_eq!(Release::MIN, quiet.unwrap_or(releases[0]));
    assert!(clicks[0] < -44.9, "{} dB", clicks[0]);
    assert!(clicks.is_sorted_by(|short, long| short > long));
}

/// Returns the levels, relative to the old one, of a held note that another takes over
/// with `gain` times its gain.
fn taken_over(gain: f32, decay: Decay, sustain: Sustain) -> Vec<f64> {
    let mut envelope = Envelope::new(Attack::MIN, Decay::MIN, Sustain::MAX, Release::MIN);
    envelope.start();
    envelope.process(&mut [1.0; 128]);
    envelope.set(Attack::MIN, decay, sustain, Release::MIN);
    envelope.scale(1.0 / gain);
    envelope.start();
    let mut levels = [gain; WINDOW as usize / 2];
    envelope.process(&mut levels);
    levels.map(f64::from).into()
}

#[test]
fn a_takeover_by_a_quieter_note_clicks_no_more_than_a_release_or_its_own_decay() {
    let release = click("the shortest release", &released(Release::MIN));
    for (gain, sustain) in [
        (0.25, 1.0),
        (0.81, 1.0),
        (0.0625, 1.0),
        (0.25, 0.7),
        (0.25, 0.0),
    ] {
        for seconds in [0.002, 0.01, 0.03, 0.05, 0.4] {
            let levels = taken_over(
                gain,
                Decay::new(seconds).unwrap(),
                Sustain::new(sustain).unwrap(),
            );
            let level = click(
                &format!("gain {gain}, sustain {sustain}, decay {seconds}"),
                &levels,
            );
            let has_no_short_decay = sustain > 0.99 || seconds >= 0.03;
            let limit = if has_no_short_decay {
                release + 0.1
            } else {
                -37.0
            };
            assert!(level < limit, "{level} dB");
        }
    }
}

#[test]
fn a_crossfade_into_a_filter_clicks_as_little_as_a_fade() -> Result<(), RangeError> {
    let levels = fade_out();
    for (output, cutoff) in [
        (Output::Low, 100.0),
        (Output::Low, 1000.0),
        (Output::High, 1000.0),
    ] {
        let filter = Filter::new(output, Cutoff::new(cutoff)?, Resonance::new(0.7)?);
        for hertz in [40.0, 55.0] {
            let level = worst(|start| {
                let mut filter = filter.clone();
                let first = -i32::from(WINDOW) * 8;
                let mut filtered: Vec<f32> = (first..i32::from(WINDOW))
                    .map(|frame| to_sample(tone(hertz, start, frame)))
                    .collect();
                filter.process_mono(&mut filtered);
                shares(|frame| {
                    let dry = level_at(&levels, frame);
                    let place = usize::try_from(frame - first).unwrap();
                    dry * tone(hertz, start, frame) + (1.0 - dry) * f64::from(filtered[place])
                })
            })
            .click;
            println!("{output:?} at {cutoff} Hz, {hertz} Hz: {level:.1} dB");
            assert!(level < -54.9, "{level} dB");
        }
    }
    Ok(())
}

#[test]
fn a_filter_changes_its_output_without_a_click() -> Result<(), RangeError> {
    let outputs = [Output::Low, Output::Band, Output::High];
    let (cutoff, resonance) = (Cutoff::new(71.0)?, Resonance::new(1.5)?);
    for (old, new) in outputs
        .into_iter()
        .flat_map(|old| outputs.map(|new| (old, new)))
        .filter(|(old, new)| old != new)
    {
        for hertz in [40.0, 55.0] {
            let level = worst(|start| {
                let first = -i32::from(WINDOW) * 8;
                let mut filter = Filter::new(old, cutoff, resonance);
                let mut signal: Vec<f32> = (first..i32::from(WINDOW))
                    .map(|frame| to_sample(tone(hertz, start, frame)))
                    .collect();
                let (before, after) = signal.split_at_mut(usize::from(WINDOW) * 8);
                filter.process_mono(before);
                filter.set(new, cutoff, resonance);
                filter.process_mono(after);
                shares(|frame| f64::from(signal[usize::try_from(frame - first).unwrap()]))
            })
            .click;
            println!("{old:?} to {new:?}, {hertz} Hz: {level:.1} dB");
            assert!(level < -48.5, "{level} dB");
        }
    }
    Ok(())
}

#[expect(clippy::cast_possible_truncation, reason = "a signal holds f32")]
fn to_sample(value: f64) -> f32 {
    value as f32
}
