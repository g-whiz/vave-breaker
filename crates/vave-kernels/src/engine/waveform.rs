use core::hint::black_box;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SampleFormat,
    waveform::{Column, Waveform},
};

use crate::{Digest, Event, Memory, dsp::THREE_BIT_SAMPLES, load::Stage};

/// The width of the screen in pixels.
const COLUMNS: usize = 240;

const SAMPLES: u32 = 4040;

/// The start and the end of a wide view, of the closest one, which starts near the end of a
/// block and so reads two, and of the one block that takes the longest.
const VIEWS: [(u32, u32); 3] = [(20, 4000), (480, 720), (505, 1010)];

/// Finds the columns of the three views of a recording in the 3-bit format, whose blocks
/// have 505 samples each. Every block of the format is a block of the results.
pub(super) fn run(_: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let data = black_box(&THREE_BIT_SAMPLES);
    let Ok(recording) = Recording::new(SampleFormat::ThreeBit, data, SAMPLE_RATE, SAMPLES, 1)
    else {
        return;
    };
    let mut columns = [Column::EMPTY; COLUMNS];
    for (start, end) in VIEWS {
        let mut waveform = Waveform::new(start, end, &mut columns);
        loop {
            emit(Event::BlockStart);
            let is_unfinished = add_block(&mut waveform, &recording, &mut columns);
            emit(Event::StageEnd(Stage::Sampler));
            emit(Event::Result(digest(&columns)));
            if !is_unfinished {
                break;
            }
        }
    }
}

#[inline(never)]
fn add_block(waveform: &mut Waveform, recording: &Recording<'_>, columns: &mut [Column]) -> bool {
    waveform.add_block(recording, columns)
}

fn digest(columns: &[Column]) -> u32 {
    let mut digest = Digest::new();
    for column in columns {
        let word = column.range().map_or(u32::MAX, |(lowest, highest)| {
            u32::from_le_bytes([lowest.cast_unsigned(), highest.cast_unsigned(), 0, 0])
        });
        digest.add(word);
    }
    digest.value()
}
