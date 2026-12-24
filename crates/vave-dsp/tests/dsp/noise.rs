use core::f64::consts::{PI, TAU};

use vave_dsp::noise::{Brightness, Noise};

use crate::support::{
    SAMPLE_RATE, decibels, range::assert_range, spectrum::Spectrum,
    splits::assert_splits_change_nothing, stability::assert_stays_finite,
};

/// 10 s.
const LONG: usize = 441_176;

const TARGET: f64 = -12.0;

fn brightness(semitones: f32) -> Brightness {
    Brightness::new(semitones).unwrap()
}

fn samples(seed: u32, semitones: f32, count: usize) -> Vec<f32> {
    let mut samples = vec![0.0; count];
    Noise::new(seed, brightness(semitones)).render(&mut samples);
    samples
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

/// Returns the mean of `values`.
fn mean(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = u32::try_from(values.len()).unwrap();
    values.sum::<f64>() / f64::from(count)
}

fn level(samples: &[f32]) -> f64 {
    decibels(mean(samples.iter().map(|sample| f64::from(*sample).powi(2))).sqrt())
}

/// Returns how much two signals are alike, from 0 for unrelated ones to 1 for equal
/// ones, also if one is upside down.
fn likeness(first: &[f32], second: &[f32]) -> f64 {
    let product = |a: &[f32], b: &[f32]| -> f64 {
        a.iter()
            .zip(b)
            .map(|(a, b)| f64::from(*a) * f64::from(*b))
            .sum()
    };
    product(first, second).abs() / (product(first, first) * product(second, second)).sqrt()
}

/// Every fourth semitone of the range.
fn steps() -> impl Iterator<Item = f32> {
    (-8_i8..=8).map(|step| f32::from(step) * 4.0)
}

#[test]
fn a_brightness_keeps_its_range() {
    assert_range(Brightness::new, Brightness::semitones, -32.0, 32.0);
}

#[test]
fn a_seed_gives_the_same_noise_each_time() {
    for seed in [0, 1, u32::MAX] {
        assert_eq!(
            bits(&samples(seed, 5.0, 1000)),
            bits(&samples(seed, 5.0, 1000))
        );
    }
}

#[test]
fn every_seed_gives_noise_at_the_target_level() {
    let edges = [0, 1, 2, 1 << 31, u32::MAX, 0x9e37_79b9];
    for seed in edges.into_iter().chain((0..32).map(|bit| 1 << bit)) {
        let error = level(&samples(seed, 0.0, 16_384)) - TARGET;
        assert!(error.abs() < 0.5, "seed {seed:#x} is off by {error} dB");
    }
}

#[test]
fn nearby_seeds_give_unrelated_noise() {
    let noises: Vec<Vec<f32>> = (0..32).map(|seed| samples(seed, 0.0, 16_384)).collect();
    for (seed, first) in noises.iter().enumerate() {
        for (other, second) in noises.iter().enumerate().skip(seed + 1) {
            let likeness = likeness(first, second);
            assert!(likeness < 0.05, "{seed} and {other}: {likeness}");
        }
    }
}

#[test]
fn seeds_that_differ_in_one_bit_give_unrelated_noise() {
    for bit in 0..32 {
        for seed in [0, 0x1234_5678] {
            let first = samples(seed, 0.0, 16_384);
            let likeness = likeness(&first, &samples(seed ^ 1 << bit, 0.0, 16_384));
            assert!(likeness < 0.05, "bit {bit} of {seed:#x}: {likeness}");
        }
    }
}

/// The first random words of three seeds, computed apart from the kernel.
const WORDS: [(u32, [u32; 16]); 3] = [
    (
        0,
        [
            0x3c6e_f35f,
            0x4750_2932,
            0xd1cc_f6e9,
            0xaaf9_5334,
            0x6252_e503,
            0x9f2e_c686,
            0x57fe_6c2d,
            0xa3d9_5fa8,
            0x81fd_bee7,
            0x94f0_af1a,
            0xcbf6_33b1,
            0xbcd1_195c,
            0x9d23_e50b,
            0xe296_f6ee,
            0x01ba_5175,
            0x83c6_b450,
        ],
    ),
    (
        1,
        [
            0x7b7e_eeaa,
            0x6392_ce01,
            0xe710_cf6c,
            0xec7a_83db,
            0xef93_e77e,
            0xf07b_e8c5,
            0x8cb5_4360,
            0x2edb_9f3f,
            0xac30_2392,
            0xa24e_edc9,
            0x25d0_1c94,
            0xddd7_5ee3,
            0x9458_36e6,
            0x473f_610d,
            0x9597_0f08,
            0x7cdf_e6c7,
        ],
    ),
    (
        u32::MAX,
        [
            0xe493_4f44,
            0x4723_11d3,
            0x8feb_ed16,
            0xb306_c17d,
            0xea13_94b8,
            0x72a6_d0b7,
            0xe7ef_76aa,
            0x0379_b601,
            0xae3a_976c,
            0x3749_abdb,
            0x2e08_ef7e,
            0x859d_50c5,
            0x96d7_8b60,
            0x6349_473f,
            0x6eb1_ab92,
            0x6712_d5c9,
        ],
    ),
];

/// A band-pass filter with a Q of 0.7 in the form of a difference equation in `f64`.
fn band_pass_samples(centre: f64, input: impl Iterator<Item = f64>) -> impl Iterator<Item = f64> {
    let (sin, cos) = (TAU * centre / SAMPLE_RATE).sin_cos();
    let alpha = sin / 1.4;
    let (mut inputs, mut outputs) = ([0.0; 2], [0.0; 2]);
    input.map(move |sample| {
        let output = (alpha * (sample - inputs[1]) + 2.0 * cos * outputs[0]
            - (1.0 - alpha) * outputs[1])
            / (1.0 + alpha);
        inputs = [sample, inputs[0]];
        outputs = [output, outputs[0]];
        output
    })
}

#[test]
fn the_noise_is_its_random_words_through_the_filter_at_the_target_level() {
    for semitones in (-32_i8..=32).map(f64::from) {
        let centre = 3000.0 * (semitones / 12.0).exp2();
        let impulse = (0..4000).map(|frame| if frame == 0 { 1.0 } else { 0.0 });
        let kept: f64 = band_pass_samples(centre, impulse)
            .map(|sample| sample * sample)
            .sum();
        let gain = 10.0_f64.powf(TARGET / 20.0) / (kept / 3.0).sqrt();
        for (seed, words) in WORDS {
            let input = words.map(|word| gain * f64::from(word.cast_signed()) / 2_147_483_648.0);
            let expected = band_pass_samples(centre, input.into_iter());
            #[expect(clippy::cast_possible_truncation, reason = "a whole number up to 32")]
            let samples = samples(seed, semitones as f32, words.len());
            for (place, (sample, expected)) in samples.into_iter().zip(expected).enumerate() {
                let error = (f64::from(sample) - expected).abs();
                assert!(
                    error < 0.00002,
                    "seed {seed:#x}, {semitones} semitones, sample {place}: off by {error}"
                );
            }
        }
    }
}

#[test]
fn the_first_samples_of_nearby_seeds_are_unrelated() {
    for place in 0..4 {
        let across: Vec<f32> = (0..10_001)
            .map(|seed| samples(seed, 32.0, 4)[place])
            .collect();
        let likeness = likeness(&across[1..], &across[..10_000]);
        assert!(likeness < 0.05, "sample {place}: {likeness}");
    }
}

#[test]
fn the_noise_has_no_dc_offset() {
    for semitones in [-32.0, 0.0, 32.0] {
        let samples = samples(1, semitones, LONG);
        let offset = mean(samples.iter().map(|sample| f64::from(*sample)));
        assert!(offset.abs() <= 0.0001, "{semitones} semitones: {offset}");
    }
}

#[test]
fn the_level_is_the_same_at_every_brightness() {
    for semitones in (-32_i8..=32).map(f32::from) {
        let error = level(&samples(1, semitones, LONG)) - TARGET;
        assert!(error.abs() <= 0.1, "{semitones} semitones: {error} dB");
    }
}

#[test]
fn more_brightness_gives_a_larger_share_of_high_frequencies() {
    let mut last = 0.0;
    for semitones in steps() {
        let spectrum = Spectrum::new(&samples(1, semitones, 1 << 18));
        let share =
            spectrum.power(3000.0..SAMPLE_RATE, &[]) / spectrum.power(0.0..SAMPLE_RATE, &[]);
        assert!(share > last, "{semitones} semitones: {share} after {last}");
        last = share;
    }
}

/// Returns the part of white noise that a band-pass filter with a Q of 0.7 lets through
/// at `hertz`, relative to that at its centre.
fn band_pass(centre: f64, hertz: f64) -> f64 {
    let ratio = (PI * hertz / SAMPLE_RATE).tan() / (PI * centre / SAMPLE_RATE).tan();
    let across = (ratio / 0.7).powi(2);
    across / ((1.0 - ratio * ratio).powi(2) + across)
}

#[test]
fn the_spectrum_is_that_of_the_filter_around_its_centre() {
    for (semitones, centre) in [(-12.0, 1500.0), (0.0, 3000.0), (12.0, 6000.0)] {
        let spectrum = Spectrum::new(&samples(1, semitones, 1 << 18));
        let bands = (0..14).map(|band| 125.0 * (f64::from(band) / 2.0).exp2());
        let errors: Vec<f64> = bands
            .map(|start| {
                let width = start * (0.5_f64.exp2() - 1.0);
                let expected: f64 = (0..100)
                    .map(|step| start + width * (f64::from(step) + 0.5) / 100.0)
                    .map(|hertz| band_pass(centre, hertz) * width / 100.0)
                    .sum();
                10.0 * (spectrum.power(start..start + width, &[]) / expected).log10()
            })
            .collect();
        let average = mean(errors.iter().copied());
        for (band, error) in errors.iter().enumerate() {
            assert!(
                (error - average).abs() < 0.7,
                "{semitones} semitones, band {band}: off by {} dB",
                error - average
            );
        }
    }
}

#[test]
fn splits_change_nothing() {
    assert_splits_change_nothing(|| {
        let mut noise = Noise::new(3, brightness(-20.0));
        noise.set(brightness(7.0));
        move |left: &mut [f32], _: &mut [f32]| noise.render(left)
    });
}

#[test]
fn repeating_the_same_brightness_does_not_hold_up_a_change() {
    let (mut once, mut often) = (
        Noise::new(1, brightness(0.0)),
        Noise::new(1, brightness(0.0)),
    );
    let (mut expected, mut output) = ([0.0; 100], [0.0; 100]);
    once.set(brightness(9.0));
    once.render(&mut expected);
    for sample in output.chunks_mut(1) {
        often.set(brightness(9.0));
        often.render(sample);
    }
    assert_eq!(bits(&output), bits(&expected));
}

#[test]
fn a_change_in_the_middle_goes_on_with_the_same_random_samples() {
    for (from, to) in [(-10.0, 10.0), (32.0, -32.0), (-32.0, 31.0)] {
        let mut changed = Noise::new(7, brightness(from));
        let mut output = vec![0.0; 4000];
        let (before, after) = output.split_at_mut(777);
        changed.render(before);
        changed.set(brightness(to));
        changed.render(after);
        let expected = samples(7, to, 4000);
        for (output, expected) in output.iter().zip(expected).skip(2500) {
            assert!((output - expected).abs() < 0.00001, "{output}, {expected}");
        }
    }
}

/// Returns the level of each of the 100 frames after a change of the brightness, as a
/// mean over many seeds.
fn levels_after_a_jump(from: f32, to: f32) -> Vec<f64> {
    const SEEDS: u32 = 4000;
    let mut powers = vec![0.0; 100];
    for seed in 0..SEEDS {
        let mut noise = Noise::new(seed, brightness(from));
        noise.render(&mut [0.0; 512]);
        noise.set(brightness(to));
        let mut output = [0.0; 100];
        noise.render(&mut output);
        for (power, sample) in powers.iter_mut().zip(output) {
            *power += f64::from(sample).powi(2) / f64::from(SEEDS);
        }
    }
    powers
        .into_iter()
        .map(|power| decibels(power.sqrt()))
        .collect()
}

#[test]
fn a_jump_of_the_brightness_overshoots_little() {
    for (from, to, limit) in [
        (32.0, -32.0, 6.2),
        (24.0, -24.0, 2.0),
        (12.0, -12.0, 0.8),
        (-12.0, 12.0, 0.5),
        (-32.0, 32.0, 0.5),
    ] {
        let highest = levels_after_a_jump(from, to)
            .into_iter()
            .fold(f64::MIN, f64::max)
            - TARGET;
        assert!(
            highest < limit,
            "{from} to {to} semitones: {highest} dB above the target"
        );
    }
}

#[test]
fn a_jump_of_the_brightness_starts_from_the_old_sound() {
    let (mut old, mut new) = (
        Noise::new(1, brightness(12.0)),
        Noise::new(1, brightness(-32.0)),
    );
    let (mut to_old, mut to_new) = (0.0, 0.0);
    let mut noise = old.clone();
    for _ in 0..500 {
        for noise in [&mut noise, &mut old, &mut new] {
            noise.render(&mut [0.0; 512]);
        }
        let [mut first, mut second, mut third] = [[0.0; 8]; 3];
        noise.set(brightness(-32.0));
        noise.render(&mut first);
        old.render(&mut second);
        new.render(&mut third);
        for ((sample, old), new) in first.into_iter().zip(second).zip(third) {
            to_old += f64::from(sample - old).powi(2);
            to_new += f64::from(sample - new).powi(2);
        }
        noise.set(brightness(12.0));
    }
    assert!(to_old < 0.5 * to_new, "{to_old} and {to_new}");
}

#[test]
fn a_brightness_that_moves_on_every_tick_keeps_the_level() {
    let mut noise = Noise::new(1, brightness(0.0));
    let mut output = vec![0.0; LONG];
    for (tick, samples) in (0_u16..).zip(output.chunks_mut(vave_dsp::TICK_FRAMES.into())) {
        noise.set(brightness(32.0 * (f32::from(tick) * 0.03).sin()));
        noise.render(samples);
    }
    let error = level(&output) - TARGET;
    assert!(error.abs() <= 1.0, "off by {error} dB");
}

#[test]
fn the_noise_stays_finite_while_the_brightness_jumps() {
    let mut noise = Noise::new(1, brightness(0.0));
    assert_stays_finite(|random, left, _| {
        noise.set(brightness(random.between(-32.0, 32.0)));
        noise.render(left);
        assert!(left.iter().all(|sample| sample.abs() < 5.0));
    });
}

#[test]
fn the_state_fits_its_limit() {
    let size = size_of::<Noise>();
    assert!(size <= 96, "the state has {size} bytes");
}
