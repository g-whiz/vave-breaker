use core::fmt::{self, Display};

use vave_engine::overload::{
    Cycles,
    costs::{self, VoiceKind},
};
use vave_kernels::load::Stage;

use crate::{BlockCost, ImageCost, largest_stages};

/// The blocks from one chord or chop to the next in the kernels of the instruments.
const BLOCKS_PER_NOTE: usize = 4;

/// The new notes on each of the two tracks in the blocks of the kernel `voice-plan`.
const NOTES: [u32; 4] = [0, 1, 4, 16];

/// The new notes in these blocks belong to drum kits.
const KIT_BLOCKS: core::ops::Range<usize> = 4..8;

/// A figure of the table beside the estimate for the same part of a block.
#[derive(Clone, Debug)]
pub struct CostFigure {
    name: String,
    table: Cycles,
    estimate: u64,
    /// How far the table may lie above the estimate, in percent.
    margin: u64,
}

impl CostFigure {
    /// Returns whether the table is at most 2% lower than the estimate, and higher by no
    /// more than its margin.
    #[must_use]
    pub const fn is_right(&self) -> bool {
        let table = self.table.number() as u64 * 100;
        table >= self.estimate * 98 && table <= self.estimate * (100 + self.margin)
    }
}

impl Display for CostFigure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.is_right() { "" } else { "  wrong" };
        write!(
            formatter,
            "{:<34} {:>9} {:>9}{mark}",
            self.name,
            self.table.number(),
            self.estimate
        )
    }
}

/// Compares the costs with which the engine plans a block with the estimates of an image,
/// all by the calibrated value.
///
/// The result is empty if a kernel or a stage is missing. The hits are compared as four that
/// sound together, for the kinds that a kernel plays.
#[must_use]
pub fn compare_cost_table(costs: &ImageCost) -> Vec<CostFigure> {
    figures(costs).unwrap_or_default()
}

fn figures(costs: &ImageCost) -> Option<Vec<CostFigure>> {
    let mut figures = instruments(costs)?;
    figures.extend(hits(costs)?);
    figures.extend(effects(costs)?);
    figures.extend(plans(costs)?);
    Some(figures)
}

fn figure(name: impl Into<String>, table: Cycles, estimate: u64) -> CostFigure {
    CostFigure {
        name: name.into(),
        table,
        estimate,
        margin: 10,
    }
}

fn blocks<'a>(costs: &'a ImageCost, kernel: &str) -> Option<&'a [BlockCost]> {
    let mut loads = costs.loads().iter();
    let (_, blocks) = loads.find(|(name, _)| *name == kernel)?;
    Some(blocks)
}

/// Returns the largest cost of a stage in some blocks.
fn largest<'a>(blocks: impl IntoIterator<Item = &'a BlockCost>, stage: Stage) -> Option<u64> {
    let stages = largest_stages(blocks.into_iter().map(BlockCost::stages));
    let (_, cycles) = stages.into_iter().find(|(known, _)| *known == stage)?;
    Some(cycles)
}

/// Returns the blocks in which no note starts.
fn running(blocks: &[BlockCost]) -> impl Iterator<Item = &BlockCost> {
    let blocks = blocks.iter().enumerate();
    blocks
        .filter(|(place, _)| place % BLOCKS_PER_NOTE != 0)
        .map(|(_, block)| block)
}

/// Returns the blocks in which one chop sounds alone. The tail of the one before takes 2
/// blocks from the start of the new one on.
fn after_tails(blocks: &[BlockCost]) -> impl Iterator<Item = &BlockCost> {
    let blocks = blocks.iter().enumerate();
    blocks
        .filter(|(place, _)| place % BLOCKS_PER_NOTE > 1)
        .map(|(_, block)| block)
}

fn instruments(costs: &ImageCost) -> Option<Vec<CostFigure>> {
    let mut figures = Vec::new();
    for (kernel, kind, modulation) in [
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
        let blocks = blocks(costs, kernel)?;
        let of_running = largest(running(blocks), Stage::Modulation)?;
        let of_start = largest(blocks, Stage::Modulation)?.saturating_sub(of_running);
        let voices = 4;
        let start = (largest(blocks, Stage::Synthesizer)? + of_start) / voices;
        let later = largest(running(blocks), Stage::Synthesizer)? / voices;
        figures.push(figure(
            format!("{kernel}, start"),
            kind.cost().start(),
            start,
        ));
        figures.push(figure(
            format!("{kernel}, later"),
            kind.cost().running(),
            later,
        ));
        figures.push(figure(
            format!("{kernel}, modulation"),
            modulation,
            of_running,
        ));
    }

    let plain = blocks(costs, "sampler-plain")?;
    let replacing = plain.get(BLOCKS_PER_NOTE);
    let chop = VoiceKind::PlainChop.cost();
    figures.extend([
        figure(
            "sampler-plain, start",
            chop.start(),
            largest(replacing, Stage::Sampler)?,
        ),
        figure(
            "sampler-plain, later",
            chop.running(),
            largest(after_tails(plain), Stage::Sampler)?,
        ),
        figure(
            "sampler-plain, modulation",
            costs::PLAIN_SAMPLER_MODULATION,
            largest(replacing, Stage::Modulation)?,
        ),
    ]);

    let blocks = blocks(costs, "sampler")?;
    let first = largest(blocks.first(), Stage::Sampler)?;
    let replacing = blocks.get(BLOCKS_PER_NOTE);
    let chop = VoiceKind::Chop.cost();
    figures.extend([
        figure("chop, start", chop.start(), first),
        figure(
            "chop that replaces one, start",
            VoiceKind::ReplacingChop.cost().start(),
            largest(replacing, Stage::Sampler)?,
        ),
        figure(
            "chop, later",
            chop.running(),
            largest(after_tails(blocks), Stage::Sampler)?,
        ),
        figure(
            "sampler, modulation",
            costs::SAMPLER_MODULATION,
            largest(replacing, Stage::Modulation)?,
        ),
    ]);
    Some(figures)
}

fn hits(costs: &ImageCost) -> Option<Vec<CostFigure>> {
    let kits = [
        (
            "kit-models",
            [
                VoiceKind::Cymbal,
                VoiceKind::Snare,
                VoiceKind::Snare,
                VoiceKind::Snare,
            ],
        ),
        ("kit-recordings", [VoiceKind::Recording; 4]),
        ("kit-recordings-4-bit", [VoiceKind::LargeRecording; 4]),
    ];
    let mut figures = Vec::new();
    for (kernel, kinds) in kits {
        let blocks = blocks(costs, kernel)?;
        let sum = |cost: fn(VoiceKind) -> Cycles| {
            kinds.map(cost).into_iter().fold(costs::KIT, Cycles::plus)
        };
        let started = sum(|kind| kind.cost().start());
        let further = [costs::RING_DOWN_FURTHER; 3].into_iter();
        let ends = further.fold(costs::RING_DOWN_FIRST, Cycles::plus);
        let replaced = largest(blocks.get(BLOCKS_PER_NOTE), Stage::Drums)?;
        let running = largest(blocks.get(BLOCKS_PER_NOTE - 1), Stage::Drums)?;
        figures.extend([
            figure(format!("{kernel}, replaced"), started.plus(ends), replaced),
            figure(
                format!("{kernel}, later"),
                sum(|kind| kind.cost().running()),
                running,
            ),
        ]);
    }
    let modulation = largest(blocks(costs, "load-track-drums")?, Stage::Modulation)?;
    figures.push(figure("kit, modulation", costs::KIT_MODULATION, modulation));
    Some(figures)
}

fn effects(costs: &ImageCost) -> Option<Vec<CostFigure>> {
    let mixer = blocks(costs, "mixer")?;
    let track = blocks(costs, "load-track-synthesizer")?;
    let load = blocks(costs, "load")?;
    let tracks = 4;
    let mut inserts = largest(mixer, Stage::Channel)? / tracks;
    for stage in [Stage::Distortion, Stage::Compressor, Stage::Eq] {
        inserts += largest(track, stage)?;
    }
    let mut of_mixer = 0;
    for stage in [Stage::Mix, Stage::Delay, Stage::Reverb, Stage::Limiter] {
        of_mixer += largest(mixer, stage)?;
    }
    for stage in [Stage::MasterEq, Stage::MasterCompressor] {
        of_mixer += largest(load, stage)?;
    }
    Some(vec![
        figure("inserts and channel", costs::INSERTS_AND_CHANNEL, inserts),
        figure("mixer", costs::MIXER, of_mixer),
    ])
}

/// Compares the plans, whose real cost lies well below the table for some instruments.
fn plans(costs: &ImageCost) -> Option<Vec<CostFigure>> {
    let slowest = |blocks: &[BlockCost]| {
        let totals = blocks.iter().map(|block| block.total().calibrated_cycles());
        totals.max()
    };
    let quick = slowest(blocks(costs, "voice-plan-quiet")?)?;
    let mut figures = vec![CostFigure {
        margin: 40,
        ..figure("quick sum of a plan", costs::QUICK_SUM, quick)
    }];
    for (place, block) in blocks(costs, "voice-plan")?.iter().enumerate() {
        let of_track = NOTES[place % NOTES.len()] * costs::DECISION_NOTE.number();
        let mut table = costs::DECISION.number() + 2 * of_track;
        if KIT_BLOCKS.contains(&place) && of_track > 0 {
            table += 2 * (costs::EXACT_SUM.number() + of_track);
        }
        figures.push(CostFigure {
            margin: 60,
            ..figure(
                format!("plan {place} with a cut"),
                Cycles::new(table),
                block.total().calibrated_cycles(),
            )
        });
    }
    Some(figures)
}
