use core::hint::black_box;

use vave_dsp::{
    SAMPLE_RATE,
    drums::metal::{LOOP_SAMPLES, Loops},
};
use vave_engine::{
    CHANNEL, DISTORTION, Engine, FILTER, Fault, KIT, Recording, SAMPLER, SYNTHESIZER, SampleFormat,
    StereoBlock, Track, TrackInput,
    chops::{Chop, Chops},
    kit::model_descriptor,
    mixer::{DELAY_SAMPLES, Mixer, MixerChange, Performance},
};
use vave_mod::{
    Amount, Connection, ConnectionIndex, InsertIndex, Modulator, ModulatorKind, ModuleDescriptor,
    Norm, Patch, PatchChange, Place, SLOTS, Scope, SlotIndex, Source,
};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, Event as TrackEvent, Frames, Level, LiveNote, NoteNumber,
    NoteSource, Pitch, TRACKS, TickIndex, TrackIndex,
};

use super::{
    BLOCKS, EVERY_MODULATOR, VOICES,
    kit::{CYMBAL, SNARE, SOUNDS},
};
use crate::{
    Digest, Event, LINE_SAMPLES, Memory, bits, dsp::THREE_BIT_SAMPLES, load::Stage, memory::Lent,
    sequencer,
};

/// The number of tracks that CPU0 renders, which are the first ones.
const CPU0_TRACKS: usize = 2;

const SAMPLES: u32 = 4040;

/// The distance of a moved parameter from the ends of its range.
const ROOM: u16 = 3000;

/// The number of the first parameter of the mixer that is a switch.
const MUTES: u8 = 8;

/// A song that starts notes on all tracks at once, every few blocks.
pub(super) struct Song {
    tracks: [&'static Sound; TRACKS],
    /// The numbers of the notes that start together, first and every other time.
    drums: [&'static [u8]; 2],
    /// The level of every note.
    level: u8,
    /// Whether the levels and the times of the mixer move in each block.
    moves_mixer: bool,
    /// The track whose whole patch is loaded in the block of the second beat.
    loaded: Option<usize>,
}

/// What a track plays.
struct Sound {
    module: &'static ModuleDescriptor,
    modulators: &'static [(ModulatorKind, Scope)],
    settings: &'static [(u8, Norm)],
    /// What the modulators move, one after another.
    moved: &'static [(Part, u8)],
}

#[derive(Clone, Copy)]
enum Part {
    Instrument,
    Insert(u8),
    Channel,
}

/// A pulse beside the saw, a resonance, and a long glide that settles.
const SYNTHESIZER_SETTINGS: &[(u8, Norm)] = &[
    (2, Norm::ONE),
    (16, Norm::HALF),
    (17, Norm::ONE),
    (9, Norm::saturating(12_000)),
];

/// Every parameter that a modulator can move on the inserts and the channel.
macro_rules! moved {
    ($($number:literal)*) => {
        &[
            $((Part::Instrument, $number),)*
            (Part::Insert(0), 1),
            (Part::Insert(0), 2),
            (Part::Insert(1), 2),
            (Part::Insert(1), 3),
            (Part::Insert(2), 1),
            (Part::Insert(2), 2),
            (Part::Channel, 4),
            (Part::Channel, 5),
            (Part::Channel, 6),
            (Part::Channel, 7),
        ]
    };
}

/// Every parameter of the synthesizer that a modulator can move.
const FULL_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &EVERY_MODULATOR,
    settings: SYNTHESIZER_SETTINGS,
    moved: moved![1 3 4 5 6 8 9 19 20 1 3 4 5 6 8 9 10 11 12 13 16 22],
};

/// The brightness, the levels, the frequency, and the decay of each hit.
const FULL_KIT: Sound = Sound {
    module: &KIT,
    modulators: &EVERY_MODULATOR,
    settings: &[],
    moved: moved![1 2 3 4 9 12 17 18 19 20 25 28 33 34 35 36 41 44 49 50 51 52],
};

/// The chords of a usual patch: an LFO of the track moves the width of the pulse, and an
/// envelope for each voice opens the filter.
const PLAIN_SYNTHESIZER: Sound = Sound {
    module: &SYNTHESIZER,
    modulators: &[
        (ModulatorKind::Lfo, Scope::Track),
        (ModulatorKind::Envelope, Scope::Voice),
    ],
    settings: &[(2, Norm::ONE), (9, Norm::saturating(12_000))],
    moved: &[(Part::Instrument, 3), (Part::Instrument, 8)],
};

/// The brightness and the decay of each hit move with LFOs of the track.
const PLAIN_KIT: Sound = Sound {
    module: &KIT,
    modulators: &[(ModulatorKind::Lfo, Scope::Track); SLOTS],
    settings: &[],
    moved: &[
        (Part::Instrument, 2),
        (Part::Instrument, 9),
        (Part::Instrument, 18),
        (Part::Instrument, 25),
        (Part::Instrument, 34),
        (Part::Instrument, 41),
        (Part::Instrument, 50),
        (Part::Instrument, 57),
    ],
};

/// An LFO of the track moves the pitch, and an envelope of the voice the level.
const PLAIN_SAMPLER: Sound = Sound {
    module: &SAMPLER,
    modulators: &[
        (ModulatorKind::Lfo, Scope::Track),
        (ModulatorKind::Envelope, Scope::Voice),
    ],
    settings: &[],
    moved: &[(Part::Instrument, 1), (Part::Instrument, 4)],
};

const ALL_HITS: &[u8] = &[0, 1, 2, 3];

/// The largest load of a song: two kits and two synthesizers whose voices are all taken over
/// at once, while everything moves. The notes are quiet, because a distortion takes longer
/// for a signal that hardly changes.
pub(super) const SLOWEST: Song = Song {
    tracks: [&FULL_SYNTHESIZER, &FULL_SYNTHESIZER, &FULL_KIT, &FULL_KIT],
    drums: [ALL_HITS; 2],
    level: 4,
    moves_mixer: true,
    loaded: None,
};

/// What music can produce: each instrument with a usual patch, and a second beat that
/// replaces two of the four hits.
pub(super) const BUSY: Song = Song {
    tracks: [
        &PLAIN_SAMPLER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_KIT,
    ],
    drums: [ALL_HITS, &[0, 1]],
    level: 128,
    moves_mixer: false,
    loaded: None,
};

/// The busy song while a synthesizer gets a whole patch in the block of the second beat.
pub(super) const LOAD: Song = Song {
    loaded: Some(1),
    ..BUSY
};

/// Two synthesizers and two kits with usual patches, whose voices are all taken over at once.
/// The notes are quiet, as in the largest load.
pub(super) const DRUMS: Song = Song {
    tracks: [
        &PLAIN_SYNTHESIZER,
        &PLAIN_SYNTHESIZER,
        &PLAIN_KIT,
        &PLAIN_KIT,
    ],
    drums: [ALL_HITS; 2],
    level: 4,
    moves_mixer: false,
    loaded: None,
};

/// The part of a song that a kernel reports.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Share {
    /// Everything.
    Both,
    /// The first tracks.
    Cpu0,
    /// The other tracks and the mixer.
    Cpu1,
}

/// The engine with the sequencer that plays it, which are too large for the stack.
#[derive(Clone, Debug)]
pub(crate) struct State {
    engine: Engine,
    sequencer: sequencer::State,
    chops: Chops,
    loops: [i16; LOOP_SAMPLES],
    output: StereoBlock,
}

impl State {
    pub(crate) const fn new() -> Self {
        Self {
            engine: Engine::new(),
            sequencer: sequencer::State::new(),
            chops: Chops::new(),
            loops: [0; LOOP_SAMPLES],
            output: StereoBlock::SILENT,
        }
    }
}

/// Plays `song` from live notes. Before the first of them comes a block that no event
/// reports, because the first tick of a new patch costs more than any other.
pub(super) fn run(memory: &mut Memory, song: &Song, share: Share, emit: &mut dyn FnMut(Event)) {
    let Lent {
        state, line, delay, ..
    } = memory.start_song();
    let State {
        engine,
        sequencer,
        chops,
        loops,
        output,
    } = state;
    let recording = Recording::new(
        SampleFormat::ThreeBit,
        black_box(&THREE_BIT_SAMPLES),
        0.9 * SAMPLE_RATE,
        SAMPLES,
        1,
    );
    let (Ok(recording), Ok(chop)) = (recording, Chop::new(0, 0, SAMPLES)) else {
        return;
    };
    if chops.set(0, Some(chop)).is_err() {
        return;
    }
    for (patch, sound) in sequencer.patches.iter_mut().zip(song.tracks) {
        set_up(patch, sound);
    }
    let lent = LentParts {
        recordings: &[recording],
        chops,
        loops: Loops::new(loops),
    };
    let (tracks, mixer) = engine.split();
    let mut player = Player {
        tracks,
        mixer,
        lines: (delay, line),
        output,
    };
    sequencer.next_block();
    player.render(sequencer, &lent, [true; TRACKS], share, &mut |_| {});
    for block in 0..BLOCKS {
        if block % super::BLOCKS_PER_CHORD == 0 {
            start_notes(song, sequencer, block);
        }
        if song.moves_mixer {
            move_mixer(player.mixer, block);
        }
        sequencer.next_block();
        debug_assert!(
            holds_every_chord(song, &sequencer.output, block),
            "a chord lost a note"
        );
        let mut loads = [false; TRACKS];
        if let Some(track) = song.loaded.and_then(|track| loads.get_mut(track)) {
            *track = block == super::BLOCKS_PER_CHORD;
        }
        player.render(sequencer, &lent, loads, share, emit);
    }
    for track in &*player.tracks {
        let faults = [
            Fault::DroppedNote,
            Fault::RefusedChange,
            Fault::SilentRecording,
        ];
        debug_assert!(
            faults.iter().all(|fault| track.report().count(*fault) == 0),
            "a track counted a fault: {:?}",
            track.report()
        );
    }
}

#[inline(never)]
fn set_up(patch: &mut Patch, sound: &Sound) {
    let inserts = [&DISTORTION, &FILTER, &DISTORTION];
    change(
        patch,
        &PatchChange::Module(Place::Instrument, Some(sound.module)),
    );
    change(patch, &PatchChange::Module(Place::Channel, Some(&CHANNEL)));
    for (index, module) in InsertIndex::all().zip(inserts) {
        change(
            patch,
            &PatchChange::Module(Place::Insert(index), Some(module)),
        );
    }
    for (slot, (kind, scope)) in SlotIndex::all().zip(sound.modulators) {
        let modulator = Modulator::new(*kind, *scope);
        change(patch, &PatchChange::Slot(slot, Some(modulator)));
    }
    if sound.module == &KIT {
        set_up_hits(patch);
    }
    for (number, value) in sound.settings {
        set(patch, Place::Instrument, *number, *value);
    }
    let of_inserts = [(0, 1, Norm::HALF), (1, 2, Norm::HALF), (2, 1, Norm::HALF)];
    for (index, number, value) in of_inserts {
        if let Ok(index) = InsertIndex::new(index) {
            set(patch, Place::Insert(index), number, value);
        }
    }
    for send in [6, 7] {
        set(patch, Place::Channel, send, Norm::saturating(25_000));
    }
    connect(patch, sound);
}

/// Gives the first hits a cymbal and three snares.
fn set_up_hits(patch: &mut Patch) {
    for (hit, sound) in (0..).zip([CYMBAL, SNARE, SNARE, SNARE]) {
        let first = 16 * hit;
        set(
            patch,
            Place::Instrument,
            first,
            Norm::for_choice(sound, SOUNDS),
        );
        for number in 1..16 {
            if let Some(descriptor) = model_descriptor(sound, number) {
                let value = descriptor.default_value();
                set(patch, Place::Instrument, first + number, value);
            }
        }
    }
}

fn set(patch: &mut Patch, place: Place, number: u8, value: Norm) {
    if let Some(parameter) = patch.parameter(place, number) {
        change(patch, &PatchChange::Base(parameter, value));
    }
}

fn change(patch: &mut Patch, change: &PatchChange) {
    let result = patch.apply(black_box(change));
    debug_assert!(result.is_ok(), "{change:?} gave {result:?}");
}

/// Moves the parameters of `sound` around values that keep them within their ranges.
fn connect(patch: &mut Patch, sound: &Sound) {
    for (index, (part, number)) in ConnectionIndex::all().zip(sound.moved) {
        let place = match *part {
            Part::Instrument => Some(Place::Instrument),
            Part::Insert(insert) => InsertIndex::new(insert).ok().map(Place::Insert),
            Part::Channel => Some(Place::Channel),
        };
        let slot = usize::from(index.number()) % sound.modulators.len();
        if let Some(target) = place.and_then(|place| patch.parameter(place, *number))
            && let Some(slot) = SlotIndex::all().nth(slot)
            && let Ok(amount) = Amount::new(black_box(1500))
        {
            let base = patch.base(target).steps();
            let base = Norm::saturating(base.clamp(ROOM, Norm::ONE.steps() - ROOM));
            change(patch, &PatchChange::Base(target, base));
            let connection = Connection::new(Source::Slot(slot), target, amount);
            change(patch, &PatchChange::Connection(index, Some(connection)));
        }
    }
}

/// Starts notes on all tracks at the start of the next block. From the second time on, they
/// replace those that sound.
#[inline(never)]
fn start_notes(song: &Song, state: &mut sequencer::State, block: u32) {
    let is_first = block == 0;
    let Ok(level) = Level::new(song.level) else {
        return;
    };
    for (track, sound) in TrackIndex::all().zip(song.tracks) {
        let chord = if is_first {
            [45, 49, 53, 57]
        } else {
            [57, 61, 65, 69]
        };
        let notes: &[u8] = if sound.module == &KIT {
            song.drums[usize::from(!is_first)]
        } else if sound.module == &SAMPLER {
            &[0]
        } else {
            &chord
        };
        for (key, number) in (0..).zip(notes) {
            if let Ok(number) = NoteNumber::new(*number) {
                let first = 2 * VOICES * track.number() + if is_first { 0 } else { VOICES };
                let source = NoteSource::Key(first + key);
                let note = LiveNote::new(source, Pitch::Note(number), level);
                let arrival = Frames::new(block * u32::from(BLOCK_FRAMES) + u32::from(key));
                let result = state.sequencer.note_on(track, note, arrival);
                debug_assert!(result.is_ok(), "the note gave {result:?}");
            }
        }
    }
}

/// Returns whether each synthesizer keeps its newest chord in the block `number`. The notes of
/// the first chord may end when the second one takes their voices.
fn holds_every_chord(song: &Song, events: &BlockOutput, number: u32) -> bool {
    let mut tracks = TrackIndex::all().zip(song.tracks);
    tracks.all(|(track, sound)| {
        let all = || TickIndex::all().flat_map(|tick| events.events(track, tick));
        let has_started = |id| {
            all().any(|event| matches!(event, TrackEvent::NoteStart(start) if start.id() == id))
        };
        let mut ends = all().filter_map(|event| match event {
            TrackEvent::NoteEnd(end) => Some(end.id()),
            _ => None,
        });
        let is_change = number == super::BLOCKS_PER_CHORD;
        sound.module != &SYNTHESIZER || ends.all(|id| is_change && !has_started(id))
    })
}

/// Moves all levels and times of the mixer from one end of their ranges to the middle and
/// back.
#[inline(never)]
fn move_mixer(mixer: &mut Mixer, block: u32) {
    let value = if block.is_multiple_of(2) {
        Norm::HALF
    } else {
        Norm::ONE
    };
    for number in 0..MUTES - 1 {
        let result = mixer.apply(MixerChange::new(number, black_box(value)));
        debug_assert!(result.is_ok(), "{number} gave {result:?}");
    }
}

/// What the caller of the engine lends in each block.
struct LentParts<'a> {
    recordings: &'a [Recording<'a>],
    chops: &'a Chops,
    loops: Loops<'a>,
}

struct Player<'a> {
    tracks: &'a mut [Track; TRACKS],
    mixer: &'a mut Mixer,
    /// The lines of the delay and of the reverb.
    lines: (&'a mut [i16; DELAY_SAMPLES], &'a mut [i16; LINE_SAMPLES]),
    output: &'a mut StereoBlock,
}

impl Player<'_> {
    /// Renders a block and reports the parts of `share`, which run after all others.
    #[inline(never)]
    fn render(
        &mut self,
        state: &sequencer::State,
        lent: &LentParts<'_>,
        loads: [bool; TRACKS],
        share: Share,
        emit: &mut dyn FnMut(Event),
    ) {
        let events = &state.output;
        let input = |index: TrackIndex, patch| {
            let input = TrackInput::new(index, events, lent.recordings)
                .with_chops(lent.chops)
                .with_loops(lent.loops);
            if loads[usize::from(index.number())] {
                input.with_patch(patch)
            } else {
                input
            }
        };
        let is_first = |index: TrackIndex| usize::from(index.number()) < CPU0_TRACKS;
        let mut render = |is_wanted: &dyn Fn(TrackIndex) -> bool, emit: &mut dyn FnMut(Event)| {
            let tracks = TrackIndex::all().zip(&mut *self.tracks).zip(&state.patches);
            for ((index, track), patch) in tracks.filter(|((index, _), _)| is_wanted(*index)) {
                track.render(&input(index, patch));
                emit(Event::StageEnd(stage(patch)));
            }
        };
        if share == Share::Cpu1 {
            render(&is_first, &mut |_| {});
        }
        emit(Event::BlockStart);
        if share != Share::Cpu1 {
            render(&is_first, emit);
        }
        let mut digest = Digest::new();
        if share == Share::Cpu0 {
            for track in self.tracks.iter().take(CPU0_TRACKS) {
                for sample in track.audio().channels().into_iter().flatten() {
                    digest.add(bits(*sample));
                }
            }
        } else {
            render(&|index| !is_first(index), emit);
            self.mix(events, emit);
            for sample in self.output.left().iter().chain(self.output.right()) {
                digest.add(bits(*sample));
            }
        }
        emit(Event::Result(digest.value()));
    }

    fn mix(&mut self, events: &BlockOutput, emit: &mut dyn FnMut(Event)) {
        let (sum, delay, reverb, master) = self.mixer.split();
        let (delay_line, reverb_line) = &mut self.lines;
        sum.run(self.tracks.each_ref().map(Track::audio), &Performance::NONE);
        emit(Event::StageEnd(Stage::Mix));
        delay.run(sum.delay(), events, delay_line);
        emit(Event::StageEnd(Stage::Delay));
        reverb.run(sum.reverb(), reverb_line);
        emit(Event::StageEnd(Stage::Reverb));
        master.run(sum.dry(), delay.output(), reverb.output(), self.output);
        emit(Event::StageEnd(Stage::Limiter));
    }
}

/// Returns the stage that stands for a whole track with the instrument of `patch`.
fn stage(patch: &Patch) -> Stage {
    let kind = patch.module(Place::Instrument).map(ModuleDescriptor::kind);
    if kind == Some(KIT.kind()) {
        Stage::Drums
    } else if kind == Some(SAMPLER.kind()) {
        Stage::Sampler
    } else {
        Stage::Synthesizer
    }
}
