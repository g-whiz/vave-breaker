use vave_mod::Norm;
use vave_seq::Tempo;

#[derive(Clone)]
pub(crate) struct Random(u32);

impl Random {
    pub(crate) const fn new(seed: u32) -> Self {
        Self(seed | 1)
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

    pub(crate) fn byte_below(&mut self, limit: usize) -> u8 {
        let limit = u32::try_from(limit).unwrap();
        u8::try_from(self.below(limit)).unwrap()
    }

    pub(crate) fn item<T: Copy>(&mut self, items: &[T]) -> T {
        items[usize::from(self.byte_below(items.len()))]
    }

    pub(crate) fn tempo(&mut self) -> Tempo {
        let hundredths = 2_000 + self.below(28_001);
        Tempo::new(u16::try_from(hundredths).unwrap()).unwrap()
    }

    pub(crate) fn norm(&mut self) -> Norm {
        Norm::new(u16::try_from(self.below(32_769)).unwrap()).unwrap()
    }
}
