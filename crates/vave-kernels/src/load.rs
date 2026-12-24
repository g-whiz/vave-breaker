//! The heaviest project that the firmware plans to play, as work for a benchmark.
//!
//! A [`FullLoad`] renders 4 tracks with every modulator, connection, and insert in
//! use. A project may hold two drum kits, which cost the most, and one track of
//! breaks, so the load plays them beside one synthesizer. Each new hit of a kit
//! replaces one that still sounds. The tracks share nothing, so
//! two cores can render them at the same time. One core then mixes them, which adds
//! the effects that all tracks share and the master chain. The parameters move on
//! every control tick, and all notes start again together every few blocks.
//!
//! Amplitude envelopes, the note effects, and the sequencer are missing.
//!
//! ```
//! use vave_kernels::{
//!     BLOCK_FRAMES, LINE_SAMPLES,
//!     load::{DELAY_SAMPLES, FullLoad, Lines},
//! };
//!
//! let (mut delay, mut reverb) = ([0; DELAY_SAMPLES], [0; LINE_SAMPLES]);
//! let mut lines = Lines::new(&mut delay, &mut reverb);
//! let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
//!
//! let mut load = FullLoad::new();
//! load.start();
//! for _ in 0..4 {
//!     let (cpu0, cpu1, master) = load.split();
//!     for track in cpu0.iter_mut().chain(&mut *cpu1) {
//!         track.render(&mut |_| {});
//!     }
//!     master.mix([cpu0, cpu1], &mut lines, &mut left, &mut right, &mut |_| {});
//! }
//! assert!(left.iter().any(|sample| *sample != 0.0));
//! ```

use crate::{BLOCK_FRAMES, Digest, Event, Kernel, LINE_SAMPLES, Process, bits, record::Core};

mod busy;
mod chain;
mod hits;
mod kit;
mod master;
mod modulation;
mod partial;
mod patch;
mod single;
mod track;
mod voices;

pub use master::{Lines, Master};
pub use partial::PartialLoad;
pub use track::Track;

use busy::FASTEST;
use kit::HITS;
use track::Instrument;

/// The number of 16-bit samples in the line of the delay, which hold 1 s of both
/// channels.
pub const DELAY_SAMPLES: usize = 44_108;

/// The number of tracks that CPU0 renders when both cores share the load.
pub const CPU0_TRACKS: usize = 2;

const TRACKS: usize = 4;

/// The number of frames for which a parameter keeps its target.
const TICK_FRAMES: usize = vave_dsp::TICK_FRAMES as usize;

/// The number of blocks from one start of all notes to the next.
const BLOCKS_PER_START: u8 = 4;

/// A part of the load whose cost is reported on its own.
#[expect(
    clippy::exhaustive_enums,
    reason = "a report has to name every part of the load"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    /// The modulators, the connections, the lanes, and the start of the notes.
    Modulation,
    /// The voices of the sampler, which decode compressed samples.
    Sampler,
    /// The hits of the drum kit, each a sample and an FM pair.
    Drums,
    /// The voices of a synthesizer, each with two oscillators and a filter.
    Synthesizer,
    /// The distortion of a track.
    Distortion,
    /// The compressor of a track.
    Compressor,
    /// The equalizer of a track.
    Eq,
    /// The level and the pan of a track.
    Channel,
    /// The sum of all tracks and what they send to the shared effects.
    Mix,
    /// The shared delay.
    Delay,
    /// The shared reverb.
    Reverb,
    /// The equalizer of the master chain.
    MasterEq,
    /// The compressor of the master chain.
    MasterCompressor,
    /// The second compressor of the master chain, in place of a limiter.
    Limiter,
}

impl Stage {
    /// The number of stages, whose numbers go from 0 to below it.
    pub const COUNT: usize = Self::Limiter as usize + 1;
}

/// A block of a load, which reports each stage after its end.
pub(crate) type StagedProcess<'a> =
    dyn FnMut(&mut [f32; BLOCK_FRAMES], &mut [f32; BLOCK_FRAMES], &mut dyn FnMut(Stage)) + 'a;

pub(crate) type SetUp = fn(&mut FullLoad, Lines<'_>, &mut dyn FnMut(&mut StagedProcess<'_>));

/// The cores that can run a kernel.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Cores {
    /// One of them, or both together.
    Both,
    /// One of them.
    Either,
    /// This one.
    Only(Core),
}

/// A kernel that renders a part of the load without an input.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LoadKernel {
    set_up: SetUp,
    cores: Cores,
}

/// The number of blocks whose results a kernel emits, in which the notes start
/// twice.
const BLOCKS: u8 = 2 * BLOCKS_PER_START;

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_load(
        "load",
        LoadKernel::new(
            |load, lines, drive| {
                load.start();
                render_all(load, lines, drive);
            },
            Cores::Both,
        ),
        (832, 0x6f1c_9fe4_b129_13b0),
    ),
    Kernel::from_load(
        "load-cpu0",
        LoadKernel::new(
            |load, _, drive| {
                load.start();
                render_cpu0(load, drive);
            },
            Cores::Only(Core::Cpu0),
        ),
        (400, 0xbee9_6d70_7384_2cd2),
    ),
    Kernel::from_load(
        "load-cpu1",
        LoadKernel::new(
            |load, lines, drive| {
                load.start();
                render_cpu1(load, lines, drive);
            },
            Cores::Only(Core::Cpu1),
        ),
        (448, 0x5615_d892_6e6a_4ed6),
    ),
];

impl LoadKernel {
    const fn new(set_up: SetUp, cores: Cores) -> Self {
        Self { set_up, cores }
    }

    pub(crate) const fn cores(self) -> Cores {
        self.cores
    }

    /// Emits the stages of each block and then the digest of its output.
    #[inline(never)]
    pub(crate) fn trace(self, load: &mut FullLoad, lines: Lines<'_>, emit: &mut dyn FnMut(Event)) {
        (self.set_up)(load, lines, &mut |process| {
            for _ in 0..BLOCKS {
                let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
                emit(Event::BlockStart);
                process(&mut left, &mut right, &mut |stage| {
                    emit(Event::StageEnd(stage));
                });
                let mut digest = Digest::new();
                for sample in left.into_iter().chain(right) {
                    digest.add(bits(sample));
                }
                emit(Event::Result(digest.value()));
            }
        });
    }

    pub(crate) fn drive(
        self,
        load: &mut FullLoad,
        lines: Lines<'_>,
        drive: &mut dyn FnMut(&mut Process<'_>),
    ) {
        (self.set_up)(load, lines, &mut |process| {
            drive(&mut |left, right| {
                if let (Ok(left), Ok(right)) = (left.try_into(), right.try_into()) {
                    process(left, right, &mut |_| {});
                }
            });
        });
    }
}

pub(crate) use busy::KERNELS as BUSY_KERNELS;
pub(crate) use hits::KERNELS as HIT_KERNELS;
pub(crate) use modulation::KERNELS as MODULATION_KERNELS;
pub(crate) use single::KERNELS as TRACK_KERNELS;

/// 4 tracks and the master chain.
///
/// The memory is too large for the stack of a device image, so it belongs in a
/// static. No function here allocates.
#[derive(Clone, Debug)]
pub struct FullLoad {
    tracks: [Track; TRACKS],
    master: Master,
}

impl FullLoad {
    /// Creates a load that is silent until [`start`](Self::start).
    #[expect(
        clippy::large_stack_arrays,
        reason = "a device image calls this only for a static, and a host thread has a far larger stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tracks: [const { Track::new() }; TRACKS],
            master: Master::new(),
        }
    }

    /// Sets up all tracks and renders their first block, in which the modulation
    /// prepares its tables.
    ///
    /// What the load held before has no effect. The function is not for the audio
    /// path.
    pub fn start(&mut self) {
        self.set_up(slowest(HITS));
    }

    fn set_up(&mut self, instruments: [Instrument; TRACKS]) {
        self.start_with(instruments);
        for track in &mut self.tracks {
            track.render(&mut |_| {});
        }
    }

    /// Sets up all tracks and the master chain.
    ///
    /// The function stays a call. The sound of a track passes over the stack on its way
    /// into the track, and that memory must not stay in use while the track renders.
    #[inline(never)]
    fn start_with(&mut self, instruments: [Instrument; TRACKS]) {
        for ((track, instrument), number) in self.tracks.iter_mut().zip(instruments).zip(0..) {
            track.start(instrument, number);
        }
        self.master.start();
    }

    /// Returns the tracks of CPU0, those of CPU1, and the master chain, which CPU1
    /// runs once all tracks are ready.
    pub fn split(&mut self) -> (&mut [Track], &mut [Track], &mut Master) {
        let (cpu0, cpu1) = self.tracks.split_at_mut(CPU0_TRACKS);
        (cpu0, cpu1, &mut self.master)
    }
}

const fn slowest(replacing: usize) -> [Instrument; TRACKS] {
    [
        Instrument::Breaks(FASTEST),
        Instrument::Synthesizer,
        Instrument::Drums(replacing),
        Instrument::Drums(replacing),
    ]
}

impl Default for FullLoad {
    fn default() -> Self {
        Self::new()
    }
}

fn render_all(
    load: &mut FullLoad,
    mut lines: Lines<'_>,
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
) {
    drive(&mut |left, right, observe| {
        let (cpu0, cpu1, master) = load.split();
        for track in cpu0.iter_mut().chain(&mut *cpu1) {
            track.render(observe);
        }
        master.mix([cpu0, cpu1], &mut lines, left, right, observe);
    });
}

/// Gives the sum of the tracks of CPU0.
fn render_cpu0(load: &mut FullLoad, drive: &mut dyn FnMut(&mut StagedProcess<'_>)) {
    render_first(CPU0_TRACKS, load, drive);
}

/// Gives the sum of the first `count` tracks.
fn render_first(count: usize, load: &mut FullLoad, drive: &mut dyn FnMut(&mut StagedProcess<'_>)) {
    drive(&mut |left, right, observe| {
        left.fill(0.0);
        right.fill(0.0);
        for track in load.tracks.iter_mut().take(count) {
            track.render(observe);
            let (track_left, track_right) = track.output();
            for (sum, sample) in left.iter_mut().zip(track_left) {
                *sum += sample;
            }
            for (sum, sample) in right.iter_mut().zip(track_right) {
                *sum += sample;
            }
        }
    });
}

/// Mixes the block that the tracks of CPU0 made at the start again and again.
fn render_cpu1(
    load: &mut FullLoad,
    mut lines: Lines<'_>,
    drive: &mut dyn FnMut(&mut StagedProcess<'_>),
) {
    drive(&mut |left, right, observe| {
        let (cpu0, cpu1, master) = load.split();
        for track in &mut *cpu1 {
            track.render(observe);
        }
        master.mix([cpu0, cpu1], &mut lines, left, right, observe);
    });
}

const _: () = assert!(LINE_SAMPLES == vave_dsp::reverb::Reverb::LINE_SAMPLES);
