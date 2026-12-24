use core::hint::black_box;

use vave_dsp::filter::{Cutoff, Filter, Output, Resonance};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "filter",
    set_up,
    (2560, 0x646f_baf9_d9ef_1b34),
)];

/// Hands on a low-pass that is still moving there from a high-pass.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(cutoff), Ok(resonance)) = (
        Cutoff::new(black_box(1000.0)),
        Resonance::new(black_box(2.0)),
    ) else {
        return;
    };
    let mut filter = Filter::new(
        black_box(Output::High),
        black_box(Cutoff::MAX),
        black_box(Resonance::MIN),
    );
    filter.set(black_box(Output::Low), cutoff, resonance);
    drive(&mut |left, right| filter.process(left, right));
}
