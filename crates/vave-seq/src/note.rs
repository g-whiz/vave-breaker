use vave_mod::{Amount, Norm};

use crate::{ClipStep, OCTAVE, RangeError, Swing};

/// The number of semitones in an octave, for signed arithmetic.
pub(crate) const SEMITONES: i32 = 12;

const _: () = assert!(SEMITONES.cast_unsigned() as usize == OCTAVE);

macro_rules! ranged {
    ($(#[$doc:meta])* $name:ident($number:ty) from $min:literal to $max:literal) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name($number);

        impl $name {
            /// Creates a value.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`] when `value` lies outside the range of the
            /// type.
            pub const fn new(value: $number) -> Result<Self, RangeError> {
                match value {
                    $min..=$max => Ok(Self(value)),
                    _ => Err(RangeError),
                }
            }

            /// Returns the value as a number.
            #[must_use]
            pub const fn number(self) -> $number {
                self.0
            }
        }
    };
}

ranged! {
    /// A MIDI note number from 0 to 127.
    ///
    /// On a track of drums it is the number of a hit, and on a track of breaks
    /// that of a slice.
    NoteNumber(u8) from 0 to 127
}

ranged! {
    /// A degree of the mode of a track, from -64 to 63.
    Degree(i8) from -64 to 63
}

ranged! {
    /// The length of a note in pulses, from 1 to 61,440.
    ///
    /// It can exceed the length of the clip, because the clip may become shorter
    /// after the note was stored.
    NoteLength(u16) from 1 to 61_440
}

ranged! {
    /// An offset from the pitch of a note, from -100 to 100 cents.
    FineOffset(i8) from -100 to 100
}

ranged! {
    /// The level of a note from 0 to 128, where 128 is full level.
    Level(u8) from 0 to 128
}

ranged! {
    /// A value of a note from -64 to 64, such as its place between left and
    /// right.
    Balance(i8) from -64 to 64
}

ranged! {
    /// The chance that a note plays, from 1 to 100 percent.
    Chance(u8) from 1 to 100
}

impl NoteNumber {
    pub(crate) const LOWEST: Self = Self(0);

    /// Moves a number by octaves into the range of a note.
    pub(crate) fn folded(number: i32) -> Self {
        const LAST_OCTAVE: i32 = 128 - SEMITONES;
        let number = match number {
            ..0 => number.rem_euclid(SEMITONES),
            0..128 => number,
            128.. => LAST_OCTAVE + (number - LAST_OCTAVE) % SEMITONES,
        };
        Self(u8::try_from(number).unwrap_or_default())
    }
}

impl FineOffset {
    /// No offset.
    pub const ZERO: Self = Self(0);
}

impl Level {
    /// Full level.
    pub const FULL: Self = Self(128);
}

impl Balance {
    /// The middle.
    pub const CENTRE: Self = Self(0);
}

impl Chance {
    /// The chance of a note that always plays.
    pub const ALWAYS: Self = Self(100);
}

impl From<Level> for Norm {
    fn from(level: Level) -> Self {
        Self::saturating(u16::from(level.0) * 256)
    }
}

impl From<Balance> for Amount {
    fn from(balance: Balance) -> Self {
        Self::new(i16::from(balance.0) * 256).unwrap_or_default()
    }
}

/// The pitch of a stored note.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the pitch, so a new kind changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pitch {
    /// A fixed note.
    Note(NoteNumber),
    /// A degree of the mode, which follows changes of the key and the mode.
    Degree(Degree),
}

impl Pitch {
    pub(crate) const fn to_byte(self) -> u8 {
        match self {
            Self::Note(note) => note.0,
            Self::Degree(degree) => degree.0.wrapping_add(64).cast_unsigned() | 0x80,
        }
    }

    const fn from_byte(byte: u8) -> Self {
        if byte < 0x80 {
            Self::Note(NoteNumber(byte))
        } else {
            Self::Degree(Degree((byte & 0x7f).cast_signed() - 64))
        }
    }
}

/// One pass of each group of 2 to 8 passes through a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PassCycle {
    pass: u8,
    passes: u8,
}

impl PassCycle {
    /// Creates the condition for the pass `pass`, counted from 1, of every
    /// `passes`.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `passes` lies outside 2 to 8, or `pass`
    /// outside 1 to `passes`.
    pub const fn new(pass: u8, passes: u8) -> Result<Self, RangeError> {
        if passes < 2 || passes > 8 || pass < 1 || pass > passes {
            return Err(RangeError);
        }
        Ok(Self { pass, passes })
    }

    /// Returns the pass that plays, counted from 1.
    #[must_use]
    pub const fn pass(self) -> u8 {
        self.pass
    }

    /// Returns the number of passes after which the condition repeats.
    #[must_use]
    pub const fn passes(self) -> u8 {
        self.passes
    }
}

/// When a note plays.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the condition, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// In every pass.
    Always,
    /// In the first pass only.
    FirstPass,
    /// In every pass but the first.
    NotFirstPass,
    /// In one pass of each group.
    Cycle(PassCycle),
    /// While the user holds the fill switch.
    Fill,
    /// While the user does not hold the fill switch.
    NotFill,
}

impl Condition {
    const fn to_byte(self) -> u8 {
        match self {
            Self::Always => 0,
            Self::FirstPass => 1,
            Self::NotFirstPass => 2,
            Self::Fill => 3,
            Self::NotFill => 4,
            Self::Cycle(PassCycle { pass, passes }) => (passes - 1) << 4 | (pass - 1),
        }
    }

    const fn from_byte(byte: u8) -> Result<Self, RangeError> {
        Ok(match byte {
            0 => Self::Always,
            1 => Self::FirstPass,
            2 => Self::NotFirstPass,
            3 => Self::Fill,
            4 => Self::NotFill,
            _ => match PassCycle::new((byte & 0xf) + 1, (byte >> 4) + 1) {
                Ok(cycle) => Self::Cycle(cycle),
                Err(error) => return Err(error),
            },
        })
    }
}

/// How the level goes on from one repeat of a note to the next.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the choice, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepeatLevel {
    /// Every repeat has the level of the note.
    Stays,
    /// Each repeat is quieter than the one before, down to a quarter of the level.
    Falls,
    /// Each repeat is louder than the one before, from a quarter of the level on.
    Rises,
}

/// How often a note plays within its length.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Repeats {
    count: u8,
    level: RepeatLevel,
}

impl Repeats {
    /// A note that plays once.
    pub const ONCE: Self = Self {
        count: 1,
        level: RepeatLevel::Stays,
    };

    /// Creates a number of repeats, in which the note itself counts.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `count` lies outside 1 to 8.
    pub const fn new(count: u8, level: RepeatLevel) -> Result<Self, RangeError> {
        if count < 1 || count > 8 {
            return Err(RangeError);
        }
        Ok(Self { count, level })
    }

    /// Returns how often the note plays.
    #[must_use]
    pub const fn count(self) -> u8 {
        self.count
    }

    /// Returns how the level goes on.
    #[must_use]
    pub const fn level(self) -> RepeatLevel {
        self.level
    }

    /// Returns the level of the repeat `index`, counted from 0, of a note with the
    /// level `level`.
    ///
    /// Only a note without a level has repeats without one.
    pub(crate) fn level_of(self, index: u8, level: Level) -> Level {
        let from_loudest = match self.level {
            RepeatLevel::Stays => return level,
            RepeatLevel::Falls => index,
            RepeatLevel::Rises => self.count.saturating_sub(index + 1),
        };
        let place = usize::from(from_loudest).checked_sub(1);
        let share = place.and_then(|place| {
            let shares = LEVEL_SHARES.get(usize::from(self.count).checked_sub(2)?)?;
            shares.get(place)
        });
        let Some(share) = share else {
            return level;
        };
        let product = (u16::from(level.0) * u16::from(*share) + 128) / 256;
        let quieter = u8::try_from(product).map_or(level.0, |product| product.max(1));
        Level(quieter.min(level.0))
    }
}

/// The levels of 2 to 8 repeats after the loudest one, in 1/256 of its level.
///
/// The last one is always a quarter, and each has the same ratio to the one before it.
/// The instruments square the level of a note, so the steps are equal in decibels and
/// end 24 dB below the loudest repeat.
const LEVEL_SHARES: [[u8; 7]; 7] = [
    [64, 64, 64, 64, 64, 64, 64],
    [128, 64, 64, 64, 64, 64, 64],
    [161, 102, 64, 64, 64, 64, 64],
    [181, 128, 91, 64, 64, 64, 64],
    [194, 147, 111, 84, 64, 64, 64],
    [203, 161, 128, 102, 81, 64, 64],
    [210, 172, 141, 116, 95, 78, 64],
];

impl RepeatLevel {
    const fn to_bits(self) -> u8 {
        match self {
            Self::Stays => 0,
            Self::Falls => 1,
            Self::Rises => 2,
        }
    }

    const fn from_bits(bits: u8) -> Result<Self, RangeError> {
        Ok(match bits {
            0 => Self::Stays,
            1 => Self::Falls,
            2 => Self::Rises,
            _ => return Err(RangeError),
        })
    }
}

const _: () = assert!(size_of::<Note>() == Note::BYTES);

/// The bits of a byte of a note that hold one less than the number of its repeats.
const COUNT_BITS: u8 = 0x07;

/// A note of a clip.
///
/// The step and the pitch identify a note, so a clip holds no two notes that
/// agree in both.
///
/// # Examples
///
/// ```
/// use vave_seq::{Chance, ClipStep, Note, NoteLength, NoteNumber, Pitch};
///
/// let kick = Pitch::Note(NoteNumber::new(36)?);
/// let note = Note::new(ClipStep::new(4)?, NoteLength::new(240)?, kick)
///     .with_chance(Chance::new(50)?);
/// assert_eq!(Note::from_bytes(note.to_bytes())?, note);
/// # Ok::<(), vave_seq::RangeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Note {
    length: NoteLength,
    /// The step in the lower 6 bits, and above them how the level of the repeats goes
    /// on.
    step: u8,
    pitch: u8,
    fine_offset: FineOffset,
    micro_timing: i8,
    level: Level,
    pan: Balance,
    engine_value: Balance,
    chance: Chance,
    condition: u8,
    /// One less than the number of repeats in the lower 3 bits, and above them the
    /// swing.
    repeats: u8,
}

impl Note {
    /// The number of bytes of a stored note.
    pub const BYTES: usize = 12;

    pub(crate) const UNUSED: Self =
        Self::new(ClipStep::FIRST, NoteLength(1), Pitch::Note(NoteNumber(0)));

    /// Creates a note at full level that always plays, once, without swing, and
    /// exactly on its step.
    #[must_use]
    pub const fn new(step: ClipStep, length: NoteLength, pitch: Pitch) -> Self {
        Self {
            length,
            step: step.number(),
            pitch: pitch.to_byte(),
            fine_offset: FineOffset::ZERO,
            micro_timing: 0,
            level: Level::FULL,
            pan: Balance::CENTRE,
            engine_value: Balance::CENTRE,
            chance: Chance::ALWAYS,
            condition: Condition::Always.to_byte(),
            repeats: 0,
        }
    }

    /// Moves the note to another step.
    #[must_use]
    pub const fn with_step(self, step: ClipStep) -> Self {
        Self {
            step: self.step & !ClipStep::BITS | step.number(),
            ..self
        }
    }

    /// Sets the length.
    #[must_use]
    pub const fn with_length(self, length: NoteLength) -> Self {
        Self { length, ..self }
    }

    /// Sets the offset from the pitch.
    #[must_use]
    pub const fn with_fine_offset(self, fine_offset: FineOffset) -> Self {
        Self {
            fine_offset,
            ..self
        }
    }

    /// Sets the distance from the step, in units of 1/256 of a step. A negative
    /// one makes the note early.
    ///
    /// The swing adds to it, and together they move the note by less than half a
    /// step.
    #[must_use]
    pub const fn with_micro_timing(self, micro_timing: i8) -> Self {
        Self {
            micro_timing,
            ..self
        }
    }

    /// Sets the level.
    #[must_use]
    pub const fn with_level(self, level: Level) -> Self {
        Self { level, ..self }
    }

    /// Sets the place between left and right, where -64 is left.
    #[must_use]
    pub const fn with_pan(self, pan: Balance) -> Self {
        Self { pan, ..self }
    }

    /// Sets the value whose meaning the instrument chooses.
    #[must_use]
    pub const fn with_engine_value(self, engine_value: Balance) -> Self {
        Self {
            engine_value,
            ..self
        }
    }

    /// Sets the chance that the note plays.
    #[must_use]
    pub const fn with_chance(self, chance: Chance) -> Self {
        Self { chance, ..self }
    }

    /// Sets when the note plays.
    #[must_use]
    pub const fn with_condition(self, condition: Condition) -> Self {
        Self {
            condition: condition.to_byte(),
            ..self
        }
    }

    /// Sets how often the note plays within its length.
    #[must_use]
    pub const fn with_repeats(self, repeats: Repeats) -> Self {
        Self {
            step: self.step & ClipStep::BITS
                | repeats.level.to_bits() << ClipStep::BITS.count_ones(),
            repeats: self.repeats & !COUNT_BITS | (repeats.count - 1),
            ..self
        }
    }

    /// Sets the swing, which also moves the repeats and the end of the note.
    #[must_use]
    pub const fn with_swing(self, swing: Swing) -> Self {
        let bits = (swing.share() - Swing::STRAIGHT.share()) << COUNT_BITS.count_ones();
        Self {
            repeats: self.repeats & COUNT_BITS | bits,
            ..self
        }
    }

    /// Returns the step.
    #[must_use]
    pub const fn step(self) -> ClipStep {
        ClipStep::from_bits(self.step)
    }

    /// Returns the length.
    #[must_use]
    pub const fn length(self) -> NoteLength {
        self.length
    }

    /// Returns the pitch.
    #[must_use]
    pub const fn pitch(self) -> Pitch {
        Pitch::from_byte(self.pitch)
    }

    /// Returns the offset from the pitch.
    #[must_use]
    pub const fn fine_offset(self) -> FineOffset {
        self.fine_offset
    }

    /// Returns the distance from the step, in units of 1/256 of a step.
    #[must_use]
    pub const fn micro_timing(self) -> i8 {
        self.micro_timing
    }

    /// Returns the level.
    #[must_use]
    pub const fn level(self) -> Level {
        self.level
    }

    /// Returns the place between left and right.
    #[must_use]
    pub const fn pan(self) -> Balance {
        self.pan
    }

    /// Returns the value whose meaning the instrument chooses.
    #[must_use]
    pub const fn engine_value(self) -> Balance {
        self.engine_value
    }

    /// Returns the chance that the note plays.
    #[must_use]
    pub const fn chance(self) -> Chance {
        self.chance
    }

    /// Returns when the note plays.
    #[must_use]
    pub const fn condition(self) -> Condition {
        match Condition::from_byte(self.condition) {
            Ok(condition) => condition,
            Err(_) => Condition::Always,
        }
    }

    /// Returns how often the note plays within its length.
    #[must_use]
    pub const fn repeats(self) -> Repeats {
        Repeats {
            count: (self.repeats & COUNT_BITS) + 1,
            level: match RepeatLevel::from_bits(self.step >> ClipStep::BITS.count_ones()) {
                Ok(level) => level,
                Err(_) => RepeatLevel::Stays,
            },
        }
    }

    /// Returns the swing.
    #[must_use]
    pub const fn swing(self) -> Swing {
        let bits = self.repeats >> COUNT_BITS.count_ones();
        match Swing::new(Swing::STRAIGHT.share() + bits) {
            Ok(swing) => swing,
            Err(_) => Swing::STRAIGHT,
        }
    }

    /// Returns the form in which a project stores the note.
    ///
    /// The bytes are the step, the length with its low byte first, the pitch, the
    /// fine offset, the micro-timing, the level, the pan, the engine value, the
    /// chance, the condition, and the number of repeats less 1. The two upper bits of
    /// the step hold how the level of the repeats goes on, and the five upper bits of
    /// the repeats the swing less 50.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; Self::BYTES] {
        let [low, high] = self.length.0.to_le_bytes();
        [
            self.step,
            low,
            high,
            self.pitch,
            self.fine_offset.0.cast_unsigned(),
            self.micro_timing.cast_unsigned(),
            self.level.0,
            self.pan.0.cast_unsigned(),
            self.engine_value.0.cast_unsigned(),
            self.chance.0,
            self.condition,
            self.repeats,
        ]
    }

    /// Reads a stored note.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when a value lies outside its range.
    pub fn from_bytes(bytes: [u8; Self::BYTES]) -> Result<Self, RangeError> {
        let [
            step,
            low,
            high,
            pitch,
            fine_offset,
            micro_timing,
            level,
            pan,
            engine_value,
            chance,
            condition,
            repeats,
        ] = bytes;
        let length = NoteLength::new(u16::from_le_bytes([low, high]))?;
        let note = Self::new(ClipStep::from_bits(step), length, Pitch::from_byte(pitch))
            .with_fine_offset(FineOffset::new(fine_offset.cast_signed())?)
            .with_micro_timing(micro_timing.cast_signed())
            .with_level(Level::new(level)?)
            .with_pan(Balance::new(pan.cast_signed())?)
            .with_engine_value(Balance::new(engine_value.cast_signed())?)
            .with_chance(Chance::new(chance)?)
            .with_condition(Condition::from_byte(condition)?)
            .with_repeats(Repeats {
                count: (repeats & COUNT_BITS) + 1,
                level: RepeatLevel::from_bits(step >> ClipStep::BITS.count_ones())?,
            })
            .with_swing(Swing::new(
                Swing::STRAIGHT.share() + (repeats >> COUNT_BITS.count_ones()),
            )?);
        Ok(note)
    }
}
