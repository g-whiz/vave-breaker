use core::hint::black_box;

use vave_dsp::decoder::{Decoder, Samples, Speed};

use crate::{Kernel, LINE_SAMPLES, Process};

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_blocks("decoder", set_up_fast, (2560, 0x1c98_2416_b8b8_8dca)),
    Kernel::from_blocks("decoder-slow", set_up_slow, (2560, 0xd9f1_73c2_8d96_c559)),
    Kernel::from_blocks("decoder-end", set_up_ends, (2560, 0xb7d4_6047_d0ad_0ddf)),
];

const START: u32 = 1000;

/// The number of calls with 128 frames that play the data from the start to its
/// end.
const CALLS: u8 = 6;

/// Eight blocks of random codes, each with a step index from 0 to 63.
pub(crate) static DATA: [u8; 2048] = {
    let mut data = [0; 2048];
    let mut word = 0x2545_f491_u32;
    let mut place = 0;
    while place < data.len() {
        word ^= word << 13;
        word ^= word >> 17;
        word ^= word << 5;
        let byte = word.to_le_bytes()[3];
        data[place] = if place % 256 == 2 { byte >> 2 } else { byte };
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
/// between two code bytes, inside a code byte, and at its end.
const COUNTS: [u32; 4] = [3536, 3701, 3700, 4040];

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
