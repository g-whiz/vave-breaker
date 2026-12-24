use crate::{
    Access, Amount, CONNECTIONS, ConnectionIndex, Descriptor, INSERTS, LANES, LaneIndex, MACROS,
    MacroIndex, Modulator, ModulatorKind, ModuleDescriptor, NoteValue, PARAMETERS, ParameterIndex,
    Place, SLOTS, STEPS, Scope, SlotIndex, StepIndex, Sum, VOICE_CONNECTIONS, counts::NOTE_VALUES,
    hash::hash, number::Norm,
};

/// What a connection reads.
#[expect(
    clippy::exhaustive_enums,
    reason = "projects store the source, so a new one changes their format"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The output of a modulator, from 0 to 1 or from -1 to 1.
    Slot(SlotIndex),
    /// A macro, from 0 to 1.
    Macro(MacroIndex),
    /// The level of the note, from 0 to 1.
    NoteLevel,
    /// The distance of the pitch from MIDI note 60 in units of 60 semitones,
    /// limited to the range from -1 to 1.
    KeyTracking,
    /// A random value from -1 to 1 that stays the same during a note.
    NoteRandom,
}

/// Carries a source to a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Connection {
    source: Source,
    scaling: Option<Source>,
    target: ParameterIndex,
    amount: Amount,
}

impl Connection {
    /// Creates a connection that adds `amount` times `source` to `target`.
    #[must_use]
    pub const fn new(source: Source, target: ParameterIndex, amount: Amount) -> Self {
        Self {
            source,
            scaling: None,
            target,
            amount,
        }
    }

    /// Also multiplies the amount by a second source.
    #[must_use]
    pub const fn scaled_by(self, scaling: Source) -> Self {
        Self {
            scaling: Some(scaling),
            ..self
        }
    }

    /// Returns the source.
    #[must_use]
    pub const fn source(self) -> Source {
        self.source
    }

    /// Returns the source that scales the amount.
    #[must_use]
    pub const fn scaling(self) -> Option<Source> {
        self.scaling
    }

    /// Returns the parameter that the connection moves.
    #[must_use]
    pub const fn target(self) -> ParameterIndex {
        self.target
    }

    /// Returns the amount.
    #[must_use]
    pub const fn amount(self) -> Amount {
        self.amount
    }

    fn reads(self, source: Source) -> bool {
        self.source == source || self.scaling == Some(source)
    }

    fn sources(self) -> impl Iterator<Item = Source> {
        [Some(self.source), self.scaling].into_iter().flatten()
    }
}

/// The automation of one parameter in a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lane {
    parameter: ParameterIndex,
}

impl Lane {
    /// Creates a lane that moves `parameter`.
    #[must_use]
    pub const fn new(parameter: ParameterIndex) -> Self {
        Self { parameter }
    }

    /// Returns the parameter that the lane moves.
    #[must_use]
    pub const fn parameter(self) -> ParameterIndex {
        self.parameter
    }
}

/// A change to a [`Patch`].
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PatchChange {
    /// Sets the value that the user chose for a parameter.
    Base(ParameterIndex, Norm),
    /// Puts a module into a place that is not a slot, or empties the place.
    ///
    /// Every parameter of the place gets its default value and loses its
    /// connections and lanes. The table of a channel starts with
    /// [`MACRO_PARAMETERS`](crate::MACRO_PARAMETERS).
    Module(Place, Option<&'static ModuleDescriptor>),
    /// Puts a modulator into a slot, or empties the slot.
    ///
    /// A new kind of modulator starts with default values and loses the
    /// connections and lanes to its parameters, and an empty slot also loses the
    /// connections that read it.
    Slot(SlotIndex, Option<Modulator>),
    /// Sets a value of the step modulator in a slot.
    Step(SlotIndex, StepIndex, Amount),
    /// Sets or removes a connection.
    Connection(ConnectionIndex, Option<Connection>),
    /// Sets or removes a lane.
    Lane(LaneIndex, Option<Lane>),
    /// Sets the seed that every random value of the track depends on.
    ///
    /// A project has one seed. The number of the track makes the tracks differ
    /// from each other, and each slot differs from the others by itself.
    Seed {
        /// The seed of the project.
        project: u32,
        /// The number of the track.
        track: u8,
    },
}

/// The reason why a [`Patch`] refuses a change.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchError {
    /// The place takes modulators and no other modules.
    NotAModulePlace,
    /// The module has more parameters than its place holds.
    ModuleTooLarge,
    /// The table of a channel does not start with the macros.
    MissingMacros,
    /// No module declares the parameter.
    UnknownParameter,
    /// Modulators may not move the parameter.
    NotModulatable,
    /// Automation may not move the parameter.
    NotAutomatable,
    /// Another lane moves the parameter.
    AlreadyAutomated,
    /// The slot that the change names is empty.
    EmptySlot,
    /// The slot holds no step modulator.
    NotASequence,
    /// A slot can only move parameters of slots with a higher number.
    SlotOrder,
    /// Too many connections would run once per voice.
    TooManyVoiceConnections,
}

impl core::fmt::Display for PatchError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::NotAModulePlace => "a slot takes only modulators",
            Self::ModuleTooLarge => "too many parameters for this place",
            Self::MissingMacros => "channel without macros",
            Self::UnknownParameter => "unknown parameter",
            Self::NotModulatable => "parameter cannot be modulated",
            Self::NotAutomatable => "parameter cannot be automated",
            Self::AlreadyAutomated => "parameter already has a lane",
            Self::EmptySlot => "empty modulator slot",
            Self::NotASequence => "slot holds no step modulator",
            Self::SlotOrder => "a slot can only move higher slots",
            Self::TooManyVoiceConnections => "too many connections per voice",
        })
    }
}

impl core::error::Error for PatchError {}

/// The sound settings of a track: its modules, the values of their parameters,
/// its modulators, and its connections.
///
/// Every change goes through [`apply`](Self::apply), which refuses what would
/// break a limit or connect modulators in a loop.
///
/// # Examples
///
/// ```
/// use vave_mod::{
///     Amount, Connection, ConnectionIndex, Modulator, ModulatorKind, Patch, PatchChange, Place,
///     Scope, SlotIndex, Source,
/// };
///
/// let mut patch = Patch::new();
/// let [first, second] = [SlotIndex::new(0)?, SlotIndex::new(1)?];
/// let lfo = Modulator::new(ModulatorKind::Lfo, Scope::Track);
/// patch.apply(&PatchChange::Slot(first, Some(lfo)))?;
/// patch.apply(&PatchChange::Slot(second, Some(lfo)))?;
///
/// let rate = patch.parameter(Place::Slot(second), 1).ok_or("no rate")?;
/// let vibrato = Connection::new(Source::Slot(first), rate, Amount::ONE);
/// patch.apply(&PatchChange::Connection(ConnectionIndex::new(0)?, Some(vibrato)))?;
///
/// let loop_back = Connection::new(Source::Slot(second), rate, Amount::ONE);
/// let change = PatchChange::Connection(ConnectionIndex::new(1)?, Some(loop_back));
/// assert!(patch.apply(&change).is_err());
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    bases: [Norm; PARAMETERS],
    steps: [[Amount; STEPS]; SLOTS],
    connections: [Option<Connection>; CONNECTIONS],
    lanes: [Option<Lane>; LANES],
    slots: [Option<Modulator>; SLOTS],
    instrument: Option<&'static ModuleDescriptor>,
    inserts: [Option<&'static ModuleDescriptor>; INSERTS],
    note_effects: Option<&'static ModuleDescriptor>,
    channel: Option<&'static ModuleDescriptor>,
    note_targets: [Option<ParameterIndex>; NOTE_VALUES],
    seed: u32,
}

impl Default for Patch {
    fn default() -> Self {
        Self::new()
    }
}

impl Patch {
    /// Creates a patch without modules and connections.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bases: [Norm::ZERO; PARAMETERS],
            steps: [[Amount::ZERO; STEPS]; SLOTS],
            connections: [None; CONNECTIONS],
            lanes: [None; LANES],
            slots: [None; SLOTS],
            instrument: None,
            inserts: [None; INSERTS],
            note_effects: None,
            channel: None,
            note_targets: [None; NOTE_VALUES],
            seed: 0,
        }
    }

    /// Applies a change.
    ///
    /// The function has a bounded cost and is safe to call in the audio path.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the patch as it was.
    pub fn apply(&mut self, change: &PatchChange) -> Result<(), PatchError> {
        match *change {
            PatchChange::Base(parameter, value) => {
                self.known(parameter)?;
                if let Some(base) = self.bases.get_mut(parameter.position()) {
                    *base = value;
                }
            }
            PatchChange::Module(place, module) => self.set_module(place, module)?,
            PatchChange::Slot(slot, modulator) => self.set_slot(slot, modulator)?,
            PatchChange::Step(slot, step, value) => {
                let modulator = self.slot(slot).ok_or(PatchError::EmptySlot)?;
                if modulator.kind() != ModulatorKind::Steps {
                    return Err(PatchError::NotASequence);
                }
                if let Some(entry) = self
                    .steps
                    .get_mut(slot.position())
                    .and_then(|steps| steps.get_mut(step.position()))
                {
                    *entry = value;
                }
            }
            PatchChange::Connection(index, connection) => {
                if let Some(connection) = connection {
                    self.check_connection(index, connection)?;
                }
                if let Some(entry) = self.connections.get_mut(index.position()) {
                    *entry = connection;
                }
            }
            PatchChange::Lane(index, lane) => {
                if let Some(lane) = lane {
                    self.check_lane(index, lane)?;
                }
                if let Some(entry) = self.lanes.get_mut(index.position()) {
                    *entry = lane;
                }
            }
            PatchChange::Seed { project, track } => self.seed = hash(project, &[track.into()]),
        }
        Ok(())
    }

    /// Returns the module in a place, which for a slot describes its modulator.
    #[must_use]
    pub fn module(&self, place: Place) -> Option<&'static ModuleDescriptor> {
        match place {
            Place::Instrument => self.instrument,
            Place::Insert(insert) => self.inserts.get(insert.position()).copied().flatten(),
            Place::NoteEffects => self.note_effects,
            Place::Channel => self.channel,
            Place::Slot(slot) => self
                .slot(slot)
                .map(|modulator| modulator.kind().descriptor()),
        }
    }

    /// Finds the parameter that the module in `place` declares with `number`.
    ///
    /// The search is short for a table whose numbers count up from 0. In any other
    /// table it goes through the parameters in their order.
    #[must_use]
    pub fn parameter(&self, place: Place, number: u8) -> Option<ParameterIndex> {
        let parameters = self.module(place)?.parameters();
        let has_number = |descriptor: &Descriptor| descriptor.number() == number;
        let expected = usize::from(number);
        let offset = if parameters.get(expected).is_some_and(has_number) {
            expected
        } else {
            parameters.iter().position(has_number)?
        };
        place.parameter(offset)
    }

    /// Returns every parameter that the module in `place` declares, in the order of
    /// its table.
    ///
    /// One pass gives all of them, where [`parameter`](Self::parameter) searches the
    /// table for each number.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_mod::{MACRO_PARAMETERS, ModuleDescriptor, ModuleKind, Patch, PatchChange, Place};
    ///
    /// static CHANNEL: ModuleDescriptor =
    ///     ModuleDescriptor::declare(ModuleKind::new(0), &MACRO_PARAMETERS);
    /// let mut patch = Patch::new();
    /// patch.apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))?;
    ///
    /// let mut places = [None; 4];
    /// for (descriptor, parameter) in patch.parameters(Place::Channel) {
    ///     places[usize::from(descriptor.number())] = Some(parameter);
    /// }
    /// assert_eq!(places[2], patch.parameter(Place::Channel, 2));
    /// # Ok::<(), vave_mod::PatchError>(())
    /// ```
    pub fn parameters(
        &self,
        place: Place,
    ) -> impl Iterator<Item = (&'static Descriptor, ParameterIndex)> + use<> {
        let parameters = self.module(place).map(ModuleDescriptor::parameters);
        let positions = (0..).map_while(move |offset| place.parameter(offset));
        parameters.unwrap_or_default().iter().zip(positions)
    }

    /// Returns the description of a parameter, if a module declares it.
    #[must_use]
    pub fn descriptor(&self, parameter: ParameterIndex) -> Option<&'static Descriptor> {
        let place = Place::of(parameter);
        let offset = parameter.position() - place.positions().start;
        self.module(place)?.parameters().get(offset)
    }

    /// Returns the value that the user chose, or 0 for an undeclared parameter.
    #[must_use]
    pub fn base(&self, parameter: ParameterIndex) -> Norm {
        self.bases
            .get(parameter.position())
            .copied()
            .unwrap_or_default()
    }

    /// Returns the modulator in a slot.
    #[must_use]
    pub fn slot(&self, slot: SlotIndex) -> Option<Modulator> {
        self.slots.get(slot.position()).copied().flatten()
    }

    /// Returns the values of the step modulator in a slot.
    #[must_use]
    pub fn steps(&self, slot: SlotIndex) -> &[Amount; STEPS] {
        const NO_STEPS: &[Amount; STEPS] = &[Amount::ZERO; STEPS];
        self.steps.get(slot.position()).unwrap_or(NO_STEPS)
    }

    /// Returns a connection.
    #[must_use]
    pub fn connection(&self, index: ConnectionIndex) -> Option<Connection> {
        self.connections.get(index.position()).copied().flatten()
    }

    /// Returns the first free place for a connection.
    #[must_use]
    pub fn vacant_connection(&self) -> Option<ConnectionIndex> {
        ConnectionIndex::all().find(|index| self.connection(*index).is_none())
    }

    /// Returns a lane.
    #[must_use]
    pub fn lane(&self, index: LaneIndex) -> Option<Lane> {
        self.lanes.get(index.position()).copied().flatten()
    }

    /// Returns the number that all random values of the track depend on.
    #[must_use]
    pub const fn seed(&self) -> u32 {
        self.seed
    }

    /// Returns whether a parameter exists once per track or once per voice,
    /// which for a parameter of a modulator is the scope of its slot.
    #[must_use]
    pub fn scope(&self, parameter: ParameterIndex) -> Scope {
        let scope = match Place::of(parameter) {
            Place::Slot(slot) => self.slot(slot).map(Modulator::scope),
            Place::Instrument | Place::Insert(_) | Place::NoteEffects | Place::Channel => {
                self.descriptor(parameter).map(Descriptor::scope)
            }
        };
        scope.unwrap_or(Scope::Track)
    }

    /// Returns whether a connection runs once per voice, which it does when it
    /// reads a voice and moves a parameter of a voice.
    #[must_use]
    pub fn runs_per_voice(&self, connection: Connection) -> bool {
        connection
            .sources()
            .any(|source| self.source_scope(source) == Scope::Voice)
            && self.scope(connection.target) == Scope::Voice
    }

    pub(crate) const fn connections(&self) -> &[Option<Connection>; CONNECTIONS] {
        &self.connections
    }

    pub(crate) const fn lanes(&self) -> &[Option<Lane>; LANES] {
        &self.lanes
    }

    /// Returns the parameters that take a value of each note, in the order of
    /// `NoteValue::ALL`.
    pub(crate) const fn note_targets(&self) -> &[Option<ParameterIndex>; NOTE_VALUES] {
        &self.note_targets
    }

    pub(crate) fn resting_value(&self, parameter: ParameterIndex) -> f32 {
        self.descriptor(parameter).map_or(0.0, |descriptor| {
            descriptor.curve().apply(Sum::from(self.base(parameter)))
        })
    }

    fn known(&self, parameter: ParameterIndex) -> Result<&'static Descriptor, PatchError> {
        self.descriptor(parameter)
            .ok_or(PatchError::UnknownParameter)
    }

    fn source_scope(&self, source: Source) -> Scope {
        match source {
            Source::Slot(slot) => self.slot(slot).map_or(Scope::Track, Modulator::scope),
            Source::Macro(_) => Scope::Track,
            Source::NoteLevel | Source::KeyTracking | Source::NoteRandom => Scope::Voice,
        }
    }

    fn check_connection(
        &self,
        index: ConnectionIndex,
        connection: Connection,
    ) -> Result<(), PatchError> {
        if self.known(connection.target)?.access() != Access::Modulated {
            return Err(PatchError::NotModulatable);
        }
        for source in connection.sources() {
            let Source::Slot(slot) = source else {
                continue;
            };
            if self.slot(slot).is_none() {
                return Err(PatchError::EmptySlot);
            }
            if matches!(Place::of(connection.target), Place::Slot(target) if target <= slot) {
                return Err(PatchError::SlotOrder);
            }
        }
        let others = ConnectionIndex::all()
            .filter(|other| *other != index)
            .filter_map(|other| self.connection(other))
            .filter(|other| self.runs_per_voice(*other))
            .count();
        if self.runs_per_voice(connection) && others >= VOICE_CONNECTIONS {
            return Err(PatchError::TooManyVoiceConnections);
        }
        Ok(())
    }

    fn check_lane(&self, index: LaneIndex, lane: Lane) -> Result<(), PatchError> {
        if self.known(lane.parameter)?.access() == Access::Fixed {
            return Err(PatchError::NotAutomatable);
        }
        let is_taken = LaneIndex::all()
            .filter(|other| *other != index)
            .filter_map(|other| self.lane(other))
            .any(|other| other.parameter == lane.parameter);
        if is_taken {
            return Err(PatchError::AlreadyAutomated);
        }
        Ok(())
    }

    fn set_module(
        &mut self,
        place: Place,
        module: Option<&'static ModuleDescriptor>,
    ) -> Result<(), PatchError> {
        let parameters = module.map_or(&[][..], ModuleDescriptor::parameters);
        let entry = match place {
            Place::Instrument => &mut self.instrument,
            Place::Insert(insert) => self
                .inserts
                .get_mut(insert.position())
                .ok_or(PatchError::NotAModulePlace)?,
            Place::NoteEffects => &mut self.note_effects,
            Place::Channel => &mut self.channel,
            Place::Slot(_) => return Err(PatchError::NotAModulePlace),
        };
        if parameters.len() > place.positions().len() {
            return Err(PatchError::ModuleTooLarge);
        }
        if place == Place::Channel && module.is_some() {
            let macros = parameters
                .iter()
                .take(MACROS)
                .filter(|descriptor| descriptor.access() == Access::AutomatedOnly)
                .count();
            if macros < MACROS {
                return Err(PatchError::MissingMacros);
            }
        }
        *entry = module;
        if place == Place::Instrument {
            self.note_targets = NoteValue::ALL.map(|value| {
                let is_target = |descriptor: &Descriptor| descriptor.note_value() == Some(value);
                place.parameter(parameters.iter().position(is_target)?)
            });
        }
        self.reset_parameters(place);
        Ok(())
    }

    fn set_slot(
        &mut self,
        slot: SlotIndex,
        modulator: Option<Modulator>,
    ) -> Result<(), PatchError> {
        let place = Place::Slot(slot);
        let previous = self.slot(slot);
        let keeps_parameters = previous.map(Modulator::kind) == modulator.map(Modulator::kind);
        let Some(entry) = self.slots.get_mut(slot.position()) else {
            return Err(PatchError::EmptySlot);
        };
        *entry = modulator;

        let voice_connections = self
            .connections
            .iter()
            .flatten()
            .copied()
            .filter(|connection| keeps_parameters || !place.contains(connection.target))
            .filter(|connection| self.runs_per_voice(*connection))
            .count();
        if voice_connections > VOICE_CONNECTIONS {
            if let Some(entry) = self.slots.get_mut(slot.position()) {
                *entry = previous;
            }
            return Err(PatchError::TooManyVoiceConnections);
        }

        if !keeps_parameters {
            self.reset_parameters(place);
            if let Some(steps) = self.steps.get_mut(slot.position()) {
                *steps = [Amount::ZERO; STEPS];
            }
        }
        if modulator.is_none() {
            for entry in &mut self.connections {
                *entry = entry.filter(|connection| !connection.reads(Source::Slot(slot)));
            }
        }
        Ok(())
    }

    fn reset_parameters(&mut self, place: Place) {
        let defaults = self
            .module(place)
            .map_or(&[][..], ModuleDescriptor::parameters)
            .iter()
            .map(Descriptor::default_value)
            .chain(core::iter::repeat(Norm::ZERO));
        if let Some(bases) = self.bases.get_mut(place.positions()) {
            for (base, default) in bases.iter_mut().zip(defaults) {
                *base = default;
            }
        }
        for entry in &mut self.connections {
            *entry = entry.filter(|connection| !place.contains(connection.target));
        }
        for entry in &mut self.lanes {
            *entry = entry.filter(|lane| !place.contains(lane.parameter));
        }
    }
}
