use vave_dsp::{StereoGain, TICK_FRAMES};
use vave_seq::{BLOCK_FRAMES, TICKS};

const FRAMES: usize = BLOCK_FRAMES as usize;
const TICK: usize = TICK_FRAMES as usize;

/// The part of a movement that is left at the end of each tick.
const REST: [f32; TICKS] = [0.75, 0.5, 0.25, 0.0];

/// A level that moves to each new value in a straight line over a whole block.
///
/// A turned knob changes it from block to block, and a line of one tick would click.
#[derive(Clone, Debug)]
pub(super) struct Level {
    present: f32,
    gain: StereoGain,
}

impl Level {
    /// Creates a level that rests at `value`, with `factor` as the factor of the last frame.
    pub(super) const fn new(value: f32, factor: f32) -> Self {
        let gain = value * factor;
        Self {
            present: value,
            gain: StereoGain::new(gain, gain),
        }
    }

    /// Multiplies a block by the level, which reaches `end` in the last frame, and by
    /// factors that reach those of `factors` at the end of each tick.
    pub(super) fn process(
        &mut self,
        end: f32,
        factors: &[f32; TICKS],
        left: &mut [f32; FRAMES],
        right: &mut [f32; FRAMES],
    ) {
        let distance = end - self.present;
        self.present = end;
        let ticks = left.chunks_mut(TICK).zip(right.chunks_mut(TICK));
        for ((left, right), (rest, factor)) in ticks.zip(REST.iter().zip(factors)) {
            let gain = factor * (end - distance * rest);
            self.gain.set(gain, gain);
            self.gain.process(left, right);
        }
    }
}
