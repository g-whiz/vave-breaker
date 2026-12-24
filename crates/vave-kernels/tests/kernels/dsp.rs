mod compressor;
mod decoder;
mod delay;
mod distortion;
mod engine;
mod envelope;
mod eq;
mod filter;
mod fm;
mod limiter;
mod load;
mod noise;
mod oscillator;
mod reverb;
mod ring_down;
mod three_bit;

/// The name, the number of results, and their digest for each kernel of the
/// sound engine, in the order of `Kernel::ALL`.
pub(crate) const KNOWN: [&[(&str, usize, u64)]; 16] = [
    oscillator::KNOWN,
    filter::KNOWN,
    distortion::KNOWN,
    compressor::KNOWN,
    eq::KNOWN,
    delay::KNOWN,
    reverb::KNOWN,
    decoder::KNOWN,
    fm::KNOWN,
    noise::KNOWN,
    ring_down::KNOWN,
    envelope::KNOWN,
    limiter::KNOWN,
    engine::KNOWN,
    three_bit::KNOWN,
    load::KNOWN,
];
