use core::hint::black_box;

use super::Cycles;

/// How far the budget of a core is lowered, because its last blocks took too long.
#[expect(
    clippy::exhaustive_enums,
    reason = "a caller may show each of these levels in its own way"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pressure {
    /// All that the limit of the core allows.
    #[default]
    Zero,
    /// 90% of the budget before the reserve.
    One,
    /// 80% of it.
    Two,
    /// 70% of it.
    Three,
}

impl Pressure {
    /// Returns the next higher level, and the highest one for itself.
    #[must_use]
    pub const fn raised(self) -> Self {
        match self {
            Self::Zero => Self::One,
            Self::One => Self::Two,
            Self::Two | Self::Three => Self::Three,
        }
    }

    /// Returns the next lower level, and the lowest one for itself.
    #[must_use]
    pub const fn lowered(self) -> Self {
        match self {
            Self::Zero | Self::One => Self::Zero,
            Self::Two => Self::One,
            Self::Three => Self::Two,
        }
    }

    /// Returns how much of its limit a core may plan, in percent.
    const fn percent(self) -> u32 {
        match self {
            Self::Zero => 100,
            Self::One => 90,
            Self::Two => 80,
            Self::Three => 70,
        }
    }
}

/// What a core may use for the voices and effects of its tracks in a block.
///
/// # Examples
///
/// ```
/// use vave_engine::overload::{Budget, Cycles, Pressure};
///
/// let budget = Budget::new(Cycles::new(103_000), Cycles::new(10_000));
/// assert_eq!(budget.cycles(Pressure::Zero), Cycles::new(90_000));
/// assert_eq!(budget.cycles(Pressure::One), Cycles::new(80_000));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    limit: Cycles,
    reserve: Cycles,
}

impl Budget {
    /// Creates the budget of a core that may use `limit` in a block.
    ///
    /// `reserve` is what the estimates leave out, such as the cycles that the work of the
    /// other core adds.
    #[must_use]
    pub const fn new(limit: Cycles, reserve: Cycles) -> Self {
        Self { limit, reserve }
    }

    /// Returns the estimated cycles that a plan may use at a pressure.
    ///
    /// An estimate can be 3% too low, so the result leaves this much free.
    #[must_use]
    pub fn cycles(self, pressure: Pressure) -> Cycles {
        let part = divide(self.limit.number(), 100 + ERROR_PERCENT);
        Cycles::new(part * pressure.percent()).minus(self.reserve)
    }
}

/// How much more than its estimate a load can take, in percent.
const ERROR_PERCENT: u32 = 3;

/// Divides by a divisor that the compiler does not know. It would otherwise multiply by the
/// inverse, with a result of 64 bits, and such a multiplication can fail on the chip.
fn divide(value: u32, divisor: u32) -> u32 {
    value.checked_div(black_box(divisor)).unwrap_or(0)
}

/// The blocks after a rise in which the pressure does not rise again.
const BLOCKS_AFTER_RISE: u8 = 7;

/// One second of blocks.
const CALM_BLOCKS: u16 = 345;

/// The pressure of a core, which follows the time that its blocks take.
///
/// It rises by one level after a block that took longer than the limit of the core, at most
/// once in 8 blocks. It falls by one level after 345 calm blocks in a row, which is one
/// second. A block within the limit is calm in either of these cases:
///
/// - It took at most 5% of the limit more than the level allows.
/// - Its plan exceeds the budget of the level, because the last new note of each track always
///   starts. The level then has nothing left to take away.
///
/// A song within the limit whose blocks take at most 9% more than their plans therefore comes
/// back to the level 0, if the reserve is right. If they take more, a song can stay at a
/// higher level. One that is late at a level and fits at the next goes back and forth.
///
/// # Examples
///
/// ```
/// use vave_engine::overload::{Budget, Cycles, Pressure, PressureState};
///
/// let budget = Budget::new(Cycles::new(371_000), Cycles::new(18_000));
/// let planned = Cycles::new(312_000);
/// let mut state = PressureState::new();
/// state.finish_block(Cycles::new(380_000), planned, budget);
/// assert_eq!(state.pressure(), Pressure::One);
///
/// for _ in 0..345 {
///     state.finish_block(Cycles::new(330_000), planned, budget);
/// }
/// assert_eq!(state.pressure(), Pressure::Zero);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressureState {
    pressure: Pressure,
    /// The blocks in which the pressure still cannot rise.
    pause: u8,
    /// The blocks in a row that were short enough for a lower level.
    calm: u16,
}

impl PressureState {
    /// Creates the state of a core that has not rendered yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            pressure: Pressure::Zero,
            pause: 0,
            calm: 0,
        }
    }

    /// Returns the pressure for the next block.
    #[must_use]
    pub const fn pressure(self) -> Pressure {
        self.pressure
    }

    /// Takes the time that a block took on the core, and the [cost](super::CorePlan::cost) of
    /// its plan.
    ///
    /// The function is safe to call in the audio path.
    pub fn finish_block(&mut self, spent: Cycles, planned: Cycles, budget: Budget) {
        let limit = budget.limit;
        let can_rise = self.pause == 0;
        self.pause = self.pause.saturating_sub(1);
        if spent.number() > limit.number() {
            self.calm = 0;
            if can_rise {
                self.pressure = self.pressure.raised();
                self.pause = BLOCKS_AFTER_RISE;
            }
            return;
        }
        let of_level = percent_of(limit, self.pressure.percent() + MARGIN_PERCENT);
        let is_level_used_up = planned > budget.cycles(self.pressure);
        if percent_of(spent, 100) > of_level && !is_level_used_up {
            self.calm = 0;
            return;
        }
        self.calm += 1;
        if self.calm >= CALM_BLOCKS {
            self.calm = 0;
            self.pressure = self.pressure.lowered();
        }
    }
}

/// How much more of the limit than its level allows a block may take before the estimates
/// count as wrong, in percent.
const MARGIN_PERCENT: u32 = 5;

/// Multiplies by a percentage of at most 105. Numbers far above the length of a block count
/// as the largest one whose product fits into 32 bits.
const fn percent_of(cycles: Cycles, percent: u32) -> u32 {
    const LARGEST: u32 = u32::MAX / 128;
    let cycles = cycles.number();
    let cycles = if cycles < LARGEST { cycles } else { LARGEST };
    cycles * percent
}
