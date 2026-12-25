use core::hint::black_box;

use vave_dsp::{
    Frequency,
    fm::{Feedback, FmPair, Index, Ratio},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "fm",
    set_up,
    (2560, 0xd83a_daad_fa97_7cef),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(frequency), Ok(ratio), Ok(index), Ok(feedback)) = (
        Frequency::new(black_box(220.0)),
        Ratio::new(black_box(2.0)),
        Index::new(black_box(5.0)),
        Feedback::new(black_box(0.5)),
    ) else {
        return;
    };
    let mut pair = FmPair::new(frequency, ratio, index, feedback);
    drive(&mut |left, _| pair.render(left));
}
