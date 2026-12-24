use core::hint::black_box;

use vave_dsp::reverb::{Decay, Reverb};

use crate::{Kernel, LINE_SAMPLES, Process};

/// The number of blocks in which the moving diffusers reach the output, and then move
/// by several samples.
const MORE_BLOCKS: u8 = 90;

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_long_blocks(
    "reverb",
    set_up,
    MORE_BLOCKS,
    (100, 0x1727_62a4_6909_08d4),
)];

fn set_up(line: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(decay) = Decay::new(black_box(2.0)) else {
        return;
    };
    let mut reverb = Reverb::new(decay);
    drive(&mut |left, right| reverb.process(left, right, line));
}
