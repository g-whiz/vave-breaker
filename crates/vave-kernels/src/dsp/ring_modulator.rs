use core::hint::black_box;

use vave_dsp::{
    Frequency,
    ring_modulator::{Mix, RingModulator},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "ring-modulator",
    set_up,
    (2560, 0xd6be_1af7_5ced_ac0f),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(frequency), Ok(mix)) = (Frequency::new(black_box(440.0)), Mix::new(black_box(0.75)))
    else {
        return;
    };
    let mut kernel = RingModulator::new(frequency, mix);
    drive(&mut |left, right| kernel.process(left, right));
}
