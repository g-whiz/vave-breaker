use core::ops::Range;

use vave_mod::{Interpolation, LANES, LaneIndex, Norm, ParameterIndex};

use crate::{
    CLIP_CHUNKS, ClipStep, PAGES_PER_LANE, PULSES_PER_QUARTER, STEPS_PER_PAGE, StepCount, Swing,
    pool::PoolIndex,
};

const _: () = {
    assert!(size_of::<Option<Lane>>() == 12);
    assert!(size_of::<Clip>() == 116);
    assert!(size_of::<Page>() == 32);
};

/// The length of a step.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the length, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepLength {
    /// A quarter note.
    Quarter,
    /// An eighth note.
    Eighth,
    /// A third of a quarter note.
    EighthTriplet,
    /// A sixteenth note.
    Sixteenth,
    /// A third of an eighth note.
    SixteenthTriplet,
    /// A thirty-second note.
    ThirtySecond,
    /// A third of a sixteenth note.
    ThirtySecondTriplet,
}

impl StepLength {
    /// Returns the length in pulses.
    #[must_use]
    pub const fn pulses(self) -> u16 {
        match self {
            Self::Quarter => PULSES_PER_QUARTER,
            Self::Eighth => PULSES_PER_QUARTER / 2,
            Self::EighthTriplet => PULSES_PER_QUARTER / 3,
            Self::Sixteenth => PULSES_PER_QUARTER / 4,
            Self::SixteenthTriplet => PULSES_PER_QUARTER / 6,
            Self::ThirtySecond => PULSES_PER_QUARTER / 8,
            Self::ThirtySecondTriplet => PULSES_PER_QUARTER / 12,
        }
    }
}

/// Whether a clip follows the swing of the project.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipSwing {
    /// The swing moves the notes and the automation of the clip.
    Follows,
    /// All steps have the same length.
    Ignores,
}

/// The length of a clip and its rhythm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipSettings {
    steps: StepCount,
    step_length: StepLength,
    swing: ClipSwing,
}

impl ClipSettings {
    pub(crate) const DEFAULT: Self = Self::new(
        StepCount::BAR_OF_SIXTEENTHS,
        StepLength::Sixteenth,
        ClipSwing::Follows,
    );

    /// Creates the settings of a clip.
    #[must_use]
    pub const fn new(steps: StepCount, step_length: StepLength, swing: ClipSwing) -> Self {
        Self {
            steps,
            step_length,
            swing,
        }
    }

    /// Returns the number of steps.
    #[must_use]
    pub const fn steps(self) -> StepCount {
        self.steps
    }

    /// Returns the length of each step.
    #[must_use]
    pub const fn step_length(self) -> StepLength {
        self.step_length
    }

    /// Returns whether the clip follows the swing.
    #[must_use]
    pub const fn swing(self) -> ClipSwing {
        self.swing
    }

    /// Returns the swing of the clip in a project with the swing `project`.
    pub(crate) const fn swing_in(self, project: Swing) -> Swing {
        match self.swing {
            ClipSwing::Follows => project,
            ClipSwing::Ignores => Swing::STRAIGHT,
        }
    }

    /// Returns the length of the clip in pulses, from 80 to 61,440.
    #[must_use]
    pub const fn pulses(self) -> u16 {
        self.steps.number() as u16 * self.step_length.pulses()
    }

    /// Returns the pulses from a step to the next time that another one plays,
    /// without swing, or `None` when one of them lies after the end of the clip.
    pub(crate) fn pulses_between(self, from: ClipStep, to: ClipStep) -> Option<u16> {
        let steps = self.steps.number();
        let distance = to.number().checked_sub(from.number());
        let distance =
            distance.unwrap_or_else(|| to.number() + steps.saturating_sub(from.number()));
        (from.number() < steps && to.number() < steps)
            .then(|| u16::from(distance) * self.step_length.pulses())
    }
}

/// How a lane goes from the end of its clip to the beginning.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhantomStep {
    /// The lane moves on from its last value to its first one, across the end of
    /// the clip.
    Wrap,
    /// The last value stays until the end of the clip, and the first one applies
    /// from its beginning.
    Hold,
    /// The lane moves from its last value to this one at the end of the clip, and
    /// the first one applies from its beginning.
    Value(Norm),
}

/// What a lane moves, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneSettings {
    parameter: ParameterIndex,
    interpolation: Interpolation,
    phantom_step: PhantomStep,
}

impl LaneSettings {
    /// Creates the settings of a lane for a parameter.
    #[must_use]
    pub const fn new(
        parameter: ParameterIndex,
        interpolation: Interpolation,
        phantom_step: PhantomStep,
    ) -> Self {
        Self {
            parameter,
            interpolation,
            phantom_step,
        }
    }

    /// Returns the parameter that the lane moves.
    #[must_use]
    pub const fn parameter(self) -> ParameterIndex {
        self.parameter
    }

    /// Returns how the lane moves between two values.
    #[must_use]
    pub const fn interpolation(self) -> Interpolation {
        self.interpolation
    }

    /// Returns what the lane does at the end of the clip.
    #[must_use]
    pub const fn phantom_step(self) -> PhantomStep {
        self.phantom_step
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Lane {
    pub(crate) settings: LaneSettings,
    pub(crate) pages: [Option<PoolIndex>; PAGES_PER_LANE],
}

impl Lane {
    /// Returns the place of the page for `step` in the lane.
    pub(crate) const fn page_position(step: ClipStep) -> usize {
        step.number() as usize / STEPS_PER_PAGE
    }
}

/// The largest number of steps in a part of a page.
const STEPS_PER_PART: usize = 6;

pub(crate) const PARTS_PER_PAGE: usize = STEPS_PER_PAGE.div_ceil(STEPS_PER_PART);

/// The values of a page on neighbouring steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PagePart([u16; STEPS_PER_PART]);

impl PagePart {
    pub(crate) const EMPTY: Self = Self([Page::NO_VALUE; STEPS_PER_PART]);
}

/// The values of a lane on some of its steps.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Page([u16; STEPS_PER_PAGE]);

impl Page {
    const NO_VALUE: u16 = u16::MAX;

    pub(crate) const EMPTY: Self = Self([Self::NO_VALUE; STEPS_PER_PAGE]);

    pub(crate) fn value(&self, step: ClipStep) -> Option<Norm> {
        Norm::new(*self.0.get(Self::position(step))?).ok()
    }

    pub(crate) fn set(&mut self, step: ClipStep, value: Option<Norm>) {
        if let Some(entry) = self.0.get_mut(Self::position(step)) {
            *entry = value.map_or(Self::NO_VALUE, Norm::steps);
        }
    }

    /// Returns the first value on the places `places`, and its place.
    pub(crate) fn first(&self, places: Range<usize>) -> Option<(usize, Norm)> {
        let values = self.0.get(places.clone())?;
        let place = values.iter().position(|value| *value != Self::NO_VALUE)?;
        Some((places.start + place, Norm::new(*values.get(place)?).ok()?))
    }

    /// Returns the last value on the places `places`, and its place.
    pub(crate) fn last(&self, places: Range<usize>) -> Option<(usize, Norm)> {
        let values = self.0.get(places.clone())?;
        let place = values.iter().rposition(|value| *value != Self::NO_VALUE)?;
        Some((places.start + place, Norm::new(*values.get(place)?).ok()?))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.iter().all(|value| *value == Self::NO_VALUE)
    }

    const fn position(step: ClipStep) -> usize {
        step.number() as usize % STEPS_PER_PAGE
    }

    /// Returns the place of the part for `step` in its page.
    pub(crate) const fn part_position(step: ClipStep) -> usize {
        Self::position(step) / STEPS_PER_PART
    }

    /// Returns the values of a part. The last part has fewer steps than the others.
    pub(crate) fn part(&self, position: usize) -> PagePart {
        let mut part = PagePart::EMPTY;
        if let Some(values) = self.0.chunks(STEPS_PER_PART).nth(position) {
            for (to, value) in part.0.iter_mut().zip(values) {
                *to = *value;
            }
        }
        part
    }

    /// Exchanges the values of a part, and returns whether it has none afterwards.
    pub(crate) fn exchange_part(&mut self, position: usize, part: &mut PagePart) -> bool {
        let mut is_empty = true;
        if let Some(values) = self.0.chunks_mut(STEPS_PER_PART).nth(position) {
            for (value, other) in values.iter_mut().zip(&mut part.0) {
                is_empty &= *other == Self::NO_VALUE;
                core::mem::swap(value, other);
            }
        }
        is_empty
    }
}

/// The notes of a clip fill its chunks without a gap.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clip {
    pub(crate) lanes: [Option<Lane>; LANES],
    pub(crate) chunks: [Option<PoolIndex>; CLIP_CHUNKS],
    pub(crate) settings: ClipSettings,
    pub(crate) note_count: u8,
}

impl Clip {
    pub(crate) const EMPTY: Self = Self {
        lanes: [None; LANES],
        chunks: [None; CLIP_CHUNKS],
        settings: ClipSettings::DEFAULT,
        note_count: 0,
    };

    pub(crate) fn lane(&self, index: LaneIndex) -> Option<&Lane> {
        self.lanes.get(usize::from(index.number()))?.as_ref()
    }

    pub(crate) fn lane_mut(&mut self, index: LaneIndex) -> Option<&mut Option<Lane>> {
        self.lanes.get_mut(usize::from(index.number()))
    }
}
