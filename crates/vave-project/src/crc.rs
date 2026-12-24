const _: () = assert!(Crc::of(b"123456789") == 0xcbf4_3926, "the check value");

/// Computes the CRC-32 with the reflected polynomial 0xEDB88320.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crc(u32);

impl Crc {
    pub(crate) const START: Self = Self(u32::MAX);

    pub(crate) const fn add(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while let [first, others @ ..] = rest {
            self.0 ^= *first as u32;
            let mut bit = 0;
            while bit < 8 {
                self.0 = (self.0 >> 1) ^ (0xedb8_8320 & (self.0 & 1).wrapping_neg());
                bit += 1;
            }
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
