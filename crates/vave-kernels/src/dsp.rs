mod compressor;
mod decoder;
mod delay;
mod distortion;
mod envelope;
mod eq;
mod filter;
mod fm;
mod gate;
mod limiter;
mod noise;
mod oscillator;
mod reverb;
mod ring_down;
mod ring_modulator;
mod three_bit;

use crate::{GENERAL, Kernel, engine, load};

pub(crate) use decoder::DATA as SAMPLES;
pub(crate) use three_bit::DATA as THREE_BIT_SAMPLES;

/// Every test kernel, first those of each component of the sound engine.
pub(crate) const GROUPS: &[&[Kernel]] = &[
    oscillator::KERNELS,
    filter::KERNELS,
    distortion::KERNELS,
    compressor::KERNELS,
    eq::KERNELS,
    gate::KERNELS,
    ring_modulator::KERNELS,
    delay::KERNELS,
    reverb::KERNELS,
    decoder::KERNELS,
    fm::KERNELS,
    noise::KERNELS,
    ring_down::KERNELS,
    envelope::KERNELS,
    limiter::KERNELS,
    engine::KERNELS,
    three_bit::KERNELS,
    load::KERNELS,
    load::BUSY_KERNELS,
    load::TRACK_KERNELS,
    load::HIT_KERNELS,
    load::MODULATION_KERNELS,
    GENERAL,
];
