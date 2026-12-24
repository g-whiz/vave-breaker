//! A decoder that plays compressed samples at any speed.
//!
//! The samples are in the 4-bit format IMA ADPCM, which stores each sample as a
//! step from the one before. A block has 256 bytes and holds 505 samples of one
//! channel. It starts with the first sample in 16 bits, the index of the step
//! size, and a reserved byte, which the decoder ignores.

use core::{hint::black_box, slice};

use crate::parameter::parameter;

parameter! {
    /// The number of samples that a decoder moves ahead for each frame of its
    /// output, from 1/64 to 4.
    ///
    /// At 1, a recording plays at its original pitch if it was made at the
    /// [sample rate](crate::SAMPLE_RATE) of the output. At 2 it sounds an octave
    /// higher.
    Speed as value from 0.015_625 to 4.0
}

/// The reason why compressed samples were rejected.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The data ends inside a block.
    Truncated,
    /// The header of a block holds an index above 88, for which there is no step
    /// size.
    StepIndex,
    /// The data does not end with the block that holds the last sample.
    Count,
}

impl core::fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Truncated => "data ends inside a block",
            Self::StepIndex => "step index above 88",
            Self::Count => "wrong number of samples",
        })
    }
}

impl core::error::Error for DecodeError {}

const BLOCK_BYTES: usize = 256;
pub(crate) const BLOCK_SAMPLES: u32 = 505;
/// The bytes of a block after its header, with two samples in each.
const CODE_BYTES: u16 = 252;

/// What follows the data. It decodes to 0 at the same cost as any other block.
static SILENCE: [u8; BLOCK_BYTES] = [0; BLOCK_BYTES];

/// The number of bits after the binary point of a position between two samples.
pub(crate) const FRACTION_BITS: u32 = 24;
/// The distance between two samples, as a position and as its value in `f32`.
pub(crate) const ONE: u32 = 1 << FRACTION_BITS;
pub(crate) const ONE_AS_F32: f32 = 16_777_216.0;

/// The position of the last sample of a part, counted from the first one.
pub(crate) const PART_END: u32 = 2 * ONE;

/// The largest position that a speed leads to, in whole samples.
pub(crate) const LARGEST_AHEAD: u32 = 5;

/// The number of frames that are silenced at once. At the highest speed, they cover 128
/// samples, and a `u32` holds a distance of up to 255.
const SURPLUS_FRAMES: u32 = 32;

/// The distances between decoded samples, by step index. An encoder needs them.
pub const STEP_SIZES: [u16; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10_442, 11_487, 12_635, 13_899, 15_289, 16_818, 18_500, 20_350, 22_385, 24_623, 27_086, 29_794,
    32_767,
];

/// The number of codes that differ in more than their sign.
pub(crate) const CODE_SIZES: u32 = 8;
pub(crate) const LAST_STEP_INDEX: u32 = 88;

/// What each code does at each step index.
///
/// The upper 16 bits hold the distance to the next sample. The lower ones hold the
/// place of the first entry for the step index that follows. The entries after the
/// last step index are unused. They make the length a power of two, so that a mask
/// replaces the check of a place.
#[expect(clippy::cast_possible_truncation, reason = "every place is below 1024")]
static MOVES: [u32; 1024] = {
    let mut moves = [0; 1024];
    let mut place = 0;
    while place < STEP_SIZES.len() * CODE_SIZES as usize {
        let (index, size) = (place as u32 / CODE_SIZES, place as u32 % CODE_SIZES);
        let step = STEP_SIZES[index as usize] as u32;
        let mut distance = step >> 3;
        if size & 4 != 0 {
            distance += step;
        }
        if size & 2 != 0 {
            distance += step >> 1;
        }
        if size & 1 != 0 {
            distance += step >> 2;
        }
        let next = if size < 4 {
            index.saturating_sub(1)
        } else if index + 2 * (size - 3) < LAST_STEP_INDEX {
            index + 2 * (size - 3)
        } else {
            LAST_STEP_INDEX
        };
        moves[place] = (distance << 16) | (next * CODE_SIZES);
        place += 1;
    }
    moves
};

/// A voice that plays one recording of compressed samples.
///
/// The decoder stores its place in the recording and never the data, so each call
/// to [`render`](Self::render) gets the same data again. Two decoders can play the
/// same data. To jump to another slice without a click, a caller starts a second
/// decoder there and fades from the first to the second.
///
/// # Examples
///
/// ```
/// use vave_dsp::decoder::{Decoder, Speed};
///
/// let mut data = [0; 512];
/// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
/// data[256..258].copy_from_slice(&(-8192_i16).to_le_bytes());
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
    /// The decoder finds the block itself, because sample `n` lies in block `n /
    /// 505`, which starts at byte `n / 505 * 256`. A caller that lends only the
    /// data from that byte on starts at sample `n % 505` instead.
    ///
    /// A block can only be decoded from its start. The next call to
    /// [`render`](Self::render) therefore also decodes the samples of the block
    /// that lie before `sample`, which are up to 504. A place after the end of the
    /// data gives silence. The function is safe to call in the audio path.
    pub fn start_at(&mut self, sample: u32) {
        let (block, sample) = block_of(sample);
        self.part = Part::before(block);
        self.ahead = sample + 3;
        self.fraction = 0;
    }

    /// Replaces `output` with the next samples of `data`, from -1 to 1.
    ///
    /// `data` consists of whole blocks and is the same in each call. Between two
    /// samples the decoder interpolates in a straight line. After the last sample
    /// it gives silence. No content of `data` can make it panic. The function is
    /// safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// The part of `output` that could not be decoded is silent, and each further
    /// call returns the same error until the decoder starts elsewhere.
    ///
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of
    ///   256. Nothing is decoded then.
    /// - [`DecodeError::StepIndex`] when playback reaches a block whose header
    ///   holds an index above 88.
    pub fn render(&mut self, data: &[u8], output: &mut [f32]) -> Result<(), DecodeError> {
        let (blocks, rest) = data.as_chunks::<BLOCK_BYTES>();
        if !rest.is_empty() {
            output.fill(0.0);
            return Err(DecodeError::Truncated);
        }
        let mut reader = Reader::new(blocks, &self.part);
        let mut frames = output.iter_mut();
        loop {
            self.play(&mut reader, &mut frames);
            if frames.len() == 0 {
                self.part = reader.part();
                return Ok(());
            }
            match Header::read(blocks, reader.next_block) {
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
            let samples = blocks * BLOCK_SAMPLES + 2 * u32::from(self.part.bytes) + self.ahead;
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
    /// use vave_dsp::decoder::{Decoder, Samples, Speed};
    ///
    /// let samples = Samples::new(&[0; 256], 3)?;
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
                let samples = blocks * BLOCK_SAMPLES + 2 * u32::from(self.part.bytes) + self.ahead;
                end.distance_behind(samples, self.fraction) > 0
            })
    }

    /// Plays until all `frames` are written, or until the next one needs the header
    /// of the next block.
    fn play(&mut self, reader: &mut Reader<'_>, frames: &mut slice::IterMut<'_, f32>) {
        while self.ahead > LARGEST_AHEAD && reader.advance() {
            self.ahead -= 2;
        }
        if self.ahead > LARGEST_AHEAD {
            return;
        }
        let mut position = (self.ahead << FRACTION_BITS) | self.fraction;
        'frames: loop {
            while position >= PART_END {
                if !reader.advance() {
                    break 'frames;
                }
                position -= PART_END;
            }
            let Some(sample) = frames.next() else {
                break;
            };
            *sample = reader.interpolate(position);
            position += self.step;
        }
        self.ahead = position >> FRACTION_BITS;
        self.fraction = position & (ONE - 1);
    }
}

/// Three samples in a row, of which the last two belong to one code byte. The part
/// of a header has only two, which are its last ones.
#[derive(Clone, Debug)]
struct Part {
    first: i16,
    middle: i16,
    last: i16,
    /// The place in [`MOVES`] of the first entry for the code after the part.
    moves: u16,
    /// The number of code bytes of the block up to the end of the part.
    bytes: u16,
    /// The block after that of the part.
    next_block: u32,
}

impl Part {
    /// Creates a silent part that ends before `block`.
    const fn before(block: u32) -> Self {
        Self {
            first: 0,
            middle: 0,
            last: 0,
            moves: 0,
            bytes: CODE_BYTES,
            next_block: block,
        }
    }
}

/// A [`Part`] with the data after it, in the types for which the processor needs the
/// fewest instructions.
struct Reader<'a> {
    first: i32,
    middle: i32,
    last: i32,
    moves: u32,
    codes: slice::Iter<'a, u8>,
    next_block: u32,
}

impl<'a> Reader<'a> {
    fn new(blocks: &'a [[u8; BLOCK_BYTES]], part: &Part) -> Self {
        let [_, _, _, _, codes @ ..] = block_at(blocks, part.next_block.wrapping_sub(1));
        Self {
            first: part.first.into(),
            middle: part.middle.into(),
            last: part.last.into(),
            moves: part.moves.into(),
            codes: codes.get(part.bytes.into()..).unwrap_or_default().iter(),
            next_block: part.next_block,
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "samples are limited to 16 bits, places are below 1024, and a block has 252 code bytes"
    )]
    fn part(&self) -> Part {
        Part {
            first: self.first as i16,
            middle: self.middle as i16,
            last: self.last as i16,
            moves: self.moves as u16,
            bytes: CODE_BYTES - self.codes.len() as u16,
            next_block: self.next_block,
        }
    }

    /// Goes to the part of the next code byte. Returns false if the block has none
    /// left.
    #[inline]
    fn advance(&mut self) -> bool {
        let Some(byte) = self.codes.next() else {
            return false;
        };
        self.first = self.last;
        (self.middle, self.moves) = follow(self.last, self.moves, *byte);
        (self.last, self.moves) = follow(self.middle, self.moves, *byte >> 4);
        true
    }

    /// Goes to the part of `header`, which starts with its second sample.
    fn open(&mut self, header: &Header<'a>) {
        self.middle = self.last;
        self.last = header.sample;
        self.moves = header.moves;
        self.codes = header.codes.iter();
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

/// The end of a recording, for the decoders of both formats.
pub(crate) struct End {
    /// The number of blocks of the data.
    pub(crate) block: usize,
    /// The place of the last sample in the last block.
    pub(crate) sample: u16,
}

impl End {
    /// Returns how many blocks after the last one a decoder stands that has moved from the
    /// block before `first` to that before `next`. Returns nothing if it has written only
    /// frames that need no change.
    ///
    /// What follows the data is silent anyway, so a place far behind it needs no precision.
    #[inline]
    pub(crate) fn blocks_before(&self, first: u32, next: u32) -> Option<u32> {
        const FAR: u32 = 1 << 20;
        let blocks = (next as usize).checked_sub(self.block)?;
        (first as usize <= self.block + 1)
            .then(|| u32::try_from(blocks).map_or(FAR, |blocks| blocks.min(FAR)))
    }

    /// Returns how far the next frame lies behind the last sample, in the unit of a
    /// position. The arguments are those of [`silence_surplus`](Self::silence_surplus).
    #[inline]
    pub(crate) fn distance_behind(&self, samples: u32, fraction: u32) -> i64 {
        let whole = i64::from(samples) - 2 - i64::from(self.sample);
        (whole << FRACTION_BITS) + i64::from(fraction)
    }

    /// Silences the frames of `output` after the last sample.
    ///
    /// The decoder has written `output`, and its next frame lies `samples` samples and
    /// `fraction` after the place 2 samples before the first one of the last block.
    #[inline(never)]
    pub(crate) fn silence_surplus(
        &self,
        samples: u32,
        fraction: u32,
        step: u32,
        output: &mut [f32],
    ) {
        let mut distance = self.distance_behind(samples, fraction);
        for frames in output.rchunks_mut(SURPLUS_FRAMES as usize) {
            if distance <= 0 {
                return;
            }
            let surplus = u32::try_from(distance - 1)
                .ok()
                .and_then(|distance| distance.checked_div(step))
                .map_or(frames.len(), |surplus| surplus as usize);
            let kept = frames.len().saturating_sub(surplus);
            if let Some(surplus) = frames.get_mut(kept..) {
                surplus.fill(0.0);
            }
            distance -= i64::from(step * SURPLUS_FRAMES);
        }
    }
}

/// Divides `value` by `divisor`, which is above 0, and returns the remainder too.
///
/// If the compiler knows a divisor, it can multiply by the inverse instead, with a result
/// of 64 bits. Such a multiplication can fail on the chip, so the divisor is hidden.
pub(crate) fn divide(value: usize, divisor: usize) -> (usize, usize) {
    let divisor = black_box(divisor).max(1);
    let quotient = value / divisor;
    (quotient, value - quotient * divisor)
}

/// Returns the block of a sample, in either format, and its place in there.
#[expect(
    clippy::cast_possible_truncation,
    reason = "neither result is larger than the sample, which has 32 bits"
)]
pub(crate) fn block_of(sample: u32) -> (u32, u32) {
    let (block, place) = divide(sample as usize, BLOCK_SAMPLES as usize);
    (block as u32, place as u32)
}

/// Checks `count` samples in blocks of `BYTES` bytes, in either format, and returns the
/// place of the last one in the last block.
pub(crate) fn check<const BYTES: usize>(data: &[u8], count: u32) -> Result<u16, DecodeError> {
    let (mut rest, mut blocks) = (data, 0_u32);
    let mut has_valid_steps = true;
    while let Some((block, others)) = rest.split_first_chunk::<BYTES>() {
        let step_index = block.get(2).copied().unwrap_or_default();
        has_valid_steps &= u32::from(step_index) <= LAST_STEP_INDEX;
        (rest, blocks) = (others, blocks.saturating_add(1));
    }
    if !rest.is_empty() {
        return Err(DecodeError::Truncated);
    }
    if !has_valid_steps {
        return Err(DecodeError::StepIndex);
    }
    let (last_block, last) = block_of(count.saturating_sub(1));
    let Ok(last) = u16::try_from(last) else {
        return Err(DecodeError::Count);
    };
    let needed = if count == 0 { 0 } else { last_block + 1 };
    if blocks != needed {
        return Err(DecodeError::Count);
    }
    Ok(last)
}

/// Checked samples of a recording, which can end anywhere in their last block.
///
/// # Examples
///
/// ```
/// use vave_dsp::decoder::{Decoder, Samples, Speed};
///
/// let mut data = [0; 256];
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
    /// - [`DecodeError::Truncated`] when the length of `data` is not a multiple of 256.
    /// - [`DecodeError::StepIndex`] when the header of a block holds an index above 88.
    /// - [`DecodeError::Count`] when the last of `count` samples does not lie in the last
    ///   block. No data holds no samples.
    pub fn new(data: &'a [u8], count: u32) -> Result<Self, DecodeError> {
        let last = check::<BLOCK_BYTES>(data, count)?;
        Ok(Self { data, last })
    }

    const fn end(&self) -> End {
        End {
            block: self.data.len() / BLOCK_BYTES,
            sample: self.last,
        }
    }
}

/// The first sample of a block, the place in [`MOVES`] for the code after it, and
/// all code bytes.
struct Header<'a> {
    sample: i32,
    moves: u32,
    codes: &'a [u8],
}

impl<'a> Header<'a> {
    fn read(blocks: &'a [[u8; BLOCK_BYTES]], block: u32) -> Result<Self, DecodeError> {
        let [low, high, step_index, _, codes @ ..] = block_at(blocks, block);
        let step_index = u32::from(*step_index);
        if step_index > LAST_STEP_INDEX {
            return Err(DecodeError::StepIndex);
        }
        Ok(Self {
            sample: i16::from_le_bytes([*low, *high]).into(),
            moves: step_index * CODE_SIZES,
            codes,
        })
    }
}

fn block_at(blocks: &[[u8; BLOCK_BYTES]], block: u32) -> &[u8; BLOCK_BYTES] {
    let block = usize::try_from(block).ok();
    block
        .and_then(|block| blocks.get(block))
        .unwrap_or(&SILENCE)
}

/// Returns the sample after `sample`, and the place in [`MOVES`] for the code that
/// follows. The code is in the lower 4 bits of `codes`, and `moves` is its place.
#[inline]
pub(crate) fn follow(sample: i32, moves: u32, codes: u8) -> (i32, u32) {
    let place = moves as usize + usize::from(codes & 7);
    let entry = MOVES[place % MOVES.len()];
    let distance = (entry >> 16).cast_signed();
    let sign = (u32::from(codes) << 28).cast_signed() >> 31;
    let next = sample + ((distance ^ sign) - sign);
    (next.clamp(i16::MIN.into(), i16::MAX.into()), entry & 0xffff)
}
