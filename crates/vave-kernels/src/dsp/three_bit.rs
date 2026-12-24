use core::hint::black_box;

use vave_dsp::{
    decoder::Speed,
    three_bit::{Decoder, Samples},
};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_blocks("decoder-3-bit", set_up_fast, (2560, 0x541c_1e97_2754_b766)),
    Kernel::from_blocks(
        "decoder-3-bit-slow",
        set_up_slow,
        (2560, 0xf13c_0b3b_86ff_a069),
    ),
    Kernel::from_blocks(
        "decoder-3-bit-end",
        set_up_ends,
        (2560, 0x4919_d366_1791_3e86),
    ),
];

const START: u32 = 1000;

/// The number of calls with 128 frames that play the data from the start to its
/// end.
const CALLS: u8 = 6;

/// Eight blocks of random codes, each with a step index from 0 to 63.
pub(crate) static DATA: [u8; 1536] = {
    let mut data = [0; 1536];
    let mut word = 0x6c07_8965_u32;
    let mut place = 0;
    while place < data.len() {
        word ^= word << 13;
        word ^= word >> 17;
        word ^= word << 5;
        let byte = word.to_le_bytes()[3];
        data[place] = if place % 192 == 2 { byte >> 2 } else { byte };
        place += 1;
    }
    data
};

/// Hands on a decoder near its highest speed.
fn set_up_fast(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    play(black_box(3.9), drive);
}

/// Hands on a decoder that plays a recording slower than its original.
fn set_up_slow(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    play(black_box(0.6), drive);
}

/// Hands on a decoder that starts again before the data ends. An error gives NaN, so that
/// it changes the results.
fn play(speed: f32, drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(speed) = Speed::new(speed) else {
        return;
    };
    let data = black_box(&DATA);
    let mut decoder = Decoder::new(speed);
    let mut calls = 0;
    drive(&mut |left, _| {
        if calls == 0 {
            decoder.start_at(black_box(START));
            calls = CALLS;
        }
        calls -= 1;
        if decoder.render(data, left).is_err() {
            left.fill(f32::NAN);
        }
    });
}

/// Numbers of samples that end in the last block of the data: after its first sample,
/// after a group of codes, inside a group, and at its end.
const COUNTS: [u32; 4] = [3536, 3704, 3700, 4040];

/// Hands on a decoder that plays the end of a recording and the silence after it, for each
/// of [`COUNTS`] in turn. An error gives NaN, so that it changes the results.
fn set_up_ends(_: &mut [i16; LINE_SAMPLES], drive: &mut dyn FnMut(&mut Process<'_>)) {
    let Ok(speed) = Speed::new(black_box(0.7)) else {
        return;
    };
    let mut decoder = Decoder::new(speed);
    let mut counts = COUNTS.into_iter().cycle();
    drive(&mut |left, _| {
        let count = black_box(counts.next().unwrap_or_default());
        decoder.start_at(count - 60);
        let samples = Samples::new(black_box(&DATA), count);
        if samples
            .and_then(|samples| decoder.render_samples(&samples, left))
            .is_err()
        {
            left.fill(f32::NAN);
        }
    });
}
