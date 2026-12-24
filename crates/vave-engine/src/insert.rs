//! The insert effects of a track.
//!
//! Each effect is a type with the functions `new`, which reads its parameters and starts at
//! rest, `set`, which moves to the parameters of the present tick, and `process`, which
//! changes both channels in place. A [`TickContext`] gives an effect all that it reads
//! besides the signal.

mod distortion;
mod filter;

use vave_mod::{ModuleDescriptor, ModuleKind, Place};

use crate::{DISTORTION, FILTER, TickBuffer, context::TickContext};
use distortion::DistortionInsert;
use filter::FilterInsert;

/// The number of the switch that every insert effect has.
pub(crate) const ON: u8 = 0;

/// An insert effect with its state.
#[derive(Clone, Debug)]
pub(crate) enum Insert {
    /// No effect, which leaves the signal as it is.
    Empty,
    Filter(FilterInsert),
    Distortion(DistortionInsert),
}

impl Insert {
    /// Returns whether the engine has an effect of this kind.
    pub(crate) fn is_known(kind: ModuleKind) -> bool {
        [&FILTER, &DISTORTION]
            .map(ModuleDescriptor::kind)
            .contains(&kind)
    }

    /// Creates the effect of a kind, whose module lies in `place`. An unknown kind gives no
    /// effect.
    pub(crate) fn new(kind: Option<ModuleKind>, context: &TickContext<'_>, place: Place) -> Self {
        if kind == Some(FILTER.kind()) {
            Self::Filter(FilterInsert::new(context, place))
        } else if kind == Some(DISTORTION.kind()) {
            Self::Distortion(DistortionInsert::new(context, place))
        } else {
            Self::Empty
        }
    }

    /// Returns whether this effect can go on as the one of `kind` with the present
    /// parameters. A filter with another `Type` counts as another effect.
    pub(crate) fn goes_on(&self, kind: Option<ModuleKind>, context: &TickContext<'_>) -> bool {
        match self {
            Self::Empty => kind.is_none(),
            Self::Filter(filter) => kind == Some(FILTER.kind()) && filter.keeps_type(context),
            Self::Distortion(_) => kind == Some(DISTORTION.kind()),
        }
    }

    pub(crate) fn set(&mut self, context: &TickContext<'_>) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.set(context),
            Self::Distortion(distortion) => distortion.set(context),
        }
    }

    pub(crate) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.process(left, right),
            Self::Distortion(distortion) => distortion.process(left, right),
        }
    }
}
