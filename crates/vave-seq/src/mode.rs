use crate::{Degree, NoteNumber, OCTAVE, RangeError, note::SEMITONES};

/// The root of the key of C to which a degree of 0 belongs.
const MIDDLE_C: i32 = 60;

/// The note on which a mode starts, as its number of semitones above C.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(u8);

impl Key {
    /// The key of C.
    pub const C: Self = Self(0);

    /// Creates a key from its number of semitones above C.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `semitones` is above 11.
    pub const fn new(semitones: u8) -> Result<Self, RangeError> {
        if semitones as usize >= OCTAVE {
            return Err(RangeError);
        }
        Ok(Self(semitones))
    }

    /// Returns the number of semitones above C.
    #[must_use]
    pub const fn semitones(self) -> u8 {
        self.0
    }
}

/// The semitones from a note to the ones that a mode has.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Distance {
    /// To the nearest one, which is the lower one of two.
    pub(crate) nearest: i8,
    /// To the next one from there upwards.
    pub(crate) up: i8,
}

/// Finds the distances for a mode, so that no note has to search it.
const fn distances_to(mode: &[u8]) -> [Distance; OCTAVE] {
    let mut has_note = [false; OCTAVE];
    let mut rest = mode;
    while let [semitone, others @ ..] = rest {
        has_note[*semitone as usize] = true;
        rest = others;
    }
    let mut distances = [Distance { nearest: 0, up: 0 }; OCTAVE];
    let mut place = 0;
    while place < OCTAVE {
        let mut up = 0;
        let mut above = place;
        while !has_note[above % OCTAVE] {
            above += 1;
            up += 1;
        }
        let mut down = 0;
        let mut below = place + OCTAVE;
        while !has_note[below % OCTAVE] {
            below -= 1;
            down += 1;
        }
        let nearest = if down <= up { -down } else { up };
        distances[place] = Distance { nearest, up };
        place += 1;
    }
    distances
}

macro_rules! modes {
    ($($(#[$doc:meta])* $name:ident $text:literal [$($semitone:literal)*],)*) => {
        /// The notes of an octave that a melody uses, counted from its key.
        ///
        /// # Examples
        ///
        /// ```
        /// use vave_seq::Mode;
        ///
        /// assert_eq!(Mode::Bayati.semitones(), [0, 2, 3, 5, 7, 8, 10]);
        /// ```
        #[expect(
            clippy::exhaustive_enums,
            reason = "projects store the mode, so a new one changes their format"
        )]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Mode {
            $($(#[$doc])* $name,)*
        }

        impl Mode {
            /// Every mode.
            pub const ALL: &'static [Self] = &[$(Self::$name,)*];

            /// The names of all modes, after one for the mode of the project.
            pub(crate) const CHOICES: &'static [&'static str] = &["Project", $($text,)*];

            /// Returns the semitones of the degrees above the key, in ascending
            /// order from 0.
            #[must_use]
            pub const fn semitones(self) -> &'static [u8] {
                match self {
                    $(Self::$name => &[$($semitone),*],)*
                }
            }

            /// Returns the way from each semitone above the key to the notes of the mode.
            pub(crate) const fn distances(self) -> &'static [Distance; OCTAVE] {
                match self {
                    $(Self::$name => const { &distances_to(&[$($semitone),*]) },)*
                }
            }
        }
    };
}

modes! {
    /// Every semitone, for a track without a mode.
    Chromatic "Chromatic" [0 1 2 3 4 5 6 7 8 9 10 11],
    /// The major scale.
    Major "Major" [0 2 4 5 7 9 11],
    /// The natural minor scale.
    NaturalMinor "Natural minor" [0 2 3 5 7 8 10],
    /// The harmonic minor scale.
    HarmonicMinor "Harmonic minor" [0 2 3 5 7 8 11],
    /// The melodic minor scale.
    MelodicMinor "Melodic minor" [0 2 3 5 7 9 11],
    /// The Dorian mode.
    Dorian "Dorian" [0 2 3 5 7 9 10],
    /// The Phrygian mode.
    Phrygian "Phrygian" [0 1 3 5 7 8 10],
    /// The Lydian mode.
    Lydian "Lydian" [0 2 4 6 7 9 11],
    /// The Mixolydian mode.
    Mixolydian "Mixolydian" [0 2 4 5 7 9 10],
    /// The Locrian mode.
    Locrian "Locrian" [0 1 3 5 6 8 10],
    /// The major pentatonic scale.
    MajorPentatonic "Major pentatonic" [0 2 4 7 9],
    /// The minor pentatonic scale.
    MinorPentatonic "Minor pentatonic" [0 3 5 7 10],
    /// The blues scale.
    Blues "Blues" [0 3 5 6 7 10],
    /// The maqam Rast, usually on C.
    Rast "Rast" [0 2 4 5 7 9 11],
    /// The maqam Bayati, usually on D.
    Bayati "Bayati" [0 2 3 5 7 8 10],
    /// The maqam Sikah, usually on E half-flat.
    Sikah "Sikah" [0 1 3 5 7 8 10],
    /// The maqam Huzam, usually on E half-flat.
    Huzam "Huzam" [0 1 3 4 7 8 10],
    /// The maqam Saba, usually on D.
    Saba "Saba" [0 2 3 4 7 8 10],
}

impl Mode {
    /// Returns the note of a degree, where the degree 0 is the root of `key` in
    /// the octave from note 60 upwards.
    ///
    /// A note that lies outside 0 to 127 moves by octaves into that range. The
    /// function is safe to call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_seq::{Degree, Key, Mode, NoteNumber};
    ///
    /// let d = Key::new(2)?;
    /// assert_eq!(Mode::Major.note(Degree::new(2)?, d), NoteNumber::new(66)?);
    /// assert_eq!(Mode::Major.note(Degree::new(-1)?, d), NoteNumber::new(61)?);
    /// # Ok::<(), vave_seq::RangeError>(())
    /// ```
    #[must_use]
    pub fn note(self, degree: Degree, key: Key) -> NoteNumber {
        let degrees = self.semitones();
        let count = i32::try_from(degrees.len()).unwrap_or(1).max(1);
        let degree = i32::from(degree.number());
        let semitone = usize::try_from(degree.rem_euclid(count))
            .ok()
            .and_then(|place| degrees.get(place))
            .copied()
            .unwrap_or_default();
        let octave = degree.div_euclid(count);
        NoteNumber::folded(MIDDLE_C + i32::from(key.0) + octave * SEMITONES + i32::from(semitone))
    }
}
