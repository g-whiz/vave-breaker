use vave_mod::{Interpolation, LaneIndex, Norm, ParameterIndex, Segment, TICK_FRAMES};
use vave_seq::{
    ClipId, ClipIndex, ClipSettings, ClipStep, Clock, Edit, LaneSettings, LaneSpan, LaneView,
    PhantomStep, Song, SongTime, StepCount, StepLength, Tempo, TickIndex, TrackIndex,
};

use crate::random::Random;

const STEP: f64 = 1.0 / 32_768.0;
const LANE: u8 = 0;
const INTERPOLATIONS: [Interpolation; 3] = [
    Interpolation::Hold,
    Interpolation::Linear,
    Interpolation::Smooth,
];
const STEP_LENGTHS: [StepLength; 7] = [
    StepLength::Quarter,
    StepLength::Eighth,
    StepLength::EighthTriplet,
    StepLength::Sixteenth,
    StepLength::SixteenthTriplet,
    StepLength::ThirtySecond,
    StepLength::ThirtySecondTriplet,
];

/// A lane in a clip, with its exact values at any time.
struct Case {
    settings: ClipSettings,
    interpolation: Interpolation,
    phantom_step: PhantomStep,
    keyframes: Vec<(u8, Norm)>,
    origin: i64,
}

impl Case {
    fn song(&self) -> Song {
        let mut song = Song::new();
        let lane = LaneIndex::new(LANE).unwrap();
        let parameter = ParameterIndex::new(9).unwrap();
        let settings = LaneSettings::new(parameter, self.interpolation, self.phantom_step);
        song.apply(&Edit::Settings(clip(), self.settings)).unwrap();
        song.apply(&Edit::Lane(clip(), lane, Some(settings)))
            .unwrap();
        for (step, value) in &self.keyframes {
            let step = ClipStep::new(*step).unwrap();
            song.apply(&Edit::Value(clip(), lane, step, Some(*value)))
                .unwrap();
        }
        song
    }

    fn length(&self) -> i64 {
        self.settings.pulses().into()
    }

    /// Lists every movement from some passes before the origin on, as the start,
    /// the end, and both values.
    fn movements(&self, passes: i64) -> Vec<(i64, i64, f64, f64)> {
        let step_length = i64::from(self.settings.step_length().pulses());
        let keyframes: Vec<_> = self
            .keyframes
            .iter()
            .filter(|(step, _)| *step < self.settings.steps().number())
            .map(|(step, value)| (i64::from(*step) * step_length, f64::from(value.to_f32())))
            .collect();
        let (Some((first, first_value)), Some((last, last_value))) =
            (keyframes.first(), keyframes.last())
        else {
            return Vec::new();
        };
        let mut movements = Vec::new();
        for pass in -5..passes + 10 {
            let start = self.origin + pass * self.length();
            let end = start + self.length();
            if self.phantom_step != PhantomStep::Wrap && *first > 0 {
                movements.push((start, start + first, *first_value, *first_value));
            }
            for pair in keyframes.windows(2) {
                movements.push((start + pair[0].0, start + pair[1].0, pair[0].1, pair[1].1));
            }
            let (to, value) = match self.phantom_step {
                PhantomStep::Wrap => (end + first, *first_value),
                PhantomStep::Hold => (end, *last_value),
                PhantomStep::Value(value) => (end, value.to_f32().into()),
            };
            movements.push((start + last, to, *last_value, value));
        }
        movements
    }

    /// Plays from `start` on, with a new segment only when a movement ends or the
    /// tempo changes, and returns the largest difference from the exact values.
    fn play(&self, start: i64, passes: i64, mut tempo: impl FnMut() -> Option<Tempo>) -> f64 {
        let song = self.song();
        let lane = lane(&song);
        let movements = self.movements(passes);
        let mut current = 0;
        let mut clock = Clock::new(tempo().unwrap_or(Tempo::MAX));
        let mut position = time(start);
        let mut units = i128::from(start) * UNITS_PER_PULSE;
        let mut playing: Option<(LaneSpan, Segment)> = None;
        let mut worst = 0.0_f64;
        while pulses_of(position) < start + passes * self.length() {
            let change = tempo();
            if let Some(tempo) = change {
                clock.set_tempo(tempo);
            }
            let units_per_tick =
                i128::from(TICK_FRAMES) * 17 * i128::from(clock.tempo().hundredths());
            let block = clock.next_block();
            for index in TickIndex::all() {
                let tick = block.tick(position, index);
                units += units_per_tick;
                let is_first = index.number() == 0;
                let segment = match &mut playing {
                    Some((span, segment)) if !span.has_ended(tick) => {
                        if change.is_some() && is_first {
                            *segment = span.segment(tick);
                        } else {
                            segment.advance();
                        }
                        *segment
                    }
                    playing => {
                        let span = lane.span(time(self.origin), tick).unwrap();
                        assert!(!span.has_ended(tick));
                        let segment = span.segment(tick);
                        *playing = Some((span, segment));
                        segment
                    }
                };
                let last = pulses_of(tick.last_pulse());
                while movements[current].1 <= last {
                    current += 1;
                }
                let exact = value(movements[current], units, self.interpolation);
                worst = worst.max((f64::from(segment.value()) - exact).abs());
            }
            position = position.plus(block.pulses());
        }
        worst
    }
}

const UNITS_PER_PULSE: i128 = 4_687_500;

fn value(movement: (i64, i64, f64, f64), units: i128, interpolation: Interpolation) -> f64 {
    let (start, end, from, to) = movement;
    let passed = as_f64(units - i128::from(start) * UNITS_PER_PULSE);
    let t = (passed / as_f64(i128::from(end - start) * UNITS_PER_PULSE)).min(1.0);
    match interpolation {
        Interpolation::Hold => from,
        Interpolation::Linear => from + (to - from) * t,
        Interpolation::Smooth => from + (to - from) * t * t * (3.0 - 2.0 * t),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the times of a test have fewer than 53 bits"
)]
fn as_f64(units: i128) -> f64 {
    units as f64
}

fn time(pulses: i64) -> SongTime {
    let quarter = i32::try_from(pulses.div_euclid(960)).unwrap();
    let pulse = u16::try_from(pulses.rem_euclid(960)).unwrap();
    SongTime::new(quarter.cast_unsigned(), pulse).unwrap()
}

fn pulses_of(time: SongTime) -> i64 {
    i64::from(time.quarter().cast_signed()) * 960 + i64::from(time.pulse())
}

fn clip() -> ClipId {
    ClipId::new(TrackIndex::new(2).unwrap(), ClipIndex::new(1).unwrap())
}

fn lane(song: &Song) -> LaneView<'_> {
    song.clip(clip())
        .lane(LaneIndex::new(LANE).unwrap())
        .unwrap()
}

fn sixteenths(steps: u8) -> ClipSettings {
    let steps = StepCount::new(steps).unwrap();
    ClipSettings::new(steps, StepLength::Sixteenth)
}

fn norm(steps: u16) -> Norm {
    Norm::new(steps).unwrap()
}

fn phantom_steps(value: Norm) -> [PhantomStep; 3] {
    [
        PhantomStep::Wrap,
        PhantomStep::Hold,
        PhantomStep::Value(value),
    ]
}

fn random_case(random: &mut Random) -> Case {
    let steps = match random.below(4) {
        0 => 1 + random.byte_below(3),
        _ => 1 + random.byte_below(20),
    };
    let density = random.below(4);
    let mut keyframes: Vec<_> = (0..64)
        .filter(|_| random.below(4) <= density)
        .map(|step| (step, Norm::ZERO))
        .collect();
    if keyframes.iter().all(|(step, _)| *step >= steps) {
        keyframes.insert(0, (random.byte_below(steps.into()), Norm::ZERO));
        keyframes.sort_unstable();
        keyframes.dedup();
    }
    for (_, value) in &mut keyframes {
        *value = random.norm();
    }
    let value = random.norm();
    Case {
        settings: ClipSettings::new(StepCount::new(steps).unwrap(), random.item(&STEP_LENGTHS)),
        interpolation: random.item(&INTERPOLATIONS),
        phantom_step: random.item(&phantom_steps(value)),
        keyframes,
        origin: match random.below(3) {
            0 => 0,
            1 => i64::from(random.below(9)) * 240,
            _ => random.below(4000).into(),
        },
    }
}

#[test]
fn lanes_have_their_exact_values_at_any_tempo() {
    let mut random = Random::new(0x5eed_0007);
    let mut worst = 0.0_f64;
    for _ in 0..3000 {
        let case = random_case(&mut random);
        let start = case.origin
            + match random.below(2) {
                0 => 0,
                _ => i64::from(random.below(u32::from(case.settings.pulses()) * 3)),
            };
        let changes = random.below(20);
        let tempo = || (random.below(20) <= changes).then(|| random.tempo());
        worst = worst.max(case.play(start, 3, tempo));
    }
    println!("largest error of a lane: {worst:e}");
    assert!(worst <= STEP);
}

#[test]
fn the_longest_movement_ends_on_time() {
    let steps = StepCount::new(64).unwrap();
    let mut worst = 0.0_f64;
    for hundredths in 2_000..2_025 {
        for interpolation in [Interpolation::Linear, Interpolation::Smooth] {
            let case = Case {
                settings: ClipSettings::new(steps, StepLength::Quarter),
                interpolation,
                phantom_step: PhantomStep::Value(Norm::ONE),
                keyframes: vec![(0, Norm::ZERO)],
                origin: 0,
            };
            let mut tempo = Some(Tempo::new(hundredths).unwrap());
            worst = worst.max(case.play(0, 1, || tempo.take()));
        }
    }
    println!("largest error over 64 quarter notes at 20 BPM: {worst:e}");
    assert!(worst <= 2.0 * STEP);
}

/// Reads the values at the ticks of a pass, at a tempo whose ticks divide it.
fn pass_values(case: &Case, pass: i64) -> Vec<u32> {
    let song = case.song();
    let mut clock = Clock::new(Tempo::new(12_500).unwrap());
    let mut position = time(case.origin + pass * case.length());
    let end = pulses_of(position) + case.length();
    let mut values = Vec::new();
    while pulses_of(position) < end {
        let block = clock.next_block();
        for tick in TickIndex::all().map(|tick| block.tick(position, tick)) {
            let span = lane(&song).span(time(case.origin), tick);
            values.push(span.unwrap().segment(tick).value().to_bits());
        }
        position = position.plus(block.pulses());
    }
    values
}

#[test]
fn all_passes_sound_the_same() {
    let keyframes = [
        vec![(0, norm(900))],
        vec![(3, norm(30_000))],
        vec![(2, norm(20_000)), (5, norm(100))],
        vec![(0, norm(5)), (7, norm(32_000))],
    ];
    for keyframes in keyframes {
        for interpolation in INTERPOLATIONS {
            for phantom_step in phantom_steps(norm(11_000)) {
                let case = Case {
                    settings: sixteenths(8),
                    interpolation,
                    phantom_step,
                    keyframes: keyframes.clone(),
                    origin: 720,
                };
                let first = pass_values(&case, 0);
                for pass in [1, 2, 1000] {
                    assert_eq!(pass_values(&case, pass), first);
                }
            }
        }
    }
}

#[test]
fn the_phantom_step_decides_what_comes_after_the_last_value() {
    let (from, to, own) = (norm(8_192), norm(24_576), norm(32_768));
    let table = [
        (PhantomStep::Wrap, [7.0 / 12.0, 1.0 / 3.0, 0.5]),
        (PhantomStep::Hold, [0.75, 0.25, 0.75]),
        (PhantomStep::Value(own), [0.875, 0.25, 0.9375]),
    ];
    for (phantom_step, expected) in table {
        let case = Case {
            settings: sixteenths(8),
            interpolation: Interpolation::Linear,
            phantom_step,
            keyframes: vec![(2, from), (4, to)],
            origin: 0,
        };
        let song = case.song();
        for (step, expected) in [6, 9, 7].into_iter().zip(expected) {
            let block = Clock::new(Tempo::MIN).next_block();
            let position = time(1920 * 5 + step * 240);
            let tick = block.tick(position, TickIndex::new(0).unwrap());
            let span = lane(&song).span(SongTime::START, tick);
            let value = f64::from(span.unwrap().segment(tick).value());
            assert!(
                (value - expected).abs() < 0.0005,
                "{phantom_step:?}: {value}"
            );
        }
    }
}

#[test]
fn an_own_value_is_reached_within_a_tick_of_the_end() {
    for hundredths in (2_000..=30_000).step_by(1_000) {
        for interpolation in [Interpolation::Linear, Interpolation::Smooth] {
            let case = Case {
                settings: sixteenths(4),
                interpolation,
                phantom_step: PhantomStep::Value(Norm::ONE),
                keyframes: vec![(1, Norm::ZERO)],
                origin: 0,
            };
            let song = case.song();
            let mut clock = Clock::new(Tempo::new(hundredths).unwrap());
            let mut position = SongTime::START;
            let mut before_end = 0.0;
            'pass: loop {
                let block = clock.next_block();
                for tick in TickIndex::all().map(|tick| block.tick(position, tick)) {
                    if tick.last_pulse().pulses_since(time(960)) >= 0 {
                        break 'pass;
                    }
                    let span = lane(&song).span(SongTime::START, tick);
                    before_end = span.unwrap().segment(tick).value();
                }
                position = position.plus(block.pulses());
            }
            let pulses_per_tick =
                f64::from(hundredths) * f64::from(TICK_FRAMES) * 17.0 / 4_687_500.0;
            let slope = 1.5 / 720.0;
            assert!(1.0 - f64::from(before_end) <= pulses_per_tick * slope + STEP);
        }
    }
}

#[test]
fn a_lane_without_values_in_the_clip_has_no_span() {
    for keyframes in [vec![], vec![(8, Norm::ONE), (63, Norm::ONE)]] {
        let case = Case {
            settings: sixteenths(8),
            interpolation: Interpolation::Linear,
            phantom_step: PhantomStep::Value(Norm::ONE),
            keyframes,
            origin: 0,
        };
        let song = case.song();
        let block = Clock::new(Tempo::MAX).next_block();
        let tick = block.tick(SongTime::START, TickIndex::new(0).unwrap());
        assert_eq!(lane(&song).span(SongTime::START, tick), None);
    }
}

#[test]
fn times_far_from_the_origin_keep_the_place_in_the_clip() {
    let case = Case {
        settings: ClipSettings::new(StepCount::new(7).unwrap(), StepLength::SixteenthTriplet),
        interpolation: Interpolation::Linear,
        phantom_step: PhantomStep::Wrap,
        keyframes: vec![(1, norm(1000)), (5, norm(31_000))],
        origin: 0,
    };
    let song = case.song();
    let span_at = |position: SongTime, origin| {
        let tick = Clock::new(Tempo::MAX)
            .next_block()
            .tick(position, TickIndex::new(0).unwrap());
        let segment = lane(&song).span(origin, tick).unwrap();
        segment.segment(tick)
    };
    let mut random = Random::new(0x5eed_0008);
    for _ in 0..10_000 {
        let origin = time(i64::from(random.word()) - (1 << 31));
        let passes = i64::from(random.below(1_900_000));
        let offset = i64::from(random.below(1120));
        let far = time(pulses_of(origin) + passes * 1120 + offset);
        let near = time(pulses_of(origin) + offset);
        assert_eq!(span_at(far, origin), span_at(near, origin));
    }
}

#[test]
fn a_change_of_tempo_does_not_move_the_value() {
    let case = Case {
        settings: sixteenths(16),
        interpolation: Interpolation::Smooth,
        phantom_step: PhantomStep::Wrap,
        keyframes: vec![(0, Norm::ZERO), (8, Norm::ONE)],
        origin: 0,
    };
    let song = case.song();
    let position = time(960);
    let tick = |tempo| {
        Clock::new(tempo)
            .next_block()
            .tick(position, TickIndex::new(0).unwrap())
    };
    let [slow, fast] = [Tempo::MIN, Tempo::MAX].map(tick);
    let span = lane(&song).span(SongTime::START, slow).unwrap();
    assert!(!span.has_ended(fast));
    let [slow, fast] = [slow, fast].map(|tick| f64::from(span.segment(tick).value()));
    let frames = f64::from(TICK_FRAMES);
    assert!((slow - 0.5).abs() < 0.000_015 * frames && (fast - 0.5).abs() < 0.000_1 * frames);
}
