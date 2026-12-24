//! Holds what a device image for the emulator and the runner on the host must
//! agree on.
//!
//! Each [`Kernel`] runs a fixed computation on fixed input and emits its
//! results as 32-bit words. The same code runs in a device image and on the
//! host, so a word that differs points at the compiler or the processor. Rust
//! does not define the bits of a computed NaN, so every NaN is emitted as
//! [`CANONICAL_NAN`].
//!
//! The other items describe the log of the emulator, through which an image
//! reports: the register that it writes to, the line that announces the test
//! tone, and the words around the results. The module [`record`] holds the
//! messages that carry the results of a benchmark over USB, [`cases`] lists what it
//! runs, [`timing`] holds its input and statistics, and [`load`] its heaviest
//! project.
//!
//! The crate is portable. It builds on `vave-dsp`, `vave-mod`, `vave-seq`,
//! `vave-project`, and `vave-engine`, uses only `core`, and holds no unsafe code. The
//! default build of the firmware does not depend on it.
//!
//! ```
//! use vave_kernels::{Kernel, Memory};
//!
//! let mut memory = Memory::new();
//! for kernel in Kernel::ALL {
//!     let mut words = 0;
//!     kernel.run(&mut memory, &mut |_| words += 1);
//!     println!("{} emits {words} words", kernel.name());
//! }
//! ```
//!
//! # Features
//!
//! The crate has no Cargo features.

#![no_std]
#![forbid(unsafe_code)]

use load::{DELAY_SAMPLES, FullLoad, Lines, LoadKernel, Stage};
use vave_mod::TrackModulation;

mod blocks;
pub mod cases;
mod digest;
mod dsp;
mod engine;
mod filters;
mod floats;
mod integers;
pub mod load;
mod modulation;
mod project;
mod random;
pub mod record;
mod sequencer;
pub mod timing;

pub use blocks::{BLOCK_FRAMES, BlockKernel, LINE_SAMPLES, Process};
pub use digest::Digest;

/// The bits that stand for every NaN in the results.
pub const CANONICAL_NAN: u32 = 0x7fc0_0000;

/// The address of the register that the emulator appends to its log.
///
/// On the chip the same register records the cause of a fault, so only an image
/// for the emulator may write to it.
pub const LOG_REGISTER: usize = 0x01ee_e244;

/// The line that the firmware logs before it plays the test tone.
pub const TONE_LINE: &str = "vave-firmware: 1000 Hz sine at -40 dBFS";

/// The words that precede the results in the log of a device image.
pub const RESULTS_START: [u32; 2] = [u32::from_le_bytes(*b"DSP "), u32::from_le_bytes(*b"BEGN")];

/// The words that follow the results in the log of a device image.
pub const RESULTS_END: [u32; 2] = [u32::from_le_bytes(*b"DSP "), u32::from_le_bytes(*b"DONE")];

/// The memory that a caller lends to the kernels.
///
/// A device image keeps it in a static, because its stack is far smaller and
/// lies above that of the interrupts.
#[derive(Clone, Debug)]
pub struct Memory {
    engine: EngineState,
    line: [i16; LINE_SAMPLES],
    delay: [i16; DELAY_SAMPLES],
    sequencer: sequencer::State,
    project: project::State,
    instruments: engine::State,
}

impl Memory {
    /// Creates the memory.
    #[expect(
        clippy::large_stack_arrays,
        reason = "a device image calls this only for a static, and a host thread has a far larger stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            engine: EngineState::new(),
            line: [0; LINE_SAMPLES],
            delay: [0; DELAY_SAMPLES],
            sequencer: sequencer::State::new(),
            project: project::State::new(),
            instruments: engine::State::new(),
        }
    }

    /// Lends the parts that every kernel but `sequencer`, `project`, and those of `vave-engine` uses.
    pub const fn engine(&mut self) -> EngineMemory<'_> {
        EngineMemory::new(&mut self.engine, &mut self.line, &mut self.delay)
    }
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

/// The modulation and the [`FullLoad`] that the kernels run.
#[derive(Clone, Debug)]
pub struct EngineState {
    track: TrackModulation,
    load: FullLoad,
}

impl EngineState {
    /// Creates the state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            track: TrackModulation::new(),
            load: FullLoad::new(),
        }
    }
}

impl Default for EngineState {
    fn default() -> Self {
        Self::new()
    }
}

/// What every kernel but `sequencer`, `project`, and those of `vave-engine` needs, borrowed from
/// a [`Memory`] or from statics of a program without room for the rest.
#[derive(Debug)]
pub struct EngineMemory<'a> {
    state: &'a mut EngineState,
    line: &'a mut [i16; LINE_SAMPLES],
    delay: &'a mut [i16; DELAY_SAMPLES],
}

impl<'a> EngineMemory<'a> {
    /// Combines the parts. What they hold has no effect.
    pub const fn new(
        state: &'a mut EngineState,
        line: &'a mut [i16; LINE_SAMPLES],
        delay: &'a mut [i16; DELAY_SAMPLES],
    ) -> Self {
        Self { state, line, delay }
    }

    /// Returns the line for a [`BlockKernel`], which is empty.
    pub fn empty_line(&mut self) -> &mut [i16; LINE_SAMPLES] {
        clear(self.line);
        self.line
    }

    /// Returns the full load and the memory of its shared effects, which is empty.
    ///
    /// [`FullLoad::start`] sets the load up.
    pub fn full_load(&mut self) -> (&mut FullLoad, Lines<'_>) {
        clear(self.delay);
        clear(self.line);
        self.full_load_as_it_is()
    }

    /// Returns the full load and the memory of its shared effects with their content.
    const fn full_load_as_it_is(&mut self) -> (&mut FullLoad, Lines<'_>) {
        (&mut self.state.load, Lines::new(self.delay, self.line))
    }
}

/// Fills a line with silence.
///
/// The function stays a call for each line. The compiler would otherwise join them
/// into sizes that a check of a program takes for addresses of registers.
#[inline(never)]
fn clear(line: &mut [i16]) {
    line.fill(0);
}

/// A computation whose results must match bit for bit on the device and on
/// the host.
#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    name: &'static str,
    computation: Computation,
}

#[derive(Clone, Copy, Debug)]
enum Computation {
    Words(fn(&mut dyn FnMut(u32))),
    Track(fn(&mut TrackModulation, &mut dyn FnMut(u32))),
    Sequencer(fn(&mut sequencer::State, &mut dyn FnMut(u32))),
    Project(fn(&mut project::State, &mut dyn FnMut(u32))),
    Blocks(BlockKernel),
    Load(LoadKernel),
    Instrument(fn(&mut Memory, &mut dyn FnMut(Event))),
}

/// What a kernel reports while it runs.
#[expect(
    clippy::exhaustive_enums,
    reason = "a reader of the log has to tell every kind of word apart"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A result.
    Result(u32),
    /// A block starts, whose stages follow.
    BlockStart,
    /// A stage of a block has ended.
    StageEnd(Stage),
}

impl Event {
    /// Returns the word that stands for the event among the results.
    #[must_use]
    pub const fn word(self) -> u32 {
        match self {
            Self::Result(word) => word,
            Self::BlockStart => u32::MAX,
            Self::StageEnd(stage) => stage as u32,
        }
    }
}

const GENERAL: &[Kernel] = &[
    Kernel::from_blocks("empty", blocks::empty),
    Kernel::new("ramp", filters::ramp),
    Kernel::new("biquad", filters::biquad),
    Kernel::new("sine", filters::sine_sweep),
    Kernel::new("exp2", filters::exp2_sweep),
    Kernel::new("tan", filters::tan_sweep),
    Kernel::new("log2", filters::log2_sweep),
    Kernel::from_track("modulation", modulation::run),
    Kernel::from_sequencer("sequencer", sequencer::run),
    Kernel::from_project("project", project::run),
    Kernel::new("saturating", integers::saturating),
    Kernel::new("wide", integers::wide),
    Kernel::new("float", floats::operations),
    Kernel::new("subnormal", floats::subnormal),
    Kernel::new("nan", floats::nan),
];

const COUNT: usize = {
    let (mut count, mut group) = (0, 0);
    while group < dsp::GROUPS.len() {
        count += dsp::GROUPS[group].len();
        group += 1;
    }
    count
};

const fn all() -> [Kernel; COUNT] {
    let mut all = [GENERAL[0]; COUNT];
    let (mut place, mut group) = (0, 0);
    while group < dsp::GROUPS.len() {
        let mut kernels = dsp::GROUPS[group];
        while let [kernel, others @ ..] = kernels {
            all[place] = *kernel;
            place += 1;
            kernels = others;
        }
        group += 1;
    }
    all
}

impl Kernel {
    /// Every kernel, in the order in which a device image runs them.
    ///
    /// The kernels of the sound engine come first, named after the modules of
    /// `vave-dsp`. These kernels follow:
    ///
    /// - `synthesizer`: The synthesizer of `vave-engine` with 4 voices that glide and take
    ///   over notes, while all their parameters move.
    /// - `synthesizer-unison`: The same with one note on all voices.
    /// - `sampler`: The sampler of `vave-engine` at its largest speed, while a chop
    ///   replaces another one near its end and all their parameters move.
    /// - `waveform`: The columns of a wide and of a close view of a recording, and of one of
    ///   a single block. Its blocks are those of the 3-bit format, of 505 samples each.
    /// - `load`: The full load of the module [`load`] on one core.
    /// - `load-cpu0`, `load-cpu1`: The share of each core when both render it.
    /// - `load-busy`, `load-busy-cpu0`, `load-busy-cpu1`: The same for one track of
    ///   breaks, one drum kit, and two synthesizers, without the worst cases of
    ///   the full load.
    /// - `load-track-*`: One track of each instrument in its slowest form.
    /// - `mod-*`: The modulation alone, with one kind of item, several counts of
    ///   it, everything at once, a changed connection, and a changed scene.
    /// - `empty`: Blocks of noise and of silence that no kernel changes.
    /// - `ramp`: Parameter ramps of `vave-dsp`, including the longest one.
    /// - `biquad`: Low-pass filters of the second order at three settings.
    /// - `sine`: The sine of `vave-dsp` at its turning points and at random
    ///   phases.
    /// - `exp2`, `tan`, `log2`: These functions of `vave-dsp`, also at special
    ///   values.
    /// - `modulation`: A track of `vave-mod` with every modulator, curve, and
    ///   value of a note, connections, lanes, and a jump in the song.
    /// - `sequencer`: A song of `vave-seq` after random edits, its tuned notes,
    ///   the clock, and its lanes with swing and changes of tempo. Then a
    ///   `Sequencer` plays random clips, commands, and live notes, a song that is
    ///   full, and two whose lanes change in each block.
    /// - `project`: A project of `vave-project` that is saved, loaded, and saved
    ///   again, and copies of it with a wrong byte.
    /// - `saturating`: Saturating, wrapping, and checked integer arithmetic.
    /// - `wide`: 64-bit products, quotients, and shifts among 16-bit and 32-bit
    ///   loads.
    /// - `float`: Every `f32` operation and conversion on arbitrary bit patterns.
    /// - `subnormal`: A decay through the subnormal numbers.
    /// - `nan`: Operations that make or meet a NaN, and the size of the smaller
    ///   and the larger zero, whose sign Rust does not define.
    pub const ALL: [Self; COUNT] = all();

    const fn new(name: &'static str, compute: fn(&mut dyn FnMut(u32))) -> Self {
        Self {
            name,
            computation: Computation::Words(compute),
        }
    }

    const fn from_track(
        name: &'static str,
        compute: fn(&mut TrackModulation, &mut dyn FnMut(u32)),
    ) -> Self {
        Self {
            name,
            computation: Computation::Track(compute),
        }
    }

    const fn from_sequencer(
        name: &'static str,
        compute: fn(&mut sequencer::State, &mut dyn FnMut(u32)),
    ) -> Self {
        Self {
            name,
            computation: Computation::Sequencer(compute),
        }
    }

    const fn from_project(
        name: &'static str,
        compute: fn(&mut project::State, &mut dyn FnMut(u32)),
    ) -> Self {
        Self {
            name,
            computation: Computation::Project(compute),
        }
    }

    const fn from_instrument(
        name: &'static str,
        compute: fn(&mut Memory, &mut dyn FnMut(Event)),
    ) -> Self {
        Self {
            name,
            computation: Computation::Instrument(compute),
        }
    }

    const fn from_blocks(name: &'static str, set_up: blocks::SetUp) -> Self {
        Self {
            name,
            computation: Computation::Blocks(BlockKernel::new(set_up, blocks::Results::Samples)),
        }
    }

    /// Emits one digest for each block, of which `more_blocks` come before the usual
    /// ones.
    const fn from_long_blocks(name: &'static str, set_up: blocks::SetUp, more_blocks: u8) -> Self {
        Self {
            name,
            computation: Computation::Blocks(BlockKernel::new(
                set_up,
                blocks::Results::Digests(more_blocks),
            )),
        }
    }

    const fn from_load(name: &'static str, kernel: LoadKernel) -> Self {
        Self {
            name,
            computation: Computation::Load(kernel),
        }
    }

    /// Returns the name of the kernel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Runs the kernel and passes each result to `emit`. What `memory` held
    /// before has no effect.
    ///
    /// A kernel takes far longer than one audio block, so it is not for the
    /// audio path.
    pub fn run(self, memory: &mut Memory, emit: &mut dyn FnMut(u32)) {
        self.trace(memory, &mut |event| emit(event.word()));
    }

    /// Runs the kernel like [`run`](Self::run) and says what each word means.
    ///
    /// Only the kernels of `vave-engine` and of [`load`] report blocks and stages,
    /// followed by one result for each block. A count of the instructions between two words then
    /// gives the cost of a stage.
    pub fn trace(self, memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
        match self.computation {
            Computation::Sequencer(compute) => {
                compute(&mut memory.sequencer, &mut |word| emit(Event::Result(word)));
            }
            Computation::Project(compute) => {
                compute(&mut memory.project, &mut |word| emit(Event::Result(word)));
            }
            Computation::Instrument(compute) => compute(memory, emit),
            Computation::Words(_)
            | Computation::Track(_)
            | Computation::Blocks(_)
            | Computation::Load(_) => self.trace_engine(&mut memory.engine(), emit),
        }
    }

    /// Runs the kernel like [`trace`](Self::trace) in the smaller memory, in which the
    /// kernels `sequencer`, `project`, `synthesizer*`, `sampler`, and `waveform` do nothing.
    pub fn trace_engine(self, memory: &mut EngineMemory<'_>, emit: &mut dyn FnMut(Event)) {
        let emit_word = &mut |word| emit(Event::Result(word));
        match self.computation {
            Computation::Words(compute) => compute(emit_word),
            Computation::Track(compute) => {
                const EMPTY: TrackModulation = TrackModulation::new();
                memory.state.track = EMPTY;
                compute(&mut memory.state.track, emit_word);
            }
            Computation::Sequencer(_) | Computation::Project(_) | Computation::Instrument(_) => {}
            Computation::Blocks(kernel) => {
                kernel.emit(memory.empty_line(), emit_word);
            }
            Computation::Load(kernel) => {
                let (load, lines) = memory.full_load();
                kernel.trace(load, lines, emit);
            }
        }
    }

    /// Sets the kernel up in `memory` and hands it to `drive`, which calls it once
    /// for each block.
    ///
    /// A kernel that processes no blocks is not handed on. A kernel of [`load`]
    /// takes whole blocks only and ignores a slice of another length.
    pub fn drive(self, memory: &mut EngineMemory<'_>, drive: &mut dyn FnMut(&mut Process<'_>)) {
        match self.computation {
            Computation::Words(_)
            | Computation::Track(_)
            | Computation::Sequencer(_)
            | Computation::Project(_)
            | Computation::Instrument(_) => {}
            Computation::Blocks(kernel) => {
                kernel.run(memory.empty_line(), drive);
            }
            Computation::Load(kernel) => {
                let (load, lines) = memory.full_load();
                kernel.drive(load, lines, drive);
            }
        }
    }

    /// Returns the kernel for use block by block, or `None` when it does not
    /// process the input of its caller.
    #[must_use]
    pub const fn blocks(self) -> Option<BlockKernel> {
        match self.computation {
            Computation::Words(_)
            | Computation::Track(_)
            | Computation::Sequencer(_)
            | Computation::Project(_)
            | Computation::Load(_)
            | Computation::Instrument(_) => None,
            Computation::Blocks(kernel) => Some(kernel),
        }
    }
}

const ROUNDS: u16 = 1000;

const EDGE_ROUNDS: usize = 64;

fn edge_pair(edges: &[u32; 8], round: usize) -> (u32, u32) {
    (edges[round % 8], edges[round / 8 % 8])
}

fn bits(value: f32) -> u32 {
    if value.is_nan() {
        CANONICAL_NAN
    } else {
        value.to_bits()
    }
}

fn emit_wide(emit: &mut dyn FnMut(u32), value: u64) {
    let bytes = value.to_le_bytes();
    let (words, _) = bytes.as_chunks::<4>();
    for word in words {
        emit(u32::from_le_bytes(*word));
    }
}
