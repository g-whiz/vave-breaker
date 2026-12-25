mod endings;
mod inserts;
pub(crate) mod kit;
pub(crate) mod mixer;
mod plan;
mod sampler;
pub(crate) mod song;
mod waveform;

use core::hint::black_box;

use vave_engine::{
    Recording, SYNTHESIZER, TickBuffer, TrackReport, context::TickContext, overload::TrackPlan,
    sampler::Sampler, synthesizer::Synthesizer,
};
use vave_mod::{
    Amount, CONNECTIONS, Connection, ConnectionIndex, Modulator, ModulatorKind, ModuleDescriptor,
    Norm, PatchChange, Place, SLOTS, Scope, SlotIndex, Source, TrackModulation,
};
use vave_seq::{
    BLOCK_FRAMES, Event as TrackEvent, Frames, Level, LiveNote, MELODIC_EFFECTS, NoteEnd,
    NoteNumber, NoteSource, NoteStart, Pitch, TickIndex, TrackIndex,
};

use crate::{Digest, Event, Kernel, Memory, bits, load::Stage, sequencer};

use song::Share;

pub(crate) use inserts::State as InsertState;

pub(crate) const KERNELS: &[Kernel] = &[
    Kernel::from_state(
        "synthesizer",
        |memory, emit| run(memory, &SET_UP, VOICES, emit),
        (80, 0x66a5_08ee_7618_0a20),
    ),
    Kernel::from_state(
        "synthesizer-unison",
        |memory, emit| run(memory, &SET_UP, 1, emit),
        (80, 0xcacb_6813_4ad3_3821),
    ),
    Kernel::from_state(
        "synthesizer-plain",
        |memory, emit| run(memory, &PLAIN, VOICES, emit),
        (80, 0xbea0_e0c8_2ffd_c6d2),
    ),
    Kernel::from_state(
        "synthesizer-endings",
        endings::run,
        (162, 0x59be_26f8_6357_a471),
    ),
    Kernel::from_state("sampler", sampler::run, (80, 0x41ee_2afe_7949_0813)),
    Kernel::from_state(
        "sampler-plain",
        sampler::run_plain,
        (80, 0x6812_d742_7e21_c93e),
    ),
    Kernel::from_state(
        "sampler-tail",
        sampler::run_tail,
        (80, 0xd1c3_d563_4ac2_bb17),
    ),
    Kernel::from_state(
        "sampler-ending",
        sampler::run_ending,
        (121, 0x624c_e55d_af04_bf3a),
    ),
    Kernel::from_state("inserts", inserts::run, (240, 0x8947_1262_ca1a_cfd6)),
    Kernel::from_state(
        "insert-none",
        |memory, emit| inserts::run_single(memory, &inserts::NONE, emit),
        (20, 0xdb0d_8096_967d_55e2),
    ),
    Kernel::from_state(
        "insert-filter",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_FILTER, emit),
        (20, 0x1690_533f_7bbb_5992),
    ),
    Kernel::from_state(
        "insert-distortion",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_DISTORTION, emit),
        (20, 0x1783_cd03_a489_de0d),
    ),
    Kernel::from_state(
        "insert-eq-at-rest",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_EQ_AT_REST, emit),
        (20, 0xa154_07fb_8c3e_1542),
    ),
    Kernel::from_state(
        "insert-eq",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_EQ, emit),
        (20, 0x60b1_c1fd_d4f5_cad4),
    ),
    Kernel::from_state(
        "insert-compressor",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_COMPRESSOR, emit),
        (20, 0xbcc6_6c0b_48d9_1964),
    ),
    Kernel::from_state(
        "insert-gate",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_GATE, emit),
        (20, 0xdb0d_8096_967d_55e2),
    ),
    Kernel::from_state(
        "insert-ring-modulator",
        |memory, emit| inserts::run_single(memory, &inserts::ONE_RING_MODULATOR, emit),
        (20, 0x926d_f262_e3c4_97b7),
    ),
    Kernel::from_state("waveform", waveform::run, (33, 0x512c_b617_817f_5d56)),
    Kernel::from_state("kit-models", kit::run_models, (82, 0xf58e_b00e_91f2_af52)),
    Kernel::from_state("kit-plain", kit::run_plain, (82, 0xd890_33ef_b290_11b6)),
    Kernel::from_state(
        "kit-recordings",
        kit::run_recordings,
        (82, 0xb10e_13f5_88eb_da61),
    ),
    Kernel::from_state(
        "kit-recordings-4-bit",
        kit::run_four_bit,
        (82, 0x3bae_22c4_00a1_be6e),
    ),
    Kernel::from_state("voice-plan", plan::run, (48, 0xc803_32e8_6609_0b81)),
    Kernel::from_state(
        "voice-plan-quiet",
        plan::run_quiet,
        (48, 0x9fb9_7756_a260_4775),
    ),
    Kernel::from_state("mixer", mixer::run, (336, 0xf94e_a6d4_e79c_6bb3)),
    Kernel::from_state(
        "song-slowest",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Both, emit),
        (80, 0xd2e0_1191_d6bc_bd5e),
    ),
    Kernel::from_state(
        "song-slowest-cpu0",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Cpu0, emit),
        (32, 0xe9eb_70f1_e8b3_1359),
    ),
    Kernel::from_state(
        "song-slowest-cpu1",
        |memory, emit| song::run(memory, &song::SLOWEST, Share::Cpu1, emit),
        (64, 0x3157_1497_0a62_4abe),
    ),
    Kernel::from_state(
        "song-busy",
        |memory, emit| song::run(memory, &song::BUSY, Share::Both, emit),
        (80, 0x3521_3e4b_9445_5a64),
    ),
    Kernel::from_state(
        "song-busy-cpu0",
        |memory, emit| song::run(memory, &song::BUSY, Share::Cpu0, emit),
        (32, 0x8115_ebde_f7d4_7272),
    ),
    Kernel::from_state(
        "song-busy-cpu1",
        |memory, emit| song::run(memory, &song::BUSY, Share::Cpu1, emit),
        (64, 0x16d2_3c33_2fbb_0724),
    ),
    Kernel::from_state(
        "song-load",
        |memory, emit| song::run(memory, &song::LOAD, Share::Both, emit),
        (80, 0x628e_2ede_9179_425f),
    ),
    Kernel::from_state(
        "song-drums",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Both, emit),
        (80, 0xceaf_c9a7_3a78_af89),
    ),
    Kernel::from_state(
        "song-drums-cpu0",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Cpu0, emit),
        (32, 0x982f_d7b3_53d7_4b87),
    ),
    Kernel::from_state(
        "song-drums-cpu1",
        |memory, emit| song::run(memory, &song::DRUMS, Share::Cpu1, emit),
        (64, 0xcc25_f526_586a_7809),
    ),
];

const BLOCKS: u32 = 8;

/// The number of blocks from one chord to the next, as in the full load.
const BLOCKS_PER_CHORD: u32 = 4;

const VOICES: u8 = 4;

/// The number of the parameter that lets one note play all voices.
const UNISON: u8 = 21;
const TICK: usize = vave_dsp::TICK_FRAMES as usize;
const BLOCK: usize = BLOCK_FRAMES as usize;

/// What a kernel sets in the patch of its track.
struct SetUp {
    module: &'static ModuleDescriptor,
    modulators: &'static [(ModulatorKind, Scope)],
    /// The number of connections. They use one slot after another.
    connections: usize,
    /// The parameters with a value for each voice.
    voice_parameters: &'static [u8],
    /// The other parameters that a modulator can move.
    track_parameters: &'static [u8],
    /// Values that differ from the defaults.
    settings: &'static [(u8, Norm)],
}

/// Every slot with a modulator for each voice.
const EVERY_MODULATOR: [(ModulatorKind, Scope); SLOTS] = [
    (ModulatorKind::Lfo, Scope::Voice),
    (ModulatorKind::Envelope, Scope::Voice),
    (ModulatorKind::Steps, Scope::Voice),
    (ModulatorKind::Random, Scope::Voice),
];

/// A pulse beside the saw, and a long glide that settles. The parameters of the track are
/// the times and the sustain level of the envelope, and the time of the glide.
const SET_UP: SetUp = SetUp {
    module: &SYNTHESIZER,
    modulators: &EVERY_MODULATOR,
    connections: CONNECTIONS,
    voice_parameters: &[1, 3, 4, 5, 6, 8, 9, 19, 20],
    track_parameters: &[10, 11, 12, 13, 16],
    settings: &[
        (2, Norm::ONE),
        (16, Norm::HALF),
        (17, Norm::ONE),
        (9, Norm::saturating(12_000)),
    ],
};

/// The chords of a usual patch: an LFO of the track moves the width of the pulse, and an
/// envelope for each voice opens the filter.
const PLAIN: SetUp = SetUp {
    module: &SYNTHESIZER,
    modulators: &[
        (ModulatorKind::Lfo, Scope::Track),
        (ModulatorKind::Envelope, Scope::Voice),
    ],
    connections: 2,
    voice_parameters: &[3, 8],
    track_parameters: &[],
    settings: &[(2, Norm::ONE), (9, Norm::saturating(12_000))],
};

/// An instrument as a track plays it.
trait Instrument {
    const STAGE: Stage;

    fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    );

    fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation);

    fn follow_plan(&mut self, plan: TrackPlan, modulation: &mut TrackModulation);

    fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    );

    fn finish_tick(&mut self, modulation: &mut TrackModulation);
}

impl Instrument for Synthesizer {
    const STAGE: Stage = Stage::Synthesizer;

    fn note_on(&mut self, start: NoteStart, _: &[Recording<'_>], modulation: &mut TrackModulation) {
        self.note_on(start, modulation);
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

/// A track with its song, the instruments, and the block that they render. They are too
/// large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    modulation: TrackModulation,
    sequencer: sequencer::State,
    synthesizer: Option<Synthesizer>,
    sampler: Option<Sampler>,
    block: Block,
}

/// Both channels of a block.
#[derive(Clone, Debug)]
struct Block {
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl Block {
    const SILENT: Self = Self {
        left: [0.0; BLOCK],
        right: [0.0; BLOCK],
    };
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            modulation: TrackModulation::new(),
            sequencer: sequencer::State::new(),
            synthesizer: None,
            sampler: None,
            block: Block::SILENT,
        }
    }
}

/// Plays chords of `notes` notes, or a note in unison if this is 1. Before them comes a
/// block that no event reports, because the first tick of a new patch costs more than any
/// other.
fn run(memory: &mut Memory, kind: &SetUp, notes: u8, emit: &mut dyn FnMut(Event)) {
    let State {
        modulation,
        sequencer,
        synthesizer,
        block,
        ..
    } = memory.start().state;
    set_up(kind, modulation, sequencer);
    if notes == 1
        && let Some(unison) = modulation.patch().parameter(Place::Instrument, UNISON)
    {
        let item = PatchChange::Base(unison, Norm::ONE);
        change(modulation, sequencer, item);
    }
    let synthesizer = create(synthesizer, modulation);
    sequencer.next_block();
    render_block(
        synthesizer,
        &[],
        None,
        block,
        modulation,
        sequencer,
        &mut |_| {},
    );
    for number in 0..BLOCKS {
        if number % BLOCKS_PER_CHORD == 0 {
            play_chord(sequencer, number, notes);
        }
        sequencer.next_block();
        render_block(synthesizer, &[], None, block, modulation, sequencer, emit);
    }
}

/// Makes the synthesizer in its place, because a copy would take more than 2 KiB of the stack.
#[inline(never)]
fn create<'a>(
    synthesizer: &'a mut Option<Synthesizer>,
    modulation: &TrackModulation,
) -> &'a mut Synthesizer {
    let synthesizer = synthesizer.get_or_insert(Synthesizer::EMPTY);
    synthesizer.follow(modulation.patch());
    synthesizer
}

#[inline(never)]
fn set_up(set_up: &SetUp, modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let mut apply = |item| change(modulation, state, item);
    apply(PatchChange::Module(
        Place::NoteEffects,
        Some(&MELODIC_EFFECTS),
    ));
    apply(PatchChange::Module(Place::Instrument, Some(set_up.module)));
    for (slot, (kind, scope)) in SlotIndex::all().zip(set_up.modulators) {
        apply(PatchChange::Slot(slot, Some(Modulator::new(*kind, *scope))));
    }
    for (number, value) in set_up.settings {
        if let Some(parameter) = modulation.patch().parameter(Place::Instrument, *number) {
            change(modulation, state, PatchChange::Base(parameter, *value));
        }
    }
    connect(set_up, modulation, state);
}

fn change(modulation: &mut TrackModulation, state: &mut sequencer::State, change: PatchChange) {
    let result = modulation.apply(black_box(&change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
    let [patch, ..] = &mut state.patches;
    let _is_accepted = patch.apply(&change).is_ok();
}

/// Moves the parameters of `set_up`, with at most 16 connections to those of the voices.
fn connect(set_up: &SetUp, modulation: &mut TrackModulation, state: &mut sequencer::State) {
    let of_voices = set_up.voice_parameters.iter().cycle().take(16);
    let targets = of_voices.chain(set_up.track_parameters.iter().cycle());
    for (place, number) in ConnectionIndex::all().zip(targets).take(set_up.connections) {
        if let Some(target) = modulation.patch().parameter(Place::Instrument, *number)
            && let Some(slot) = SlotIndex::all().nth(usize::from(place.number()) % SLOTS)
            && let Ok(amount) = Amount::new(black_box(1500))
        {
            let connection = Connection::new(Source::Slot(slot), target, amount);
            let item = PatchChange::Connection(place, Some(connection));
            change(modulation, state, item);
        }
    }
}

/// Presses this number of keys at the start of the next block, whose notes take over all
/// voices.
fn play_chord(state: &mut sequencer::State, block: u32, notes: u8) {
    let start = block * u32::from(BLOCK_FRAMES);
    let is_first = block == 0;
    for key in 0..notes {
        let number = NoteNumber::new(if is_first { 45 } else { 57 } + 4 * key);
        if let (Ok(track), Ok(number)) = (TrackIndex::new(0), number) {
            let source = NoteSource::Key(key + if is_first { 0 } else { VOICES });
            let note = LiveNote::new(source, Pitch::Note(number), Level::FULL);
            let arrival = Frames::new(start + u32::from(key));
            let _is_full = state.sequencer.note_on(track, note, arrival).is_err();
        }
    }
}

#[inline(never)]
fn render_block<I: Instrument>(
    instrument: &mut I,
    recordings: &[Recording<'_>],
    plan: Option<TrackPlan>,
    Block { left, right }: &mut Block,
    modulation: &mut TrackModulation,
    state: &sequencer::State,
    emit: &mut dyn FnMut(Event),
) {
    let Ok(track) = TrackIndex::new(0) else {
        return;
    };
    let mut report = TrackReport::new();
    let (lefts, _) = left.as_chunks_mut::<TICK>();
    let (rights, _) = right.as_chunks_mut::<TICK>();
    emit(Event::BlockStart);
    if let Some(plan) = plan {
        instrument.follow_plan(plan, modulation);
        emit(Event::StageEnd(I::STAGE));
    }
    for ((tick, left), right) in TickIndex::all().zip(lefts).zip(rights) {
        for event in state.output.events(track, tick) {
            match event {
                TrackEvent::NoteStart(start) => {
                    instrument.note_on(start, recordings, modulation);
                }
                TrackEvent::NoteEnd(end) => instrument.note_off(end, modulation),
                TrackEvent::Patch(change) => {
                    let _is_accepted = modulation.apply(&change).is_ok();
                }
                TrackEvent::Jump(position) => modulation.set_position(position),
                TrackEvent::ClipStart(start) => modulation.start_clip(start.origin()),
                TrackEvent::Segment(lane, segment) => modulation.set_segment(lane, segment),
            }
        }
        modulation.tick(state.output.position(tick));
        emit(Event::StageEnd(Stage::Modulation));
        let context = TickContext::new(modulation, recordings, 0.0);
        instrument.render(&context, &mut report, left, right);
        instrument.finish_tick(modulation);
        emit(Event::StageEnd(I::STAGE));
    }
    let mut digest = Digest::new();
    for sample in left.iter().chain(&*right) {
        digest.add(bits(*sample));
    }
    emit(Event::Result(digest.value()));
}
