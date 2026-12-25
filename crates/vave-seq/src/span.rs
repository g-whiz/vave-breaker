use vave_mod::{Interpolation, Norm, Segment};

use crate::{ClipSettings, ClipStep, LaneView, PhantomStep, SongTime, TickTime};

const UNITS_PER_SEGMENT: f32 = 4_294_967_296.0;

/// The movement of a lane from one time in the song to a later one.
///
/// It keeps its two values and times when the tempo changes, and only its
/// [`segment`](Self::segment) differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneSpan {
    start: SongTime,
    end: SongTime,
    from: Norm,
    to: Norm,
    interpolation: Interpolation,
}

impl LaneSpan {
    /// Returns the movement that keeps its first value until its end.
    pub(crate) const fn held(self) -> Self {
        Self {
            interpolation: Interpolation::Hold,
            ..self
        }
    }

    /// Returns whether the movement has ended by the last pulse of a tick, so
    /// that the tick belongs to the next one.
    #[must_use]
    pub const fn has_ended(self, tick: TickTime) -> bool {
        tick.last_pulse().pulses_since(self.end) >= 0
    }

    /// Returns the segment that a tick receives. Its phase belongs to the end of
    /// the tick, and its increment to the tempo of the tick.
    ///
    /// The function is safe to call in the audio path.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "a movement has fewer than 24 bits of pulses, and a cast to u32 saturates"
    )]
    #[must_use]
    pub const fn segment(self, tick: TickTime) -> Segment {
        let scale = UNITS_PER_SEGMENT / self.end.pulses_since(self.start) as f32;
        Segment::new(
            self.from,
            self.to,
            self.interpolation,
            (tick.pulses_since(self.start) * scale) as u32,
            (tick.length() * scale + 0.5) as u32,
        )
    }
}

/// The place of a tick in a clip that plays, the same for all lanes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlaceInClip {
    /// The start of the pass.
    pass: SongTime,
    length: u32,
    step_length: u32,
    step: ClipStep,
}

impl PlaceInClip {
    /// Finds the place of the last pulse of a tick in a clip that began at
    /// `origin`.
    pub(crate) fn new(clip: ClipSettings, origin: SongTime, tick: TickTime) -> Self {
        let length = u32::from(clip.pulses());
        let step_length = u32::from(clip.step_length().pulses());
        let now = tick.last_pulse();
        let elapsed = now.offset_in(origin, length);
        Self {
            pass: now.minus(elapsed),
            length,
            step_length,
            step: step_number(elapsed, step_length),
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "a clip has at most 64 steps"
    )]
    const fn time_of(&self, step: usize) -> SongTime {
        self.pass.plus(step as u32 * self.step_length)
    }
}

/// Returns the step of a clip that contains an offset from its start.
pub(crate) fn step_number(offset: u32, step_length: u32) -> ClipStep {
    let number = offset.checked_div(step_length);
    number
        .and_then(|number| ClipStep::new(u8::try_from(number).ok()?).ok())
        .unwrap_or(ClipStep::FIRST)
}

impl LaneView<'_> {
    /// Finds the movement to which the last pulse of a tick belongs, or returns
    /// `None` when no step of the clip has a value.
    ///
    /// The first pass of the clip began at `origin`. Every pass plays the same, so before the first step with a value, the
    /// first pass also goes on from the end of an imagined earlier one.
    ///
    /// The function searches only as far as the nearest values, reads each step of
    /// the lane at most once, and is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{Interpolation, LaneIndex, Norm, ParameterIndex};
    /// use vave_seq::{
    ///     ClipId, ClipIndex, ClipStep, Clock, Edit, LaneSettings, PhantomStep, Song, SongTime,
    ///     Tempo, TickIndex, TrackIndex,
    /// };
    ///
    /// let mut song = Song::new();
    /// let clip = ClipId::new(TrackIndex::new(0)?, ClipIndex::new(0)?);
    /// let (lane, step) = (LaneIndex::new(0)?, ClipStep::new(0)?);
    /// let fade_in = PhantomStep::Value(Norm::ONE);
    /// let settings = LaneSettings::new(ParameterIndex::new(3)?, Interpolation::Linear, fade_in);
    /// song.apply(&Edit::Lane(clip, lane, Some(settings)))?;
    /// song.apply(&Edit::Value(clip, lane, step, Some(Norm::ZERO)))?;
    ///
    /// let mut clock = Clock::new(Tempo::new(12_000)?);
    /// let third_quarter = SongTime::new(2, 0)?;
    /// let tick = clock.next_block().tick(third_quarter, TickIndex::new(0)?);
    /// let lane = song.clip(clip).lane(lane).ok_or("no lane")?;
    /// let span = lane.span(SongTime::START, tick).ok_or("no value")?;
    /// assert!((span.segment(tick).value() - 0.5).abs() < 0.001);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn span(self, origin: SongTime, tick: TickTime) -> Option<LaneSpan> {
        let clip = self.clip().settings();
        self.span_at(&PlaceInClip::new(clip, origin, tick))
    }

    /// Finds the movement at a place in the clip, as [`span`](Self::span) does.
    pub(crate) fn span_at(self, place: &PlaceInClip) -> Option<LaneSpan> {
        let steps = usize::from(self.clip().settings().steps().number());
        let after_now = place.step.position() + 1;
        let before = self.last(0..after_now);
        let after = self.first(after_now..steps);
        let phantom_step = self.settings().phantom_step();
        let (start, from) = match (before, phantom_step) {
            (Some((step, value)), _) => (place.time_of(step), value),
            (None, PhantomStep::Wrap) => {
                let (step, value) = self.last(after_now..steps)?;
                (place.time_of(step).minus(place.length), value)
            }
            (None, PhantomStep::Hold | PhantomStep::Value(_)) => (place.pass, after?.1),
        };
        let next_pass = place.pass.plus(place.length);
        let (end, to) = match (after, phantom_step) {
            (Some((step, value)), _) => (place.time_of(step), value),
            (None, PhantomStep::Wrap) => {
                let (step, value) = self.first(0..after_now)?;
                (place.time_of(step).plus(place.length), value)
            }
            (None, PhantomStep::Hold) => (next_pass, from),
            (None, PhantomStep::Value(value)) => (next_pass, value),
        };
        Some(LaneSpan {
            start,
            end,
            from,
            to,
            interpolation: self.settings().interpolation(),
        })
    }

    /// Returns the first value of the movement that begins on a step or goes on
    /// there.
    pub(crate) fn value_from(self, step: ClipStep) -> Option<Norm> {
        let steps = usize::from(self.clip().settings().steps().number());
        let after = step.position() + 1;
        let value = self
            .last(0..after)
            .or_else(|| match self.settings().phantom_step() {
                PhantomStep::Wrap => self.last(after..steps),
                PhantomStep::Hold | PhantomStep::Value(_) => self.first(after..steps),
            });
        value.map(|(_, value)| value)
    }
}
