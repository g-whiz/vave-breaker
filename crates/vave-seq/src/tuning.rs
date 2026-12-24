use crate::{FineOffset, Key, NoteNumber, OCTAVE, RangeError};

const UNITS_PER_CENT: i32 = 10;
const UNITS_PER_SEMITONE: i32 = 100 * UNITS_PER_CENT;

const _: () = assert!(size_of::<Tuning>() == 24);

/// The offset of a semitone from equal temperament, up to an octave each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TuningOffset(i16);

impl TuningOffset {
    /// No offset.
    pub const ZERO: Self = Self(0);

    const OCTAVE: i16 = 12_000;
    const QUARTER_TONE_DOWN: Self = Self(-500);

    /// Creates an offset from tenths of a cent.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `tenths` lies outside -12,000 to 12,000.
    pub const fn new(tenths: i16) -> Result<Self, RangeError> {
        if tenths < -Self::OCTAVE || tenths > Self::OCTAVE {
            return Err(RangeError);
        }
        Ok(Self(tenths))
    }

    /// Returns the offset in tenths of a cent.
    #[must_use]
    pub const fn tenths(self) -> i16 {
        self.0
    }
}

/// A pitch in tenths of a cent above MIDI note 0, or below it when negative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TunedPitch(i32);

impl TunedPitch {
    pub(crate) const LOWEST: Self = Self(0);

    /// Returns the pitch in tenths of a cent above MIDI note 0.
    #[must_use]
    pub const fn tenths(self) -> i32 {
        self.0
    }

    /// Returns the pitch as a MIDI note number with a fraction.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a pitch has fewer than 24 bits, which an f32 holds exactly"
    )]
    #[must_use]
    pub const fn semitones(self) -> f32 {
        self.0 as f32 / UNITS_PER_SEMITONE as f32
    }
}

/// An offset for each semitone above the key, the same in every octave.
///
/// # Examples
///
/// The third of Rast lies a quarter tone below the major third:
///
/// ```
/// use vave_seq::{BuiltInTuning, FineOffset, Key, NoteNumber, Tuning};
///
/// let rast = Tuning::from(BuiltInTuning::Rast);
/// let pitch = rast.pitch(NoteNumber::new(64)?, FineOffset::ZERO, Key::C);
/// assert_eq!(pitch.semitones(), 63.5);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tuning([TuningOffset; OCTAVE]);

impl Tuning {
    /// Equal temperament.
    pub const EQUAL: Self = Self([TuningOffset::ZERO; OCTAVE]);

    /// Creates a tuning from the offsets of the semitones, starting at the key.
    #[must_use]
    pub const fn new(offsets: [TuningOffset; OCTAVE]) -> Self {
        Self(offsets)
    }

    /// Returns the offsets of the semitones, starting at the key.
    #[must_use]
    pub const fn offsets(&self) -> &[TuningOffset; OCTAVE] {
        &self.0
    }

    pub(crate) const fn offsets_mut(&mut self) -> &mut [TuningOffset; OCTAVE] {
        &mut self.0
    }

    /// Returns the pitch of a note with its own offset, in the key of the track.
    ///
    /// The function is safe to call in the audio path.
    #[must_use]
    pub fn pitch(&self, note: NoteNumber, fine_offset: FineOffset, key: Key) -> TunedPitch {
        let degree = (usize::from(note.number()) + OCTAVE - usize::from(key.semitones())) % OCTAVE;
        let offset = self.0.get(degree).copied().unwrap_or_default();
        TunedPitch(
            i32::from(note.number()) * UNITS_PER_SEMITONE
                + i32::from(fine_offset.number()) * UNITS_PER_CENT
                + i32::from(offset.0),
        )
    }

    const fn lowered(semitones: &[usize]) -> Self {
        let mut offsets = Self::EQUAL.0;
        let mut rest = semitones;
        while let [semitone, others @ ..] = rest {
            offsets[*semitone] = TuningOffset::QUARTER_TONE_DOWN;
            rest = others;
        }
        Self(offsets)
    }
}

/// A tuning for a maqam, in plain quarter tones.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the tuning, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltInTuning {
    /// Lowers the third and the seventh of [`Mode::Rast`](crate::Mode::Rast).
    Rast,
    /// Lowers the second of [`Mode::Bayati`](crate::Mode::Bayati), and the sixth
    /// of its form with a major sixth.
    Bayati,
    /// Lowers the tonic and the fifth of [`Mode::Sikah`](crate::Mode::Sikah).
    Sikah,
    /// Lowers the tonic of [`Mode::Huzam`](crate::Mode::Huzam).
    Huzam,
    /// Lowers the second of [`Mode::Saba`](crate::Mode::Saba).
    Saba,
}

impl BuiltInTuning {
    pub(crate) const ALL: [Self; 5] = [
        Self::Rast,
        Self::Bayati,
        Self::Sikah,
        Self::Huzam,
        Self::Saba,
    ];

    pub(crate) const COUNT: u8 = Self::ALL.len().to_le_bytes()[0];

    pub(crate) const fn table(self) -> &'static Tuning {
        const RAST: &Tuning = &Tuning::lowered(&[4, 11]);
        const BAYATI: &Tuning = &Tuning::lowered(&[2, 9]);
        const SIKAH: &Tuning = &Tuning::lowered(&[0, 7]);
        const HUZAM: &Tuning = &Tuning::lowered(&[0]);
        const SABA: &Tuning = &Tuning::lowered(&[2]);
        match self {
            Self::Rast => RAST,
            Self::Bayati => BAYATI,
            Self::Sikah => SIKAH,
            Self::Huzam => HUZAM,
            Self::Saba => SABA,
        }
    }
}

impl From<BuiltInTuning> for Tuning {
    fn from(tuning: BuiltInTuning) -> Self {
        *tuning.table()
    }
}
