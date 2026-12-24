use vave_mod::{Norm, Sum};

use crate::MIXER;

/// The parameters of a part of the mixer, whose numbers follow each other from `FIRST` on.
#[derive(Clone, Debug)]
pub(super) struct Values<const FIRST: u8, const COUNT: usize> {
    norms: [Norm; COUNT],
    /// The values after their curves, or `None` after a change.
    curved: Option<[f32; COUNT]>,
}

impl<const FIRST: u8, const COUNT: usize> Values<FIRST, COUNT> {
    /// The defaults of all parameters.
    pub(super) const fn new() -> Self {
        let mut norms = [Norm::ZERO; COUNT];
        let mut rest = MIXER.parameters();
        while let [parameter, others @ ..] = rest {
            let number = parameter.number();
            if number >= FIRST && ((number - FIRST) as usize) < COUNT {
                norms[(number - FIRST) as usize] = parameter.default_value();
            }
            rest = others;
        }
        Self {
            norms,
            curved: None,
        }
    }

    /// Changes the parameter with `number`, and returns whether it is one of these.
    pub(super) fn set(&mut self, number: u8, value: Norm) -> bool {
        let place = number.checked_sub(FIRST).map(usize::from);
        let Some(norm) = place.and_then(|place| self.norms.get_mut(place)) else {
            return false;
        };
        *norm = value;
        self.curved = None;
        true
    }

    /// Returns the values, which are finite and lie within the ranges of their curves apart
    /// from rounding.
    pub(super) fn get(&mut self) -> [f32; COUNT] {
        *self.curved.get_or_insert_with(|| {
            let mut values = [0.0; COUNT];
            for ((value, norm), number) in values.iter_mut().zip(&self.norms).zip(FIRST..) {
                let mut parameters = MIXER.parameters().iter();
                if let Some(parameter) = parameters.find(|entry| entry.number() == number) {
                    *value = parameter.curve().apply(Sum::new(norm.to_f32()));
                }
            }
            values
        })
    }
}
