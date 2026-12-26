use vave_dsp::dc_blocker::DcBlocker;

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "dc-blocker",
    set_up,
    (2560, 0x7f3c_9993_0244_20c2),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let mut kernel = DcBlocker::new();
    drive(&mut |left, right| kernel.process(left, right));
}
