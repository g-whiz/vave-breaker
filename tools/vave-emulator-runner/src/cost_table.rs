use core::{
    error::Error,
    fmt::{self, Display},
};

use vave_engine::overload::{
    Cycles,
    costs::{self, InsertKind, VoiceKind},
};
use vave_kernels::load::Stage;

use crate::ImageCost;

/// The blocks from one chord or chop to the next in the kernels of the instruments.
const BLOCKS_PER_NOTE: usize = 4;

/// The new notes on each of the two tracks in the blocks of the kernel `voice-plan`.
const NOTES: [u32; 4] = [0, 1, 4, 16];

/// The new notes in these blocks belong to drum kits.
const KIT_BLOCKS: core::ops::Range<usize> = 4..8;

/// What the level, the pan, and the settings of a hit take beside its model: a quarter of the
/// difference between the hits of the kernel `kit-models` and the kernels of their models.
const HIT_WITHOUT_MODEL: u64 = 9500;

/// How far the table may lie above an estimate, in percent.
const MARGIN: u64 = 10;

/// The same for what is much smaller than a voice. These figures cover the dearest case, and
/// the kernels do not play it.
const SMALL_MARGIN: u64 = 80;

/// How far the table may lie below an estimate, in percent.
const SHORTFALL: u64 = 2;

/// What the stages of each block of a kernel take, in calibrated cycles.
#[expect(
    clippy::exhaustive_structs,
    reason = "a test makes up the costs of a kernel"
)]
#[derive(Clone, Debug)]
pub struct KernelCycles {
    /// The name of the kernel.
    pub name: &'static str,
    /// The stages of each block. A kernel without stages has one, [`Stage::Drums`].
    pub blocks: Vec<Vec<(Stage, u64)>>,
}

impl ImageCost {
    /// Returns the calibrated cycles of every kernel.
    #[must_use]
    pub fn cycles(&self) -> Vec<KernelCycles> {
        let loads = self.loads().iter().map(|(name, blocks)| {
            let stages = blocks.iter().map(|block| {
                let stages = block.stages().iter();
                stages
                    .map(|(stage, cost)| (*stage, cost.calibrated_cycles()))
                    .collect()
            });
            KernelCycles {
                name,
                blocks: stages.collect(),
            }
        });
        let kernels = self.kernels().iter().map(|(name, blocks)| {
            let blocks = blocks.iter();
            KernelCycles {
                name,
                blocks: blocks
                    .map(|cost| vec![(Stage::Drums, cost.calibrated_cycles())])
                    .collect(),
            }
        });
        loads.chain(kernels).collect()
    }
}

/// The reason why the table of costs cannot be compared.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostTableError {
    /// The image does not hold this kernel.
    Kernel(&'static str),
    /// The kernel has no such block, or this stage is missing in it.
    Stage(&'static str, Stage),
}

impl Display for CostTableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kernel(name) => write!(formatter, "the image has no kernel {name}"),
            Self::Stage(name, stage) => {
                write!(formatter, "a block of {name} lacks the stage {stage:?}")
            }
        }
    }
}

impl Error for CostTableError {}

/// A figure of the table beside the estimate for the same part of a block.
#[derive(Clone, Debug)]
pub struct CostFigure {
    name: String,
    table: u64,
    estimate: u64,
    margin: u64,
}

impl CostFigure {
    /// Returns the name of the part.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns whether the table lies within the range that the estimate allows.
    #[must_use]
    pub const fn is_right(&self) -> bool {
        self.lowest() <= self.table && self.table <= self.highest()
    }

    const fn lowest(&self) -> u64 {
        (self.estimate * (100 - SHORTFALL)).div_ceil(100)
    }

    const fn highest(&self) -> u64 {
        self.estimate * (100 + self.margin) / 100
    }
}

impl Display for CostFigure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (lowest, highest) = (self.lowest(), self.highest());
        let mark = if self.table < lowest {
            "  too low"
        } else if self.table > highest {
            "  too high"
        } else {
            ""
        };
        write!(
            formatter,
            "{:<36} {:>7} {:>8}  {lowest:>7} to {highest:>7}{mark}",
            self.name, self.table, self.estimate
        )
    }
}

/// Compares the costs with which the engine plans a block with those that kernels take.
///
/// The figures for a drum hit with a tone alone or with noise have no kernel, so nothing
/// compares them. A sampler uses the figures for the ring-down of a synthesizer. The chop of
/// its kernel has no low part, so its end costs less, and the comparison leaves it out.
///
/// # Errors
///
/// Returns a [`CostTableError`] if a kernel or a stage is missing.
pub fn compare_cost_table(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let mut figures = instruments(kernels)?;
    figures.push(tail(kernels)?);
    figures.extend(ring_downs(kernels)?);
    figures.extend(kits(kernels)?);
    figures.extend(single_hits(kernels)?);
    figures.extend(inserts(kernels)?);
    figures.push(mixer(kernels)?);
    figures.extend(plans(kernels)?);
    Ok(figures)
}

fn figure(name: impl Into<String>, table: Cycles, estimate: u64) -> CostFigure {
    CostFigure {
        name: name.into(),
        table: table.number().into(),
        estimate,
        margin: MARGIN,
    }
}

fn small_figure(name: impl Into<String>, table: Cycles, estimate: u64) -> CostFigure {
    CostFigure {
        margin: SMALL_MARGIN,
        ..figure(name, table, estimate)
    }
}

fn find<'a>(
    kernels: &'a [KernelCycles],
    name: &'static str,
) -> Result<&'a KernelCycles, CostTableError> {
    let mut kernels = kernels.iter();
    kernels
        .find(|kernel| kernel.name == name)
        .ok_or(CostTableError::Kernel(name))
}

impl KernelCycles {
    /// Returns the largest cost of a stage in the blocks whose places `is_chosen` names.
    fn largest(
        &self,
        stage: Stage,
        is_chosen: impl Fn(usize) -> bool,
    ) -> Result<u64, CostTableError> {
        let blocks = self.blocks.iter().enumerate();
        let blocks = blocks.filter(|(place, _)| is_chosen(*place));
        let stages = blocks.flat_map(|(_, stages)| stages);
        stages
            .filter(|(known, _)| *known == stage)
            .map(|(_, cycles)| *cycles)
            .max()
            .ok_or(CostTableError::Stage(self.name, stage))
    }

    /// Returns what a stage takes in one block, in which it can come more than once.
    fn of_block(&self, stage: Stage, place: usize) -> Result<u64, CostTableError> {
        let stages = self.blocks.get(place).into_iter().flatten();
        let costs = stages.filter(|(known, _)| *known == stage);
        let costs: Vec<u64> = costs.map(|(_, cycles)| *cycles).collect();
        if costs.is_empty() {
            return Err(CostTableError::Stage(self.name, stage));
        }
        Ok(costs.iter().sum())
    }

    fn total(&self, place: usize) -> u64 {
        let stages = self.blocks.get(place).into_iter().flatten();
        stages.map(|(_, cycles)| cycles).sum()
    }
}

const fn any(_: usize) -> bool {
    true
}

/// Returns whether no note starts in the block.
const fn is_running(place: usize) -> bool {
    !place.is_multiple_of(BLOCKS_PER_NOTE)
}

/// Returns whether one chop sounds alone. The tail of the one before takes 2 blocks from the
/// start of the new one on.
const fn is_after_tail(place: usize) -> bool {
    place % BLOCKS_PER_NOTE > 1
}

/// Returns whether the block is the first one in which notes replace others.
const fn is_replacing(place: usize) -> bool {
    place == BLOCKS_PER_NOTE
}

const fn is_first(place: usize) -> bool {
    place == 0
}

fn instruments(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let mut figures = Vec::new();
    for (name, kind, modulation) in [
        (
            "synthesizer",
            VoiceKind::Synthesizer,
            costs::SYNTHESIZER_MODULATION,
        ),
        (
            "synthesizer-plain",
            VoiceKind::PlainSynthesizer,
            costs::PLAIN_SYNTHESIZER_MODULATION,
        ),
    ] {
        let kernel = find(kernels, name)?;
        let of_running = kernel.largest(Stage::Modulation, is_running)?;
        let of_start = kernel
            .largest(Stage::Modulation, any)?
            .saturating_sub(of_running);
        let voices = 4;
        let start = (kernel.largest(Stage::Synthesizer, any)? + of_start) / voices;
        let later = kernel.largest(Stage::Synthesizer, is_running)? / voices;
        figures.extend([
            figure(format!("{name}, start"), kind.cost().start(), start),
            figure(format!("{name}, later"), kind.cost().running(), later),
            figure(format!("{name}, modulation"), modulation, of_running),
        ]);
    }
    for (name, name_of_replaced, kind, modulation) in [
        (
            "sampler",
            "sampler-tail",
            VoiceKind::ReplacingChop,
            costs::SAMPLER_MODULATION,
        ),
        (
            "sampler-plain",
            "sampler-plain",
            VoiceKind::PlainChop,
            costs::PLAIN_SAMPLER_MODULATION,
        ),
    ] {
        let kernel = find(kernels, name)?;
        let start = find(kernels, name_of_replaced)?.largest(Stage::Sampler, is_replacing)?;
        let later = kernel.largest(Stage::Sampler, is_after_tail)?;
        let of_modulation = kernel.largest(Stage::Modulation, is_replacing)?;
        figures.extend([
            figure(
                format!("{name_of_replaced}, replaced"),
                kind.cost().start(),
                start,
            ),
            figure(format!("{name}, later"), kind.cost().running(), later),
            figure(format!("{name}, modulation"), modulation, of_modulation),
        ]);
    }
    let first = find(kernels, "sampler")?.largest(Stage::Sampler, is_first)?;
    let chop = VoiceKind::Chop.cost();
    figures.push(figure("sampler, start", chop.start(), first));
    Ok(figures)
}

/// Compares what the tail of a replaced chop adds to the chop after it. In the second block of
/// that chop, the tail sounds in all ticks, and in the third one in none.
fn tail(kernels: &[KernelCycles]) -> Result<CostFigure, CostTableError> {
    let kernel = find(kernels, "sampler-tail")?;
    let block = |after| kernel.of_block(Stage::Sampler, BLOCKS_PER_NOTE + after);
    let estimate = block(1)?.saturating_sub(block(2)?);
    Ok(figure("sampler-tail", costs::TAIL, estimate))
}

/// Compares what the end of voices costs by the differences between blocks, because the other
/// voices sound on. The kernel ends one voice, and then two others while that one rings down.
fn ring_downs(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let kernel = find(kernels, "synthesizer-endings")?;
    let block = |place| kernel.of_block(Stage::Synthesizer, place);
    let later = block(5)?.saturating_sub(block(15)?);
    let first = block(2)?.saturating_sub(block(3)?) + later;
    let two = block(4)?.saturating_sub(block(5)?);
    let table_of_two = costs::RING_DOWN_FIRST
        .minus(costs::RING_DOWN_LATER)
        .plus(costs::RING_DOWN_FURTHER);
    Ok(vec![
        figure("ring-down, end of a voice", costs::RING_DOWN_FIRST, first),
        small_figure("ring-down, two further ends", table_of_two, two),
        small_figure("ring-down, later block", costs::RING_DOWN_LATER, later),
    ])
}

fn kits(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    use VoiceKind::{Cymbal, LargeRecording, PlainCymbal, PlainSnare, Recording, Snare};
    let mut figures = Vec::new();
    for (name, kinds) in [
        ("kit-models", [Cymbal, Snare, Snare, Snare]),
        (
            "kit-plain",
            [PlainCymbal, PlainSnare, PlainSnare, PlainSnare],
        ),
        ("kit-recordings", [Recording; 4]),
        ("kit-recordings-4-bit", [LargeRecording; 4]),
    ] {
        let kernel = find(kernels, name)?;
        let sum = |cost: fn(VoiceKind) -> Cycles| {
            kinds.map(cost).into_iter().fold(costs::KIT, Cycles::plus)
        };
        let start = kernel.largest(Stage::Drums, is_first)?;
        let later = kernel.largest(Stage::Drums, |place| place == BLOCKS_PER_NOTE - 1)?;
        let replaced = kernel.largest(Stage::Drums, is_replacing)?;
        let further = [costs::KIT_RING_DOWN_FURTHER; 3].into_iter();
        let ends = further.fold(costs::KIT_RING_DOWN_FIRST, Cycles::plus);
        figures.extend([
            figure(
                format!("{name}, start"),
                sum(|kind| kind.cost().start()),
                start,
            ),
            figure(
                format!("{name}, later"),
                sum(|kind| kind.cost().running()),
                later,
            ),
            small_figure(
                format!("{name}, ring-down of 4 hits"),
                ends,
                replaced.saturating_sub(start),
            ),
        ]);
    }
    for (name, modulation) in [
        ("load-track-drums", costs::KIT_MODULATION),
        ("kit-plain", costs::PLAIN_KIT_MODULATION),
    ] {
        let estimate = find(kernels, name)?.largest(Stage::Modulation, any)?;
        figures.push(figure(format!("{name}, modulation"), modulation, estimate));
    }
    Ok(figures)
}

fn single_hits(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let slowest = |name| find(kernels, name)?.largest(Stage::Drums, any);
    let oscillators = slowest("hit-oscillators")?;
    let models = [
        ("hit-kick-moving", VoiceKind::Kick, 0),
        ("hit-snare-moving", VoiceKind::Snare, 0),
        ("hit-hat-moving", VoiceKind::Hat, oscillators),
        ("hit-cymbal-moving", VoiceKind::Cymbal, oscillators),
        ("hit-clap-moving", VoiceKind::Clap, 0),
    ];
    let figures = models.into_iter().map(|(name, kind, shared)| {
        let estimate = slowest(name)? + shared + HIT_WITHOUT_MODEL;
        Ok(figure(name, kind.cost().running(), estimate))
    });
    figures.collect()
}

/// Compares the inserts without what three empty slots take, which belongs to the channel.
fn inserts(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let slots = |name| find(kernels, name)?.largest(Stage::Distortion, any);
    let empty = slots("insert-none")?;
    let tracks = 4;
    let channel = find(kernels, "mixer")?.largest(Stage::Channel, any)? / tracks;
    let mut figures = vec![figure("channel", costs::CHANNEL, channel + empty)];
    for (name, kind) in [
        ("insert-filter", InsertKind::Filter),
        ("insert-distortion", InsertKind::Distortion),
        ("insert-eq-at-rest", InsertKind::EqAtRest),
        ("insert-eq", InsertKind::Eq),
        ("insert-compressor", InsertKind::Compressor),
        ("insert-gate", InsertKind::Gate),
        ("insert-ring-modulator", InsertKind::RingModulator),
    ] {
        let estimate = slots(name)?.saturating_sub(empty);
        figures.push(figure(name, kind.cost(), estimate));
    }
    Ok(figures)
}

fn mixer(kernels: &[KernelCycles]) -> Result<CostFigure, CostTableError> {
    let mixer = find(kernels, "mixer")?;
    let load = find(kernels, "load")?;
    let mut estimate = 0;
    for stage in [Stage::Mix, Stage::Delay, Stage::Reverb, Stage::Limiter] {
        estimate += mixer.largest(stage, any)?;
    }
    for stage in [Stage::MasterEq, Stage::MasterCompressor] {
        estimate += load.largest(stage, any)?;
    }
    Ok(figure("mixer", costs::MIXER, estimate))
}

/// Compares the plans, whose real cost lies well below the table for some instruments.
fn plans(kernels: &[KernelCycles]) -> Result<Vec<CostFigure>, CostTableError> {
    let quiet = find(kernels, "voice-plan-quiet")?;
    let quick = (0..quiet.blocks.len()).map(|place| quiet.total(place));
    let quick = quick.max().unwrap_or(0);
    let mut figures = vec![small_figure("quick sum of a plan", costs::QUICK_SUM, quick)];
    let cuts = find(kernels, "voice-plan")?;
    for place in 0..cuts.blocks.len() {
        let of_track = NOTES[place % NOTES.len()] * costs::DECISION_NOTE.number();
        let mut table = costs::DECISION.number() + 2 * of_track;
        if KIT_BLOCKS.contains(&place) && of_track > 0 {
            table += 2 * (costs::EXACT_SUM.number() + of_track);
        }
        let name = format!("plan {place} with a cut");
        figures.push(small_figure(name, Cycles::new(table), cuts.total(place)));
    }
    Ok(figures)
}
