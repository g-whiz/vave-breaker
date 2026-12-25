use vave_dsp::{SAMPLE_RATE, TICK_FRAMES};
use vave_seq::{BlockOutput, TICKS, TickIndex};

/// The part of the tempo by which it has to change before it counts as another one.
///
/// The positions of a steady song are rounded, so they give a slightly different tempo in
/// each block. The smallest step of the tempo that a user can set is more than three times as
/// large.
const TOLERANCE: f32 = 0.000_01;

/// The tempo that the positions of the blocks give, in quarter notes per frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tempo(f32);

impl Tempo {
    /// The tempo of a new sequencer.
    pub(crate) const FIRST: Self = Self(120.0 / (60.0 * SAMPLE_RATE));

    /// Takes the tempo of a block. The last one stays while the position does not move.
    pub(crate) fn follow(&mut self, events: &BlockOutput) {
        if let Some(tempo) = measured(events)
            && (tempo - self.0).abs() > TOLERANCE * self.0
        {
            self.0 = tempo;
        }
    }

    pub(crate) const fn quarter_notes_per_frame(self) -> f32 {
        self.0
    }
}

/// Returns the tempo from the first to the last tick of a block, or `None` if the position
/// does not move.
#[expect(
    clippy::cast_precision_loss,
    reason = "the relative error is far below that of a tempo that can be heard"
)]
fn measured(events: &BlockOutput) -> Option<f32> {
    const FRAMES: f32 = ((TICKS - 1) * TICK_FRAMES as usize) as f32;
    const WHOLE: f32 = 4_294_967_296.0;
    let fraction = |tick| events.position(tick).fraction();
    let first = TickIndex::all().next().map(fraction)?;
    let moved = TickIndex::all().last().map(fraction)?.wrapping_sub(first);
    (moved > 0).then_some(moved as f32 * (1.0 / (WHOLE * FRAMES)))
}
