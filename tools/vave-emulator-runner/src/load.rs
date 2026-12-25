use core::{error::Error, fmt};

use vave_kernels::{BLOCK_FRAMES, Event, Kernel, Memory, RESULTS_START, StoreCall, load::Stage};

use crate::{
    RecordError,
    cost::{Cost, Meter},
    machine::power_on,
};

const WORD: usize = 4;

/// The reason why the cost of an image is unknown.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CostError {
    /// The image faulted, or did not end in time.
    Run(RecordError),
    /// The image wrote other words than the kernels of this computer.
    Mismatch {
        /// The name of the kernel of the first word that differs.
        kernel: &'static str,
    },
}

impl fmt::Display for CostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Run(error) => error.fmt(f),
            Self::Mismatch { kernel } => {
                write!(f, "the image does not give the results of {kernel}")
            }
        }
    }
}

impl Error for CostError {}

/// The cost of one block of a kernel, by stage.
#[derive(Clone, Debug, Default)]
pub struct BlockCost {
    stages: Vec<(Stage, Cost)>,
    code_lines: usize,
}

impl BlockCost {
    /// Returns each stage of the block once, in the order of its first end.
    #[must_use]
    pub fn stages(&self) -> &[(Stage, Cost)] {
        &self.stages
    }

    /// Returns the number of cache lines of 64 bytes from which the block ran, which
    /// are the misses of a block that starts without any of its code in the cache.
    #[must_use]
    pub const fn code_lines(&self) -> usize {
        self.code_lines
    }

    /// Returns the cost of all stages.
    #[must_use]
    pub fn total(&self) -> Cost {
        let mut total = Cost::default();
        for (_, cost) in &self.stages {
            total.add(cost);
        }
        total
    }

    fn add(&mut self, stage: Stage, cost: &Cost) {
        match self.stages.iter_mut().find(|(known, _)| *known == stage) {
            Some((_, sum)) => sum.add(cost),
            None => self.stages.push((stage, *cost)),
        }
    }
}

/// What the calls of one function of the project store cost.
#[derive(Clone, Copy, Debug)]
pub struct CallCost {
    kernel: &'static str,
    function: StoreCall,
    calls: usize,
    slowest: Cost,
    total: Cost,
    stack: u32,
}

impl CallCost {
    /// Returns the name of the kernel that makes the calls.
    #[must_use]
    pub const fn kernel(&self) -> &'static str {
        self.kernel
    }

    /// Returns the function.
    #[must_use]
    pub const fn function(&self) -> StoreCall {
        self.function
    }

    /// Returns the number of calls.
    #[must_use]
    pub const fn calls(&self) -> usize {
        self.calls
    }

    /// Returns the cost of the slowest call by the calibrated estimate, which includes
    /// writing the word that ends it.
    #[must_use]
    pub const fn slowest(&self) -> &Cost {
        &self.slowest
    }

    /// Returns the cost of all calls.
    #[must_use]
    pub const fn total(&self) -> &Cost {
        &self.total
    }

    /// Returns the largest number of bytes of stack below the caller, with the frame of
    /// the function and of all that it calls.
    #[must_use]
    pub const fn stack(&self) -> u32 {
        self.stack
    }

    fn add(&mut self, cost: &Cost, stack: u32) {
        self.calls += 1;
        self.total.add(cost);
        self.stack = self.stack.max(stack);
        if cost.calibrated_cycles() > self.slowest.calibrated_cycles() {
            self.slowest = *cost;
        }
    }
}

/// The highest and the lowest stack pointer since the last word.
#[derive(Clone, Copy, Debug)]
struct StackRange {
    highest: u32,
    lowest: u32,
}

impl StackRange {
    const START: Self = Self {
        highest: 0,
        lowest: u32::MAX,
    };

    fn add(&mut self, pointer: u32) {
        self.highest = self.highest.max(pointer);
        self.lowest = self.lowest.min(pointer);
    }

    /// Returns the depth, and starts the next range.
    fn take(&mut self) -> u32 {
        let Self { highest, lowest } = core::mem::replace(self, Self::START);
        highest.saturating_sub(lowest)
    }
}

/// Returns the most calibrated cycles that each stage takes in any block.
///
/// `blocks` holds the stages of each block. The stages come in the order in which they first
/// appear. Apart from rounding, no block takes more than their sum. The largest costs can lie in
/// different blocks, so a block that takes as much need not exist.
pub fn largest_stages<'a>(
    blocks: impl IntoIterator<Item = &'a [(Stage, Cost)]>,
) -> Vec<(Stage, u64)> {
    let mut largest: Vec<(Stage, u64)> = Vec::new();
    for (stage, cost) in blocks.into_iter().flatten() {
        let cycles = cost.calibrated_cycles();
        match largest.iter_mut().find(|(known, _)| known == stage) {
            Some((_, most)) => *most = cycles.max(*most),
            None => largest.push((*stage, cycles)),
        }
    }
    largest
}

/// What the kernels of an image cost.
#[derive(Clone, Debug, Default)]
pub struct ImageCost {
    calls: Vec<CallCost>,
    loads: Vec<(&'static str, Vec<BlockCost>)>,
    kernels: Vec<(&'static str, Vec<Cost>)>,
}

impl ImageCost {
    /// Returns the blocks of each kernel that reports its stages.
    ///
    /// The cost of a stage includes writing the word that ends it.
    #[must_use]
    pub fn loads(&self) -> &[(&'static str, Vec<BlockCost>)] {
        &self.loads
    }

    /// Returns the blocks of each kernel that emits all samples, without the first block.
    ///
    /// The cost of a block includes its input and writing its results. The kernel `empty`
    /// costs only that.
    #[must_use]
    pub fn kernels(&self) -> &[(&'static str, Vec<Cost>)] {
        &self.kernels
    }

    /// Returns the functions of the project store that each kernel calls, in the order of
    /// their first calls.
    #[must_use]
    pub fn calls(&self) -> &[CallCost] {
        &self.calls
    }

    fn add_call(&mut self, kernel: &'static str, function: StoreCall, cost: &Cost, stack: u32) {
        let mut calls = self.calls.iter_mut();
        if let Some(call) = calls.find(|call| call.kernel == kernel && call.function == function) {
            call.add(cost, stack);
        } else {
            self.calls.push(CallCost {
                kernel,
                function,
                calls: 1,
                slowest: *cost,
                total: *cost,
                stack,
            });
        }
    }

    fn add_block(&mut self, kernel: &'static str, cost: Cost) {
        match self.kernels.last_mut() {
            Some((name, blocks)) if *name == kernel => blocks.push(cost),
            _ => self.kernels.push((kernel, vec![cost])),
        }
    }
}

/// Runs `image`, which emits the results of all kernels, one instruction at a time,
/// and returns what they cost.
///
/// # Errors
///
/// Returns a [`CostError`] when the image faults, does not emit all results, or
/// emits others than this computer.
pub fn measure_cost(image: &[u8], limit_ms: u64) -> Result<ImageCost, CostError> {
    let mut events = Vec::new();
    let mut memory = Memory::new();
    for kernel in Kernel::ALL {
        kernel.trace(&mut memory, &mut |event| {
            events.push((kernel.name(), event));
        });
    }

    let mut board = power_on(image);
    let mut meter = Meter::default();
    let mut words_seen = 0;
    let mut start = None;
    let mut costs = ImageCost::default();
    let mut block = Block::default();
    let mut stack = StackRange::START;
    loop {
        let fault = |reason, log: &[u8]| {
            CostError::Run(RecordError::Fault {
                reason,
                log: log.to_vec(),
            })
        };
        if let Err(reason) = board.step(&mut meter) {
            return Err(fault(reason, &board.soc().console));
        }
        if let Some(pointer) = board.main_stack_pointer() {
            stack.add(pointer);
        }
        let soc = board.soc();
        if soc.periph.ms() >= limit_ms {
            return Err(CostError::Run(RecordError::Timeout {
                limit_ms,
                log: soc.console.clone(),
            }));
        }
        let (words, _) = soc.console.as_chunks::<WORD>();
        if words.len() == words_seen {
            continue;
        }
        words_seen = words.len();
        let cost = meter.take();
        let depth = stack.take();
        let Some(first) = start else {
            if words.ends_with(&RESULTS_START.map(u32::to_le_bytes)) {
                start = Some(words_seen);
            }
            continue;
        };
        let Some((kernel, event)) = events.get(words_seen - first - 1).copied() else {
            return Ok(costs);
        };
        if words.last() != Some(&event.word().to_le_bytes()) {
            return Err(CostError::Mismatch { kernel });
        }
        match event {
            Event::BlockStart => {
                meter.forget_code_lines();
                match costs.loads.last_mut() {
                    Some((name, blocks)) if *name == kernel => blocks.push(BlockCost::default()),
                    _ => costs.loads.push((kernel, vec![BlockCost::default()])),
                }
            }
            Event::StageEnd(stage) => {
                if let Some(block) = costs
                    .loads
                    .last_mut()
                    .and_then(|(_, blocks)| blocks.last_mut())
                {
                    block.add(stage, &cost);
                    block.code_lines = meter.code_lines();
                }
            }
            Event::CallEnd(function) => costs.add_call(kernel, function, &cost, depth),
            Event::Result(_) => {
                if let Some(cost) = block.add_word(kernel, &cost)
                    && processes_blocks(kernel)
                {
                    costs.add_block(kernel, cost);
                }
            }
        }
    }
}

/// The words of a block of both channels, as a kernel emits them.
#[derive(Default)]
struct Block {
    kernel: &'static str,
    words: usize,
    cost: Cost,
}

impl Block {
    /// Adds the cost up to a word. Returns that of the whole block at its last word,
    /// except for the first block, which includes the start of the kernel.
    fn add_word(&mut self, kernel: &'static str, cost: &Cost) -> Option<Cost> {
        if self.kernel != kernel {
            *self = Self {
                kernel,
                ..Self::default()
            };
        }
        self.words += 1;
        self.cost.add(cost);
        if !self.words.is_multiple_of(2 * BLOCK_FRAMES) {
            return None;
        }
        let cost = core::mem::take(&mut self.cost);
        (self.words > 2 * BLOCK_FRAMES).then_some(cost)
    }
}

fn processes_blocks(name: &str) -> bool {
    let mut kernels = Kernel::ALL.iter();
    kernels.any(|kernel| kernel.name() == name && kernel.blocks().is_some())
}
