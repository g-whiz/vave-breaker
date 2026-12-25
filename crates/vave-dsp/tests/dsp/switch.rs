use vave_dsp::{FadeOut, StereoGain, Switch, TICK_FRAMES};

const POINT: usize = Switch::POINT_FRAMES as usize;
const POINTS: usize = FadeOut::FRAMES / POINT;

fn gains(switch: &mut Switch, count: usize) -> Vec<f32> {
    (0..count).map(|_| switch.advance()).collect()
}

#[test]
fn a_switch_moves_along_the_curve_of_a_fade() {
    let mut fade = StereoGain::new(1.0, 1.0).fade_out();
    let mut expected = Vec::new();
    while !fade.is_over() {
        const TICK: usize = TICK_FRAMES as usize;
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        fade.add(&[1.0; TICK], &mut left, &mut right);
        let points = left.chunks(POINT);
        expected.extend(points.map(|part| *part.last().unwrap()));
    }
    let mut switch = Switch::new(true);
    switch.set(false);
    assert_eq!(gains(&mut switch, POINTS), expected);
    switch.set(true);
    let rising: Vec<f32> = expected.iter().map(|gain| 1.0 - gain).collect();
    assert_eq!(gains(&mut switch, POINTS), rising);
}

#[test]
fn a_switch_rests_until_it_is_set() {
    for is_on in [false, true] {
        let mut switch = Switch::new(is_on);
        switch.set(!is_on);
        assert!(!switch.is_resting());
        switch.set(is_on);
        assert!(switch.is_resting());
        let rest = if is_on { 1.0 } else { 0.0 };
        assert_eq!(gains(&mut switch, 20), [rest; 20]);
        switch.set(!is_on);
        for _ in 0..POINTS {
            assert!(!switch.is_resting());
            switch.advance();
        }
        assert!(switch.is_resting());
    }
}

#[test]
fn a_movement_ends_before_the_next_one_starts() {
    let mut plain = Switch::new(false);
    plain.set(true);
    let up = gains(&mut plain, POINTS);
    plain.set(false);
    let down = gains(&mut plain, POINTS);
    for turn in 1..=POINTS {
        let mut switch = Switch::new(false);
        switch.set(true);
        let mut actual = gains(&mut switch, turn);
        switch.set(false);
        actual.extend(gains(&mut switch, 2 * POINTS - turn));
        assert_eq!(actual, [&up[..], &down[..]].concat(), "{turn}");
    }
}

#[test]
fn only_the_last_choice_during_a_movement_counts() {
    let mut switch = Switch::new(false);
    switch.set(true);
    let _start = switch.advance();
    switch.set(false);
    let _middle = switch.advance();
    switch.set(true);
    let rest = gains(&mut switch, 20);
    assert_eq!(rest[POINTS - 3..], [1.0; 21 - POINTS + 2]);
}
