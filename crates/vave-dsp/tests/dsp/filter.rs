use core::f64::consts::{PI, TAU};

use vave_dsp::{
    Crossfade,
    filter::{BandPass, Cutoff, Filter, FixedFilter, HighPass, Output, Resonance},
};

use crate::support::{
    SAMPLE_RATE, decibels,
    random::Random,
    range::assert_range,
    response::Response,
    spectrum::Spectrum,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = vave_dsp::TICK_FRAMES as usize;

const OUTPUTS: [Output; 3] = [Output::Low, Output::Band, Output::High];

fn filter(output: Output, cutoff: f32, resonance: f32) -> Filter {
    let mut filter = Filter::new(output, Cutoff::MIN, Resonance::MIN);
    set(&mut filter, output, cutoff, resonance);
    filter.process(&mut [0.0; TICK], &mut [0.0; TICK]);
    filter
}

fn set(filter: &mut Filter, output: Output, cutoff: f32, resonance: f32) {
    let cutoff = Cutoff::new(cutoff).unwrap();
    filter.set(output, cutoff, Resonance::new(resonance).unwrap());
}

/// Returns the gain in decibels of the analogue filter whose frequencies the
/// trapezoidal rule maps onto those below half the sample rate.
fn analytic_gain(output: Output, cutoff: f32, resonance: f32, hertz: f64) -> f64 {
    let ratio = (PI * hertz / SAMPLE_RATE).tan() / (PI * f64::from(cutoff) / SAMPLE_RATE).tan();
    let damped = ratio / f64::from(resonance);
    let above = match output {
        Output::Low => 1.0,
        Output::Band => damped,
        Output::High => ratio * ratio,
    };
    decibels(above / (1.0 - ratio * ratio).hypot(damped))
}

#[test]
fn a_cutoff_keeps_its_range() {
    assert_range(Cutoff::new, Cutoff::hertz, 20.0, 20_000.0);
}

#[test]
fn a_resonance_keeps_its_range() {
    assert_range(Resonance::new, Resonance::value, 0.5, 40.0);
}

#[test]
fn the_state_is_small() {
    assert!(size_of::<Filter>() <= 72, "{}", size_of::<Filter>());
}

#[test]
fn every_output_has_its_analytic_response() {
    for cutoff in [100.0, 1000.0, 8000.0] {
        for resonance in [0.5, 2.0, 20.0] {
            for output in OUTPUTS {
                let mut filter = filter(output, cutoff, resonance);
                Response::of(400, |left, right| filter.process(left, right))
                    .assert_matches(|hertz| analytic_gain(output, cutoff, resonance, hertz), 0.1);
            }
        }
    }
}

#[test]
fn the_gain_at_the_cutoff_follows_the_resonance() {
    for (output, expected) in [
        (Output::Low, 20.0),
        (Output::Band, 1.0),
        (Output::High, 20.0),
    ] {
        for cutoff in [100.0, 1000.0, 8000.0] {
            let mut filter = filter(output, cutoff, 20.0);
            let gain = Response::of(400, |left, right| filter.process(left, right))
                .decibels(f64::from(cutoff));
            let error = gain - decibels(expected);
            assert!(error.abs() < 0.1, "{output:?} at {cutoff}: {error} dB");
        }
    }
}

#[test]
fn a_split_changes_nothing() {
    for output in OUTPUTS {
        assert_splits_change_nothing(|| {
            let mut filter = filter(output, 1000.0, 2.0);
            move |left: &mut [f32], right: &mut [f32]| filter.process(left, right)
        });
    }
}

#[test]
fn a_split_during_a_change_changes_nothing() {
    assert_splits_change_nothing(|| {
        let mut filter = filter(Output::Low, 100.0, 20.0);
        set(&mut filter, Output::High, 9000.0, 0.5);
        move |left: &mut [f32], right: &mut [f32]| filter.process(left, right)
    });
}

#[test]
fn one_channel_sounds_like_the_left_one_of_two() {
    let mut random = Random::new(3);
    for (from, to) in [
        (Output::Low, Output::High),
        (Output::High, Output::Band),
        (Output::Band, Output::Low),
    ] {
        let mut stereo = filter(from, 300.0, 4.0);
        set(&mut stereo, to, 5000.0, 0.7);
        let mut mono = stereo.clone();
        for length in [5, 128, 1, 77] {
            let mut left = vec![0.0; length];
            random.fill(&mut left);
            let mut samples = left.clone();
            stereo.process(&mut left, &mut vec![0.0; length]);
            mono.process_mono(&mut samples);
            assert_eq!(samples, left, "{to:?}, {length} frames");
        }
    }
}

#[test]
fn a_changed_filter_ends_up_like_a_new_one() {
    for output in OUTPUTS {
        let (cutoff, resonance) = (Cutoff::new(3000.0).unwrap(), Resonance::new(7.0).unwrap());
        let mut new = Filter::new(output, cutoff, resonance);
        let mut changed = filter(output, 3000.0, 7.0);
        let mut random = Random::new(11);
        let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
        random.fill(&mut left);
        random.fill(&mut right);
        let (mut other_left, mut other_right) = (left, right);
        new.process(&mut left, &mut right);
        changed.process(&mut other_left, &mut other_right);
        assert_eq!(left.map(f32::to_bits), other_left.map(f32::to_bits));
        assert_eq!(right.map(f32::to_bits), other_right.map(f32::to_bits));
    }
}

/// Returns the largest step between two frames of the output for an input of 1,
/// before and after a change of the parameters.
fn largest_steps(from: (Output, f32, f32), to: (Output, f32, f32)) -> [f32; 2] {
    let mut filter = filter(from.0, from.1, from.2);
    let mut last = None;
    [false, true].map(|change| {
        if change {
            set(&mut filter, to.0, to.1, to.2);
        }
        let mut largest = 0.0_f32;
        for frame in 0..20_000 {
            let (mut left, mut right) = ([1.0], [1.0]);
            filter.process(&mut left, &mut right);
            if frame >= 19_000 || change {
                largest = largest.max((left[0] - last.unwrap_or(left[0])).abs());
            }
            last = Some(left[0]);
        }
        largest
    })
}

#[test]
fn a_change_of_the_output_is_a_crossfade_and_the_newest_one_waits() {
    const FRAMES: usize = Crossfade::FRAMES;
    let mut random = Random::new(5);
    let mut changed = filter(Output::Low, 700.0, 3.0);
    let mut plain = OUTPUTS.map(|output| filter(output, 700.0, 3.0));
    let ends = [(0, 0), (0, 2), (2, 1), (1, 1)];
    for (part, (old, new)) in ends.into_iter().enumerate() {
        let mut fade = Crossfade::new();
        for tick in 0..FRAMES / TICK {
            match (part, tick) {
                (1, 0) => set(&mut changed, Output::High, 700.0, 3.0),
                (1, 2) => set(&mut changed, Output::Low, 700.0, 3.0),
                (1, 5) => set(&mut changed, Output::Band, 700.0, 3.0),
                _ => {}
            }
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            random.fill(&mut left);
            random.fill(&mut right);
            let of_outputs = plain.each_mut().map(|filter| {
                let (mut left, mut right) = (left, right);
                filter.process(&mut left, &mut right);
                [left, right]
            });
            let [mut wanted_left, mut wanted_right] = of_outputs[new];
            fade.process(&of_outputs[old], &mut wanted_left, &mut wanted_right);
            changed.process(&mut left, &mut right);
            let wanted = wanted_left.iter().chain(&wanted_right);
            for (sample, wanted) in left.iter().chain(&right).zip(wanted) {
                assert!((sample - wanted).abs() < 1e-5, "{sample} and not {wanted}");
            }
        }
    }
}

#[test]
fn a_change_does_not_click() {
    let [before, after] = largest_steps((Output::Low, 1000.0, 2.0), (Output::High, 1000.0, 2.0));
    assert!(before < 0.001, "{before}");
    assert!(after < 0.04, "a jump of 1 is spread into steps of {after}");
    let [_, after] = largest_steps((Output::Low, 100.0, 2.0), (Output::Low, 15_000.0, 2.0));
    assert!(after < 0.001, "{after}");
}

#[test]
fn a_change_of_the_cutoff_by_an_octave_during_a_tone_does_not_click() {
    let steps = |changed: bool| {
        let mut filter = filter(Output::High, 1000.0, 0.5);
        let mut samples = Vec::new();
        for frame in 0..4000_u16 {
            if changed && frame == 3011 {
                set(&mut filter, Output::High, 2000.0, 0.5);
            }
            let phase = u32::from(frame).wrapping_mul(97_391_549);
            let (mut left, mut right) = ([vave_dsp::sine(phase)], [0.0]);
            filter.process(&mut left, &mut right);
            samples.extend(left);
        }
        samples[3000..].windows(2).fold(0.0_f32, |largest, pair| {
            largest.max((pair[1] - pair[0]).abs())
        })
    };
    let (steady, changed) = (steps(false), steps(true));
    assert!(changed < 1.1 * steady, "{changed} instead of {steady}");
}

#[test]
#[expect(clippy::cast_possible_truncation, reason = "the filter takes f32")]
fn a_cutoff_that_moves_on_every_tick_adds_no_noise() {
    for output in OUTPUTS {
        for resonance in [0.7, 5.0] {
            let mut filter = filter(output, 1000.0, resonance);
            let mut left: Vec<f32> = (0..32_768_u32)
                .map(|frame| (TAU * 440.0 / SAMPLE_RATE * f64::from(frame)).sin() as f32)
                .collect();
            let mut right = left.clone();
            for (tick, (left, right)) in
                (0_u16..).zip(left.chunks_mut(TICK).zip(right.chunks_mut(TICK)))
            {
                let octaves = 2.0 * (f32::from(tick) * 0.02).sin();
                set(&mut filter, output, 1000.0 * octaves.exp2(), resonance);
                filter.process(left, right);
            }
            let power = Spectrum::new(&left[16_384..]).power(2000.0..22_000.0, &[]) / 0.5;
            let above = 10.0 * power.log10();
            println!("{output:?} with Q {resonance}: {above:.1} dB");
            assert!(
                above < -60.0,
                "{output:?} with Q {resonance} makes {above} dB"
            );
        }
    }
}

#[test]
fn a_filter_with_jumping_parameters_stays_finite_and_then_falls_silent() {
    for output in OUTPUTS {
        let mut filter = filter(output, 1000.0, 2.0);
        assert_stays_finite(|random, left, right| {
            let output = OUTPUTS[usize::try_from(random.word() >> 16).unwrap() % 3];
            let cutoff = random.between(20.0, 20_000.0);
            set(&mut filter, output, cutoff, random.between(0.5, 40.0));
            filter.process(left, right);
        });
        set(&mut filter, output, 20.0, 40.0);
        assert_falls_to(1e-6, 20, |left, right| filter.process(left, right));
    }
}

#[test]
fn a_filter_at_the_ends_of_its_range_stays_finite_and_then_falls_silent() {
    for output in OUTPUTS {
        for cutoff in [20.0, 20_000.0] {
            for resonance in [0.5, 40.0] {
                let mut filter = filter(output, cutoff, resonance);
                assert_stays_finite(|_, left, right| filter.process(left, right));
                assert_falls_to(1e-6, 20, |left, right| filter.process(left, right));
            }
        }
    }
}

#[test]
fn a_filter_recovers_after_an_extreme_input() {
    for output in OUTPUTS {
        let mut filter = filter(output, 1000.0, 40.0);
        let (mut left, mut right) = ([1e30; 128], [-1e30; 128]);
        filter.process(&mut left, &mut right);
        assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
        assert_falls_to(1e-6, 20, |left, right| filter.process(left, right));
    }
}

/// Returns the energy of the difference between a [`FixedFilter`] and a [`Filter`], relative
/// to the sound, in decibels. Both get noise, and the cutoff and the resonance move from the
/// first value to the second one and back in every other tick if they differ.
fn difference<const HIGH: bool>(cutoffs: [f32; 2], resonances: [f32; 2]) -> f64 {
    let output = if HIGH { Output::High } else { Output::Band };
    let cutoffs = cutoffs.map(|cutoff| Cutoff::new(cutoff).unwrap());
    let resonances = resonances.map(|resonance| Resonance::new(resonance).unwrap());
    let mut exact = Filter::new(output, cutoffs[0], resonances[0]);
    let mut fixed = FixedFilter::<HIGH>::new(cutoffs[0], resonances[0]);
    let mut random = Random::new(17);
    let (mut error, mut energy) = (0.0, 0.0);
    for tick in 0..2000 {
        let (cutoff, resonance) = (cutoffs[tick / 2 % 2], resonances[tick / 2 % 2]);
        exact.set(output, cutoff, resonance);
        fixed.set(cutoff, resonance);
        let mut expected = [0.0; TICK];
        random.fill(&mut expected);
        let mut found = expected;
        exact.process_mono(&mut expected);
        fixed.process(&mut found);
        for (found, expected) in found.into_iter().zip(expected) {
            error += f64::from(found - expected).powi(2);
            energy += f64::from(expected).powi(2);
        }
    }
    decibels((error / energy).sqrt())
}

#[test]
fn a_fixed_filter_differs_from_the_filter_only_by_rounding() {
    for (cutoffs, resonances, limit) in [
        ([55.0; 2], [15.4; 2], -38.0),
        ([874.0; 2], [15.4; 2], -76.0),
        ([20.0; 2], [0.707; 2], -60.0),
        ([200.0; 2], [0.707; 2], -95.0),
        ([1000.0; 2], [4.0; 2], -92.0),
        ([5000.0; 2], [0.707; 2], -130.0),
        ([12_000.0; 2], [4.0; 2], -125.0),
        ([200.0, 220.0], [0.707; 2], -88.0),
        ([1000.0, 5000.0], [4.0; 2], -104.0),
        ([5000.0, 12_000.0], [0.707; 2], -130.0),
        ([1000.0; 2], [0.707, 15.4], -90.0),
        ([5000.0; 2], [15.4, 0.707], -100.0),
    ] {
        let band = difference::<false>(cutoffs, resonances);
        let high = difference::<true>(cutoffs, resonances);
        assert!(
            band < limit && high < limit,
            "{cutoffs:?} Hz, {resonances:?}: {band} and {high} dB"
        );
    }
}

#[test]
fn splitting_a_block_changes_nothing_in_a_fixed_filter() {
    let (cutoffs, resonance) = (
        [300.0, 6000.0].map(|hertz| Cutoff::new(hertz).unwrap()),
        Resonance::MIN,
    );
    assert_splits_change_nothing(|| {
        let mut band = BandPass::new(cutoffs[0], resonance);
        let mut high = HighPass::new(cutoffs[1], resonance);
        band.set(cutoffs[1], resonance);
        high.set(cutoffs[0], resonance);
        move |left: &mut [f32], right: &mut [f32]| {
            band.process(left);
            high.process(right);
        }
    });
}

/// Returns a filter for the left channel and one for the right.
fn fixed_filters(cutoff: f32, resonance: f32) -> (BandPass, HighPass) {
    let cutoff = Cutoff::new(cutoff).unwrap();
    let resonance = Resonance::new(resonance).unwrap();
    (
        BandPass::new(cutoff, resonance),
        HighPass::new(cutoff, resonance),
    )
}

#[test]
fn a_fixed_filter_with_jumping_parameters_stays_finite_and_then_falls_silent() {
    let (mut band, mut high) = fixed_filters(1000.0, 2.0);
    assert_stays_finite(|random, left, right| {
        let cutoff = Cutoff::new(random.between(20.0, 20_000.0)).unwrap();
        let resonance = Resonance::new(random.between(0.5, 40.0)).unwrap();
        band.set(cutoff, resonance);
        high.set(cutoff, resonance);
        band.process(left);
        high.process(right);
    });
    assert_falls_to(1e-6, 20, |left, right| {
        band.process(left);
        high.process(right);
    });
}

#[test]
fn a_fixed_filter_at_the_ends_of_its_range_stays_finite_and_then_falls_silent() {
    for cutoff in [20.0, 20_000.0] {
        for resonance in [0.5, 40.0] {
            let (mut band, mut high) = fixed_filters(cutoff, resonance);
            assert_stays_finite(|_, left, right| {
                band.process(left);
                high.process(right);
            });
            assert_falls_to(1e-6, 20, |left, right| {
                band.process(left);
                high.process(right);
            });
        }
    }
}

#[test]
fn a_fixed_filter_recovers_after_an_extreme_input() {
    let (mut band, mut high) = fixed_filters(1000.0, 40.0);
    let (mut left, mut right) = ([1e30; 128], [-1e30; 128]);
    band.process(&mut left);
    high.process(&mut right);
    assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
    assert_falls_to(1e-6, 20, |left, right| {
        band.process(left);
        high.process(right);
    });
}
