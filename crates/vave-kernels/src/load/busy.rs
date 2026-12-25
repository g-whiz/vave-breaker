use super::{Cores, FullLoad, LoadKernel, render_all, render_cpu0, render_cpu1, track::Instrument};
use crate::{Kernel, record::Core};

/// How a voice of the sampler reads its sample.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reading {
    /// The sample with which each note starts.
    pub(super) start: u32,
    /// The speed in the middle of its range, which is 0.1 wide on both sides.
    pub(super) speed: f32,
}

/// Up to the highest speed, from the last sample of a compressed block,
/// which makes the decoder read the whole block at once.
pub(super) const FASTEST: Reading = Reading {
    start: 504,
    speed: 3.9,
};

/// Close to the speed of the recording, from its first sample.
const ORIGINAL: Reading = Reading {
    start: 0,
    speed: 0.9,
};

/// The kernels of the full load with fewer worst cases at once.
pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_load(
        "load-busy",
        LoadKernel::new(
            |load, lines, drive| {
                start(load);
                render_all(load, lines, drive);
            },
            Cores::Either,
        ),
        (832, 0x497c_4aa4_0d17_af1b),
    ),
    Kernel::from_load(
        "load-busy-cpu0",
        LoadKernel::new(
            |load, _, drive| {
                start(load);
                render_cpu0(load, drive);
            },
            Cores::Only(Core::Cpu0),
        ),
        (400, 0x2090_3e0a_93a5_db4e),
    ),
    Kernel::from_load(
        "load-busy-cpu1",
        LoadKernel::new(
            |load, lines, drive| {
                start(load);
                render_cpu1(load, lines, drive);
            },
            Cores::Only(Core::Cpu1),
        ),
        (448, 0x28ab_e669_4984_63fc),
    ),
];

pub(super) fn start(load: &mut FullLoad) {
    load.set_up([
        Instrument::Breaks(ORIGINAL),
        Instrument::Synthesizer,
        Instrument::Drums(2),
        Instrument::Synthesizer,
    ]);
}
