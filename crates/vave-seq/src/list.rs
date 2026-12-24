/// The first items of an array.
#[derive(Clone, Copy, Debug)]
pub(crate) struct List<T, const N: usize> {
    items: [T; N],
    count: u8,
}

impl<T: Copy, const N: usize> List<T, N> {
    /// Creates an empty list. The unused places hold `filler`.
    pub(crate) const fn new(filler: T) -> Self {
        const { assert!(N <= u8::MAX as usize, "the count is a u8") };
        Self {
            items: [filler; N],
            count: 0,
        }
    }

    pub(crate) const fn is_full(&self) -> bool {
        self.count as usize >= N
    }

    pub(crate) const fn clear(&mut self) {
        self.count = 0;
    }

    #[inline]
    pub(crate) fn as_slice(&self) -> &[T] {
        self.items.get(..usize::from(self.count)).unwrap_or(&[])
    }

    #[inline]
    pub(crate) fn as_mut_slice(&mut self) -> &mut [T] {
        self.items
            .get_mut(..usize::from(self.count))
            .unwrap_or(&mut [])
    }

    /// Adds an item at the end, or does nothing when the list is full.
    pub(crate) fn push(&mut self, item: T) {
        if let Some(place) = self.items.get_mut(usize::from(self.count)) {
            *place = item;
            self.count += 1;
        }
    }

    /// Removes an item and closes the gap, so the others keep their order.
    pub(crate) fn remove(&mut self, index: usize) -> Option<T> {
        let rest = self.as_mut_slice().get_mut(index..)?;
        let removed = *rest.first()?;
        rest.copy_within(1.., 0);
        self.count -= 1;
        Some(removed)
    }

    /// Keeps the items for which `keeps` returns true, in their order.
    pub(crate) fn retain(&mut self, mut keeps: impl FnMut(&T) -> bool) {
        let mut kept = 0;
        for index in 0..usize::from(self.count) {
            let Some(item) = self.items.get(index).copied() else {
                continue;
            };
            if keeps(&item)
                && let Some(place) = self.items.get_mut(usize::from(kept))
            {
                *place = item;
                kept += 1;
            }
        }
        self.count = kept;
    }
}
