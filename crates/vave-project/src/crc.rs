const _: () = assert!(Crc::of(b"123456789") == 0xcbf4_3926, "the check value");

/// The change of the register by its lowest four bits. A table for whole bytes would be
/// faster and 16 times as large.
const TABLE: [u32; 16] = {
    let mut table = [0; 16];
    let mut rest: &mut [u32] = &mut table;
    let mut index: u32 = 0;
    while let [entry, others @ ..] = rest {
        let mut value = index;
        let mut bit = 0;
        while bit < 4 {
            value = (value >> 1) ^ (0xedb8_8320 & (value & 1).wrapping_neg());
            bit += 1;
        }
        *entry = value;
        index += 1;
        rest = others;
    }
    table
};

/// Computes the CRC-32 with the reflected polynomial 0xEDB88320.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crc(u32);

impl Crc {
    pub(crate) const START: Self = Self(u32::MAX);

    pub(crate) const fn add(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let [first, others @ ..] = rest {
            self.0 ^= *first as u32;
            self.0 = (self.0 >> 4) ^ TABLE[(self.0 & 15) as usize];
            self.0 = (self.0 >> 4) ^ TABLE[(self.0 & 15) as usize];
            rest = others;
        }
    }

    pub(crate) const fn value(self) -> u32 {
        !self.0
    }

    pub(crate) const fn of(bytes: &[u8]) -> u32 {
        let mut crc = Self::START;
        crc.add(bytes);
        crc.value()
    }
}
