use crate::counts::{PLACE_PAGES, PLACE_SECTORS, PLACES, PROJECTS, SHARED_PLACES};

/// A number that lies outside the range of its type.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError;

impl core::fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("number out of range")
    }
}

impl core::error::Error for RangeError {}

macro_rules! index {
    ($(#[$doc:meta])* $name:ident below $count:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u8);

        impl $name {
            /// Creates an index, counted from 0.
            ///
            /// # Errors
            ///
            /// Returns [`RangeError`] when there is no such item.
            pub fn new(index: u8) -> Result<Self, RangeError> {
                if usize::from(index) < $count {
                    Ok(Self(index))
                } else {
                    Err(RangeError)
                }
            }

            /// Returns every index, in ascending order.
            pub fn all() -> impl DoubleEndedIterator<Item = Self> {
                (0..const { $count.to_le_bytes()[0] }).map(Self)
            }

            /// Returns the number of the item, counted from 0.
            #[must_use]
            pub const fn number(self) -> u8 {
                self.0
            }
        }
    };
}

index! {
    /// One of the places in which the user keeps a project.
    ProjectSlot below PROJECTS
}

index! {
    /// A range of flash that holds at most one copy of one project.
    FlashPlace below PLACES
}

index! {
    /// A sector of a flash place.
    SectorIndex below PLACE_SECTORS
}

index! {
    /// A page of a flash place.
    PageIndex below PLACE_PAGES
}

index! {
    /// A place for a module that all tracks share.
    SharedPlace below SHARED_PLACES
}

impl SectorIndex {
    /// The sector with the header and the confirmation.
    pub(crate) const FIRST: Self = Self(0);
}

impl PageIndex {
    pub(crate) const HEADER: Self = Self(0);
    pub(crate) const CONFIRMATION: Self = Self(1);
    /// The first page of the body.
    pub(crate) const BODY: Self = Self(2);
}
