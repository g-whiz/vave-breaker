use crate::{Curve, INSTRUMENT_PARAMETERS, MACROS, Norm, counts::NOTE_VALUES};

/// The unit of a parameter after its curve.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// A plain number, or an entry of a list.
    None,
    /// Cycles per second.
    Hertz,
    /// A gain factor, which the screen shows in decibels.
    Decibels,
    /// Seconds.
    Seconds,
    /// Semitones of twelve-tone equal temperament.
    Semitones,
    /// A share of 1, which the screen shows in percent.
    Percent,
}

/// Whether a value exists once per track or once per voice.
#[expect(
    clippy::exhaustive_enums,
    reason = "a value exists in one of these two places"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// One value for the whole track.
    Track,
    /// One value for each voice.
    Voice,
}

/// What may move a parameter besides the user.
#[expect(
    clippy::exhaustive_enums,
    reason = "each value allows less than the one before it"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Modulators and automation.
    Modulated,
    /// Automation, but no modulator.
    AutomatedOnly,
    /// Nothing, because a change rebuilds state.
    Fixed,
}

/// A value that belongs to each note.
#[expect(
    clippy::exhaustive_enums,
    reason = "every note has exactly these values"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteValue {
    /// The level of the note.
    Level,
    /// The position of the note between left and right.
    Pan,
    /// The value whose meaning depends on the engine.
    Engine,
}

impl NoteValue {
    pub(crate) const ALL: [Self; NOTE_VALUES] = [Self::Level, Self::Pan, Self::Engine];
}

/// Describes one parameter of a module.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descriptor {
    number: u8,
    name: &'static str,
    unit: Unit,
    curve: Curve,
    default: Norm,
    scope: Scope,
    access: Access,
    note_value: Option<NoteValue>,
    is_later: bool,
}

impl Descriptor {
    /// Describes a parameter of the track that modulators and automation may
    /// move.
    ///
    /// Projects store `number`, so a module never uses it again for another
    /// parameter. The name has 1 to 12 ASCII characters.
    #[must_use]
    pub const fn new(
        number: u8,
        name: &'static str,
        unit: Unit,
        curve: Curve,
        default: Norm,
    ) -> Self {
        Self {
            number,
            name,
            unit,
            curve,
            default,
            scope: Scope::Track,
            access: Access::Modulated,
            note_value: None,
            is_later: false,
        }
    }

    /// Gives each voice a value of its own.
    ///
    /// The scope of a modulator parameter is that of its slot, whatever its
    /// descriptor says.
    #[must_use]
    pub const fn per_voice(self) -> Self {
        Self {
            scope: Scope::Voice,
            ..self
        }
    }

    /// Gives each voice a value of its own, and adds `value` of its note to it
    /// without a connection.
    #[must_use]
    pub const fn with_note_value(self, value: NoteValue) -> Self {
        Self {
            scope: Scope::Voice,
            note_value: Some(value),
            ..self
        }
    }

    /// Limits what may move the parameter.
    #[must_use]
    pub const fn with_access(self, access: Access) -> Self {
        Self { access, ..self }
    }

    /// Marks a parameter that joined its module after projects with the module existed.
    ///
    /// A project then stores its value only if it is not the default, so that an older
    /// firmware can still open a project that does not use the parameter.
    #[must_use]
    pub const fn added_later(self) -> Self {
        Self {
            is_later: true,
            ..self
        }
    }

    /// Returns the number that projects store.
    #[must_use]
    pub const fn number(&self) -> u8 {
        self.number
    }

    /// Returns the name for the screen.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// Returns the unit of the value after the curve.
    #[must_use]
    pub const fn unit(&self) -> Unit {
        self.unit
    }

    /// Returns the curve from the stored value to the value in its unit.
    #[must_use]
    pub const fn curve(&self) -> Curve {
        self.curve
    }

    /// Returns the value of a new module.
    #[must_use]
    pub const fn default_value(&self) -> Norm {
        self.default
    }

    /// Returns whether each voice has a value of its own.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// Returns what may move the parameter.
    #[must_use]
    pub const fn access(&self) -> Access {
        self.access
    }

    /// Returns the value of a note that is added without a connection.
    #[must_use]
    pub const fn note_value(&self) -> Option<NoteValue> {
        self.note_value
    }

    /// Returns whether the parameter joined its module after projects with the module
    /// existed.
    #[must_use]
    pub const fn is_later(&self) -> bool {
        self.is_later
    }

    const fn has_valid_name(&self) -> bool {
        let mut rest = self.name.as_bytes();
        if rest.is_empty() || rest.len() > 12 {
            return false;
        }
        while let [first, others @ ..] = rest {
            if !first.is_ascii_graphic() && *first != b' ' {
                return false;
            }
            rest = others;
        }
        true
    }
}

const fn macro_descriptor(number: u8, name: &'static str) -> Descriptor {
    let curve = Curve::Linear { min: 0.0, max: 1.0 };
    Descriptor::new(number, name, Unit::Percent, curve, Norm::ZERO)
        .with_access(Access::AutomatedOnly)
}

/// The macros, which the table of every channel starts with.
pub const MACRO_PARAMETERS: [Descriptor; MACROS] = [
    macro_descriptor(0, "Macro 1"),
    macro_descriptor(1, "Macro 2"),
    macro_descriptor(2, "Macro 3"),
    macro_descriptor(3, "Macro 4"),
];

/// The number by which projects name a kind of module.
///
/// A number is never used again for another kind in the same place of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModuleKind(u8);

impl ModuleKind {
    /// Creates the kind with this number.
    #[must_use]
    pub const fn new(number: u8) -> Self {
        Self(number)
    }

    /// Returns the number that projects store.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}

/// A fault in a table of parameters.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DescriptorError {
    /// The table has more parameters than any module may have.
    TooManyParameters,
    /// A name is empty, too long, or not ASCII.
    Name,
    /// The limits of a curve are not finite or not in order.
    Curve,
    /// Two parameters have the same number.
    DuplicateNumber,
    /// Two parameters take the same value of a note.
    DuplicateNoteValue,
}

impl core::fmt::Display for DescriptorError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::TooManyParameters => "too many parameters",
            Self::Name => "invalid parameter name",
            Self::Curve => "invalid curve limits",
            Self::DuplicateNumber => "duplicate parameter number",
            Self::DuplicateNoteValue => "duplicate note value",
        })
    }
}

impl core::error::Error for DescriptorError {}

/// Describes the parameters of one kind of module, which is an instrument, an
/// insert effect, the note effects, the channel of a track, or a modulator.
///
/// # Examples
///
/// ```
/// use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};
///
/// static PARAMETERS: [Descriptor; 1] = [Descriptor::new(
///     0,
///     "Cutoff",
///     Unit::Hertz,
///     Curve::Exponential { min: 20.0, octaves: 10.0 },
///     Norm::ONE,
/// )];
/// let filter = ModuleDescriptor::new(ModuleKind::new(1), &PARAMETERS)?;
/// assert_eq!(filter.parameters().len(), 1);
/// # Ok::<(), vave_mod::DescriptorError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModuleDescriptor {
    kind: ModuleKind,
    parameters: &'static [Descriptor],
}

impl ModuleDescriptor {
    /// Checks a table of parameters.
    ///
    /// The cost grows with the square of the number of parameters, so a constant
    /// evaluates it at compile time.
    ///
    /// # Errors
    ///
    /// Returns the first fault that it finds.
    pub const fn new(
        kind: ModuleKind,
        parameters: &'static [Descriptor],
    ) -> Result<Self, DescriptorError> {
        if parameters.len() > INSTRUMENT_PARAMETERS {
            return Err(DescriptorError::TooManyParameters);
        }
        let mut rest = parameters;
        while let [first, others @ ..] = rest {
            if !first.has_valid_name() {
                return Err(DescriptorError::Name);
            }
            if !first.curve.is_valid() {
                return Err(DescriptorError::Curve);
            }
            let mut following = others;
            while let [second, remaining @ ..] = following {
                if first.number == second.number {
                    return Err(DescriptorError::DuplicateNumber);
                }
                if let (Some(one), Some(other)) = (first.note_value, second.note_value)
                    && one as u8 == other as u8
                {
                    return Err(DescriptorError::DuplicateNoteValue);
                }
                following = remaining;
            }
            rest = others;
        }
        Ok(Self { kind, parameters })
    }

    /// Declares a module in a constant or a static.
    ///
    /// The compiler evaluates the call there and refuses an invalid table. Any
    /// other code uses [`new`](Self::new).
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{MACRO_PARAMETERS, ModuleDescriptor, ModuleKind};
    ///
    /// static CHANNEL: ModuleDescriptor =
    ///     ModuleDescriptor::declare(ModuleKind::new(0), &MACRO_PARAMETERS);
    /// assert_eq!(CHANNEL.parameters().len(), 4);
    /// ```
    ///
    /// # Panics
    ///
    /// Panics on every table for which [`new`](Self::new) returns an error.
    #[expect(
        clippy::panic,
        reason = "only constants and statics call this function, so a fault stops the compiler"
    )]
    #[must_use]
    pub const fn declare(kind: ModuleKind, parameters: &'static [Descriptor]) -> Self {
        match Self::new(kind, parameters) {
            Ok(module) => module,
            Err(_) => panic!("a table of parameters is invalid"),
        }
    }

    /// Returns the number by which projects name the module.
    #[must_use]
    pub const fn kind(&self) -> ModuleKind {
        self.kind
    }

    /// Returns the parameters in the order of the track's table.
    #[must_use]
    pub const fn parameters(&self) -> &'static [Descriptor] {
        self.parameters
    }
}
