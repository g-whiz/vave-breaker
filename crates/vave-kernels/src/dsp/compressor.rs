use core::hint::black_box;

use vave_dsp::compressor::{Attack, Compressor, Knee, Makeup, Ratio, Release, Threshold};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "compressor",
    set_up,
    (2560, 0x1d96_bfb6_186b_3fdd),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(threshold), Ok(ratio), Ok(knee), Ok(attack), Ok(release), Ok(makeup)) = (
        Threshold::new(black_box(-24.0)),
        Ratio::new(black_box(4.0)),
        Knee::new(black_box(6.0)),
        Attack::new(black_box(5.0)),
        Release::new(black_box(100.0)),
        Makeup::new(black_box(6.0)),
    ) else {
        return;
    };
    let mut kernel = Compressor::new(threshold, ratio, knee, attack, release, makeup);
    drive(&mut |left, right| kernel.process(left, right));
}
