use core::hint::black_box;

use vave_dsp::{
    RangeError, TICK_FRAMES,
    envelope::{Attack, Decay, Envelope, Release, Sustain},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "envelope",
    set_up,
    (2560, 0xcdcd_ed63_fabd_a0d2),
)];

/// The number of blocks after which the notes repeat.
const PERIOD: u8 = 8;

type Settings = (Attack, Decay, Sustain, Release);

fn settings([attack, decay, sustain, release]: [f32; 4]) -> Result<Settings, RangeError> {
    Ok((
        Attack::new(black_box(attack))?,
        Decay::new(black_box(decay))?,
        Sustain::new(black_box(sustain))?,
        Release::new(black_box(release))?,
    ))
}

/// Plays a note that is released, and then a short and quieter one that takes over its
/// voice above a level of 1 and decays to 0.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let (Ok(long), Ok(short)) = (
        settings([0.004, 0.02, 0.5, 0.03]),
        settings([0.001, 0.002, 0.0, 0.03]),
    ) else {
        return;
    };
    let mut kernel = Envelope::new(long.0, long.1, long.2, long.3);
    let mut block = 0;
    drive(&mut |left, _| {
        match block {
            0 => kernel.start(),
            3 => kernel.release(),
            5 => {
                kernel.scale(black_box(16.0));
                kernel.start();
            }
            _ => {}
        }
        let (attack, decay, sustain, release) = if block < 5 { long } else { short };
        for tick in left.chunks_mut(TICK_FRAMES.into()) {
            kernel.set(attack, decay, sustain, release);
            kernel.process(tick);
        }
        block = (block + 1) % PERIOD;
    });
}
