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

use load::{LoadKernel, Stage};

mod blocks;
pub mod cases;
mod digest;
mod dsp;
mod engine;
mod filters;
mod floats;
mod integers;
pub mod load;
mod memory;
mod modulation;
mod project;
mod random;
pub mod record;
mod sequencer;
pub mod timing;

pub use blocks::{BLOCK_FRAMES, BlockKernel, LINE_SAMPLES, Process};
pub use digest::Digest;
pub use memory::{EngineMemory, Memory};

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

/// A computation whose results must match bit for bit on the device and on
/// the host.
#[derive(Clone, Copy, Debug)]
pub struct Kernel {
    name: &'static str,
    computation: Computation,
    known: (usize, u64),
}

#[derive(Clone, Copy, Debug)]
enum Computation {
    Words(fn(&mut dyn FnMut(u32))),
    Blocks(BlockKernel),
    Load(LoadKernel),
    Stateful(fn(&mut Memory, &mut dyn FnMut(Event))),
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
    /// A function of the project store has returned, which was called right after the
    /// last word.
    CallEnd(StoreCall),
}

/// A function of `vave-project` whose cost and stack a runner measures.
#[expect(
    clippy::exhaustive_enums,
    reason = "a report has to name every function"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreCall {
    /// `Store::scan`, which reads all flash places.
    Scan,
    /// `Store::save`, which compares the project with the flash.
    Save,
    /// `Save::step`, once for each step.
    Step,
    /// `Store::check`, which changes no project.
    Check,
    /// `Store::load`, which includes the check.
    Load,
    /// `Store::delete`.
    Delete,
    /// `Delete::step`, once for each step.
    DeleteStep,
}

impl Event {
    /// Returns the word that stands for the event among the results.
    #[must_use]
    pub const fn word(self) -> u32 {
        match self {
            Self::Result(word) => word,
            Self::BlockStart => u32::MAX,
            Self::StageEnd(stage) => stage as u32,
            Self::CallEnd(call) => call as u32,
        }
    }
}

const GENERAL: &[Kernel] = &[
    Kernel::from_blocks("empty", blocks::empty, (2560, 0xd840_1ec8_80f7_01ba)),
    Kernel::new("ramp", filters::ramp, (1502, 0x4167_e127_c1b0_e748)),
    Kernel::new("biquad", filters::biquad, (3000, 0x3a92_fd4d_0204_8980)),
    Kernel::new("sine", filters::sine_sweep, (1000, 0xa19b_a0a6_80ec_aafc)),
    Kernel::new("exp2", filters::exp2_sweep, (1005, 0x5229_f4da_0149_3070)),
    Kernel::new("tan", filters::tan_sweep, (1005, 0x18f0_1c44_7574_0434)),
    Kernel::new("log2", filters::log2_sweep, (1005, 0x838c_3938_1dfa_9786)),
    Kernel::from_state("modulation", modulation::run, (435, 0x540c_5222_d844_f3c6)),
    Kernel::from_state("sequencer", sequencer::run, (1279, 0xae18_ec96_311b_3193)),
    Kernel::from_state("project", project::run, (107, 0x6288_f559_f9d3_0133)),
    Kernel::from_state(
        "store-usual",
        project::run_usual,
        (56, 0xbd32_6b25_b27f_a6bf),
    ),
    Kernel::from_state(
        "store-largest",
        project::run_largest,
        (123, 0xe844_4a52_b428_542f),
    ),
    Kernel::from_state(
        "store-faults",
        project::run_faults,
        (774, 0x1adc_e53b_ae32_ae67),
    ),
    Kernel::new(
        "saturating",
        integers::saturating,
        (12000, 0x935e_1fa1_7a69_70a6),
    ),
    Kernel::new("wide", integers::wide, (14000, 0x05ca_3db1_5608_cc3d)),
    Kernel::new("float", floats::operations, (16000, 0x35a0_280c_c713_6b5f)),
    Kernel::new(
        "subnormal",
        floats::subnormal,
        (2000, 0x272c_df08_b162_3c52),
    ),
    Kernel::new("nan", floats::nan, (8, 0x013c_e38d_baa1_26b5)),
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
    /// - The kernels of `vave-engine`, each named after a module of that crate: an
    ///   instrument or another part while all its parameters move. A suffix names a
    ///   further setting.
    /// - `insert-*`: One insert in the first of three slots.
    /// - `song-slowest`, `song-busy`: Four tracks with the whole mixer of `vave-engine`,
    ///   with every voice taken over while everything moves, and with a usual patch for each
    ///   instrument. `-cpu0` and `-cpu1` report the share of each core. A stage stands for a
    ///   whole track.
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
    /// - `store-usual`, `store-largest`: A project that a `Store` saves to a flash in
    ///   RAM whose other places are full, checks, and loads. Each call of the store is
    ///   an event.
    /// - `store-faults`: Saves, deletions, checks, and loads with a flash that fails,
    ///   with damaged copies, and with a flash that changes during a load.
    /// - `saturating`: Saturating, wrapping, and checked integer arithmetic.
    /// - `wide`: 64-bit products, quotients, and shifts among 16-bit and 32-bit
    ///   loads.
    /// - `float`: Every `f32` operation and conversion on arbitrary bit patterns.
    /// - `subnormal`: A decay through the subnormal numbers.
    /// - `nan`: Operations that make or meet a NaN, and the size of the smaller
    ///   and the larger zero, whose sign Rust does not define.
    pub const ALL: [Self; COUNT] = all();

    const fn new(
        name: &'static str,
        compute: fn(&mut dyn FnMut(u32)),
        known: (usize, u64),
    ) -> Self {
        Self {
            name,
            computation: Computation::Words(compute),
            known,
        }
    }

    const fn from_state(
        name: &'static str,
        compute: fn(&mut Memory, &mut dyn FnMut(Event)),
        known: (usize, u64),
    ) -> Self {
        Self {
            name,
            computation: Computation::Stateful(compute),
            known,
        }
    }

    const fn from_blocks(name: &'static str, set_up: blocks::SetUp, known: (usize, u64)) -> Self {
        Self {
            name,
            computation: Computation::Blocks(BlockKernel::new(set_up, blocks::Results::Samples)),
            known,
        }
    }

    /// Emits one digest for each block, of which `more_blocks` come before the usual
    /// ones.
    const fn from_long_blocks(
        name: &'static str,
        set_up: blocks::SetUp,
        more_blocks: u8,
        known: (usize, u64),
    ) -> Self {
        Self {
            name,
            computation: Computation::Blocks(BlockKernel::new(
                set_up,
                blocks::Results::Digests(more_blocks),
            )),
            known,
        }
    }

    const fn from_load(name: &'static str, kernel: LoadKernel, known: (usize, u64)) -> Self {
        Self {
            name,
            computation: Computation::Load(kernel),
            known,
        }
    }

    /// Returns the name of the kernel.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// Returns the number of results and their digest, which is the FNV-1a hash of 64 bits
    /// over the bytes of the results in little-endian order.
    ///
    /// They stand beside the kernel so that a new one is a single entry in one list.
    #[must_use]
    pub const fn known_results(self) -> (usize, u64) {
        self.known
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
    /// followed by one result for each block, and only those of the project store
    /// report calls. A count of the instructions between two words then
    /// gives the cost of a stage.
    pub fn trace(self, memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
        match self.computation {
            Computation::Stateful(compute) => compute(memory, emit),
            Computation::Words(_) | Computation::Blocks(_) | Computation::Load(_) => {
                self.trace_engine(&mut memory.engine(), emit);
            }
        }
    }

    /// Runs the kernel like [`trace`](Self::trace) in the smaller memory. It holds
    /// no state but that of [`load`], so a kernel that needs another one does nothing.
    pub fn trace_engine(self, memory: &mut EngineMemory<'_>, emit: &mut dyn FnMut(Event)) {
        let emit_word = &mut |word| emit(Event::Result(word));
        match self.computation {
            Computation::Words(compute) => compute(emit_word),
            Computation::Stateful(_) => {}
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
            Computation::Words(_) | Computation::Stateful(_) => {}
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
            Computation::Words(_) | Computation::Load(_) | Computation::Stateful(_) => None,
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
