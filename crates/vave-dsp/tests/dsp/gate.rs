use vave_dsp::{
    TICK_FRAMES,
    gate::{Attack, Floor, Gate, Hold, Release, Threshold},
};

use crate::support::{
    SAMPLE_RATE,
    random::Random,
    range::assert_range,
    splits::assert_splits_change_nothing,
    stability::{assert_falls_to, assert_stays_finite},
};

const TICK: usize = TICK_FRAMES as usize;
const GROUP: usize = 8;

#[test]
fn a_threshold_keeps_its_range() {
    assert_range(Threshold::new, Threshold::decibels, -80.0, 0.0);
}

#[test]
fn a_floor_keeps_its_range() {
    assert_range(Floor::new, Floor::value, 0.0, 1.0);
}

#[test]
fn an_attack_keeps_its_range() {
    assert_range(Attack::new, Attack::milliseconds, 1.0, 200.0);
}

#[test]
fn a_hold_keeps_its_range() {
    assert_range(Hold::new, Hold::milliseconds, 0.0, 500.0);
}

#[test]
fn a_release_keeps_its_range() {
    assert_range(Release::new, Release::milliseconds, 10.0, 2_000.0);
}

type Setting = (Threshold, Floor, Attack, Hold, Release);

/// Takes the values in the order of the parameters of `Gate::new`.
fn setting([threshold, floor, attack, hold, release]: [f32; 5]) -> Setting {
    (
        Threshold::new(threshold).unwrap(),
        Floor::new(floor).unwrap(),
        Attack::new(attack).unwrap(),
        Hold::new(hold).unwrap(),
        Release::new(release).unwrap(),
    )
}

fn gate(values: [f32; 5]) -> Gate {
    let (threshold, floor, attack, hold, release) = setting(values);
    Gate::new(threshold, floor, attack, hold, release)
}

fn set(kernel: &mut Gate, values: [f32; 5]) {
    let (threshold, floor, attack, hold, release) = setting(values);
    kernel.set(threshold, floor, attack, hold, release);
}

/// Feeds a constant to both channels and returns the gain of each frame.
fn gains(kernel: &mut Gate, level: f32, frames: usize) -> Vec<f32> {
    let (mut left, mut right) = (vec![level; frames], vec![-level; frames]);
    kernel.process(&mut left, &mut right);
    left.into_iter()
        .zip(right)
        .map(|(left, right)| {
            assert_eq!(left.to_bits(), (-right).to_bits());
            left / level
        })
        .collect()
}

/// The gate with 64 bits, written frame by frame from its description.
struct Model {
    frame: usize,
    peak: f64,
    is_open: bool,
    held: f64,
    from: f64,
    to: f64,
}

impl Model {
    fn new(floor: f64) -> Self {
        Self {
            frame: 0,
            peak: 0.0,
            is_open: false,
            held: 0.0,
            from: floor,
            to: floor,
        }
    }

    fn advance(&mut self, values: [f32; 5], input: [f32; 2]) -> [f64; 2] {
        let [threshold, floor, attack, hold, release] = values.map(f64::from);
        let input = input.map(f64::from);
        self.peak = self.peak.max(input[0].abs()).max(input[1].abs());
        if self.frame.is_multiple_of(GROUP) {
            self.start_group(
                10.0_f64.powf(threshold / 20.0),
                floor,
                [attack, release],
                hold,
            );
        }
        let step = f64::from(u32::try_from(self.frame % GROUP + 1).unwrap()) / 8.0;
        self.frame += 1;
        input.map(|sample| sample * (self.from + (self.to - self.from) * step))
    }

    fn start_group(&mut self, threshold: f64, floor: f64, times: [f64; 2], hold: f64) {
        const GROUPS_PER_MILLISECOND: f64 = SAMPLE_RATE / 8000.0;
        let needed = if self.is_open {
            threshold / 2.0
        } else {
            threshold
        };
        if self.peak >= needed {
            (self.is_open, self.held) = (true, hold * GROUPS_PER_MILLISECOND);
        } else if self.held > 0.0 {
            self.held -= 1.0;
        } else {
            self.is_open = false;
        }
        self.peak = 0.0;
        let (goal, time) = if self.is_open {
            (1.0, times[0])
        } else {
            (floor, times[1])
        };
        let share = 1.0 / (time * GROUPS_PER_MILLISECOND + 0.5);
        self.from = self.to;
        self.to += share * (goal - self.to);
        if (goal - self.from).abs() < 1e-5 {
            self.to = goal;
        }
    }
}

fn random_values(random: &mut Random) -> [f32; 5] {
    [
        random.between(-40.0, 0.0),
        random.between(0.0, 1.0),
        random.between(1.0, 200.0).min(random.between(1.0, 200.0)),
        random.between(0.0, 20.0),
        random.between(10.0, 100.0),
    ]
}

#[test]
fn a_gate_follows_its_model() {
    let mut random = Random::new(0x6a7e);
    let mut values = random_values(&mut random);
    let mut kernel = gate(values);
    let mut model = Model::new(f64::from(values[1]));
    let (mut loudness, mut largest, mut changes, mut was_open) = (1.0, 0.0_f64, 0, false);
    for tick in 0..100_000 {
        if tick % 20 == 0 {
            loudness = 10.0_f32.powf(random.between(-3.0, 0.0));
        }
        if tick % 100 == 0 {
            values = random_values(&mut random);
            set(&mut kernel, values);
        }
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        random.fill(&mut left);
        random.fill(&mut right);
        for sample in left.iter_mut().chain(&mut right) {
            *sample *= loudness;
        }
        let expected: Vec<_> = left
            .iter()
            .zip(&right)
            .map(|(left, right)| model.advance(values, [*left, *right]))
            .collect();
        kernel.process(&mut left, &mut right);
        for ((left, right), expected) in left.iter().zip(&right).zip(expected) {
            for (sample, expected) in [left, right].into_iter().zip(expected) {
                largest = largest.max((f64::from(*sample) - expected).abs());
            }
        }
        changes += u32::from(was_open != model.is_open);
        was_open = model.is_open;
    }
    println!("the largest error is {largest:e}, with {changes} changes");
    assert!(largest < 2e-5, "{largest:e}");
    assert!(changes > 1500, "{changes}");
}

#[test]
fn a_gate_opens_at_the_threshold_and_closes_6_decibels_below_it() {
    let mut kernel = gate([-20.0, 0.0, 1.0, 0.0, 10.0]);
    for (level, expected) in [
        (0.0999, 0.0),
        (0.1001, 1.0),
        (0.0501, 1.0),
        (0.0499, 0.0),
        (0.0999, 0.0),
    ] {
        let gain = *gains(&mut kernel, level, 10_000).last().unwrap();
        assert!((gain - expected).abs() < 1e-6, "{level} has {gain}");
    }
}

/// Returns the number of frames until the gain has gone 63% of its way.
fn time(gains: &[f32], from: f32, to: f32) -> f32 {
    let share = 1.0 - (-1.0_f32).exp();
    let frame = gains
        .iter()
        .position(|gain| (gain - from) / (to - from) >= share);
    f32::from(u16::try_from(frame.unwrap()).unwrap())
}

#[test]
fn an_attack_a_hold_and_a_release_take_their_times() {
    const FRAMES_PER_MILLISECOND: f32 = vave_dsp::SAMPLE_RATE / 1000.0;
    for (attack, hold, release) in [(1.0, 0.0, 10.0), (20.0, 100.0, 300.0), (200.0, 500.0, 80.0)] {
        for offset in 0..GROUP {
            let mut kernel = gate([-20.0, 0.25, attack, hold, release]);
            gains(&mut kernel, 0.01, 800 + offset);
            let opening = time(&gains(&mut kernel, 0.5, 100_000), 0.25, 1.0);
            let expected = attack * FRAMES_PER_MILLISECOND;
            assert!(
                (0.95 * expected..1.05 * expected + 8.0).contains(&opening),
                "{attack} ms take {opening} frames"
            );
            let closing = time(&gains(&mut kernel, 0.01, 100_000), 1.0, 0.25);
            let expected = (hold + release) * FRAMES_PER_MILLISECOND;
            assert!(
                (0.95 * expected..1.05 * expected + 16.0).contains(&closing),
                "{hold} and {release} ms take {closing} frames"
            );
        }
    }
}

/// The steps of a slow gain near 1 are smaller than the last digit of the gain.
#[test]
fn a_gate_with_slow_times_reaches_its_goals() {
    let mut kernel = gate([-20.0, 0.5, 200.0, 0.0, 2_000.0]);
    for (level, goal, seconds) in [(0.25, 1.0_f32, 3), (0.03125, 0.5, 26)] {
        let gain = *gains(&mut kernel, level, seconds * 44_118).last().unwrap();
        assert_eq!(gain.to_bits(), goal.to_bits(), "{gain} and not {goal}");
    }
}

/// An exponential curve needs 11.5 time constants for 100 dB and never reaches 0.
#[test]
fn a_gate_is_silent_after_12_time_constants() {
    let mut kernel = gate([-20.0, 0.0, 1.0, 0.0, 10.0]);
    gains(&mut kernel, 0.5, 4096);
    let closing = gains(&mut kernel, 0.01, 12 * 441 + 32);
    assert!(closing[10 * 441] > 0.0);
    assert_eq!(closing.last().unwrap().to_bits(), 0);
}

#[test]
fn a_gate_starts_open_if_the_first_samples_reach_the_threshold() {
    for (loud, level) in [(0.11, 1.0_f32), (0.09, 0.25)] {
        for is_left in [false, true] {
            let mut kernel = gate([-20.0, 0.25, 200.0, 1.0, 10.0]);
            let (mut hit, other) = ([0.0; TICK], [0.0; TICK]);
            hit[TICK - 1] = -loud;
            if is_left {
                kernel.start_from(&hit, &other);
            } else {
                kernel.start_from(&other, &hit);
            }
            let gains = gains(&mut kernel, 0.01, 40);
            assert!(
                gains.iter().all(|gain| gain.to_bits() == level.to_bits()),
                "{gains:?}"
            );
        }
    }
}

#[test]
fn a_hold_of_half_a_period_keeps_the_gate_open_for_a_low_tone() {
    let tone = |frame: usize| {
        let turns = 40.0 * vave_dsp::SAMPLE_RATE.recip() * f32::from(u16::try_from(frame).unwrap());
        0.5 * (core::f32::consts::TAU * turns).sin()
    };
    for (hold, is_kept) in [(13.0, true), (0.0, false)] {
        let mut kernel = gate([-6.1, 0.0, 1.0, hold, 10.0]);
        let mut left: Vec<f32> = (0..20_000).map(tone).collect();
        let mut right = left.clone();
        kernel.process(&mut left, &mut right);
        let is_same = left[10_000..]
            .iter()
            .enumerate()
            .all(|(frame, sample)| (sample - tone(10_000 + frame)).abs() < 1e-4);
        assert_eq!(is_same, is_kept, "{hold} ms");
    }
}

#[test]
fn a_single_peak_of_either_channel_opens_both_at_every_place() {
    for place in 0..16 {
        for is_left in [false, true] {
            let mut kernel = gate([-20.0, 0.0, 1.0, 1.0, 10.0]);
            let (mut left, mut right) = ([0.01; 32], [0.01; 32]);
            if is_left {
                left[place] = 1.0;
            } else {
                right[place] = 1.0;
            }
            kernel.process(&mut left, &mut right);
            assert!(left[31] > 0.002 && left[31].to_bits() == right[31].to_bits());
        }
    }
}

#[test]
fn a_floor_of_1_changes_nothing() {
    let mut kernel = gate([0.0, 1.0, 1.0, 0.0, 10.0]);
    let mut random = Random::new(3);
    for _ in 0..100 {
        let (mut left, mut right) = ([0.0; TICK], [0.0; TICK]);
        random.fill(&mut left);
        random.fill(&mut right);
        let input = (left, right);
        kernel.process(&mut left, &mut right);
        assert_eq!((left, right), input);
    }
}

#[test]
fn new_parameters_set_in_without_a_jump() {
    let mut kernel = gate([-60.0, 0.0, 1.0, 0.0, 10.0]);
    let mut before = *gains(&mut kernel, 0.5, 10_000).last().unwrap();
    for values in [
        [0.0, 0.0, 1.0, 0.0, 10.0],
        [0.0, 0.9, 1.0, 500.0, 10.0],
        [0.0, 0.1, 1.0, 0.0, 10.0],
        [-60.0, 0.1, 1.0, 0.0, 10.0],
    ] {
        set(&mut kernel, values);
        for gain in gains(&mut kernel, 0.5, 30_000) {
            assert!((gain - before).abs() < 0.025, "from {before} to {gain}");
            before = gain;
        }
    }
}

#[test]
fn a_gate_gives_the_same_result_for_any_split() {
    assert_splits_change_nothing(|| {
        let mut kernel = gate([-0.5, 0.0, 2.0, 0.0, 10.0]);
        set(&mut kernel, [-0.2, 0.1, 1.0, 0.5, 20.0]);
        move |left: &mut [f32], right: &mut [f32]| kernel.process(left, right)
    });
}

#[test]
fn a_gate_stays_finite_and_silence_stays_silent() {
    let mut kernel = gate([-40.0, 0.5, 1.0, 10.0, 10.0]);
    assert_stays_finite(|random, left, right| {
        set(&mut kernel, random_values(random));
        kernel.process(left, right);
        assert!(left.iter().chain(&*right).all(|sample| sample.abs() <= 1.0));
    });
    assert_falls_to(0.0, 0, |left, right| kernel.process(left, right));
}

#[test]
fn a_gate_recovers_after_an_extreme_input() {
    let mut kernel = gate([-40.0, 0.0, 1.0, 0.0, 10.0]);
    for input in [f32::MAX, f32::INFINITY, f32::NAN] {
        let (mut left, mut right) = ([input; TICK], [0.5; TICK]);
        kernel.process(&mut left, &mut right);
        let gain = *gains(&mut kernel, 0.5, 20_000).last().unwrap();
        assert!((gain - 1.0).abs() < 1e-6, "the gain is {gain}");
        let gain = *gains(&mut kernel, 0.001, 40_000).last().unwrap();
        assert!(gain.abs() < 1e-6, "the gain is {gain}");
    }
}

#[test]
fn the_state_of_a_gate_is_small() {
    assert!(size_of::<Gate>() <= 64);
}
