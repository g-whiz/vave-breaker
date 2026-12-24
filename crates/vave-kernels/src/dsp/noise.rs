use core::hint::black_box;

use vave_dsp::noise::{Brightness, Noise};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "noise",
    set_up,
    (2560, 0xb001_7555_f898_d68b),
)];

/// Hands on a noise that is still moving to its brightness.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(brightness) = Brightness::new(black_box(5.0)) else {
        return;
    };
    let mut noise = Noise::new(black_box(1), black_box(Brightness::MIN));
    noise.set(brightness);
    drive(&mut |left, _| noise.render(left));
}
