use vave_mod::{Amount, Norm};

#[derive(Clone, Debug)]
pub(crate) struct Random(u32);

impl Random {
    pub(crate) const fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9) | 1)
    }

    pub(crate) const fn word(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    pub(crate) const fn below(&mut self, limit: u32) -> u32 {
        (self.word() >> 8) % limit
    }

    pub(crate) fn place(&mut self, limit: usize) -> usize {
        usize::try_from(self.below(u32::try_from(limit).unwrap())).unwrap()
    }

    pub(crate) fn byte_below(&mut self, limit: usize) -> u8 {
        u8::try_from(self.place(limit)).unwrap()
    }

    pub(crate) fn byte(&mut self) -> u8 {
        self.byte_below(256)
    }

    /// Returns `true` in `share` of 100 cases.
    pub(crate) const fn chance(&mut self, share: u32) -> bool {
        self.below(100) < share
    }

    pub(crate) fn item<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.place(items.len())]
    }

    pub(crate) fn norm(&mut self) -> Norm {
        Norm::new(u16::try_from(self.below(32_769)).unwrap()).unwrap()
    }

    pub(crate) fn amount(&mut self) -> Amount {
        let steps = i32::try_from(self.below(32_769)).unwrap() - 16_384;
        Amount::new(i16::try_from(steps).unwrap()).unwrap()
    }
}
