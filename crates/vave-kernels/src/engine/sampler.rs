use core::hint::black_box;

use vave_dsp::SAMPLE_RATE;
use vave_engine::{
    Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport,
    chops::Chop,
    context::TickContext,
    overload::{Cycles, TrackPlan},
    sampler::Sampler,
    voices::Placement,
};
use vave_mod::{CONNECTIONS, ModulatorKind, Scope, TrackModulation};
use vave_seq::{
    BLOCK_FRAMES, Frames, Level, LiveNote, NoteEnd, NoteNumber, NoteSource, NoteStart, Pitch,
    TrackIndex,
};

use super::{
    BLOCKS, EVERY_MODULATOR, Instrument, SetUp, State, endings::ending_all_but, render_block,
    set_up,
};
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

/// The same for a chop that lasts longer than the tail after it is replaced.
const LONG_START: u32 = 504;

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

    fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation) {
        self.follow_plan(plan, modulation);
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
    play(memory, &FAST, emit);
}

/// Plays longer chops, whose tails last for the whole length of the fade.
pub(super) fn run_tail(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        chop: (LONG_START, SAMPLES),
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays the first chop alone, which a plan ends in the second block. The ring-down is over
/// before the last block.
pub(super) fn run_ending(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        blocks: 12,
        ending: Some(1),
        ..FAST
    };
    play(memory, &song, emit);
}

/// Plays the chops of a usual patch at their original speed.
pub(super) fn run_plain(memory: &mut Memory, emit: &mut dyn FnMut(Event)) {
    let song = Song {
        set_up: &PLAIN,
        sample_rate: SAMPLE_RATE,
        ..FAST
    };
    play(memory, &song, emit);
}

/// Chops in every fourth block, until a plan ends one.
struct Song {
    set_up: &'static SetUp,
    sample_rate: f32,
    /// The first sample of each chop, and the end.
    chop: (u32, u32),
    blocks: u32,
    /// The block at whose start a plan ends the chop. No other one follows.
    ending: Option<u32>,
}

const FAST: Song = Song {
    set_up: &SET_UP,
    sample_rate: 8.0 * SAMPLE_RATE,
    chop: (START, END),
    blocks: BLOCKS,
    ending: None,
};

fn play(memory: &mut Memory, song: &Song, emit: &mut dyn FnMut(Event)) {
    let recording = Recording::new(
        SampleFormat::ThreeBit,
        black_box(&THREE_BIT_SAMPLES),
        song.sample_rate,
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
    set_up(song.set_up, modulation, sequencer);
    let sampler = create(sampler, modulation);
    let (start, end) = song.chop;
    let chop = Chop::new(0, start, end);
    if sampler.chops_mut().set(NUMBER, chop.ok()).is_err() {
        return;
    }
    for number in 0..song.blocks {
        if number % BLOCKS_PER_CHOP == 0 && song.ending.is_none_or(|ending| number < ending) {
            play_chop(sequencer, number);
        }
        let is_last = song.ending == Some(number);
        let plan = is_last.then(|| ending_all_but(0, sampler.voice_loads(Cycles::new(30_000))));
        sequencer.next_block();
        render_block(
            sampler,
            &recordings,
            plan,
            block,
            modulation,
            sequencer,
            emit,
        );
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
