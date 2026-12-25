use crate::{ProjectSlot, header::Header};

/// What is wrong with a stored project.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadFault {
    /// The project slot has no project.
    EmptySlot,
    /// The bytes of the body do not match their checksum.
    Damaged,
    /// A newer firmware wrote the project.
    NewerVersion,
    /// A reserved byte is not 0.
    Header,
    /// The name breaks the rules of a [`ProjectName`](crate::ProjectName).
    Name,
    /// A section or a record ends too early.
    Truncated,
    /// A section is longer than its records.
    TrailingBytes,
    /// This firmware does not know the section.
    UnknownSection,
    /// The project has no settings.
    MissingSection,
    /// A section or a record is out of order or appears twice.
    Order,
    /// A number or a code lies outside its range.
    Range,
    /// This firmware does not have the module or the modulator.
    UnknownModule,
    /// The module does not have the parameter.
    UnknownParameter,
    /// An instrument is on more tracks than it allows.
    TooManyTracks,
    /// The track does not take the module.
    RefusedModule,
    /// The track does not take the connection.
    RefusedConnection,
    /// The clip does not take the automation lane.
    RefusedLane,
    /// The track has chops, but no instrument that plays them.
    RefusedChops,
    /// The notes or the values of lanes do not fit in the song.
    PoolFull,
    /// More than 8 notes are on a step.
    StepFull,
    /// A value belongs to a feature that this firmware does not have yet.
    LaterFeature,
    /// The flash returned other bytes than for the check right before.
    Unstable,
}

impl core::fmt::Display for LoadFault {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::EmptySlot => "empty project slot",
            Self::Damaged => "damaged project",
            Self::NewerVersion => "project of a newer firmware",
            Self::Header => "reserved byte in use",
            Self::Name => "invalid name",
            Self::Truncated => "content ends too early",
            Self::TrailingBytes => "content after the last record",
            Self::UnknownSection => "unknown section",
            Self::MissingSection => "missing settings",
            Self::Order => "wrong order",
            Self::Range => "number out of range",
            Self::UnknownModule => "unknown module",
            Self::UnknownParameter => "unknown parameter",
            Self::TooManyTracks => "instrument on too many tracks",
            Self::RefusedModule => "refused module",
            Self::RefusedConnection => "refused connection",
            Self::RefusedLane => "refused automation lane",
            Self::RefusedChops => "chops without a sampler",
            Self::PoolFull => "too many notes or values",
            Self::StepFull => "too many notes on a step",
            Self::LaterFeature => "feature of a newer firmware",
            Self::Unstable => "flash reads differently each time",
        })
    }
}

/// The reason why a stored project does not load, with its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoadError {
    fault: LoadFault,
    position: Option<(u8, u16)>,
}

impl LoadError {
    pub(crate) const fn new(fault: LoadFault) -> Self {
        Self {
            fault,
            position: None,
        }
    }

    pub(crate) const fn at(fault: LoadFault, section: u8, offset: u16) -> Self {
        Self {
            fault,
            position: Some((section, offset)),
        }
    }

    /// Returns what is wrong.
    #[must_use]
    pub const fn fault(self) -> LoadFault {
        self.fault
    }

    /// Returns the identifier of the section with the fault and the offset in the
    /// body, or `None` when the fault lies in no section, such as a header of a section
    /// that is cut off.
    #[must_use]
    pub const fn position(self) -> Option<(u8, u16)> {
        self.position
    }
}

impl core::fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.fault.fmt(formatter)?;
        match self.position {
            Some((section, offset)) => {
                write!(formatter, " in section {section:#04x} at byte {offset}")
            }
            None => Ok(()),
        }
    }
}

impl core::error::Error for LoadError {}

/// A newer, damaged version of a project that takes the only room for a write.
///
/// The value comes from [`SaveError::DamagedCopy`] or [`DeleteError::DamagedCopy`].
/// A write that gets it back may replace this version, and no other one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DamagedCopy {
    slot: ProjectSlot,
    sequence: u32,
    body_crc: u32,
}

impl DamagedCopy {
    pub(crate) const fn new(header: &Header) -> Self {
        Self {
            slot: header.slot,
            sequence: header.sequence,
            body_crc: header.body_crc,
        }
    }

    /// Returns the slot of the project.
    #[must_use]
    pub const fn slot(self) -> ProjectSlot {
        self.slot
    }
}

/// The reason why a save failed. The project is still open in RAM.
///
/// Before the save programs its confirmation, the old version of the project
/// stays as it was. After that, the flash holds the old version or the new one.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveError {
    /// The flash reported a fault. Another save tries another place.
    Flash,
    /// The flash does not hold what was written. Another save tries another place.
    Verify,
    /// As [`Flash`](Self::Flash) or [`Verify`](Self::Verify), and every place that a
    /// save could use has now failed.
    NoGoodPlace,
    /// The only room holds a newer, damaged version of another project. Only the user
    /// can allow a save to replace it.
    DamagedCopy(DamagedCopy),
    /// A load would refuse the project.
    Refused(LoadError),
    /// The project does not fit in a flash place.
    TooLarge,
    /// The slot has no higher number for a new copy. A deletion of its project
    /// makes room.
    SequenceExhausted,
}

impl core::fmt::Display for SaveError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Flash => formatter.write_str("flash operation failed"),
            Self::Verify => formatter.write_str("flash holds other bytes than were written"),
            Self::NoGoodPlace => formatter.write_str("no usable flash place"),
            Self::DamagedCopy(copy) => write_damaged_copy(formatter, copy.slot),
            Self::Refused(error) => write!(formatter, "refused project: {error}"),
            Self::TooLarge => formatter.write_str("project too large"),
            Self::SequenceExhausted => formatter.write_str("no sequence number left"),
        }
    }
}

impl core::error::Error for SaveError {}

/// The reason why a deletion failed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeleteError {
    /// The flash reported a fault. The project is still there or it is deleted.
    Flash,
    /// The flash does not hold what was written. The project is still there or it
    /// is deleted.
    Verify,
    /// The only room holds a newer, damaged version of another project. Only the user
    /// can allow a deletion to replace it.
    DamagedCopy(DamagedCopy),
    /// An old copy could be neither erased nor made invalid. If it is an older copy of this
    /// project, the project is still there. Otherwise it may come back after a restart.
    /// [`Store::slot`](crate::Store::slot) shows whether the project is there now.
    NotErased,
}

impl core::fmt::Display for DeleteError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Flash => formatter.write_str("flash operation failed"),
            Self::Verify => formatter.write_str("flash holds other bytes than were written"),
            Self::DamagedCopy(copy) => write_damaged_copy(formatter, copy.slot),
            Self::NotErased => formatter.write_str("old copy could not be erased"),
        }
    }
}

impl core::error::Error for DeleteError {}

fn write_damaged_copy(
    formatter: &mut core::fmt::Formatter<'_>,
    slot: ProjectSlot,
) -> core::fmt::Result {
    let number = slot.number();
    write!(formatter, "damaged version of project {number} in the way")
}
