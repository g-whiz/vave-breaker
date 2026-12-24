use core::hint::black_box;

use vave_dsp::distortion::{Distortion, Drive};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "distortion",
    set_up,
    (2560, 0x0d7c_bfcd_92a7_f868),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(level) = Drive::new(black_box(20.0)) else {
        return;
    };
    let mut kernel = Distortion::new(level);
    drive(&mut |left, right| kernel.process(left, right));
}
