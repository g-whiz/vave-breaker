use vave_dsp::{
    decoder::{self, DecodeError},
    three_bit::{self, BLOCK_SAMPLES},
};

/// How the samples of a [`Recording`] are compressed.
#[expect(
    clippy::exhaustive_enums,
    reason = "each format has a render function of its own, so a new one changes the callers"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    /// Samples of 3 bits, in the format of [`three_bit::Decoder`].
    ThreeBit,
    /// Samples of 4 bits, in the format of [`decoder::Decoder`].
    FourBit,
}

/// The reason why a recording was rejected or could not be played.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordingError {
    /// The compressed samples are damaged.
    Data(DecodeError),
    /// The recording has no samples, or its data does not end with the block of the last
    /// one.
    Samples,
    /// The sample rate is not a finite number above 0.
    SampleRate,
    /// The number of bars is not from 1 to 4.
    Bars,
    /// The recording has another format than the decoder.
    Format,
}

impl core::fmt::Display for RecordingError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Data(_) => "damaged samples",
            Self::Samples => "wrong number of samples",
            Self::SampleRate => "invalid sample rate",
            Self::Bars => "number of bars not from 1 to 4",
            Self::Format => "format of another decoder",
        })
    }
}

impl core::error::Error for RecordingError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Data(error) => Some(error),
            Self::Samples | Self::SampleRate | Self::Bars | Self::Format => None,
        }
    }
}

/// Compressed samples of one channel for a break or a drum hit.
///
/// The data can only be played through [`render_three_bit`](Self::render_three_bit) and
/// [`render_four_bit`](Self::render_four_bit), which stop at the end of the recording.
///
/// # Examples
///
/// ```
/// use vave_engine::{Recording, RecordingError, SampleFormat};
///
/// let data = [0; 384];
/// let recording = Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 1000, 2)?;
/// assert_eq!(recording.samples(), 1000);
/// assert_eq!(
///     Recording::new(SampleFormat::ThreeBit, &data, 22_050.0, 1011, 2).err(),
///     Some(RecordingError::Samples)
/// );
/// # Ok::<(), RecordingError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Recording<'a> {
    checked: Checked<'a>,
    sample_rate: f32,
    samples: u32,
    bars: u8,
}

#[derive(Clone, Copy, Debug)]
enum Checked<'a> {
    ThreeBit(three_bit::Samples<'a>),
    FourBit(decoder::Samples<'a>),
}

impl<'a> Recording<'a> {
    /// The largest number of bars.
    pub const MAX_BARS: u8 = 4;

    /// Checks a recording of `samples` samples that lasts `bars` bars of four quarter
    /// notes, from 1 to [`MAX_BARS`](Self::MAX_BARS).
    ///
    /// The number of bars has no meaning for a drum hit, which has 1. `sample_rate` is in
    /// hertz. The data does not show its format, because its length can be whole blocks of
    /// both. Only the last block of `data` can hold more samples than the recording has,
    /// and those are not played.
    ///
    /// The function reads every block, so it belongs to the loading of samples and not to
    /// the audio path.
    ///
    /// # Errors
    ///
    /// Returns the first fault that it finds.
    pub fn new(
        format: SampleFormat,
        data: &'a [u8],
        sample_rate: f32,
        samples: u32,
        bars: u8,
    ) -> Result<Self, RecordingError> {
        let checked = match format {
            SampleFormat::ThreeBit => three_bit::Samples::new(data, samples).map(Checked::ThreeBit),
            SampleFormat::FourBit => decoder::Samples::new(data, samples).map(Checked::FourBit),
        };
        let checked = checked.map_err(|error| match error {
            DecodeError::Count => RecordingError::Samples,
            error => RecordingError::Data(error),
        })?;
        if samples == 0 {
            return Err(RecordingError::Samples);
        }
        if !(sample_rate > 0.0 && sample_rate.is_finite()) {
            return Err(RecordingError::SampleRate);
        }
        if !(1..=Self::MAX_BARS).contains(&bars) {
            return Err(RecordingError::Bars);
        }
        Ok(Self {
            checked,
            sample_rate,
            samples,
            bars,
        })
    }

    /// Replaces `output` with the next samples of a 3-bit recording, from -1 to 1.
    ///
    /// After the last sample of the recording it gives silence. The function is safe to
    /// call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_dsp::{decoder::Speed, three_bit::Decoder};
    /// use vave_engine::{Recording, SampleFormat};
    ///
    /// let mut data = [0; 192];
    /// data[..2].copy_from_slice(&8192_i16.to_le_bytes());
    /// let recording = Recording::new(SampleFormat::ThreeBit, &data, 44_100.0, 3, 1)?;
    ///
    /// let mut output = [1.0; 4];
    /// recording.render_three_bit(&mut Decoder::new(Speed::new(1.0)?), &mut output)?;
    /// assert_eq!(output, [0.25, 0.25, 0.25, 0.0]);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Format`] for a recording of 4 bits. `output` is then
    /// silent, and the decoder stays where it is.
    pub fn render_three_bit(
        &self,
        decoder: &mut three_bit::Decoder,
        output: &mut [f32],
    ) -> Result<(), RecordingError> {
        let Checked::ThreeBit(samples) = &self.checked else {
            output.fill(0.0);
            return Err(RecordingError::Format);
        };
        decoder
            .render_samples(samples, output)
            .map_err(RecordingError::Data)
    }

    /// Returns the recording without the samples from `end` on.
    pub(crate) fn up_to(&self, end: u32) -> Self {
        let checked = match &self.checked {
            Checked::ThreeBit(samples) => Checked::ThreeBit(samples.first(end)),
            Checked::FourBit(samples) => Checked::FourBit(*samples),
        };
        Self { checked, ..*self }
    }

    /// Writes the samples of a block of a 3-bit recording to the start of `output`, and
    /// returns their number. There are none in a recording of 4 bits.
    pub(crate) fn decode_block(&self, block: u32, output: &mut [i16; BLOCK_SAMPLES]) -> usize {
        match &self.checked {
            Checked::ThreeBit(samples) => samples.decode_block(block, output),
            Checked::FourBit(_) => 0,
        }
    }

    /// Returns the number of samples from the next frame of `decoder` to the last sample of a
    /// 3-bit recording, or a negative number after it.
    pub(crate) fn samples_left(&self, decoder: &three_bit::Decoder) -> f32 {
        match &self.checked {
            Checked::ThreeBit(samples) => decoder.samples_left(samples),
            Checked::FourBit(_) => -1.0,
        }
    }

    /// Returns whether `decoder` has played the last sample of a 3-bit recording.
    ///
    /// The result holds after a call to [`render_three_bit`](Self::render_three_bit) with the
    /// same decoder. If the last sample is the first one of its block, the result can be true
    /// only one call later, because the decoder has not read that block yet. For a recording of 4 bits it is true, because there is nothing to play.
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn has_played(&self, decoder: &three_bit::Decoder) -> bool {
        match &self.checked {
            Checked::ThreeBit(samples) => decoder.has_played(samples),
            Checked::FourBit(_) => true,
        }
    }

    /// Replaces `output` with the next samples of a 4-bit recording, from -1 to 1.
    ///
    /// The function works like [`render_three_bit`](Self::render_three_bit) and is safe to
    /// call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns [`RecordingError::Format`] for a recording of 3 bits. `output` is then
    /// silent, and the decoder stays where it is.
    pub fn render_four_bit(
        &self,
        decoder: &mut decoder::Decoder,
        output: &mut [f32],
    ) -> Result<(), RecordingError> {
        let Checked::FourBit(samples) = &self.checked else {
            output.fill(0.0);
            return Err(RecordingError::Format);
        };
        decoder
            .render_samples(samples, output)
            .map_err(RecordingError::Data)
    }

    /// Returns whether `decoder` has played the last sample of a 4-bit recording.
    ///
    /// The function works like [`has_played`](Self::has_played) and is safe to call in the
    /// audio path. For a recording of 3 bits it is true.
    #[must_use]
    pub fn has_played_four_bit(&self, decoder: &decoder::Decoder) -> bool {
        match &self.checked {
            Checked::ThreeBit(_) => true,
            Checked::FourBit(samples) => decoder.has_played(samples),
        }
    }

    /// Returns the format, which decides which decoder can play the recording.
    #[must_use]
    pub const fn format(&self) -> SampleFormat {
        match self.checked {
            Checked::ThreeBit(_) => SampleFormat::ThreeBit,
            Checked::FourBit(_) => SampleFormat::FourBit,
        }
    }

    /// Returns the number of samples in each second, in hertz.
    #[must_use]
    pub const fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Returns the number of samples.
    #[must_use]
    pub const fn samples(&self) -> u32 {
        self.samples
    }

    /// Returns the length in bars of four quarter notes at the original tempo.
    #[must_use]
    pub const fn bars(&self) -> u8 {
        self.bars
    }
}
