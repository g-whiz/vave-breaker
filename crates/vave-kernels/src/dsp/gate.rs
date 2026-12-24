use core::hint::black_box;

use vave_dsp::gate::{Attack, Floor, Gate, Hold, Release, Threshold};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "gate",
    set_up,
    (2560, 0xaacf_b1ec_605b_055a),
)];

fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(threshold), Ok(floor), Ok(attack), Ok(hold), Ok(release)) = (
        Threshold::new(black_box(-0.5)),
        Floor::new(black_box(0.1)),
        Attack::new(black_box(1.0)),
        Hold::new(black_box(0.5)),
        Release::new(black_box(20.0)),
    ) else {
        return;
    };
    let mut kernel = Gate::new(threshold, floor, attack, hold, release);
    drive(&mut |left, right| kernel.process(left, right));
}
