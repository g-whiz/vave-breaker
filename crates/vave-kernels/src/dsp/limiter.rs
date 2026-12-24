use vave_dsp::limiter::Limiter;

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "limiter",
    set_up,
    (2560, 0x56ba_8f49_3c87_c129),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let mut kernel = Limiter::new();
    drive(&mut |left, right| kernel.process(left, right));
}
