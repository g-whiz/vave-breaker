use vave_dsp::Ramp;

fn assert_close(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn a_new_ramp_rests_at_its_value() {
    let mut ramp = Ramp::new(0.3);
    assert!(!ramp.is_ramping());
    assert_eq!(ramp.advance().to_bits(), 0.3_f32.to_bits());
}

#[test]
fn a_ramp_follows_the_straight_line_to_its_target() {
    let mut ramp = Ramp::new(-1.0);
    ramp.set_target(1.0, 1000);
    for sample in 1..=1000_u16 {
        assert!(ramp.is_ramping());
        let expected = -1.0 + 2.0 * f32::from(sample) / 1000.0;
        assert_close(ramp.advance(), expected, 1e-6);
    }
    assert!(!ramp.is_ramping());
}

#[test]
fn the_longest_ramp_ends_exactly_on_its_target_and_stays_there() {
    let mut ramp = Ramp::new(0.1);
    ramp.set_target(0.7, u16::MAX);
    let mut previous = ramp.value();
    for _ in 0..u16::MAX {
        let value = ramp.advance();
        assert!(value >= previous, "{value} is below {previous}");
        previous = value;
    }
    assert_eq!(previous.to_bits(), 0.7_f32.to_bits());
    assert_eq!(ramp.advance().to_bits(), 0.7_f32.to_bits());
}

#[test]
fn a_new_target_during_a_ramp_starts_from_the_current_value() {
    let mut ramp = Ramp::new(0.0);
    ramp.set_target(1.0, 10);
    for _ in 0..5 {
        ramp.advance();
    }
    ramp.set_target(0.0, 5);
    assert_close(ramp.value(), 0.5, 1e-6);
    assert_close(ramp.advance(), 0.4, 1e-6);
}

#[test]
fn a_ramp_of_no_samples_changes_the_value_at_once() {
    let mut ramp = Ramp::new(0.0);
    ramp.set_target(1.0, 10);
    ramp.set_target(0.25, 0);
    assert!(!ramp.is_ramping());
    assert_eq!(ramp.value().to_bits(), 0.25_f32.to_bits());
}

#[test]
fn a_blend_equals_one_step_for_each_sample() {
    let other: Vec<f32> = (0_u8..50).map(|place| f32::from(place) - 20.0).collect();
    for steps in [0, 3, 32, 60] {
        let mut ramp = Ramp::new(0.2);
        ramp.set_target(0.9, steps);
        let mut single = ramp;
        for length in [0, 1, 7, 13, 29] {
            let mut output = vec![0.7; length];
            ramp.blend(&mut output, &other[..length]);
            for (sample, other) in output.iter().zip(&other) {
                let expected = 0.7 + single.advance() * (other - 0.7);
                assert_eq!(sample.to_bits(), expected.to_bits(), "{steps} steps");
            }
            assert_eq!(ramp.is_ramping(), single.is_ramping());
        }
    }
}
