//! The insert effects of a track.
//!
//! Each effect is a type with the functions `new`, which reads its parameters and starts at
//! rest, `set`, which moves to the parameters of the present tick, and `process`, which
//! changes both channels in place. A [`TickContext`] gives an effect all that it reads
//! besides the signal.

mod compressor;
mod distortion;
mod eq;
mod filter;
mod gate;
mod ring_modulator;

use vave_mod::{ModuleDescriptor, ModuleKind, Place};

use crate::{
    COMPRESSOR, DISTORTION, EQ, FILTER, GATE, RING_MODULATOR, TickBuffer, context::TickContext,
};
use compressor::CompressorInsert;
use distortion::DistortionInsert;
use eq::EqInsert;
use filter::FilterInsert;
use gate::GateInsert;
use ring_modulator::RingModulatorInsert;

/// The number of the switch that every insert effect has.
pub(crate) const ON: u8 = 0;

/// An insert effect with its state.
#[derive(Clone, Debug)]
pub(crate) enum Insert {
    /// No effect, which leaves the signal as it is.
    Empty,
    Filter(FilterInsert),
    Distortion(DistortionInsert),
    Eq(EqInsert),
    Compressor(CompressorInsert),
    Gate(GateInsert),
    RingModulator(RingModulatorInsert),
}

impl Insert {
    /// Returns whether the engine has an effect of this kind.
    pub(crate) fn is_known(kind: ModuleKind) -> bool {
        [
            &FILTER,
            &DISTORTION,
            &EQ,
            &COMPRESSOR,
            &GATE,
            &RING_MODULATOR,
        ]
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
        } else if kind == Some(EQ.kind()) {
            Self::Eq(EqInsert::new(context, place))
        } else if kind == Some(COMPRESSOR.kind()) {
            Self::Compressor(CompressorInsert::new(context, place))
        } else if kind == Some(GATE.kind()) {
            Self::Gate(GateInsert::new(context, place))
        } else if kind == Some(RING_MODULATOR.kind()) {
            Self::RingModulator(RingModulatorInsert::new(context, place))
        } else {
            Self::Empty
        }
    }

    /// Returns whether this is the effect of `kind`.
    pub(crate) fn is(&self, kind: Option<ModuleKind>) -> bool {
        match self {
            Self::Empty => kind.is_none(),
            Self::Filter(_) => kind == Some(FILTER.kind()),
            Self::Distortion(_) => kind == Some(DISTORTION.kind()),
            Self::Eq(_) => kind == Some(EQ.kind()),
            Self::Compressor(_) => kind == Some(COMPRESSOR.kind()),
            Self::Gate(_) => kind == Some(GATE.kind()),
            Self::RingModulator(_) => kind == Some(RING_MODULATOR.kind()),
        }
    }

    /// Returns for how many ticks a new effect hears the signal before it is heard itself.
    ///
    /// An equalizer that starts at rest rings at the frequencies that it raises, and this
    /// has died away when the change begins.
    pub(crate) const fn warm_up_ticks(&self) -> u8 {
        match self {
            Self::Eq(_) => 8,
            _ => 0,
        }
    }

    pub(crate) fn set(&mut self, context: &TickContext<'_>) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.set(context),
            Self::Distortion(distortion) => distortion.set(context),
            Self::Eq(eq) => eq.set(context),
            Self::Compressor(compressor) => compressor.set(context),
            Self::Gate(gate) => gate.set(context),
            Self::RingModulator(modulator) => modulator.set(context),
        }
    }

    pub(crate) fn process(&mut self, left: &mut TickBuffer, right: &mut TickBuffer) {
        match self {
            Self::Empty => {}
            Self::Filter(filter) => filter.process(left, right),
            Self::Distortion(distortion) => distortion.process(left, right),
            Self::Eq(eq) => eq.process(left, right),
            Self::Compressor(compressor) => compressor.process(left, right),
            Self::Gate(gate) => gate.process(left, right),
            Self::RingModulator(modulator) => modulator.process(left, right),
        }
    }
}
