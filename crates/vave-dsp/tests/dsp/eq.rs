use core::f64::consts::{SQRT_2, TAU};

use vave_dsp::{
    RangeError,
    eq::{BandFrequency, Eq, Gain, Peak, Quality, Shelf},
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

#[test]
fn a_band_frequency_keeps_its_range() {
    assert_range(BandFrequency::new, BandFrequency::hertz, 40.0, 16_000.0);
}

#[test]
fn a_gain_keeps_its_range() {
    assert_range(Gain::new, Gain::decibels, -18.0, 18.0);
}

#[test]
fn a_quality_keeps_its_range() {
    assert_range(Quality::new, Quality::value, 0.25, 4.0);
}

#[test]
fn a_band_keeps_its_setting() -> Result<(), RangeError> {
    let (frequency, gain) = (BandFrequency::new(250.0)?, Gain::new(-6.0)?);
    let quality = Quality::new(1.5)?;
    let shelf = Shelf::new(frequency, gain);
    assert_eq!((shelf.frequency(), shelf.gain()), (frequency, gain));
    let peak = Peak::new(frequency, gain, quality);
    assert_eq!(
        (peak.frequency(), peak.gain(), peak.quality()),
        (frequency, gain, quality)
    );
    Ok(())
}

/// The frequency, the gain, and the quality factor of a band. A shelf has no
/// quality factor and ignores it.
type Band = [f32; 3];

const FLAT: Band = [1000.0, 0.0, 1.0];

fn shelf([frequency, gain, _]: Band) -> Shelf {
    Shelf::new(
        BandFrequency::new(frequency).unwrap(),
        Gain::new(gain).unwrap(),
    )
}

fn peak([frequency, gain, quality]: Band) -> Peak {
    Peak::new(
        BandFrequency::new(frequency).unwrap(),
        Gain::new(gain).unwrap(),
        Quality::new(quality).unwrap(),
    )
}

fn eq([low, first, second, high]: [Band; 4]) -> Eq {
    Eq::new(shelf(low), peak(first), peak(second), shelf(high))
}

fn set(kernel: &mut Eq, [low, first, second, high]: [Band; 4]) {
    kernel.set(shelf(low), peak(first), peak(second), shelf(high));
}

/// The coefficients b0, b1, b2, a0, a1, and a2 of the cookbook, where a shelf has
/// the slope 1, which is a quality factor of the square root of 1/2.
fn cookbook(place: usize, [frequency, gain, quality]: Band) -> [f64; 6] {
    let [frequency, gain, quality] = [frequency, gain, quality].map(f64::from);
    let (sin, cos) = (TAU * frequency / SAMPLE_RATE).sin_cos();
    let a = 10.0_f64.powf(gain / 40.0);
    let (up, down) = (a + 1.0, a - 1.0);
    let root = a.sqrt() * sin * SQRT_2;
    let alpha = sin / (2.0 * quality);
    match place {
        0 => [
            a * (up - down * cos + root),
            2.0 * a * (down - up * cos),
            a * (up - down * cos - root),
            up + down * cos + root,
            -2.0 * (down + up * cos),
            up + down * cos - root,
        ],
        3 => [
            a * (up + down * cos + root),
            -2.0 * a * (down + up * cos),
            a * (up + down * cos - root),
            up - down * cos + root,
            2.0 * (down - up * cos),
            up - down * cos - root,
        ],
        _ => [
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        ],
    }
}

fn size([first, second, third]: [f64; 3], hertz: f64) -> f64 {
    let (sin, cos) = (TAU * hertz / SAMPLE_RATE).sin_cos();
    let (sin_twice, cos_twice) = (2.0 * sin * cos, 2.0 * cos * cos - 1.0);
    (first + second * cos + third * cos_twice).hypot(second * sin + third * sin_twice)
}

fn expected(bands: [Band; 4], hertz: f64) -> f64 {
    bands
        .into_iter()
        .enumerate()
        .map(|(place, band)| {
            let [b0, b1, b2, a0, a1, a2] = cookbook(place, band);
            decibels(size([b0, b1, b2], hertz) / size([a0, a1, a2], hertz))
        })
        .sum()
}

fn assert_response(bands: [Band; 4]) {
    let mut kernel = eq(bands);
    println!("{bands:?}");
    Response::of(1000, |left, right| kernel.process(left, right))
        .assert_matches(|hertz| expected(bands, hertz), 0.1);
}

#[test]
fn each_band_has_its_analytic_response() {
    for place in 0..4 {
        for frequency in [40.0, 41.2, 3000.0, 16_000.0] {
            for gain in [-18.0, 0.0, 18.0] {
                for quality in [0.25, 1.0, 4.0] {
                    if (place == 0 || place == 3) && quality > 0.25 {
                        continue;
                    }
                    let mut bands = [FLAT; 4];
                    bands[place] = [frequency, gain, quality];
                    assert_response(bands);
                }
            }
        }
    }
}

#[test]
fn four_bands_have_their_analytic_response_together() {
    for bands in [
        [
            [40.0, -18.0, 1.0],
            [41.2, 18.0, 4.0],
            [40.0, 18.0, 0.25],
            [49.4, 12.3, 1.0],
        ],
        [
            [40.0, 18.0, 1.0],
            [40.0, -18.0, 4.0],
            [16_000.0, 18.0, 4.0],
            [16_000.0, -18.0, 1.0],
        ],
        [
            [120.0, 6.0, 1.0],
            [500.0, -9.0, 1.5],
            [2500.0, 4.5, 0.7],
            [8000.0, -3.0, 1.0],
        ],
    ] {
        assert_response(bands);
    }
}

#[test]
fn a_ramp_ends_on_the_new_response() {
    let bands = [
        [120.0, 6.0, 1.0],
        [500.0, -9.0, 1.5],
        [2500.0, 4.5, 0.7],
        [8000.0, -3.0, 1.0],
    ];
    let mut kernel = eq([FLAT; 4]);
    set(&mut kernel, bands);
    kernel.process(&mut [0.0; TICK], &mut [0.0; TICK]);
    Response::of(1000, |left, right| kernel.process(left, right))
        .assert_matches(|hertz| expected(bands, hertz), 0.1);
}

/// Jumps between -18 and 18 dB every 512 frames, which a change of the
/// coefficients at once would turn into clicks of -28.7 dB. Coefficients for groups of
/// 16 frames give -34.0 dB.
#[test]
#[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
fn a_jump_of_the_gain_sets_in_without_a_click() {
    let bands = |gain| [FLAT, [1000.0, gain, 1.0], FLAT, FLAT];
    let mut kernel = eq(bands(-18.0));
    let mut output: Vec<f32> = (0..16_384_u32)
        .map(|frame| (TAU * 1000.0 / SAMPLE_RATE * f64::from(frame)).sin() as f32)
        .collect();
    for (block, samples) in output.chunks_mut(512).enumerate() {
        set(
            &mut kernel,
            bands(if block % 2 == 0 { -18.0 } else { 18.0 }),
        );
        kernel.process(samples, &mut [0.0; 512]);
    }
    let clicks = 10.0 * Spectrum::new(&output).power(5000.0..22_000.0, &[]).log10();
    println!("the clicks have {clicks:.1} dB");
    assert!(clicks < -33.9, "the clicks have {clicks} dB");
}

/// Sends one impulse after silence, at each frame of the first group after a change of the
/// gain. The states are at rest, so what the band adds shows its share in that frame.
#[test]
fn a_gain_moves_in_equal_steps_that_reach_the_end_of_each_group() {
    const GROUP: u8 = 16;
    for place in 0..4 {
        let mut bands = [FLAT; 4];
        bands[place][1] = 12.0;
        let added = |frame: u8| {
            let mut kernel = eq([FLAT; 4]);
            set(&mut kernel, bands);
            let mut output = [0.0; TICK];
            output[usize::from(frame)] = 1.0;
            kernel.process(&mut output, &mut [0.0; TICK]);
            output[usize::from(frame)] - 1.0
        };
        let end = added(GROUP - 1);
        assert!(end.abs() > 0.001, "band {place} adds {end}");
        for frame in 0..GROUP {
            let expected = end * f32::from(frame + 1) / f32::from(GROUP);
            let added = added(frame);
            assert!(
                (added - expected).abs() < 0.01 * end.abs(),
                "band {place}, frame {frame}: {added} and not {expected}"
            );
        }
    }
}

/// Moves one band back and forth by 1/128 of its range, 32 times in 0.4 s, while a loud
/// tone of 40 Hz plays. The limit is that of an insert whose knob turns by one step.
///
/// The gain of the low shelf is left out, because its step changes the level of the tone,
/// which is no fault of the filter. The step of another gain at the frequency of the tone
/// is the loudest one that is left, for the same reason.
#[test]
#[expect(clippy::cast_possible_truncation, reason = "the kernel takes f32")]
fn a_small_step_of_any_band_stays_quiet_under_a_low_tone() {
    let mut loudest = f64::NEG_INFINITY;
    for place in 0..4 {
        for frequency in [40.0, 100.0, 500.0, 3000.0] {
            for [ratio, more_gain] in [[1.048, 0.0], [1.0, 0.281]] {
                if place == 0 && more_gain > 0.0 {
                    continue;
                }
                let bands = |is_moved: bool| {
                    let mut bands = [FLAT; 4];
                    bands[place] = if is_moved {
                        [frequency * ratio, 12.0 + more_gain, 1.0]
                    } else {
                        [frequency, 12.0, 1.0]
                    };
                    bands
                };
                let mut kernel = eq(bands(false));
                let mut output: Vec<f32> = (0..32_768_u32)
                    .map(|frame| (TAU * 40.0 / SAMPLE_RATE * f64::from(frame)).sin() as f32)
                    .collect();
                for (block, samples) in output.chunks_mut(512).enumerate() {
                    set(&mut kernel, bands(block % 2 == 1));
                    kernel.process(samples, &mut [0.0; 512]);
                }
                let power = Spectrum::new(&output[16_384..]).power(500.0..22_000.0, &[]);
                let clicks = 10.0 * power.log10();
                println!("band {place} at {frequency} Hz: {clicks:.1} dB");
                loudest = loudest.max(clicks);
            }
        }
    }
    assert!(loudest < -48.5, "the clicks have {loudest} dB");
}

/// Sends an impulse through both channels while the bands go back and forth between two
/// settings for 2 s. Each setting lasts for its number of ticks. Returns the largest sample
/// of all, and that of the last tenth.
fn ring_of(settings: [[Band; 4]; 2], ticks: [usize; 2]) -> [f32; 2] {
    const TOTAL: usize = 2756;
    let mut kernel = eq(settings[0]);
    let mut largest = [0.0_f32; 2];
    for tick in 0..TOTAL {
        let is_second = tick % (ticks[0] + ticks[1]) >= ticks[0];
        set(&mut kernel, settings[usize::from(is_second)]);
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        if tick == 0 {
            (left[0], right[0]) = (1.0, -1.0);
        }
        kernel.process(&mut left, &mut right);
        let peak = left
            .iter()
            .chain(&right)
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!(!left.iter().chain(&right).any(|sample| sample.is_nan()));
        largest[0] = largest[0].max(peak);
        if tick >= TOTAL * 9 / 10 {
            largest[1] = largest[1].max(peak);
        }
    }
    largest
}

/// A filter whose states hold a part of its output grows by 453 dB here.
#[test]
fn a_peak_that_jumps_between_two_frequencies_falls_silent() {
    let peak = |frequency| [FLAT, [frequency, 12.0, 2.61], FLAT, FLAT];
    let [loudest, last] = ring_of([peak(1802.61), peak(55.45)], [1, 34]);
    println!("the loudest sample is {loudest}, and the last ones reach {last}");
    assert!(loudest < 8.0 && last < 1e-4);
}

/// A tick takes 0.73 ms, so 17 to 34 ticks are half a period of 40 to 20 Hz.
#[test]
fn a_square_of_20_to_40_hz_on_the_frequency_of_any_band_falls_silent() {
    let mut largest = [0.0_f32; 2];
    for place in 0..4 {
        for gain in [-18.0, -9.0, 9.0, 18.0] {
            for [low, high] in [[40.0, 16_000.0], [55.0, 1800.0], [40.0, 400.0]] {
                for ticks in (17..=34).step_by(4) {
                    let bands = |frequency| {
                        let mut bands = [FLAT; 4];
                        bands[place] = [frequency, gain, 4.0];
                        bands
                    };
                    let [loudest, last] = ring_of([bands(low), bands(high)], [ticks; 2]);
                    assert!(
                        loudest < 16.0 && last < 1e-4,
                        "band {place}, {gain} dB, {low} to {high} Hz, {ticks} ticks: {loudest}, at last {last}"
                    );
                    largest = [largest[0].max(loudest), largest[1].max(last)];
                }
            }
        }
    }
    println!("the largest samples are {largest:?}");
}

#[test]
fn an_equalizer_falls_silent_while_every_tick_moves_all_bands_at_random() {
    let mut random = Random::new(0xfa57);
    for _ in 0..20 {
        let mut kernel = eq(random_bands(&mut random));
        let mut peak = 0.0_f32;
        for tick in 0..2756 {
            set(&mut kernel, random_bands(&mut random));
            let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
            if tick == 0 {
                (left[0], right[0]) = (1.0, -1.0);
            }
            kernel.process(&mut left, &mut right);
            peak = left.iter().chain(&right).fold(0.0, |peak, sample| {
                assert!(sample.abs() < 100.0, "tick {tick}: {sample}");
                peak.max(sample.abs())
            });
        }
        assert!(peak < 1e-4, "{peak}");
    }
}

#[test]
fn an_equalizer_falls_silent_under_every_periodic_movement() {
    let mut random = Random::new(0x5eed);
    let mut largest = [0.0_f32; 2];
    for pattern in 0..400 {
        let mut settings = [random_bands(&mut random), random_bands(&mut random)];
        if pattern % 2 == 0 {
            let place = (random.word() % 4) as usize;
            for bands in &mut settings {
                for (_, band) in bands.iter_mut().enumerate().filter(|(at, _)| *at != place) {
                    *band = FLAT;
                }
            }
        }
        let ticks = [(); 2].map(|()| 1 + (random.word() % 40) as usize);
        let [loudest, last] = ring_of(settings, ticks);
        assert!(
            loudest < 1000.0 && last < 1e-3,
            "{settings:?} for {ticks:?} ticks give {loudest} and at last {last}"
        );
        largest = [largest[0].max(loudest), largest[1].max(last)];
    }
    println!("the largest samples are {largest:?}");
}

#[test]
fn an_equalizer_starts_again_after_a_sample_that_is_not_finite() {
    let bands = [[500.0, 12.0, 1.0]; 4];
    for first in [bands, [[2000.0, -6.0, 2.0]; 4]] {
        for (place, bad) in [(0, f32::NAN), (31, f32::INFINITY), (31, f32::NAN)] {
            for is_left in [true, false] {
                let mut kernel = eq(first);
                set(&mut kernel, bands);
                let (mut hit, mut other) = ([0.5; TICK], [0.5; TICK]);
                hit[place] = bad;
                if is_left {
                    kernel.process(&mut hit, &mut other);
                } else {
                    kernel.process(&mut other, &mut hit);
                }
                let mut fresh = eq(bands);
                let [mut output, mut expected] = [[[0.5; TICK]; 2]; 2];
                for (kernel, [left, right]) in
                    [(&mut kernel, &mut output), (&mut fresh, &mut expected)]
                {
                    kernel.process(left, right);
                }
                assert_eq!(output, expected);
            }
        }
    }
}

/// A band of 40 Hz rings longest. A PC computes subnormal numbers slowly.
#[test]
fn an_equalizer_falls_silent_without_subnormal_numbers() {
    let mut random = Random::new(0x51e7);
    for bands in [
        [[40.0, 18.0, 1.0], [40.0, 18.0, 4.0], FLAT, FLAT],
        [[16_000.0, 18.0, 1.0], [40.0, -18.0, 4.0], FLAT, FLAT],
        [[40.0, 18.0, 1.0]; 4],
    ] {
        let mut kernel = eq(bands);
        let (mut left, mut right) = ([0.0; 4096], [0.0; 4096]);
        random.fill(&mut left);
        random.fill(&mut right);
        kernel.process(&mut left, &mut right);
        assert_falls_to(0.0, 20, |left, right| {
            kernel.process(left, right);
            for sample in left.iter().chain(&*right) {
                assert!(!sample.is_subnormal(), "{sample:e}");
            }
        });
    }
}

#[test]
fn a_ramp_of_the_bands_gives_the_same_result_for_any_split() {
    let mut random = Random::new(0x3417);
    let mut kernels = [eq([FLAT; 4]), eq([FLAT; 4])];
    for pieces in [
        [5, 7, 11, 9],
        [2, 15, 3, 12],
        [16, 13, 1, 2],
        [10, 6, 14, 2],
    ] {
        let bands = random_bands(&mut random);
        let [mut left, mut right] = [[0.0; TICK]; 2];
        random.fill(&mut left);
        random.fill(&mut right);
        let (mut split_left, mut split_right) = (left, right);
        let [whole, split] = &mut kernels;
        set(whole, bands);
        whole.process(&mut left, &mut right);
        set(split, bands);
        let mut start = 0;
        for frames in pieces {
            let piece = start..start + frames;
            split.process(&mut split_left[piece.clone()], &mut split_right[piece]);
            start += frames;
        }
        assert_eq!(start, TICK);
        assert_eq!([split_left, split_right], [left, right], "{pieces:?}");
    }
}

#[test]
fn a_change_of_one_value_of_one_band_moves_the_response() {
    let first = [
        [120.0, 6.0, 1.0],
        [500.0, -9.0, 1.5],
        [2500.0, 4.5, 0.7],
        [8000.0, -3.0, 1.0],
    ];
    for place in 0..4 {
        for (value, factor) in [(0, 1.5), (1, -1.0), (2, 2.0)] {
            if value == 2 && !(1..3).contains(&place) {
                continue;
            }
            let mut second = first;
            second[place][value] *= factor;
            let mut kernel = eq(first);
            set(&mut kernel, second);
            kernel.process(&mut [0.0; TICK], &mut [0.0; TICK]);
            Response::of(1000, |left, right| kernel.process(left, right))
                .assert_matches(|hertz| expected(second, hertz), 0.1);
        }
    }
}

fn random_bands(random: &mut Random) -> [Band; 4] {
    [(); 4].map(|()| {
        [
            random.between(40.0, 16_000.0),
            random.between(-18.0, 18.0),
            random.between(0.25, 4.0),
        ]
    })
}

#[test]
fn the_channels_of_an_equalizer_are_treated_alike_while_its_bands_move() {
    let mut random = Random::new(5);
    let first = random_bands(&mut random);
    let (mut straight, mut crossed) = (eq(first), eq(first));
    for _ in 0..64 {
        let bands = random_bands(&mut random);
        set(&mut straight, bands);
        set(&mut crossed, bands);
        let [mut left, mut right] = [(); 2].map(|()| [(); 32].map(|()| random.between(-1.0, 1.0)));
        let (mut other_left, mut other_right) = (right, left);
        straight.process(&mut left, &mut right);
        crossed.process(&mut other_left, &mut other_right);
        assert_eq!([left, right], [other_right, other_left]);
    }
}

#[test]
fn an_equalizer_goes_back_to_its_first_settings() {
    let (first, second) = ([[500.0, 12.0, 1.0]; 4], [[500.0, -12.0, 1.0]; 4]);
    let (mut kernel, mut unmoved) = (eq(first), eq(first));
    for bands in [second, first] {
        set(&mut kernel, bands);
        kernel.process(&mut [0.0; 512], &mut [0.0; 512]);
    }
    let mut outputs = [[0.0_f32; 512]; 2];
    for (output, kernel) in outputs.iter_mut().zip([&mut kernel, &mut unmoved]) {
        output[0] = 1.0;
        kernel.process(output, &mut [0.0; 512]);
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[test]
fn an_equalizer_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut random = Random::new(3);
        let mut kernel = eq(random_bands(&mut random));
        set(&mut kernel, random_bands(&mut random));
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn an_equalizer_stays_finite_and_falls_silent() {
    let mut kernel = eq([FLAT; 4]);
    assert_stays_finite(|random, left, right| {
        set(&mut kernel, random_bands(random));
        kernel.process(left, right);
    });
    set(&mut kernel, [[40.0, 18.0, 4.0]; 4]);
    assert_falls_to(1e-6, 4, |left, right| kernel.process(left, right));
}

#[test]
fn the_state_of_an_equalizer_is_small() {
    assert!(size_of::<Eq>() <= 204);
}
