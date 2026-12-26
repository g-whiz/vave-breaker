use core::array;

use vave_dsp::{TICK_FRAMES, dc_blocker::DcBlocker, limiter::Limiter};
use vave_seq::BLOCK_FRAMES;

use super::{level::Level, values::Values};
use crate::StereoBlock;

const FRAMES: usize = BLOCK_FRAMES as usize;

/// The part of the rise at the start that a tick covers.
const RISE_PER_TICK: f32 = TICK_FRAMES as f32 / 4096.0;

/// The last part of the mixer: the level of the whole mix, a DC blocker, and the safety
/// limiter.
///
/// The DC blocker lies ahead of the limiter, because a DC offset would take up headroom
/// there, and because a filter after the limiter would raise peaks above the ceiling again.
///
/// No sample of its output is larger than [`Limiter::CEILING`], whatever its input is.
#[derive(Clone, Debug)]
pub struct Master {
    pub(super) values: Values<6, 1>,
    /// How far the output has risen since the start, up to 1.
    rise: f32,
    /// The level of the mix, or `None` before the first block.
    level: Option<Level>,
    blocker: DcBlocker,
    limiter: Limiter,
}

impl Master {
    pub(super) const fn new() -> Self {
        Self {
            values: Values::new(),
            rise: 0.0,
            level: None,
            blocker: DcBlocker::new(),
            limiter: Limiter::new(),
        }
    }

    /// Writes the sum of the three inputs over `output`, at the level of the mix, without
    /// a DC offset, and within the ceiling.
    ///
    /// The function is safe to call in the audio path.
    pub fn run(
        &mut self,
        dry: &StereoBlock,
        delay: &StereoBlock,
        reverb: &StereoBlock,
        output: &mut StereoBlock,
    ) {
        let [level] = self.values.get();
        let StereoBlock { left, right } = output;
        add([&dry.left, &delay.left, &reverb.left], left);
        add([&dry.right, &delay.right, &reverb.right], right);
        let rises = array::from_fn(|_| {
            self.rise = (self.rise + RISE_PER_TICK).min(1.0);
            self.rise
        });
        let present = self.level.get_or_insert(Level::new(level, 0.0));
        present.process(level, &rises, left, right);
        self.blocker.process(left, right);
        self.limiter.process(left, right);
    }
}

fn add([dry, delay, reverb]: [&[f32; FRAMES]; 3], output: &mut [f32; FRAMES]) {
    let effects = delay
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reverb.as_chunks::<4>().0);
    let inputs = dry.as_chunks::<4>().0.iter().zip(effects);
    for (output, (dry, (delay, reverb))) in output.as_chunks_mut::<4>().0.iter_mut().zip(inputs) {
        output[0] = dry[0] + delay[0] + reverb[0];
        output[1] = dry[1] + delay[1] + reverb[1];
        output[2] = dry[2] + delay[2] + reverb[2];
        output[3] = dry[3] + delay[3] + reverb[3];
    }
}
