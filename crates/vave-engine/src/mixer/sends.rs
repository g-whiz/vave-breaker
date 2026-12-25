use vave_dsp::{
    SAMPLE_RATE, TICK_FRAMES,
    delay::{Delay, Feedback, Time},
    reverb::{Decay, Reverb},
};
use vave_seq::{BlockOutput, TICKS, TickIndex};

use super::{DELAY_SAMPLES, level::Level, values::Values};
use crate::StereoBlock;

/// The length of each entry of `Delay note` in quarter notes, or 0 for the free time.
const NOTES: [f32; 11] = [
    0.0,
    1.0 / 8.0,
    1.0 / 6.0,
    1.0 / 4.0,
    1.0 / 3.0,
    3.0 / 8.0,
    1.0 / 2.0,
    2.0 / 3.0,
    3.0 / 4.0,
    1.0,
    2.0,
];

/// The change of the time, in frames, below which the delay stays where it is.
const TOLERANCE: f32 = 0.25;

/// The shared delay, with the level of its repeats.
#[derive(Clone, Debug)]
pub struct DelaySend {
    pub(super) values: Values<0, 4>,
    /// The tempo of the last block, which is that of a new sequencer at first.
    quarter_notes_per_frame: f32,
    time: Time,
    effect: Option<Effect<Delay>>,
    output: StereoBlock,
}

/// The shared reverb, with the level of its echoes.
#[derive(Clone, Debug)]
pub struct ReverbSend {
    pub(super) values: Values<4, 2>,
    effect: Option<Effect<Reverb>>,
    output: StereoBlock,
}

#[derive(Clone, Debug)]
struct Effect<Kernel> {
    kernel: Kernel,
    level: Level,
}

impl<Kernel> Effect<Kernel> {
    fn new(kernel: Kernel, level: f32) -> Self {
        Self {
            kernel,
            level: Level::new(level, 1.0),
        }
    }
}

impl DelaySend {
    pub(super) const fn new() -> Self {
        Self {
            values: Values::new(),
            quarter_notes_per_frame: 120.0 / (60.0 * SAMPLE_RATE),
            time: Time::MIN,
            effect: None,
            output: StereoBlock::SILENT,
        }
    }

    /// Replaces the output with the repeats of `input`.
    ///
    /// `events` belongs to the same block. Its positions give the tempo, which the last block
    /// keeps if they do not move. `line` holds zeros before the first block, and the same
    /// memory afterwards. The function is safe to call in the audio path.
    pub fn run(
        &mut self,
        input: &StereoBlock,
        events: &BlockOutput,
        line: &mut [i16; DELAY_SAMPLES],
    ) {
        let [note, seconds, feedback, level] = self.values.get();
        if let Some(tempo) = quarter_notes_per_frame(events) {
            self.quarter_notes_per_frame = tempo;
        }
        let frames = delay_frames(note, seconds, self.quarter_notes_per_frame);
        if (frames - self.time.frames()).abs() > TOLERANCE {
            let frames = frames.clamp(Time::MIN.frames(), Time::MAX.frames());
            self.time = Time::new(frames).unwrap_or(Time::MIN);
        }
        let feedback = feedback.clamp(Feedback::MIN.value(), Feedback::MAX.value());
        let feedback = Feedback::new(feedback).unwrap_or(Feedback::MIN);
        let time = self.time;
        let effect = self
            .effect
            .get_or_insert_with(|| Effect::new(Delay::new(time, feedback), level));
        effect.kernel.set(time, feedback);
        self.output.clone_from(input);
        let StereoBlock { left, right } = &mut self.output;
        effect.kernel.process(left, right, line);
        effect.level.process(level, &[1.0; TICKS], left, right);
    }

    /// Returns the repeats of the last block.
    #[must_use]
    pub const fn output(&self) -> &StereoBlock {
        &self.output
    }
}

impl ReverbSend {
    pub(super) const fn new() -> Self {
        Self {
            values: Values::new(),
            effect: None,
            output: StereoBlock::SILENT,
        }
    }

    /// Replaces the output with the echoes of `input`.
    ///
    /// `line` holds zeros before the first block, and the same memory afterwards. The
    /// function is safe to call in the audio path.
    pub fn run(&mut self, input: &StereoBlock, line: &mut [i16; Reverb::LINE_SAMPLES]) {
        /// Many echoes add up at a long decay, so the return is quieter than the sends.
        const RETURN: f32 = 0.25;
        let [decay, level] = self.values.get();
        let decay = decay.clamp(Decay::MIN.seconds(), Decay::MAX.seconds());
        let decay = Decay::new(decay).unwrap_or(Decay::MIN);
        let level = RETURN * level;
        let effect = self
            .effect
            .get_or_insert_with(|| Effect::new(Reverb::new(decay), level));
        effect.kernel.set(decay);
        self.output.clone_from(input);
        let StereoBlock { left, right } = &mut self.output;
        effect.kernel.process(left, right, line);
        effect.level.process(level, &[1.0; TICKS], left, right);
    }

    /// Returns the echoes of the last block.
    #[must_use]
    pub const fn output(&self) -> &StereoBlock {
        &self.output
    }
}

/// Returns the time of the delay in frames for the entry `note` of the list, or for `seconds`
/// if the entry is the free time. A note that is too long for the line is halved until it
/// fits.
fn delay_frames(note: f32, seconds: f32, quarter_notes_per_frame: f32) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the entry is a small whole number"
    )]
    let length = NOTES.get(note as usize).copied().unwrap_or(0.0);
    if length <= 0.0 {
        return seconds * SAMPLE_RATE;
    }
    let mut frames = (length / quarter_notes_per_frame).min(f32::MAX);
    while frames > Time::MAX.frames() {
        frames *= 0.5;
    }
    frames
}

/// Returns the tempo from the first to the last tick of a block, or `None` if the position
/// does not move.
#[expect(
    clippy::cast_precision_loss,
    reason = "the relative error is far below that of a tempo that can be heard"
)]
fn quarter_notes_per_frame(events: &BlockOutput) -> Option<f32> {
    const FRAMES: f32 = ((TICKS - 1) * TICK_FRAMES as usize) as f32;
    const WHOLE: f32 = 4_294_967_296.0;
    let fraction = |tick| events.position(tick).fraction();
    let first = TickIndex::all().next().map(fraction)?;
    let moved = TickIndex::all().last().map(fraction)?.wrapping_sub(first);
    (moved > 0).then_some(moved as f32 * (1.0 / (WHOLE * FRAMES)))
}
