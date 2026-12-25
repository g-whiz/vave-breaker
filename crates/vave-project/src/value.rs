use vave_mod::{Curve, Norm};

/// Stands for a parameter number that a module does not have, or for a parameter that joined
/// it later and has its default.
pub(crate) const NO_VALUE: u16 = u16::MAX;

/// Returns the form in which a project stores a value of a parameter: the entry
/// of a list, which stays the same when the list grows, or the steps.
pub(crate) fn stored(curve: Curve, value: Norm) -> u16 {
    if let Curve::Choices(names) = curve {
        value.choice(count(names)).into()
    } else {
        value.steps()
    }
}

/// Reads a stored value of a parameter.
pub(crate) fn read(curve: Curve, stored: u16) -> Option<Norm> {
    if let Curve::Choices(names) = curve {
        let entry = u8::try_from(stored).ok()?;
        let count = count(names);
        (entry < count).then(|| Norm::for_choice(entry, count))
    } else {
        Norm::new(stored).ok()
    }
}

fn count(names: &[&str]) -> u8 {
    u8::try_from(names.len()).unwrap_or(u8::MAX)
}
