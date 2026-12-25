use vave_engine::overload::{
    Budget, Cycles, Pressure, PressureState, TrackPlan,
    costs::{
        CHANNEL, InsertKind, SAMPLER_MODULATION, SYNTHESIZER_MODULATION, VoiceCost, VoiceKind,
    },
    plan,
};

use super::{
    cycles,
    instrument::{Instrument, Kind, Start},
};
use crate::random::Random;

const LIMIT: u32 = 371_000;
const SECOND: u32 = 345;

/// What the work of the other core and a plan without a cut take on CPU0.
const RESERVE: Cycles = Cycles::new(20_000);

const LEVELS: [Pressure; 4] = [
    Pressure::Zero,
    Pressure::One,
    Pressure::Two,
    Pressure::Three,
];

const fn budget() -> Budget {
    Budget::new(Cycles::new(LIMIT), RESERVE)
}

/// Runs blocks that take a part of the limit in percent, and returns the pressure after
/// each.
fn run(state: &mut PressureState, percent: u32, blocks: u32) -> Vec<Pressure> {
    let spent = Cycles::new(LIMIT / 100 * percent);
    (0..blocks)
        .map(|_| {
            state.finish_block(spent, Cycles::ZERO, budget());
            state.pressure()
        })
        .collect()
}

#[test]
fn a_spike_lowers_the_budget_for_one_second() {
    let mut state = PressureState::new();
    run(&mut state, 97, 1000);
    assert_eq!(state.pressure(), Pressure::Zero);
    assert_eq!(run(&mut state, 130, 1), [Pressure::One]);

    let after = run(&mut state, 90, SECOND);
    let (last, before) = after.split_last().unwrap();
    assert!(before.iter().all(|pressure| *pressure == Pressure::One));
    assert_eq!(*last, Pressure::Zero);
    assert!(
        run(&mut state, 97, 1000)
            .iter()
            .all(|now| *now == Pressure::Zero)
    );
}

#[test]
fn a_lasting_overload_raises_the_pressure_every_eight_blocks() {
    let mut state = PressureState::new();
    let levels = run(&mut state, 101, 40);
    let rises: Vec<usize> = (1..levels.len())
        .filter(|block| levels[*block] != levels[block - 1])
        .collect();
    assert_eq!(levels[0], Pressure::One);
    assert_eq!(rises, [8, 16]);
    assert_eq!(state.pressure(), Pressure::Three);
}

#[test]
fn a_full_song_leaves_every_level_if_the_estimates_are_right() {
    let mut state = PressureState::new();
    run(&mut state, 101, 24);
    for (percent, below) in [
        (70, Pressure::Two),
        (80, Pressure::One),
        (90, Pressure::Zero),
    ] {
        assert_ne!(run(&mut state, percent, SECOND - 1).last(), Some(&below));
        assert_eq!(run(&mut state, percent, 1), [below]);
    }
}

#[test]
fn a_song_that_takes_more_than_planned_stays_at_its_level() {
    let mut state = PressureState::new();
    run(&mut state, 104, 1);
    assert!(
        run(&mut state, 97, 20 * SECOND)
            .iter()
            .all(|now| *now == Pressure::One)
    );
    run(&mut state, 96, 20 * SECOND);
    assert_eq!(state.pressure(), Pressure::One);

    run(&mut state, 97, SECOND / 2);
    run(&mut state, 95, SECOND - 1);
    assert_eq!(state.pressure(), Pressure::One);
    run(&mut state, 97, 1);
    run(&mut state, 95, SECOND - 1);
    assert_eq!(state.pressure(), Pressure::One);
    assert_eq!(run(&mut state, 95, 1), [Pressure::Zero]);
}

/// The song needs more than its limit at level 0 and fits well at level 1, so it goes back
/// and forth between the two.
#[test]
fn a_song_between_two_levels_rises_at_most_once_in_a_second() {
    let mut state = PressureState::new();
    let (mut rises, mut late) = (0, 0);
    for _ in 0..20 * SECOND {
        let before = state.pressure();
        let percent = if before == Pressure::Zero { 104 } else { 92 };
        run(&mut state, percent, 1);
        rises += u32::from(state.pressure() > before);
        late += u32::from(percent > 100);
        assert!(state.pressure() <= Pressure::One);
    }
    assert_eq!((rises, late), (20, 20));
}

#[test]
fn the_levels_stop_at_both_ends() {
    for pair in LEVELS.windows(2) {
        assert_eq!((pair[0].raised(), pair[1].lowered()), (pair[1], pair[0]));
    }
    assert_eq!(Pressure::Zero.lowered(), Pressure::Zero);
    assert_eq!(Pressure::Three.raised(), Pressure::Three);
}

#[test]
fn a_budget_leaves_room_for_the_error_and_the_reserve() {
    let budget = Budget::new(Cycles::new(371_200), RESERVE);
    let thousands = LEVELS.map(|pressure| budget.cycles(pressure).number() / 1000);
    assert_eq!(thousands, [340, 304, 268, 232]);

    let nothing = Budget::new(Cycles::new(1000), Cycles::new(5000));
    assert_eq!(nothing.cycles(Pressure::Zero), Cycles::ZERO);
}

#[test]
fn the_largest_numbers_do_not_overflow() {
    let largest = Cycles::new(u32::MAX);
    let mut state = PressureState::new();
    let of = |limit| Budget::new(limit, largest);
    state.finish_block(largest, largest, of(Cycles::ZERO));
    assert_eq!(state.pressure(), Pressure::One);
    state.finish_block(largest, largest, of(largest));
    state.finish_block(Cycles::ZERO, largest, of(largest));
    assert_eq!(state.pressure(), Pressure::One);
    assert!(Budget::new(largest, Cycles::ZERO).cycles(Pressure::Zero) < largest);
    assert_eq!(largest.plus(largest), largest);
    assert_eq!(Cycles::ZERO.minus(largest), Cycles::ZERO);
}

#[test]
fn a_block_that_takes_exactly_the_limit_is_not_late() {
    let mut state = PressureState::new();
    let limit = Cycles::new(LIMIT);
    state.finish_block(limit, Cycles::ZERO, budget());
    assert_eq!(state.pressure(), Pressure::Zero);
    state.finish_block(limit.plus(Cycles::new(1)), Cycles::ZERO, budget());
    assert_eq!(state.pressure(), Pressure::One);
}

#[test]
fn a_long_block_is_calm_only_if_its_plan_exceeds_the_budget_of_the_level() {
    let of_level = budget().cycles(Pressure::Three);
    let above = of_level.plus(Cycles::new(1));
    for (spent, planned, after) in [
        (LIMIT, above, Pressure::Two),
        (LIMIT, of_level, Pressure::Three),
        (LIMIT / 100 * 75, of_level, Pressure::Two),
        (LIMIT / 100 * 76, of_level, Pressure::Three),
    ] {
        let mut state = at_level(Pressure::Three);
        for _ in 0..SECOND {
            state.finish_block(Cycles::new(spent), planned, budget());
        }
        assert_eq!(state.pressure(), after, "{spent} {planned:?}");
    }
}

/// Returns a state that late blocks have raised to a level.
fn at_level(level: Pressure) -> PressureState {
    let mut state = PressureState::new();
    while state.pressure() < level {
        run(&mut state, 101, 1);
    }
    state
}

/// Two instruments on CPU0 that play and end notes at random, and what the rest of their
/// tracks costs.
struct Song {
    instruments: [Instrument; 2],
    fixed: [Cycles; 2],
    cost: [VoiceCost; 2],
}

/// What a block of a song took and what it was planned to take, without the reserve.
struct Played {
    planned: u32,
    spent: u32,
    is_cut: bool,
}

impl Song {
    fn new(kinds: [Kind; 2], cost: [VoiceKind; 2], fixed: [Cycles; 2]) -> Self {
        Self {
            instruments: kinds.map(Instrument::new),
            fixed,
            cost: cost.map(VoiceKind::cost),
        }
    }

    /// Starts this number of notes on each track and plays the block.
    fn play(&mut self, counts: [u8; 2], cycles: Cycles, random: &mut Random) -> Played {
        let starts = [0, 1].map(|track| -> Vec<Start> {
            let start = |place: u8| Start {
                frame: 9 * place,
                number: 36 + random.byte_below(24),
                cost: self.cost[track],
            };
            (0..counts[track]).map(start).collect()
        });
        let [first, second] = &mut self.instruments;
        let notes = [first.notes(&starts[0]), second.notes(&starts[1])];
        let loads = [
            first.load(self.fixed[0], &notes[0]),
            second.load(self.fixed[1], &notes[1]),
        ];
        let plan = plan(&loads, cycles);
        let [of_first, of_second] = plan.tracks();
        let spent = self.fixed[0].plus(self.fixed[1]).number()
            + first.play(of_first, &starts[0], random)
            + second.play(of_second, &starts[1], random);
        Played {
            planned: plan.cost().number(),
            spent,
            is_cut: [of_first, of_second] != [TrackPlan::NOTHING; 2],
        }
    }
}

/// Three late blocks at the start raise the pressure to its highest level. Two notes in every
/// half second then exceed the threshold of that level, because the last note of each track
/// always starts. The blocks of the first song take up to 5% more than their plan, and those of
/// the second one up to 4%. With 1% more, a full block of the song would be late.
///
/// Each track has an equalizer that moves and a filter. With cheaper inserts, the second song
/// fills the budget so exactly that 6% more make it late without any pressure.
#[test]
fn a_song_whose_last_notes_exceed_the_budget_leaves_the_highest_level() {
    let channel = cycles([CHANNEL, InsertKind::Eq.cost(), InsertKind::Filter.cost()]);
    let synthesizer = channel.plus(SYNTHESIZER_MODULATION);
    let sampler = channel.plus(SAMPLER_MODULATION);
    let songs = [
        (
            [Kind::Notes, Kind::Notes],
            [VoiceKind::Synthesizer; 2],
            [synthesizer; 2],
            105,
        ),
        (
            [Kind::Chops, Kind::Notes],
            [VoiceKind::ReplacingChop, VoiceKind::Synthesizer],
            [sampler, synthesizer],
            104,
        ),
    ];
    let songs = songs.into_iter().flat_map(|(kinds, costs, fixed, most)| {
        [100, most].map(|percent| (kinds, costs, fixed, percent))
    });
    for (kinds, costs, fixed, percent) in songs {
        let mut random = Random::new(5);
        let mut song = Song::new(kinds, costs, fixed);
        let mut state = PressureState::new();
        let (mut silent, mut highest) = (0, Pressure::Zero);
        for block in 0..60 * SECOND {
            let counts = if block % 172 == 0 { [1, 1] } else { [0, 0] };
            let cycles = budget().cycles(state.pressure());
            let played = song.play(counts, cycles, &mut random);
            let is_late = [0, 10, 20].contains(&block);
            let spent = if is_late {
                LIMIT + 1
            } else {
                played.spent / 100 * percent + RESERVE.number()
            };
            state.finish_block(Cycles::new(spent), Cycles::new(played.planned), budget());
            highest = highest.max(state.pressure());
            silent += u32::from(song.instruments.iter().any(|track| track.sounding() == 0));
            if block > 4 * SECOND {
                assert_eq!(
                    state.pressure(),
                    Pressure::Zero,
                    "{kinds:?} {percent}% at {block}"
                );
            }
        }
        assert_eq!(highest, Pressure::Three);
        assert!(silent < 3 * SECOND, "{kinds:?} {percent}%: {silent} blocks");
    }
}

/// The costs lie up to 3% below or 9% above their estimates.
#[test]
fn a_song_leaves_every_level_if_its_costs_are_nearly_right() {
    let mut random = Random::new(21);
    let (mut checked, mut above_threshold, mut cuts) = (0, 0, 0);
    for _ in 0..600 {
        let kinds = [0, 1].map(|_| Kind::ALL[random.below(4) as usize]);
        let costs = kinds.map(|kind| match kind {
            Kind::Kit => VoiceKind::ALL[5 + random.below(9) as usize],
            Kind::Notes | Kind::Unison => VoiceKind::ALL[random.below(2) as usize],
            Kind::Chops => VoiceKind::ReplacingChop,
        });
        let fixed = kinds.map(|_| Cycles::new(20_000 + random.below(100_000)));
        let error = 970 + random.below(121);
        let interval = 1 + random.below(300);
        let level = LEVELS[random.below(4) as usize];
        let mut song = Song::new(kinds, costs, fixed);
        let mut state = at_level(level);
        let mut is_within_limit = true;
        let mut exceeds_level = false;
        for block in 0..4 * SECOND {
            if random.below(40) == 0 {
                song.instruments[0].release_oldest();
                song.instruments[1].end_released();
            }
            let counts = [0, 1].map(|track| {
                let is_due = (block + track * 7) % interval == 0;
                if is_due { 1 + random.byte_below(4) } else { 0 }
            });
            let pressure = state.pressure();
            let played = song.play(counts, budget().cycles(pressure), &mut random);
            let spent = played.spent / 1000 * error + RESERVE.number();
            is_within_limit &= spent <= LIMIT;
            exceeds_level |= spent / 100 > LIMIT / 10_000 * (105 - 10 * pressure as u32);
            cuts += u32::from(played.is_cut);
            state.finish_block(Cycles::new(spent), Cycles::new(played.planned), budget());
        }
        if is_within_limit {
            checked += 1;
            above_threshold += u32::from(exceeds_level);
            assert_eq!(state.pressure(), Pressure::Zero, "{kinds:?} from {level:?}");
        }
    }
    assert!(checked > 300, "{checked}");
    assert!(above_threshold > 30, "{above_threshold}");
    assert!(cuts > 1000, "{cuts}");
}
