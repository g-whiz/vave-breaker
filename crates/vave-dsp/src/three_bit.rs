//! A decoder that plays samples of 3 bits at any speed.
//!
//! The format takes three quarters of the space of the 4-bit one in [`decoder`]. A block
//! has 192 bytes and holds 505 samples of one channel, as many as a 4-bit block. It starts
//! with the first sample in 16 bits and the index of the step size in 8. Then 63 groups of 3
//! bytes follow, each with 8 codes, of which the first one is in the lowest bits.
//!
//! A code of 3 bits is one of 4 bits whose lowest bit is left out and counts as 0. The
//! step sizes and what a code does to them are therefore those of the 4-bit format, and
//! both decoders share one table.

use core::slice;

use crate::decoder::{
    self, BLOCK_SAMPLES as SAMPLES_PER_BLOCK, CODE_SIZES, DecodeError, End, FRACTION_BITS,
    LARGEST_AHEAD, LAST_STEP_INDEX, ONE, ONE_AS_F32, PART_END, Speed, check, divide, follow,
};

/// The number of samples in a block.
pub const BLOCK_SAMPLES: usize = SAMPLES_PER_BLOCK as usize;

/// Returns the block of a sample and the place of the sample in there, both counted from 0.
///
/// The function is safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_dsp::three_bit::block_of;
///
/// assert_eq!(block_of(504), (0, 504));
/// assert_eq!(block_of(505), (1, 0));
/// ```
#[must_use]
pub fn block_of(sample: u32) -> (u32, u32) {
    decoder::block_of(sample)
}

const BLOCK_BYTES: usize = 192;
/// The bytes of a block after its header.
const CODE_BYTES: u16 = 189;

/// What follows the data. It decodes to 0 at the same cost as any other block.
static SILENCE: [u8; BLOCK_BYTES] = [0; BLOCK_BYTES];

/// The mark above the codes of a group. Only the mark is left after the last code.
const MARK: u32 = 1 << 24;
const NO_CODES: u32 = 1;

/// A voice that plays one recording of 3-bit samples.
///
/// It works like the [4-bit one](crate::decoder::Decoder): it stores its place in the
/// recording and never the data, so each call to [`render`](Self::render) gets the same
/// data again.
///
/// # Examples
///
/// ```
/// use vave_dsp::{decoder::Speed, three_bit::Decoder};
///
/// let mut data = [0; 384];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// data[192..194].copy_from_slice(&(-8192_i16).to_le_bytes());
///
/// let mut decoder = Decoder::new(Speed::new(1.0)?);
/// let mut output = [0.0; 1];
/// decoder.render(&data, &mut output)?;
/// assert_eq!(output, [0.25]);
///
/// decoder.start_at(505);
/// decoder.render(&data, &mut output)?;
/// assert_eq!(output, [-0.25]);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Decoder {
    step: u32,
    /// The part of the data that holds the next frame.
    part: Part,
    /// The position of the next frame in that part, in whole samples and in the bits
    /// after the binary point.
    ahead: u32,
    fraction: u32,
}

impl Decoder {
    /// Creates a decoder that starts at the first sample.
    #[must_use]
    pub fn new(speed: Speed) -> Self {
        let mut decoder = Self {
            step: 0,
            part: Part::before(0),
            ahead: 0,
            fraction: 0,
        };
        decoder.set(speed);
        decoder.start_at(0);
        decoder
    }

    /// Changes the speed and goes on from the current place.
    ///
    /// The pitch jumps and the signal does not, so the change makes no click. The
    /// function is safe to call in the audio path.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a speed is positive and at most 4, so the product is at most 2 to the power of 26"
    )]
    pub fn set(&mut self, speed: Speed) {
        self.step = (speed.value() * ONE_AS_F32) as u32;
    }

    /// Moves to `sample`, counted from 0 at the start of the data.
    ///
    /// Sample `n` lies in block `n / 505`, which starts at byte `n / 505 * 192`. A caller
    /// that lends only the data from that byte on starts at sample `n % 505` instead.
    ///
    /// A block can only be decoded from its start. The next call to
    /// [`render`](Self::render) therefore also decodes the samples of the block that lie
    /// before `sample`, which are up to 504. A place after the end of the data gives
    /// silence. The function is safe to call in the audio path.
    pub fn start_at(&mut self, sample: u32) {
        let (block, sample) = block_of(sample);
        self.part = Part::before(block);
        self.ahead = sample + 3;
        self.fraction = 0;
    }

    /// Replaces `output` with the next samples of `data`, from -1 to 1.
    ///
    /// `data` consists of whole blocks and is the same in each call. Between two samples
    /// the decoder interpolates in a straight line. After the last sample it gives
    /// silence. No content of `data` can make it panic. The function is safe to call in
    /// the audio path.
    ///
    /// # Errors
    ///
    /// The part of `output` that could not be decoded is silent, and each further call
    /// returns the same error until the decoder starts elsewhere.
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 192.
    ///   Nothing is decoded then.
    /// - [`DecodeError::StepIndex`] when playback reaches a block whose header holds an
    ///   index above 88.
    pub fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        let (_, rest) = divide(data.len(), BLOCK_BYTES);
        if rest > 0 {
            output.fill(0.0);
            return Err(DecodeError::Truncated);
        }
        let mut reader = Reader::new(data, &self.part);
        let mut frames = output.iter_mut();
        loop {
            self.play(&mut reader, &mut frames);
            if frames.len() == 0 {
                self.part = reader.part();
                return Ok(());
            }
            match Header::read(data, reader.next_block) {
                Ok(header) => {
                    reader.open(&header);
                    self.ahead -= 1;
                }
                Err(error) => {
                    self.part = reader.part();
                    frames.into_slice().fill(0.0);
                    return Err(error);
                }
            }
        }
    }

    /// Replaces `output` like [`render`](Self::render), up to the last of `samples`.
    ///
    /// Every frame after the last sample is silent. The function is safe to call in the
    /// audio path.
    ///
    /// # Errors
    ///
    /// The errors are those of [`render`](Self::render). [`Samples::new`] has checked the
    /// data, so none occurs.
    pub fn render_samples(
        &mut self,
        samples: &Samples<'_>,
        output: &mut [f32],
    ) -> Result<(), DecodeError> {
        let end = samples.end();
        let first_block = self.part.next_block;
        let result = self.render(samples.data, output);
        if let Some(blocks) = end.blocks_before(first_block, self.part.next_block) {
            let samples = blocks * SAMPLES_PER_BLOCK + self.part.decoded() + self.ahead;
            end.silence_surplus(samples, self.fraction, self.step, output);
        }
        result
    }

    /// Returns whether the last of `samples` lies before the next frame, so that
    /// [`render_samples`](Self::render_samples) gives only silence from now on.
    ///
    /// The result holds after a call to that function with the same `samples`. If
    /// the last sample is the first one of its block, it can be true only one call later,
    /// because the decoder has not read that block yet. The function is safe to call in the
    /// audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::{
    ///     decoder::Speed,
    ///     three_bit::{Decoder, Samples},
    /// };
    ///
    /// let samples = Samples::new(&[0; 192], 3)?;
    /// let mut decoder = Decoder::new(Speed::new(1.0)?);
    /// decoder.render_samples(&samples, &mut [0.0; 2])?;
    /// assert!(!decoder.has_played(&samples));
    /// decoder.render_samples(&samples, &mut [0.0; 1])?;
    /// assert!(decoder.has_played(&samples));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn has_played(&self, samples: &Samples<'_>) -> bool {
        let end = samples.end();
        end.blocks_before(0, self.part.next_block)
            .is_some_and(|blocks| {
                let samples = blocks * SAMPLES_PER_BLOCK + self.part.decoded() + self.ahead;
                end.distance_behind(samples, self.fraction) > 0
            })
    }

    /// Returns how many samples lie between the next frame and the last of `samples`, with a
    /// fraction, or a negative number after the last one.
    ///
    /// The result is exact to a thousandth of a sample within 8,000 samples of the end. The
    /// function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::{
    ///     decoder::Speed,
    ///     three_bit::{Decoder, Samples},
    /// };
    ///
    /// let samples = Samples::new(&[0; 192], 101)?;
    /// let mut decoder = Decoder::new(Speed::new(1.5)?);
    /// assert_eq!(decoder.samples_left(&samples), 100.0);
    /// decoder.render_samples(&samples, &mut [0.0; 5])?;
    /// assert_eq!(decoder.samples_left(&samples), 92.5);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss,
        reason = "data has fewer blocks than an i32 counts, and rounding far from the end changes nothing"
    )]
    pub fn samples_left(&self, samples: &Samples<'_>) -> f32 {
        const FAR: i32 = 4_000_000;
        let blocks = samples.end().block as i32;
        let blocks = blocks.wrapping_sub_unsigned(self.part.next_block);
        let place = (self.part.decoded() + self.ahead).cast_signed();
        let whole = blocks.clamp(-FAR, FAR) * SAMPLES_PER_BLOCK.cast_signed();
        let whole = whole + 2 + i32::from(samples.last) - place;
        whole as f32 - self.fraction as f32 / ONE_AS_F32
    }

    /// Plays until all `frames` are written, or until the next one needs the header of
    /// the next block.
    fn play(&mut self, reader: &mut Reader<'_>, frames: &mut slice::IterMut<'_, f32>) {
        while self.ahead > LARGEST_AHEAD && reader.advance() {
            self.ahead -= 2;
        }
        if self.ahead > LARGEST_AHEAD {
            return;
        }
        let mut position = (self.ahead << FRACTION_BITS) | self.fraction;
        'parts: loop {
            while position < PART_END {
                let Some(sample) = frames.next() else {
                    break 'parts;
                };
                *sample = reader.interpolate(position);
                position += self.step;
            }
            while position >= PART_END {
                if !reader.advance() {
                    break 'parts;
                }
                position -= PART_END;
            }
        }
        self.ahead = position >> FRACTION_BITS;
        self.fraction = position & (ONE - 1);
    }
}

/// Checked samples of a recording, which can end anywhere in their last block.
///
/// The type works like the [4-bit one](crate::decoder::Samples).
///
/// # Examples
///
/// ```
/// use vave_dsp::{
///     decoder::Speed,
///     three_bit::{Decoder, Samples},
/// };
///
/// let mut data = [0; 192];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// let samples = Samples::new(&data, 2)?;
///
/// let mut output = [1.0; 4];
/// Decoder::new(Speed::new(1.0)?).render_samples(&samples, &mut output)?;
/// assert_eq!(output, [0.25, 0.25, 0.0, 0.0]);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Samples<'a> {
    data: &'a [u8],
    /// The place of the last sample in the last block.
    last: u16,
}

impl<'a> Samples<'a> {
    /// Checks `data`, which holds `count` samples in whole blocks.
    ///
    /// The last block can hold more samples, which are not played. The function reads
    /// every block, so its time grows with the length of `data`, and it is not for the
    /// audio path.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 192.
    /// - [`DecodeError::StepIndex`] when the header of a block holds an index above 88.
    /// - [`DecodeError::Count`] when the last of `count` samples does not lie in the last
    ///   block. No data holds no samples.
    pub fn new(data: &'a [u8], count: u32) -> Result<Self, DecodeError> {
        let last = check::<BLOCK_BYTES>(data, count)?;
        Ok(Self { data, last })
    }

    /// Returns the first `count` of the samples, or all of them if there are fewer.
    ///
    /// The function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::three_bit::{BLOCK_SAMPLES, Samples};
    ///
    /// let samples = Samples::new(&[0; 384], 600)?.first(3);
    /// assert_eq!(samples.decode_block(0, &mut [0; BLOCK_SAMPLES]), 3);
    /// assert_eq!(samples.decode_block(1, &mut [0; BLOCK_SAMPLES]), 0);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a place in a block is below 505"
    )]
    pub fn first(&self, count: u32) -> Self {
        let Some(last) = count.checked_sub(1) else {
            return Self { data: &[], last: 0 };
        };
        let (block, last) = block_of(last);
        let blocks = self.end().block;
        let (block, last) = (block as usize, last as u16);
        if block >= blocks || (block + 1 == blocks && last >= self.last) {
            return *self;
        }
        let data = self.data.get(..(block + 1) * BLOCK_BYTES);
        Self {
            data: data.unwrap_or_default(),
            last,
        }
    }

    /// Writes the samples of a block to the start of `output`, and returns their number.
    ///
    /// Blocks count from 0. Each one but the last has [`BLOCK_SAMPLES`] samples, and one
    /// after the last has none. The function is meant for a picture of the samples. It
    /// decodes a whole block at once, which costs less than a [`Decoder`].
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::three_bit::{BLOCK_SAMPLES, Samples};
    ///
    /// let mut data = [0; 192];
    /// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
    /// let samples = Samples::new(&data, 2)?;
    ///
    /// let mut output = [0; BLOCK_SAMPLES];
    /// assert_eq!(samples.decode_block(0, &mut output), 2);
    /// assert_eq!(output[..2], [8192, 8192]);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub fn decode_block(&self, block: u32, output: &mut [i16; BLOCK_SAMPLES]) -> usize {
        let blocks = self.end().block;
        let is_present = usize::try_from(block).is_ok_and(|block| block < blocks);
        let Some(header) = is_present
            .then(|| Header::read(self.data, block).ok())
            .flatten()
        else {
            return 0;
        };
        let (mut sample, mut moves) = (header.sample, header.moves);
        let [first, others @ ..] = output;
        *first = to_16_bits(sample);
        let (groups, _) = header.groups.as_chunks::<3>();
        let (outputs, _) = others.as_chunks_mut::<8>();
        for ([low, middle, high], outputs) in groups.iter().zip(outputs) {
            let mut codes = u32::from_le_bytes([*low, *middle, *high, 0]) << 1;
            for output in outputs {
                let [code, ..] = codes.to_le_bytes();
                (sample, moves) = follow(sample, moves, code & 0xe);
                *output = to_16_bits(sample);
                codes >>= 3;
            }
        }
        if block as usize + 1 == blocks {
            usize::from(self.last) + 1
        } else {
            BLOCK_SAMPLES
        }
    }

    fn end(&self) -> End {
        End {
            block: divide(self.data.len(), BLOCK_BYTES).0,
            sample: self.last,
        }
    }
}

/// Three samples in a row, of which the last two belong to two codes in a row. The part
/// of a header has only two, which are its last ones.
#[derive(Clone, Debug)]
struct Part {
    first: i16,
    middle: i16,
    last: i16,
    /// The place in the table of the first entry for the code after the part.
    moves: u16,
    /// The codes of the group that follow the part, below a mark.
    codes: u32,
    /// The block after that of the part.
    next_block: u32,
    /// The number of code bytes of the block up to the end of the group.
    bytes: u16,
}

impl Part {
    /// Creates a silent part that ends before `block`.
    const fn before(block: u32) -> Self {
        Self {
            first: 0,
            middle: 0,
            last: 0,
            moves: 0,
            codes: NO_CODES,
            next_block: block,
            bytes: CODE_BYTES,
        }
    }

    /// Returns the number of codes of the block up to the end of the part.
    #[expect(clippy::cast_possible_truncation, reason = "a block has 505 samples")]
    fn decoded(&self) -> u32 {
        let bits = 8 * usize::from(self.bytes) - self.codes.ilog2() as usize;
        divide(bits, 3).0 as u32
    }
}

/// A [`Part`] with the data after it, in the types for which the processor needs the
/// fewest instructions.
struct Reader<'a> {
    first: i32,
    middle: i32,
    last: i32,
    moves: u32,
    codes: u32,
    groups: &'a [u8],
    next_block: u32,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8], part: &Part) -> Self {
        let [_, _, _, groups @ ..] = block_at(data, part.next_block.wrapping_sub(1));
        Self {
            first: part.first.into(),
            middle: part.middle.into(),
            last: part.last.into(),
            moves: part.moves.into(),
            codes: part.codes,
            groups: groups.get(part.bytes.into()..).unwrap_or_default(),
            next_block: part.next_block,
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "samples are limited to 16 bits, places are below 1024, and a block has 189 code bytes"
    )]
    fn part(&self) -> Part {
        Part {
            first: self.first as i16,
            middle: self.middle as i16,
            last: self.last as i16,
            moves: self.moves as u16,
            codes: self.codes,
            next_block: self.next_block,
            bytes: CODE_BYTES - self.groups.len() as u16,
        }
    }

    /// Goes to the part of the next two codes. Returns false if the block has none left.
    #[inline]
    fn advance(&mut self) -> bool {
        if self.codes == NO_CODES {
            core::hint::cold_path();
            let [low, middle, high, groups @ ..] = self.groups else {
                return false;
            };
            self.codes = u32::from_le_bytes([*low, *middle, *high, 0]) | MARK;
            self.groups = groups;
        }
        let [code, ..] = (self.codes << 1).to_le_bytes();
        let [next, ..] = (self.codes >> 2 & !1).to_le_bytes();
        self.first = self.last;
        (self.middle, self.moves) = follow(self.last, self.moves, code);
        (self.last, self.moves) = follow(self.middle, self.moves, next);
        self.codes >>= 6;
        true
    }

    /// Goes to the part of `header`, which starts with its second sample.
    fn open(&mut self, header: &Header<'a>) {
        self.middle = self.last;
        self.last = header.sample;
        self.moves = header.moves;
        self.codes = NO_CODES;
        self.groups = header.groups;
        self.next_block = self.next_block.saturating_add(1);
    }

    /// Returns the value at `position`, which lies before [`PART_END`].
    #[inline]
    #[expect(
        clippy::cast_precision_loss,
        reason = "samples, their differences, and fractions have at most 24 bits, which an f32 holds exactly"
    )]
    fn interpolate(&self, position: u32) -> f32 {
        let (current, next) = if position < ONE {
            (self.first, self.middle)
        } else {
            (self.middle, self.last)
        };
        let fraction = (position & (ONE - 1)) as f32 / ONE_AS_F32;
        (current as f32 + (next - current) as f32 * fraction) / 32_768.0
    }
}

/// The first sample of a block, the place in the table for the code after it, and all
/// groups of codes.
struct Header<'a> {
    sample: i32,
    moves: u32,
    groups: &'a [u8],
}

impl<'a> Header<'a> {
    fn read(data: &'a [u8], block: u32) -> Result<Self, DecodeError> {
        let [low, high, step_index, groups @ ..] = block_at(data, block);
        let step_index = u32::from(*step_index);
        if step_index > LAST_STEP_INDEX {
            return Err(DecodeError::StepIndex);
        }
        Ok(Self {
            sample: i16::from_le_bytes([*low, *high]).into(),
            moves: step_index * CODE_SIZES,
            groups,
        })
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "each sample of a decoder is limited to 16 bits"
)]
const fn to_16_bits(sample: i32) -> i16 {
    sample as i16
}

fn block_at(data: &[u8], block: u32) -> &[u8; BLOCK_BYTES] {
    usize::try_from(block)
        .ok()
        .filter(|block| *block < data.len())
        .and_then(|block| data.get(block * BLOCK_BYTES..)?.first_chunk())
        .unwrap_or(&SILENCE)
}
