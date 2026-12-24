use core::hint::black_box;

use vave_dsp::{
    Frequency,
    oscillator::{Oscillator, Shape, Width},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "oscillator",
    set_up,
    (2560, 0xd4e6_c354_8ec5_e46b),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(frequency), Ok(width)) = (
        Frequency::new(black_box(1000.0)),
        Width::new(black_box(0.3)),
    ) else {
        return;
    };
    let mut oscillator = Oscillator::new(frequency);
    drive(&mut |left, _| oscillator.render(Shape::Pulse(width), left));
}
