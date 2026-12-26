use core::slice;

use crate::{
    Curve, LANES, LaneIndex, MacroIndex, Modulator, NoteValues, ParameterIndex, Patch, PatchChange,
    PatchError, Place, SLOT_PARAMETERS, SLOTS, Scope, Segment, SlotIndex, SongPosition, Source,
    Sum, VOICES, VoiceIndex,
    counts::PARAMETERS,
    cycles::Cycles,
    hash::RandomStream,
    modulator::{Inputs, NoteStart, Restart, Settings, SlotValues, State},
    place::macro_number,
    source::{SourceIndex, Sources},
    targets::{Entry, Moved, SlotTargets, Targets},
    voice::{Column, Voices},
};

const NOTE_STREAM: u8 = u8::MAX;

#[cfg(target_pointer_width = "32")]
const _: () = assert!(size_of::<TrackModulation>() == 5732);

/// Evaluates the parameters of a track, its modulators, and its lanes at each
/// control tick.
///
/// The value holds a copy of the [`Patch`], which follows the original through
/// the same changes. All functions allocate nothing, have a bounded cost, and
/// are safe to call in the audio path. The first [`tick`](Self::tick) after a
/// change to modules, slots, or connections also sorts the targets, which takes
/// longer. After a change to lanes only, it takes a little longer.
///
/// # Examples
///
/// ```
/// use vave_mod::{
///     Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, PatchChange, Place, Scope,
///     SlotIndex, SongPosition, Source, TrackModulation,
/// };
///
/// let mut track = TrackModulation::new();
/// let [first, second] = [SlotIndex::new(0)?, SlotIndex::new(1)?];
/// let lfo = Some(Modulator::new(ModulatorKind::Lfo, Scope::Track));
/// track.apply(&PatchChange::Slot(first, lfo))?;
/// track.apply(&PatchChange::Slot(second, lfo))?;
///
/// let rate = track.patch().parameter(Place::Slot(second), 1).ok_or("no rate")?;
/// let vibrato = Connection::new(Source::Slot(first), rate, Amount::ONE);
/// track.apply(&PatchChange::Connection(ConnectionIndex::new(0)?, Some(vibrato)))?;
///
/// let before = track.track_value(rate);
/// track.tick(SongPosition::START);
/// assert!(track.track_value(rate) > before);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct TrackModulation {
    patch: Patch,
    targets: Targets,
    is_sorted: bool,
    has_new_lanes: bool,
    values: [f32; PARAMETERS],
    segments: [Option<Segment>; LANES],
    moved: Moved,
    slots: [Slot; SLOTS],
    sources: Sources,
    voices: Voices,
    latest: Option<VoiceIndex>,
    latest_note: NoteStart,
    /// Whether the last tick was the first one of a note.
    has_new_note: bool,
    position: Cycles,
    clip_start: Cycles,
}

/// The modulator of a slot, prepared for the control ticks.
#[derive(Clone, Copy, Debug)]
struct Slot {
    modulator: Option<Modulator>,
    /// The position among the slots that run once per voice.
    row: Entry,
    restart: Restart,
    random: RandomStream,
    settings: Settings,
    /// The state of a slot of the track, or the common phase of all voices.
    state: State,
}

impl Slot {
    const EMPTY: Self = Self {
        modulator: None,
        row: Entry::NONE,
        restart: Restart::Never,
        random: RandomStream::new(0, 0),
        settings: Settings::NONE,
        state: State::new(crate::ModulatorKind::Lfo),
    };
}

impl Default for TrackModulation {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackModulation {
    /// Creates the modulation of a track with an empty patch.
    ///
    /// The value takes several KiB. A constant or a static holds the result
    /// without the temporary copies that a call at run time puts on the stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            patch: Patch::new(),
            targets: Targets::EMPTY,
            is_sorted: true,
            has_new_lanes: false,
            values: [0.0; PARAMETERS],
            segments: [None; LANES],
            moved: Moved::NOTHING,
            slots: [Slot::EMPTY; SLOTS],
            sources: Sources::INITIAL,
            voices: Voices::IDLE,
            latest: None,
            latest_note: NoteStart::NONE,
            has_new_note: false,
            position: Cycles::ZERO,
            clip_start: Cycles::ZERO,
        }
    }

    /// Returns the patch that the track plays.
    #[must_use]
    pub const fn patch(&self) -> &Patch {
        &self.patch
    }

    /// Applies a change to the patch, which is heard from the next tick on.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which changes nothing. A change that the
    /// original patch has accepted is refused only if an earlier one was lost.
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError> {
        let previous = match *change {
            PatchChange::Slot(slot, _) => self.patch.slot(slot),
            PatchChange::Base(..)
            | PatchChange::Module(..)
            | PatchChange::Step(..)
            | PatchChange::Connection(..)
            | PatchChange::Lane(..)
            | PatchChange::Seed { .. } => None,
        };
        self.patch.apply(change)?;
        match *change {
            PatchChange::Base(parameter, value) => {
                self.rest(parameter);
                self.targets.set_start(parameter, Sum::from(value));
                self.moved.macros = true;
                if let Place::Slot(slot) = Place::of(parameter) {
                    self.follow_parameters(slot);
                }
            }
            PatchChange::Module(place, _) => {
                self.rest_all(place);
                self.is_sorted = false;
            }
            PatchChange::Slot(slot, modulator) => {
                self.rest_all(Place::Slot(slot));
                if modulator != previous {
                    self.reset_slot(slot, modulator);
                }
                self.follow_parameters(slot);
                self.is_sorted = false;
            }
            PatchChange::Lane(lane, _) => {
                self.set_segment(lane, None);
                self.has_new_lanes = true;
            }
            PatchChange::Connection(..) => self.is_sorted = false,
            PatchChange::Seed { .. } => self.moved = Moved::EVERYTHING,
            PatchChange::Step(..) => {}
        }
        Ok(())
    }

    /// Replaces the whole patch, ends all voices, and clears the segments.
    ///
    /// The track goes on as a new one that got the same patch through single
    /// changes, at the current position and with the same start of the clip. Until
    /// the next [`tick`](Self::tick), every parameter has its base value. That tick
    /// prepares all targets, so an audio path loads at most one track in a block.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{Modulator, ModulatorKind, Patch, PatchChange, Scope, SlotIndex, TrackModulation};
    ///
    /// let mut patch = Patch::new();
    /// let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Voice);
    /// patch.apply(&PatchChange::Slot(SlotIndex::new(0)?, Some(lfo)))?;
    ///
    /// let mut track = TrackModulation::new();
    /// track.load(&patch);
    /// assert_eq!(track.patch(), &patch);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub fn load(&mut self, patch: &Patch) {
        self.patch.clone_from(patch);
        self.segments = [None; LANES];
        self.sources = Sources::INITIAL;
        self.voices.end_all();
        self.latest = None;
        self.latest_note = NoteStart {
            position: self.position,
            ..NoteStart::NONE
        };
        self.targets.detach();
        for parameter in ParameterIndex::all() {
            self.rest(parameter);
        }
        for slot in SlotIndex::all() {
            self.reset_slot(slot, self.patch.slot(slot));
            self.follow_parameters(slot);
        }
        self.is_sorted = false;
    }

    /// Moves the song to `position` without any time passing.
    ///
    /// Every jump needs this call: a start, a continuation, or a stop of playback
    /// that changes the position, and a track that joins a song. It comes before
    /// the events of the next tick, because a note starts at the position that the
    /// track knows. A synchronized modulator that restarts with a note or a clip
    /// keeps its phase over the jump. One that never restarts takes its phase from
    /// the new position.
    pub fn set_position(&mut self, position: SongPosition) {
        let previous = core::mem::replace(&mut self.position, position.0);
        let notes = self.voices.notes.iter_mut().chain([&mut self.latest_note]);
        let starts = notes.map(|note| &mut note.position);
        for start in starts.chain([&mut self.clip_start]) {
            *start = position.0.since(previous.since(*start));
        }
    }

    /// Starts a note on a voice, at the end of the last tick or at the position
    /// that [`set_position`](Self::set_position) has set since.
    ///
    /// Envelopes start from their current level, which is 0 unless the voice was
    /// still sounding.
    pub fn note_on(&mut self, voice: VoiceIndex, note: &NoteValues) {
        let (level, key) = note.sources();
        let random = RandomStream::new(self.patch.seed(), NOTE_STREAM).value(note.count(), 0);
        let sources = [level, key, random];
        let start = NoteStart {
            count: note.count(),
            position: self.position,
        };
        self.latest = Some(voice);
        self.latest_note = start;
        self.sources.set_note(sources);

        let sounding = self.voices.sounding(voice);
        let column = sounding.unwrap_or_else(|| self.voices.start(voice));
        let place = column.position();
        self.voices.notes[place] = start;
        let offsets = SourceIndex::OFFSETS.into_iter().zip(note.offsets());
        for (source, value) in SourceIndex::NOTE.into_iter().zip(sources).chain(offsets) {
            if let Some(row) = self.voices.sources.of_mut(source) {
                row[place] = value;
            }
        }
        self.moved.notes = true;
        for slot in &mut self.slots {
            let Some(modulator) = slot.modulator else {
                continue;
            };
            let row = slot.row.position();
            if let Some(states) = row.and_then(|row| self.voices.states.get_mut(row)) {
                let state = &mut states[place];
                if sounding.is_none() {
                    *state = State::new(modulator.kind());
                }
                state.start(match slot.restart {
                    Restart::Note => Cycles::ZERO,
                    Restart::Clip | Restart::Never => slot.state.cycles(),
                });
            } else if slot.restart == Restart::Note {
                slot.state.start(Cycles::ZERO);
            }
        }
    }

    /// Releases the note on a voice, so its envelopes start their release.
    ///
    /// The voice goes on until [`end_voice`](Self::end_voice). An envelope of the
    /// track follows the voice that started last.
    pub fn note_off(&mut self, voice: VoiceIndex) {
        if self.latest == Some(voice) {
            for slot in &mut self.slots {
                slot.state.release();
            }
        }
        let place = self.voices.column(voice).position();
        for states in &mut self.voices.states {
            states[place].release();
        }
    }

    /// Ends a voice that has become silent or that another note takes.
    ///
    /// An idle voice costs nothing. A parameter of the track that followed it
    /// keeps the last value of its sources.
    pub fn end_voice(&mut self, voice: VoiceIndex) {
        self.note_off(voice);
        self.voices.end(voice);
    }

    /// Restarts the modulators that restart with the clip, whose first step lies
    /// at `origin`.
    ///
    /// The origin may lie before the current position. A synchronized modulator
    /// then has the phase that it would have if the clip had played from its first
    /// step, and a free one starts its cycle now. A new pass of the same clip is
    /// not a start.
    pub fn start_clip(&mut self, origin: SongPosition) {
        self.clip_start = origin.0;
        for slot in &mut self.slots {
            if slot.modulator.is_none() || slot.restart != Restart::Clip {
                continue;
            }
            slot.state.start(Cycles::ZERO);
            let row = slot.row.position();
            if let Some(states) = row.and_then(|row| self.voices.states.get_mut(row)) {
                for state in states {
                    state.start(Cycles::ZERO);
                }
            }
        }
    }

    /// Sets the movement of a lane from the next tick on, or stops the lane, which
    /// gives the parameter back to its base value.
    ///
    /// The next [`tick`](Self::tick) gives the value of `segment` as it is, and
    /// each later one advances it first. The phase therefore belongs to the end of
    /// that tick, and a keyframe anywhere in the tick takes effect in it.
    ///
    /// A lane without a parameter ignores the segment, and a lane that moves a
    /// choice always holds its value.
    pub fn set_segment(&mut self, lane: LaneIndex, segment: Option<Segment>) {
        let segment = segment.and_then(|segment| {
            let parameter = self.patch.lane(lane)?.parameter();
            Some(match self.patch.descriptor(parameter)?.curve() {
                Curve::Choices(_) => segment.held(),
                Curve::Linear { .. }
                | Curve::Exponential { .. }
                | Curve::Decibels { .. }
                | Curve::Square { .. } => segment,
            })
        });
        if let Some(entry) = self.segments.get_mut(lane.position()) {
            *entry = segment;
        }
    }

    /// Moves one control tick ahead and computes every value for its end, at
    /// which the song has reached `position`.
    ///
    /// The position goes on from that of the last tick. After a jump,
    /// [`set_position`](Self::set_position) comes first.
    pub fn tick(&mut self, position: SongPosition) {
        self.position = position.0;
        self.has_new_note = self.moved.notes;
        if !self.is_sorted {
            self.sort_targets();
        }
        if self.has_new_lanes {
            self.resolve_lanes();
        }
        self.targets.evaluate_lanes(
            &self.patch,
            &mut self.segments,
            &mut self.values,
            &mut self.moved,
        );
        if self.moved.macros {
            self.read_macros();
        }
        let latest = self.latest.and_then(|voice| self.voices.sounding(voice));
        for index in SlotIndex::all() {
            self.run_slot(index, latest);
        }
        self.evaluate(self.targets.sounds);
        self.moved = Moved::NOTHING;
    }

    /// Returns the value of a parameter after its curve, without what differs
    /// between voices.
    #[must_use]
    #[inline]
    pub fn track_value(&self, parameter: ParameterIndex) -> f32 {
        self.values
            .get(parameter.position())
            .copied()
            .unwrap_or_default()
    }

    /// Returns what [`track_value`](Self::track_value) gives for `COUNT` parameters that
    /// follow one another in the patch, or `None` if the patch has no room for so many.
    ///
    /// The parameters of a module follow one another in the order of its table. An
    /// instrument that reads many of them in each tick finds its place once.
    #[must_use]
    #[inline]
    pub fn track_values<const COUNT: usize>(&self, first: ParameterIndex) -> Option<&[f32; COUNT]> {
        self.values.get(first.position()..)?.first_chunk()
    }

    /// Returns what the connections add to a parameter for the whole track, before
    /// the curve and without a limit, or 0 if nothing moves it.
    ///
    /// The sum leaves out the base value, the lane, and what differs between
    /// voices. A caller that evaluates the parameter elsewhere starts a
    /// [`Sum`] with its own value and adds this one. The function reads the sources
    /// of the last [`tick`](Self::tick), so it belongs directly after one.
    #[must_use]
    pub fn modulation(&self, parameter: ParameterIndex) -> f32 {
        self.targets.modulation(parameter, &self.sources)
    }

    /// Returns whether a lane, a modulator, or a new note has given a parameter its value for
    /// the whole track in the last [`tick`](Self::tick).
    ///
    /// These sources count:
    ///
    /// - A lane while it has a segment, also one that has come after the tick.
    /// - A modulator whose connection has an amount other than 0, also if it only scales the
    ///   connection. A new connection counts from the next tick on.
    /// - A macro that a lane with a segment moves, through such a connection.
    /// - The level, the key, or the random value of a note through such a connection, in the
    ///   first tick of a note.
    ///
    /// A macro that only the user turns does not count. Without one of these sources, a new
    /// value comes from the user or from the end of a lane, so a caller can give it more time.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{
    ///     Curve, Descriptor, Interpolation, Lane, LaneIndex, ModuleDescriptor, ModuleKind, Norm,
    ///     PatchChange, Place, Segment, SongPosition, TrackModulation, Unit,
    /// };
    ///
    /// static MODULE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(1), &[
    ///     Descriptor::new(0, "Mix", Unit::Percent, Curve::Linear { min: 0.0, max: 1.0 }, Norm::ZERO),
    /// ]);
    /// let mut track = TrackModulation::new();
    /// track.apply(&PatchChange::Module(Place::Instrument, Some(&MODULE)))?;
    /// let mix = track.patch().parameter(Place::Instrument, 0).ok_or("no parameter")?;
    /// let lane = LaneIndex::new(0)?;
    /// track.apply(&PatchChange::Lane(lane, Some(Lane::new(mix))))?;
    /// track.tick(SongPosition::START);
    /// assert!(!track.is_moved(mix));
    ///
    /// let segment = Segment::new(Norm::ZERO, Norm::ONE, Interpolation::Linear, 0, 1 << 30);
    /// track.set_segment(lane, Some(segment));
    /// assert!(track.is_moved(mix));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub fn is_moved(&self, parameter: ParameterIndex) -> bool {
        let mut sources = SourceIndex::SLOT_BITS;
        if self.has_new_note {
            sources |= SourceIndex::NOTE_BITS;
        }
        if self.targets.reads(parameter, sources) {
            return true;
        }
        let mut macros = 0;
        for (lane, segment) in self.patch.lanes().iter().zip(&self.segments) {
            let (Some(lane), Some(_)) = (lane, segment) else {
                continue;
            };
            if lane.parameter() == parameter {
                return true;
            }
            if let Some(number) = macro_number(lane.parameter()) {
                macros |= SourceIndex::of(Source::Macro(number)).bit();
            }
        }
        macros != 0 && self.targets.reads(parameter, macros)
    }

    /// Returns the value of a parameter for a voice after its curve.
    ///
    /// The value belongs to the last tick, so a new voice has none before the
    /// first tick after its note.
    #[must_use]
    #[inline]
    pub fn voice_value(&self, parameter: ParameterIndex, voice: VoiceIndex) -> f32 {
        let own = || {
            let row = self.targets.of(parameter)?.voice_row.position()?;
            let row = self.voices.values.get(row)?;
            Some(row[self.voices.column(voice).position()])
        };
        own().unwrap_or_else(|| self.track_value(parameter))
    }

    /// Returns the entry of a list that a parameter selects after the next
    /// [`tick`](Self::tick), or `None` if the parameter selects none.
    ///
    /// A new segment or base value already counts, so a caller can decide what a note
    /// needs before the tick in which the note starts. The function is meant for
    /// parameters that no connection moves, because it leaves connections out.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{
    ///     Access, Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, PatchChange, Place,
    ///     TrackModulation, Unit,
    /// };
    ///
    /// static MODULE: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(1), &[
    ///     Descriptor::new(0, "Slices", Unit::None, Curve::Choices(&["8", "16"]), Norm::ZERO)
    ///         .with_access(Access::AutomatedOnly),
    /// ]);
    /// let mut track = TrackModulation::new();
    /// track.apply(&PatchChange::Module(Place::Instrument, Some(&MODULE)))?;
    /// let slices = track.patch().parameter(Place::Instrument, 0).ok_or("no parameter")?;
    /// assert_eq!(track.next_choice(slices), Some(0));
    /// track.apply(&PatchChange::Base(slices, Norm::ONE))?;
    /// assert_eq!(track.next_choice(slices), Some(1));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a list has at most 128 names"
    )]
    #[must_use]
    pub fn next_choice(&self, parameter: ParameterIndex) -> Option<u8> {
        let curve = self.patch.descriptor(parameter)?.curve();
        if !matches!(curve, Curve::Choices(_)) {
            return None;
        }
        let mut lanes = self.patch.lanes().iter().zip(&self.segments);
        let segment = lanes
            .find(|(lane, _)| lane.is_some_and(|lane| lane.parameter() == parameter))
            .and_then(|(_, segment)| segment.as_ref());
        let sum = segment.map_or_else(
            || Sum::from(self.patch.base(parameter)),
            |segment| Sum::new(segment.value()),
        );
        Some(curve.apply(sum) as u8)
    }

    fn rest(&mut self, parameter: ParameterIndex) {
        if let Some(value) = self.values.get_mut(parameter.position()) {
            *value = self.patch.resting_value(parameter);
        }
    }

    fn rest_all(&mut self, place: Place) {
        for offset in 0..place.positions().len() {
            if let Some(parameter) = place.parameter(offset) {
                self.rest(parameter);
            }
        }
    }

    /// Follows a change of the values that a user has given to the parameters of a
    /// slot. Nothing else moves the parameter that says what restarts it.
    fn follow_parameters(&mut self, index: SlotIndex) {
        if let Some(slot) = self.slots.get_mut(index.position())
            && let Some(modulator) = slot.modulator
        {
            slot.restart = Restart::of(modulator.kind(), slot_values(&self.values, index));
        }
        self.moved.insert(index);
    }

    fn reset_slot(&mut self, index: SlotIndex, modulator: Option<Modulator>) {
        self.sources.set(SourceIndex::of(Source::Slot(index)), 0.0);
        if let Some(slot) = self.slots.get_mut(index.position()) {
            *slot = Slot::EMPTY;
        }
        let Some(modulator) = modulator else {
            return;
        };
        let state = State::new(modulator.kind());
        let row = match modulator.scope() {
            Scope::Voice => Entry::new(index.position()),
            Scope::Track => Entry::NONE,
        };
        if let Some(slot) = self.slots.get_mut(index.position()) {
            *slot = Slot {
                modulator: Some(modulator),
                row,
                state,
                ..Slot::EMPTY
            };
        }
        let states = row.position();
        if let Some(states) = states.and_then(|row| self.voices.states.get_mut(row)) {
            states.fill(state);
        }
    }

    fn sort_targets(&mut self) {
        for parameter in self.targets.rebuild(&self.patch).iter() {
            self.rest(parameter);
        }
        self.is_sorted = true;
        self.has_new_lanes = true;
        self.moved = Moved::EVERYTHING;
    }

    fn resolve_lanes(&mut self) {
        for (segment, lane) in self.segments.iter_mut().zip(self.patch.lanes()) {
            if lane.is_none() {
                *segment = None;
            }
        }
        let released = self.targets.resolve_lanes(&self.patch);
        for parameter in released.into_iter().flatten() {
            self.rest(parameter);
            self.moved.macros = true;
            if let Place::Slot(slot) = Place::of(parameter) {
                self.moved.insert(slot);
            }
        }
        self.has_new_lanes = false;
    }

    fn read_macros(&mut self) {
        for (number, value) in MacroIndex::all().zip(self.targets.macros) {
            self.set_source(Source::Macro(number), value.limited());
        }
    }

    /// Sets a source of the track, also for the voices if their connections read
    /// it.
    #[inline]
    fn set_source(&mut self, source: Source, value: f32) {
        let source = SourceIndex::of(source);
        self.sources.set(source, value);
        if self.targets.voice_sources & source.bit() != 0
            && let Some(row) = self.voices.sources.of_mut(source)
        {
            *row = [value; VOICES];
        }
    }

    #[inline]
    fn evaluate(&mut self, targets: SlotTargets) {
        if !targets.track.is_empty() {
            self.targets
                .evaluate_track(targets.track, &self.sources, &mut self.values);
        }
        if !targets.voice.is_empty() {
            self.targets
                .evaluate_voices(targets.voice, self.moved.notes, &mut self.voices);
        }
    }

    /// Computes the parameters of a slot and then its output. `latest` is the
    /// column of the voice that started last, if it still sounds.
    #[inline]
    fn run_slot(&mut self, index: SlotIndex, latest: Option<Column>) {
        let place = index.position() % SLOTS;
        let Some(modulator) = self.slots[place].modulator else {
            return;
        };
        let targets = self.targets.slots[place];
        self.evaluate(targets);
        let slot = &mut self.slots[place];
        let kind = modulator.kind();
        let values = slot_values(&self.values, index);
        if !targets.track.is_empty() || self.moved.contains(index) {
            slot.settings = Settings::new(kind, values);
            slot.random = RandomStream::new(self.patch.seed(), index.number());
        }
        let inputs = Inputs {
            position: self.position,
            clip_start: self.clip_start,
            restart: slot.restart,
            steps: self.patch.steps(index),
            random: slot.random,
        };
        let source = SourceIndex::of(Source::Slot(index));
        let voices = &mut self.voices;
        let count = voices.count();
        let row = slot.row.position();
        let Some(states) = row.and_then(|row| voices.states.get_mut(row)) else {
            let mut output = 0.0;
            slot.settings.advance(
                &inputs,
                slice::from_ref(&self.latest_note),
                slice::from_mut(&mut slot.state),
                slice::from_mut(&mut output),
            );
            self.set_source(Source::Slot(index), output);
            return;
        };

        slot.settings.advance_clock(&inputs, &mut slot.state);
        let states = states.get_mut(..count).unwrap_or_default();
        let Some(outputs) = voices.sources.of_mut(source) else {
            return;
        };
        let columns = states.iter_mut().zip(&voices.notes).zip(&mut *outputs);
        if targets.voice.is_empty() {
            slot.settings
                .advance(&inputs, &voices.notes, states, outputs);
        } else {
            let own_targets = self.targets.voice_list.get(targets.voice.range());
            let own_values = voices.values.get(targets.voice.range());
            for (column, ((state, note), output)) in columns.enumerate() {
                let mut values = *values;
                let own = own_targets.unwrap_or_default().iter();
                for (target, own) in own.zip(own_values.unwrap_or_default()) {
                    let offset = usize::from(target.parameter.slot_offset());
                    if let Some((value, own)) = values.get_mut(offset).zip(own.get(column)) {
                        *value = *own;
                    }
                }
                Settings::new(kind, &values).advance(
                    &inputs,
                    slice::from_ref(note),
                    slice::from_mut(state),
                    slice::from_mut(output),
                );
            }
        }
        if let Some(column) = latest {
            let output = voices.sources.of(source)[column.position()];
            self.sources.set(source, output);
        }
    }
}

fn slot_values(values: &[f32; PARAMETERS], slot: SlotIndex) -> &SlotValues {
    const NONE: &SlotValues = &[0.0; SLOT_PARAMETERS];
    values
        .get(Place::Slot(slot).positions())
        .and_then(|values| values.first_chunk())
        .unwrap_or(NONE)
}
