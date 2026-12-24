use crate::{
    FlashPlace, PageIndex, SectorIndex,
    counts::{PAGE_BYTES, PLACE_BYTES},
};

/// The flash did not finish an erase or a program without a fault.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FlashError;

impl FlashError {
    /// Creates the error.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl core::fmt::Display for FlashError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("flash operation failed")
    }
}

impl core::error::Error for FlashError {}

/// The flash that holds the projects and nothing else.
///
/// The trait has no addresses, so its user cannot name a byte outside the flash
/// places. An implementation returns from a write only when the flash has
/// finished it or a time limit has passed. After a write,
/// [`bytes`](Self::bytes) returns what the flash holds, and nothing from a cache
/// that is older.
///
/// Only one value for the flash of a device exists, and it does not implement
/// [`Clone`]. Two of them would allow two stores, and each would trust what it
/// remembers while the other one writes.
pub trait ProjectFlash {
    /// Returns the bytes of a flash place.
    fn bytes(&self, place: FlashPlace) -> &[u8; PLACE_BYTES];

    /// Sets every bit of a sector.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError`] when the sector may hold something else.
    fn erase(&mut self, place: FlashPlace, sector: SectorIndex) -> Result<(), FlashError>;

    /// Clears the bits of a page that are 0 in `bytes`. A [`Store`](crate::Store) also
    /// programs zeros over a page that holds data.
    ///
    /// # Errors
    ///
    /// Returns [`FlashError`] when the page may hold something else.
    fn program(
        &mut self,
        place: FlashPlace,
        page: PageIndex,
        bytes: &[u8; PAGE_BYTES],
    ) -> Result<(), FlashError>;
}
