use vave_dsp::{Crossfade, StereoGain, TICK_FRAMES};

const TICK: usize = TICK_FRAMES as usize;

#[test]
fn the_old_signal_leaves_along_the_curve_of_a_fade_out() {
    let mut fade = StereoGain::new(1.0, 0.5).fade_out();
    let mut change = Crossfade::new();
    for _ in 0..Crossfade::FRAMES / TICK {
        assert!(!change.is_over());
        let (mut faded_left, mut faded_right) = ([0.0; TICK], [0.0; TICK]);
        fade.add(&[1.0; TICK], &mut faded_left, &mut faded_right);
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        change.process(&[[1.0; TICK], [0.5; TICK]], &mut left, &mut right);
        for (mixed, faded) in left
            .iter()
            .chain(&right)
            .zip(faded_left.iter().chain(&faded_right))
        {
            assert!((mixed - faded).abs() < 1e-6, "{mixed} and not {faded}");
        }
    }
    assert!(change.is_over() && fade.is_over());
    let (mut left, mut right) = ([0.3; TICK], [0.7; TICK]);
    change.process(&[[1.0; TICK]; 2], &mut left, &mut right);
    assert_eq!(left.map(f32::to_bits), [0.3_f32.to_bits(); TICK]);
    assert_eq!(right.map(f32::to_bits), [0.7_f32.to_bits(); TICK]);
}

#[test]
fn two_equal_signals_keep_their_bits() {
    let mut change = Crossfade::new();
    while !change.is_over() {
        let (mut left, mut right) = ([0.3; TICK], [-0.7; TICK]);
        change.process(&[[0.3; TICK], [-0.7; TICK]], &mut left, &mut right);
        assert_eq!(left.map(f32::to_bits), [0.3_f32.to_bits(); TICK]);
        assert_eq!(right.map(f32::to_bits), [(-0.7_f32).to_bits(); TICK]);
    }
}
