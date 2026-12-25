/// A number of cycles of a core in one block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cycles(u32);

impl Cycles {
    /// No cycles.
    pub const ZERO: Self = Self(0);

    /// Creates a number of cycles.
    #[must_use]
    pub const fn new(cycles: u32) -> Self {
        Self(cycles)
    }

    /// Returns the number.
    #[must_use]
    pub const fn number(self) -> u32 {
        self.0
    }

    /// Adds two numbers. The sum stops at the largest number.
    #[must_use]
    pub const fn plus(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }

    /// Subtracts a number. The difference stops at 0.
    #[must_use]
    pub const fn minus(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    /// Multiplies by a small number. The product stops at the largest one that fits into 32
    /// bits, because a multiplication with a result of 64 bits can fail on the chip.
    pub(super) const fn times(self, factor: u8) -> Self {
        const LARGEST: u32 = u32::MAX >> u8::BITS;
        let cycles = if self.0 < LARGEST { self.0 } else { LARGEST };
        Self(cycles * factor as u32)
    }

    pub(super) const fn thousands(thousands: u32) -> Self {
        Self(thousands * 1000)
    }
}
