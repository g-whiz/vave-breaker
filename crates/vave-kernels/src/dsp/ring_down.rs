use core::hint::black_box;

use vave_dsp::{RingDown, StereoGain, sine};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[Kernel::from_blocks(
    "ring-down",
    set_up,
    (2560, 0xe1f3_94e3_9730_e8ca),
)];

/// The number of blocks from one stop to the next, during which the sound of the last
/// one goes on.
const BLOCKS: u8 = 2;

/// The part of a turn by which a tone of 60 Hz moves on in each frame.
const STEP: u32 = 5_841_155;

/// Takes each channel of the input for a voice, and a low tone as loud as the first
/// sample for a third one. Stops all three at the end of every second block.
fn set_up(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let gains = black_box([[0.7, 0.2], [0.1, 0.6], [0.5, 0.4]])
        .map(|[left, right]| StereoGain::new(left, right));
    let mut ring_down = RingDown::new();
    let (mut blocks, mut phase) = (0, 0_u32);
    drive(&mut |left, right| {
        if blocks == 0 {
            let mut tone = [0.0; 2 * RingDown::PART_FRAMES];
            for sample in &mut tone {
                *sample = left[0] * sine(phase);
                phase = phase.wrapping_add(STEP);
            }
            for (samples, gain) in [&*left, &*right, &tone].into_iter().zip(&gains) {
                if let [.., older, newer] = samples.as_chunks().0 {
                    ring_down.stop([older, newer], gain);
                }
            }
            blocks = BLOCKS;
        }
        blocks -= 1;
        left.fill(0.0);
        right.fill(0.0);
        ring_down.add(left, right);
    });
}
