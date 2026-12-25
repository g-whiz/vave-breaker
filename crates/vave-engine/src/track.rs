mod instrument;

use vave_dsp::drums::metal::Loops;
use vave_mod::{
    INSERTS, InsertIndex, ModuleDescriptor, ModuleKind, ParameterIndex, Patch, PatchChange, Place,
    TrackModulation, VoiceIndex,
};
use vave_seq::{BlockOutput, Event, TickIndex, TrackIndex};

use crate::{
    Fault, PATCH_CHANGES, Recording, TickAudio, TrackAudio, TrackReport, channel::Channel,
    chops::Chops, context::TickContext, slot::InsertSlot, tempo::Tempo,
};
use instrument::Instrument;

/// Everything that a track reads in a block.
///
/// The caller owns the patches and the recordings and lends them. The builder functions add
/// what not every track or block needs.
///
/// # Examples
///
/// ```
/// use vave_engine::{CHANNEL, Track, TrackInput};
/// use vave_mod::{Patch, PatchChange, Place};
/// use vave_seq::{BlockOutput, TrackIndex};
///
/// let mut patch = Patch::new();
/// patch.apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))?;
/// let level = patch.parameter(Place::Channel, 4).ok_or("no level")?;
///
/// let (events, shown) = (BlockOutput::new(), [level]);
/// let input = TrackInput::new(TrackIndex::new(2)?, &events, &[]);
/// let mut track = Track::new();
/// track.render(&input.with_patch(&patch).with_shown(&shown));
/// assert_eq!(track.report().shown().len(), 1);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct TrackInput<'a> {
    track: TrackIndex,
    events: &'a BlockOutput,
    recordings: &'a [Recording<'a>],
    chops: Option<&'a Chops>,
    loops: Option<Loops<'a>>,
    patch: Option<&'a Patch>,
    changes: &'a [PatchChange],
    shown: &'a [ParameterIndex],
}

impl<'a> TrackInput<'a> {
    /// Creates the input for the events of `track`.
    ///
    /// The chops of a sampler and the entries of a drum kit name `recordings` by their places,
    /// so each block gets the same ones in the same order.
    #[must_use]
    pub const fn new(
        track: TrackIndex,
        events: &'a BlockOutput,
        recordings: &'a [Recording<'a>],
    ) -> Self {
        Self {
            track,
            events,
            recordings,
            chops: None,
            loops: None,
            patch: None,
            changes: &[],
            shown: &[],
        }
    }

    /// Lends the chops of a sampler, which it reads at the start of each note.
    ///
    /// The caller passes them in each block. In a block without them, the sampler keeps those
    /// that it has, and a new sampler has none. A sounding chop does not change.
    #[must_use]
    pub const fn with_chops(self, chops: &'a Chops) -> Self {
        Self {
            chops: Some(chops),
            ..self
        }
    }

    /// Lends the loops from which a drum kit plays hi-hats, cymbals, and cowbells. They are
    /// silent in a block without them.
    #[must_use]
    pub const fn with_loops(self, loops: Loops<'a>) -> Self {
        Self {
            loops: Some(loops),
            ..self
        }
    }

    /// Replaces the whole patch of the track before the events of the block, and ends all of
    /// its notes.
    ///
    /// The first tick with a new patch takes long, so a caller does this for one track in a
    /// block at most. The automation lanes stop, until
    /// [`Sequencer::resend_lanes`](vave_seq::Sequencer::resend_lanes) sends them again.
    #[must_use]
    pub const fn with_patch(self, patch: &'a Patch) -> Self {
        Self {
            patch: Some(patch),
            ..self
        }
    }

    /// Changes the patch before the events of the block, and after
    /// [`with_patch`](Self::with_patch).
    ///
    /// A track takes the first [`PATCH_CHANGES`] of them. The rest is lost, and the track
    /// counts one [`Fault::RefusedChange`] for all of it, however many changes that are. A
    /// caller with more changes, such as all parameters of a drum kit, uses
    /// [`with_patch`](Self::with_patch).
    #[must_use]
    pub const fn with_changes(self, changes: &'a [PatchChange]) -> Self {
        Self { changes, ..self }
    }

    /// Asks for the values that these parameters have at the end of the block, for
    /// [`TrackReport::shown`]. A track shows the first
    /// [`SHOWN_PARAMETERS`](crate::SHOWN_PARAMETERS) of them.
    #[must_use]
    pub const fn with_shown(self, parameters: &'a [ParameterIndex]) -> Self {
        Self {
            shown: parameters,
            ..self
        }
    }
}

/// A track of a song: its patch with the modulators, an instrument, three insert effects, and
/// its channel.
///
/// A track plays the [`TrackInput`] of each block and shares nothing with the others. What
/// goes wrong is counted in its [`report`](Self::report).
///
/// The value takes more than 10 KiB, so it belongs into a static or a box.
#[derive(Clone, Debug)]
pub struct Track {
    chain: Chain,
    audio: TrackAudio,
    report: TrackReport,
}

/// What makes the sound of a track, in the order in which it runs.
#[derive(Clone, Debug)]
struct Chain {
    modulation: TrackModulation,
    instrument: Instrument,
    /// The kind of the instrument in the patch, if the engine does not know it.
    unknown: Option<ModuleKind>,
    slots: [InsertSlot; INSERTS],
    channel: Channel,
    tempo: Tempo,
}

/// The slots of a track before the first tick.
const NEW_SLOTS: [InsertSlot; INSERTS] = [new_slot::<0>(), new_slot::<1>(), new_slot::<2>()];

const fn new_slot<const INDEX: u8>() -> InsertSlot {
    const {
        match InsertIndex::new(INDEX) {
            Ok(index) => InsertSlot::new(index),
            Err(_) => panic!("a track has no such slot"),
        }
    }
}

/// The most memory that a track may take, without the room for the delay lines of insert
/// effects and of instruments, which do not exist.
const TRACK_BYTES: usize = 15_360;

const _: () = {
    assert!(
        size_of::<TrackModulation>() <= 6144,
        "the modulation keeps to its share of the memory of a track"
    );
    assert!(
        size_of::<TrackAudio>() <= 1088,
        "the output block keeps to its share of the memory of a track"
    );
    assert!(
        size_of::<TrackReport>() + size_of::<Channel>() <= 512,
        "the channel and the report keep to their share of the memory of a track"
    );
    assert!(
        size_of::<Track>() <= TRACK_BYTES,
        "a track needs more memory than planned"
    );
};

impl Default for Track {
    fn default() -> Self {
        Self::new()
    }
}

impl Track {
    /// Creates a silent track with an empty patch.
    ///
    /// A constant or a static holds the result without the temporary copies that a call at
    /// run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            chain: Chain {
                modulation: TrackModulation::new(),
                instrument: Instrument::Empty,
                unknown: None,
                slots: NEW_SLOTS,
                channel: Channel::EMPTY,
                tempo: Tempo::FIRST,
            },
            audio: TrackAudio::SILENT,
            report: TrackReport::new(),
        }
    }

    /// Plays the next block, which [`audio`](Self::audio) then returns.
    ///
    /// If a sample is not finite, the block is silent, and the instrument and the insert
    /// effects start anew in the next one. The function is safe to call in the audio path.
    pub fn render(&mut self, input: &TrackInput<'_>) {
        let Self {
            chain,
            audio,
            report,
        } = self;
        chain.start_block(input, report);
        for (tick, mut audio) in audio.ticks_mut() {
            for event in input.events.events(input.track, tick) {
                chain.apply(event, input.recordings, report);
            }
            chain.render_tick(input, tick, &mut audio, report);
        }
        if !audio.finish(report) {
            chain.start_instrument();
            chain.slots.iter_mut().for_each(InsertSlot::restart);
        }
        let values = input.shown.iter();
        report.set_shown(values.map(|parameter| chain.modulation.track_value(*parameter)));
    }

    /// Returns the last block after the channel, for the mixer.
    #[must_use]
    pub const fn audio(&self) -> &TrackAudio {
        &self.audio
    }

    /// Returns the faults since the start, and the peaks and the shown values of the last
    /// block.
    #[must_use]
    pub const fn report(&self) -> &TrackReport {
        &self.report
    }
}

impl Chain {
    /// Does what comes before the events of a block.
    fn start_block(&mut self, input: &TrackInput<'_>, report: &mut TrackReport) {
        if let Some(patch) = input.patch {
            self.modulation.load(patch);
            self.channel.follow(patch);
        }
        for change in input.changes.iter().take(PATCH_CHANGES) {
            self.change_patch(change, report);
        }
        if input.changes.len() > PATCH_CHANGES {
            report.record(Fault::RefusedChange);
        }
        self.follow_patch(input.patch.is_some(), report);
        if let Some(chops) = input.chops {
            self.instrument.set_chops(chops);
        }
        self.tempo.follow(input.events);
    }

    fn change_patch(&mut self, change: &PatchChange, report: &mut TrackReport) {
        if self.modulation.apply(change).is_err() {
            report.record(Fault::RefusedChange);
            return;
        }
        match change {
            PatchChange::Module(Place::Channel, _) => self.channel.follow(self.modulation.patch()),
            PatchChange::Module(Place::Insert(index), _) => {
                if let Some(slot) = self.slots.get_mut(usize::from(index.number())) {
                    slot.renew();
                }
            }
            _ => {}
        }
    }

    /// Changes the instrument if the patch has one of another kind, or `is_loaded`.
    fn follow_patch(&mut self, is_loaded: bool, report: &mut TrackReport) {
        let kind = self.kind();
        let unknown = kind.filter(|kind| !Instrument::is_known(*kind));
        if unknown.is_some() && unknown != self.unknown {
            report.record(Fault::UnknownModule);
        }
        self.unknown = unknown;
        let known = kind.filter(|_| unknown.is_none());
        if is_loaded || !self.instrument.is(known) {
            self.start_instrument();
        }
    }

    fn kind(&self) -> Option<ModuleKind> {
        let module = self.modulation.patch().module(Place::Instrument);
        module.map(ModuleDescriptor::kind)
    }

    /// Starts the instrument of the patch anew, without a sounding voice.
    fn start_instrument(&mut self) {
        for voice in VoiceIndex::all() {
            self.modulation.end_voice(voice);
        }
        self.instrument
            .replace(self.kind(), self.modulation.patch());
    }

    fn apply(&mut self, event: Event, recordings: &[Recording<'_>], report: &mut TrackReport) {
        let modulation = &mut self.modulation;
        match event {
            Event::Patch(change) => self.change_patch(&change, report),
            Event::Jump(position) => modulation.set_position(position),
            Event::ClipStart(start) => modulation.start_clip(start.origin()),
            Event::Segment(lane, segment) => modulation.set_segment(lane, segment),
            Event::NoteEnd(end) => self.instrument.note_off(end, modulation),
            Event::NoteStart(start) => {
                let placement = self.instrument.note_on(start, recordings, modulation);
                if placement.has_lost_note() {
                    report.record(Fault::DroppedNote);
                }
            }
        }
    }

    /// Computes a tick after its events.
    fn render_tick(
        &mut self,
        input: &TrackInput<'_>,
        tick: TickIndex,
        audio: &mut TickAudio<'_>,
        report: &mut TrackReport,
    ) {
        self.modulation.tick(input.events.position(tick));
        let mut context = TickContext::new(
            &self.modulation,
            input.recordings,
            self.tempo.quarter_notes_per_frame(),
        );
        if let Some(loops) = input.loops {
            context = context.with_loops(loops);
        }
        let [left, right] = audio.channels();
        self.instrument.render(&context, report, left, right);
        for slot in &mut self.slots {
            slot.process(&context, report, left, right);
        }
        self.channel.process(&self.modulation, audio);
        self.instrument.finish_tick(&mut self.modulation);
    }
}
