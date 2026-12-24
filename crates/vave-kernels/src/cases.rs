//! What a benchmark runs: each kernel under each condition that its result needs.
//!
//! The image that times the cases and the computer that reads the results share
//! this list, so a number means the same to both when they are built from the same
//! commit. A new kernel gets its cases without a change here, which moves the
//! numbers of the cases behind it.
//!
//! ```
//! use vave_kernels::{Memory, cases::Case, timing::{LEAD_BLOCKS, TIMED_BLOCKS}};
//!
//! let mut memory = Memory::new();
//! let case = Case::all().next().unwrap();
//! let mut blocks = 0;
//! let digest = case.run(&mut memory, &mut |process| {
//!     process();
//!     blocks += 1;
//! });
//! assert_eq!(blocks, LEAD_BLOCKS + TIMED_BLOCKS);
//! assert_eq!(digest, case.run(&mut memory, &mut |process| process()));
//! ```

use crate::{
    BLOCK_FRAMES, Computation, Digest, Kernel, Memory, bits,
    load::Cores,
    record::{Cache, CaseNumber, Core, Input, Mode, OtherCore, Placement},
    timing::{LEAD_BLOCKS, Signal, TIMED_BLOCKS},
};

const CORES: [Core; 2] = [Core::Cpu0, Core::Cpu1];
const PLACEMENTS: [Placement; 2] = [Placement::Flash, Placement::Ram];
const INPUTS: [Input; 3] = [Input::FullScale, Input::Silence, Input::Tail];

/// The states of the caches together with the work of the other core. The first
/// two run with every input, and the others with noise only.
const SURROUNDINGS: [(Cache, OtherCore); 5] = [
    (Cache::Warm, OtherCore::Idle),
    (Cache::Cold, OtherCore::Idle),
    (Cache::HalfCold, OtherCore::Idle),
    (Cache::Cold, OtherCore::FlashReads),
    (Cache::Cold, OtherCore::FullLoad),
];

/// One kernel under one set of conditions.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    number: CaseNumber,
    kernel: Kernel,
    mode: Mode,
}

impl Case {
    /// Returns every case in the order of the numbers, which start at 0.
    ///
    /// Kernels that process no blocks have no case. A kernel that renders a part of
    /// the full load makes its own input, so its input counts as
    /// [`Input::FullScale`].
    ///
    /// While the other core renders its share of the full load, the kernel `load`
    /// stands for the load that both cores share: each core renders its tracks, and
    /// the result is that of one core. The kernels of the modulation use the
    /// memory of the load, so they never run beside it.
    pub fn all() -> impl Iterator<Item = Self> {
        Kernel::ALL
            .into_iter()
            .flat_map(|kernel| modes().map(move |mode| (kernel, mode)))
            .filter(|(kernel, mode)| has_case(*kernel, *mode))
            .zip(0..)
            .filter_map(|((kernel, mode), number)| {
                let number = CaseNumber::new(number).ok()?;
                Some(Self {
                    number,
                    kernel,
                    mode,
                })
            })
    }

    /// Returns the case with this number, or `None` when there is none.
    #[must_use]
    pub fn from_number(number: CaseNumber) -> Option<Self> {
        Self::all().nth(number.number().into())
    }

    /// Returns the number of the case.
    #[must_use]
    pub const fn number(self) -> CaseNumber {
        self.number
    }

    /// Returns the kernel that the case runs.
    #[must_use]
    pub const fn kernel(self) -> Kernel {
        self.kernel
    }

    /// Returns the conditions of the case.
    #[must_use]
    pub const fn mode(self) -> Mode {
        self.mode
    }

    /// Runs all blocks of the case on one core and returns the digest of the output
    /// of the timed blocks.
    ///
    /// `time` is called once for each block, first for the
    /// [`LEAD_BLOCKS`], and has to call the function
    /// that it gets once. That function only processes the block, so its time does
    /// not include the input and the digest. What `memory` held before has no
    /// effect.
    ///
    /// The placement, the caches, and the other core are up to the caller. A run is
    /// not for the audio path.
    pub fn run(self, memory: &mut Memory, time: &mut dyn FnMut(&mut dyn FnMut())) -> u32 {
        let mut digest = Digest::new();
        self.kernel.drive(&mut memory.engine(), &mut |process| {
            let mut signal = Signal::new(self.mode.input());
            let (mut left, mut right) = ([0.0; BLOCK_FRAMES], [0.0; BLOCK_FRAMES]);
            for block in 0..LEAD_BLOCKS + TIMED_BLOCKS {
                signal.fill(&mut left, &mut right);
                time(&mut || process(&mut left, &mut right));
                if block >= LEAD_BLOCKS {
                    for sample in left.iter().chain(&right) {
                        digest.add(bits(*sample));
                    }
                }
            }
        });
        digest.value()
    }
}

fn modes() -> impl Iterator<Item = Mode> {
    CORES.into_iter().flat_map(|core| {
        PLACEMENTS.into_iter().flat_map(move |placement| {
            SURROUNDINGS.into_iter().flat_map(move |(cache, other)| {
                INPUTS
                    .into_iter()
                    .map(move |input| Mode::new(core, placement, input, cache, other))
            })
        })
    })
}

fn has_case(kernel: Kernel, mode: Mode) -> bool {
    let has_noise = mode.input() == Input::FullScale;
    let is_beside_load = mode.other_core() == OtherCore::FullLoad;
    match kernel.computation {
        Computation::Words(_)
        | Computation::Track(_)
        | Computation::Sequencer(_)
        | Computation::Project(_)
        | Computation::Instrument(_) => false,
        Computation::Blocks(_) => {
            has_noise || mode.other_core() == OtherCore::Idle && mode.cache() != Cache::HalfCold
        }
        Computation::Load(load) => {
            has_noise
                && match load.cores() {
                    Cores::Both => true,
                    Cores::Either => !is_beside_load,
                    Cores::Only(core) => !is_beside_load && mode.core() == core,
                }
        }
    }
}
