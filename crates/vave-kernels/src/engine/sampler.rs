use core::hint::black_box;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport, chops::Chop, context::TickContext,
    sampler::Sampler, voices::Placement,
};
use vave_mod::{CONNECTIONS, ModulatorKind, Scope, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, Frames, Level, LiveNote, NoteEnd, NoteNumber, NoteSource, NoteStart, Pitch,
    TrackIndex,
};

use super::{BLOCKS, EVERY_MODULATOR, Instrument, SetUp, State, render_block, set_up};
use crate::{Event, Memory, dsp::THREE_BIT_SAMPLES, load::Stage, sequencer};

/// The number of blocks from one chop to the next.
const BLOCKS_PER_CHOP: u32 = 4;

const SAMPLES: u32 = 4040;

const NUMBER: u8 = 15;

/// The chop starts 504 samples after the start of a block of the format, which the decoder
/// has to pass first. It lasts 600 frames at the largest speed, so it is in its last fade
/// when the next note replaces it after 512.
const START: u32 = 1009;
const END: u32 = START + 600 * 4;

const SET_UP: SetUp = SetUp {
    module: &SAMPLER,
    modulators: &EVERY_MODULATOR,
    connections: CONNECTIONS,
    voice_parameters: &[1, 4, 5],
    track_parameters: &[2, 3],
    settings: &[],
};

/// A usual patch: an LFO of the track moves the pan, and an envelope for each chop its level.
const PLAIN: SetUp = SetUp {
    module: &SAMPLER,
    modulators: &[
        (ModulatorKind::Lfo, Scope::Track),
        (ModulatorKind::Envelope, Scope::Voice),
    ],
    connections: 2,
    voice_parameters: &[5, 4],
    track_parameters: &[],
    settings: &[],
};

impl Instrument for Sampler {
    const STAGE: Stage = Stage::Sampler;

    fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) {
        let placement = self.note_on(start, recordings, modulation);
        debug_assert!(
            matches!(placement, Placement::Started { .. }),
            "the chop gave {placement:?}"
        );
    }

    fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        self.note_off(end, modulation);
    }

    fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        self.render(context, report, left, right);
    }

    fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        self.finish_tick(modulation);
    }
}

/// Plays a recording whose rate asks for more than the largest speed, so that the decoder
/// stays at that speed while the pitch moves.
pub(super) fn run(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    play(memory, &SET_UP, 8.0 * SAMPLE_RATE, emit);
}

/// Plays the chops of a usual patch at their original speed.
pub(super) fn run_plain(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    play(memory, &PLAIN, SAMPLE_RATE, emit);
}

fn play(memory: &mut Memory, kind: &SetUp, sample_rate: f32, emit: &mut dyn FnMut(Event)) {
    let recording = Recording::new(
        SampleFormat::ThreeBit,
        black_box(&THREE_BIT_SAMPLES),
        sample_rate,
        SAMPLES,
        1,
    );
    let Ok(recording) = recording else {
        return;
    };
    let recordings = [recording];
    let State {
        modulation,
        sequencer,
        sampler,
        block,
        ..
    } = memory.start().state;
    set_up(kind, modulation, sequencer);
    let sampler = create(sampler, modulation);
    let chop = Chop::new(0, START, END);
    if sampler.chops_mut().set(NUMBER, chop.ok()).is_err() {
        return;
    }
    for number in 0..BLOCKS {
        if number % BLOCKS_PER_CHOP == 0 {
            play_chop(sequencer, number);
        }
        sequencer.next_block();
        render_block(sampler, &recordings, block, modulation, sequencer, emit);
    }
}

/// Makes the sampler in a function of its own, so that its copy on the stack is gone
/// before a block is rendered.
#[inline(never)]
fn create<'a>(sampler: &'a mut Option<Sampler>, modulation: &TrackModulation) -> &'a mut Sampler {
    sampler.insert(Sampler::new(modulation.patch()))
}

/// Presses a key at the start of the next block, whose chop replaces the sounding one.
fn play_chop(state: &mut sequencer::State, block: u32) {
    let start = (block * u32::from(BLOCK_FRAMES)).wrapping_sub(BLOCK_FRAMES.into());
    if let (Ok(track), Ok(number)) = (TrackIndex::new(0), NoteNumber::new(NUMBER)) {
        let source = NoteSource::Key(u8::from(block != 0));
        let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
        let _is_full = state
            .sequencer
            .note_on(track, note, Frames::new(start))
            .is_err();
    }
}
