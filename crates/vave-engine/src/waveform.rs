//! A picture of a part of a recording, for the screen.

use vave_dsp::three_bit::BLOCK_SAMPLES;

use crate::{Recording, chops::place_of_part};

const SAMPLES_PER_BLOCK: u32 = to_u32(BLOCK_SAMPLES);

/// The lowest and the highest sample of one column of a picture, in 8 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    lowest: i8,
    highest: i8,
}

impl Column {
    /// A column without samples.
    pub const EMPTY: Self = Self {
        lowest: i8::MAX,
        highest: i8::MIN,
    };

    /// Returns the lowest and the highest sample, from -128 to 127, or `None` if the column
    /// has none.
    #[must_use]
    pub const fn range(self) -> Option<(i8, i8)> {
        if self.lowest > self.highest {
            None
        } else {
            Some((self.lowest, self.highest))
        }
    }

    fn add(&mut self, samples: &[i16]) {
        let mut range = (i16::from(self.lowest) << 8, i16::from(self.highest) << 8);
        for sample in samples {
            range = (range.0.min(*sample), range.1.max(*sample));
        }
        let [_, lowest] = range.0.to_le_bytes();
        let [_, highest] = range.1.to_le_bytes();
        (self.lowest, self.highest) = (lowest.cast_signed(), highest.cast_signed());
    }
}

/// The progress of a picture, which takes shape one block of samples at a time.
///
/// The caller keeps the columns and draws them. It can do other work between two blocks,
/// and a new picture can take the place of an unfinished one at any time.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     Recording, SampleFormat,
///     waveform::{Column, Waveform},
/// };
///
/// let mut data = [0; 384];
/// data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
/// let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 1010, 1)?;
///
/// let mut columns = [Column::EMPTY; 2];
/// let mut waveform = Waveform::new(0, 1010, &mut columns);
/// while waveform.add_block(&recording, &mut columns) {}
/// assert_eq!(columns.map(Column::range), [Some((0, 0)), Some((64, 64))]);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Waveform {
    start: u32,
    length: u32,
    /// The next sample to be read, and its column.
    next: u32,
    column: usize,
}

impl Waveform {
    /// Starts a picture of the samples from `start` up to the one before `end`, and empties
    /// `columns`.
    ///
    /// Each column gets the same number of samples, or one more than another. The closest
    /// view has one sample for each column, so a shorter range grows at its end.
    #[must_use]
    pub fn new(start: u32, end: u32, columns: &mut [Column]) -> Self {
        columns.fill(Column::EMPTY);
        Self {
            start,
            length: end.saturating_sub(start).max(to_u32(columns.len())),
            next: start,
            column: 0,
        }
    }

    /// Adds the samples of the next block to `columns`, which are those of
    /// [`new`](Self::new). Returns whether more blocks follow.
    ///
    /// A column after the end of the recording stays empty, and so do all columns for a
    /// recording of 4 bits. The first call decodes a whole block, wherever the picture starts
    /// in it. The function uses about 1 KiB of the stack, and it is not for the audio path.
    pub fn add_block(&mut self, recording: &Recording<'_>, columns: &mut [Column]) -> bool {
        let count = to_u32(columns.len());
        let mut block = [0; BLOCK_SAMPLES];
        let decoded = recording.decode_block(self.next / SAMPLES_PER_BLOCK, &mut block);
        let first = (self.next % SAMPLES_PER_BLOCK) as usize;
        let mut samples = block.get(first..decoded).unwrap_or_default();
        while !samples.is_empty() {
            let Some(column) = columns.get_mut(self.column) else {
                return false;
            };
            let end = place_of_part(self.length, to_u32(self.column) + 1, count);
            let left = end.saturating_sub(self.next - self.start) as usize;
            let (of_column, others) = samples.split_at(left.min(samples.len()));
            column.add(of_column);
            self.next += to_u32(of_column.len());
            samples = others;
            if of_column.len() == left {
                self.column += 1;
            }
        }
        decoded > 0 && self.next < recording.samples() && self.column < columns.len()
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a picture has at most a few hundred columns, and a block has 505 samples"
)]
const fn to_u32(count: usize) -> u32 {
    count as u32
}
