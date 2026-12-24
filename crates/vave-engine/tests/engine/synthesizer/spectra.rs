use vave_mod::Norm;

use super::{
    pitches::{hertz, size_of_tone},
    stage::{Stage, cutoff, down, number, plain, share},
};

/// Returns the sizes of the harmonics with these numbers in a held note, after `change` was
/// made to the sounding voice.
fn harmonics<const COUNT: usize>(
    settings: &[(u8, Norm)],
    change: &[(u8, Norm)],
    numbers: [f64; COUNT],
) -> [f64; COUNT] {
    let mut stage = Stage::new(settings);
    stage.press(&[down(0, 0, 45, 128)]);
    stage.run(1024);
    for (number, value) in change {
        stage.set(*number, *value);
    }
    stage.run(24_000);
    numbers.map(|number| size_of_tone(&stage.audio[0][4000..], number * hertz(45.0)))
}

/// Checks settings from the start of a note, and as a change of a sounding one.
fn assert_harmonics<const COUNT: usize>(
    changes: &[(u8, Norm)],
    numbers: [f64; COUNT],
    is_expected: impl Fn([f64; COUNT]) -> bool,
) {
    let settings = [plain(), changes.to_vec()].concat();
    for sizes in [
        harmonics(&settings, &[], numbers),
        harmonics(&plain(), changes, numbers),
    ] {
        assert!(is_expected(sizes), "{sizes:?} for {changes:?}");
    }
}

#[test]
fn each_oscillator_has_its_own_shape_and_width() {
    let width = |value: f64| share((value - 0.05) / 0.9);
    let oscillators = [
        (
            Norm::ZERO,
            [number::FIRST_SHAPE, number::FIRST_WIDTH],
            number::SECOND_WIDTH,
        ),
        (
            Norm::ONE,
            [number::SECOND_SHAPE, number::SECOND_WIDTH],
            number::FIRST_WIDTH,
        ),
    ];
    for (mix, [shape, own], other) in oscillators {
        let saw = [(number::MIX, mix)];
        assert_harmonics(&saw, [1.0, 2.0], |[first, second]| {
            (second / first - 0.5).abs() < 0.01
        });
        for (value, share_of_second) in [(0.5, 0.0), (0.25, 0.707)] {
            let pulse = [
                (number::MIX, mix),
                (shape, Norm::ONE),
                (own, width(value)),
                (other, width(0.75 - value)),
            ];
            assert_harmonics(&pulse, [1.0, 2.0], |[first, second]| {
                (second / first - share_of_second).abs() < 0.01
            });
        }
    }
}

#[test]
fn each_type_of_the_filter_passes_its_part_of_the_sound() {
    let numbers = [1.0, 10.0, 100.0];
    let open = harmonics(&plain(), &[], numbers);
    let near = |value: f64, expected: f64| (value / expected - 1.0).abs() < 0.2;
    for (choice, expected) in [
        (0, [1.0, 0.7, 0.007]),
        (1, [0.14, 1.0, 0.11]),
        (2, [0.01, 0.7, 1.0]),
    ] {
        let settings = [
            (number::FILTER, Norm::for_choice(choice, 3)),
            (number::CUTOFF, cutoff(1100.0)),
            (number::RESONANCE, share((0.7_f64 / 0.5).log2() / 6.321_928)),
        ];
        assert_harmonics(&settings, numbers, |sizes| {
            let gains = [0, 1, 2].map(|place| sizes[place] / open[place]);
            (0..3).all(|place| near(gains[place], expected[place]))
        });
    }
}
