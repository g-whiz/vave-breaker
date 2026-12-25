use vave_mod::{
    CHANNEL_PARAMETERS, INSERT_PARAMETERS, INSERTS, INSTRUMENT_PARAMETERS, ModulatorKind,
    ModuleDescriptor, ModuleKind, NOTE_EFFECT_PARAMETERS, Place,
};
use vave_seq::TRACKS;

use crate::{
    SharedPlace,
    counts::{
        BODY_BYTES, CHOPS, FORMAT_SLOTS, FULL_LISTS, MODULE_RECORD, SHARED_PARAMETERS,
        SHARED_PLACES, SLOT_RECORD, STEP_VALUES, VALUE,
    },
};

/// The modules that a place takes.
type Modules = &'static [&'static ModuleDescriptor];

/// An instrument, and the number of tracks that may use it at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instrument {
    module: &'static ModuleDescriptor,
    tracks: usize,
    has_chops: bool,
}

impl Instrument {
    /// Allows an instrument on `tracks` tracks at once.
    #[must_use]
    pub const fn new(module: &'static ModuleDescriptor, tracks: usize) -> Self {
        Self {
            module,
            tracks,
            has_chops: false,
        }
    }

    /// Lets the tracks of the instrument have chops, as a sampler does. A load refuses the
    /// chops of any other track.
    #[must_use]
    pub const fn with_chops(self) -> Self {
        Self {
            has_chops: true,
            ..self
        }
    }

    /// Returns the module.
    #[must_use]
    pub const fn module(&self) -> &'static ModuleDescriptor {
        self.module
    }

    /// Returns the number of tracks that may use the instrument at once.
    #[must_use]
    pub const fn tracks(&self) -> usize {
        self.tracks
    }

    /// Returns whether the instrument plays chops.
    #[must_use]
    pub const fn has_chops(&self) -> bool {
        self.has_chops
    }
}

/// The modules of a firmware by the places that take them.
#[derive(Clone, Copy, Debug)]
pub struct ModuleLists {
    instruments: &'static [Instrument],
    inserts: Modules,
    note_effects: Modules,
    channels: Modules,
    shared: [Modules; SHARED_PLACES],
}

impl Default for ModuleLists {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleLists {
    /// Creates empty lists.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            instruments: &[],
            inserts: &[],
            note_effects: &[],
            channels: &[],
            shared: [&[]; SHARED_PLACES],
        }
    }

    /// Sets the instruments.
    #[must_use]
    pub const fn with_instruments(self, instruments: &'static [Instrument]) -> Self {
        Self {
            instruments,
            ..self
        }
    }

    /// Sets the insert effects.
    #[must_use]
    pub const fn with_inserts(self, inserts: Modules) -> Self {
        Self { inserts, ..self }
    }

    /// Sets the modules for the note effects of a track.
    #[must_use]
    pub const fn with_note_effects(self, note_effects: Modules) -> Self {
        Self {
            note_effects,
            ..self
        }
    }

    /// Sets the channels.
    #[must_use]
    pub const fn with_channels(self, channels: Modules) -> Self {
        Self { channels, ..self }
    }

    /// Sets the modules for each place that all tracks share.
    #[must_use]
    pub const fn with_shared(self, shared: [Modules; SHARED_PLACES]) -> Self {
        Self { shared, ..self }
    }

    /// Returns the instruments.
    #[must_use]
    pub const fn instruments(&self) -> &'static [Instrument] {
        self.instruments
    }

    /// Returns the insert effects.
    #[must_use]
    pub const fn inserts(&self) -> &'static [&'static ModuleDescriptor] {
        self.inserts
    }

    /// Returns the modules for the note effects of a track.
    #[must_use]
    pub const fn note_effects(&self) -> &'static [&'static ModuleDescriptor] {
        self.note_effects
    }

    /// Returns the channels.
    #[must_use]
    pub const fn channels(&self) -> &'static [&'static ModuleDescriptor] {
        self.channels
    }

    /// Returns the modules for each place that all tracks share.
    #[must_use]
    pub const fn shared(&self) -> &[&'static [&'static ModuleDescriptor]; SHARED_PLACES] {
        &self.shared
    }
}

/// The reason why a [`Catalogue`] refuses its lists.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogueError {
    /// Two modules for the same place have the same kind.
    DuplicateKind,
    /// A parameter has the number 255, which the format cannot count.
    ParameterNumber,
    /// A module has more parameters than its place holds.
    ModuleTooLarge,
    /// The largest project would not fit into a flash place.
    ProjectTooLarge,
}

impl core::fmt::Display for CatalogueError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::DuplicateKind => "two modules of the same kind",
            Self::ParameterNumber => "parameter number too high",
            Self::ModuleTooLarge => "too many parameters for the place",
            Self::ProjectTooLarge => "largest project too large",
        })
    }
}

impl core::error::Error for CatalogueError {}

/// All modules that a firmware knows, by which a load finds those of a project.
///
/// # Examples
///
/// A constant evaluates the checks, so lists with a fault stop the compiler:
///
/// ```
/// use vave_mod::{MACRO_PARAMETERS, ModuleDescriptor, ModuleKind};
/// use vave_project::{Catalogue, ModuleLists};
/// use vave_seq::MELODIC_EFFECTS;
///
/// static CHANNEL: ModuleDescriptor =
///     ModuleDescriptor::declare(ModuleKind::new(0), &MACRO_PARAMETERS);
/// const CHANNELS: &[&ModuleDescriptor] = &[&CHANNEL];
/// const NOTE_EFFECTS: &[&ModuleDescriptor] = &[&MELODIC_EFFECTS];
/// static CATALOGUE: Catalogue = {
///     let lists = ModuleLists::new()
///         .with_channels(CHANNELS)
///         .with_note_effects(NOTE_EFFECTS);
///     match Catalogue::new(lists) {
///         Ok(catalogue) => catalogue,
///         Err(_) => panic!("the lists have a fault"),
///     }
/// };
/// assert!(CATALOGUE.largest_body() < 15_872);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Catalogue {
    lists: ModuleLists,
    largest_body: usize,
}

impl Catalogue {
    /// Checks the lists, and that every project with their modules fits into a
    /// flash place.
    ///
    /// # Errors
    ///
    /// Returns the first fault that it finds.
    pub const fn new(lists: ModuleLists) -> Result<Self, CatalogueError> {
        let mut size = FULL_LISTS;
        size += match largest_instruments(lists.instruments) {
            Ok(size) => size,
            Err(error) => return Err(error),
        };
        size += match largest_record(lists.inserts, INSERT_PARAMETERS) {
            Ok(size) => TRACKS * INSERTS * size,
            Err(error) => return Err(error),
        };
        size += match largest_record(lists.note_effects, NOTE_EFFECT_PARAMETERS) {
            Ok(size) => TRACKS * size,
            Err(error) => return Err(error),
        };
        size += match largest_record(lists.channels, CHANNEL_PARAMETERS) {
            Ok(size) => TRACKS * size,
            Err(error) => return Err(error),
        };
        size += match largest_slot() {
            Ok(size) => TRACKS * FORMAT_SLOTS * size,
            Err(error) => return Err(error),
        };
        let mut rest: &[Modules] = &lists.shared;
        while let [first, others @ ..] = rest {
            size += match largest_record(first, SHARED_PARAMETERS) {
                Ok(size) => size,
                Err(error) => return Err(error),
            };
            rest = others;
        }
        if size > BODY_BYTES {
            return Err(CatalogueError::ProjectTooLarge);
        }
        Ok(Self {
            lists,
            largest_body: size,
        })
    }

    /// Returns the number of bytes of the body of the largest project, which is
    /// at most 15,872.
    #[must_use]
    pub const fn largest_body(&self) -> usize {
        self.largest_body
    }

    /// Returns the lists, from which a screen can offer the modules.
    #[must_use]
    pub const fn lists(&self) -> &ModuleLists {
        &self.lists
    }

    /// Returns the module of a kind for a place of a track that is not a slot.
    pub(crate) fn module(
        &self,
        place: Place,
        kind: ModuleKind,
    ) -> Option<&'static ModuleDescriptor> {
        match place {
            Place::Instrument => self.instrument(kind).map(|entry| entry.module),
            Place::Insert(_) => find(self.lists.inserts, kind),
            Place::NoteEffects => find(self.lists.note_effects, kind),
            Place::Channel => find(self.lists.channels, kind),
            Place::Slot(_) => None,
        }
    }

    /// Returns the module of a kind for a place that all tracks share.
    pub(crate) fn shared(
        &self,
        place: SharedPlace,
        kind: ModuleKind,
    ) -> Option<&'static ModuleDescriptor> {
        find(self.lists.shared.get(usize::from(place.number()))?, kind)
    }

    /// Returns the number of tracks that may use an instrument.
    pub(crate) fn tracks(&self, kind: ModuleKind) -> usize {
        self.instrument(kind).map_or(0, |entry| entry.tracks)
    }

    /// Returns whether an instrument plays chops.
    pub(crate) fn has_chops(&self, kind: ModuleKind) -> bool {
        self.instrument(kind).is_some_and(|entry| entry.has_chops)
    }

    fn instrument(&self, kind: ModuleKind) -> Option<&'static Instrument> {
        let mut instruments = self.lists.instruments.iter();
        instruments.find(|entry| entry.module.kind() == kind)
    }
}

fn find(modules: Modules, kind: ModuleKind) -> Option<&'static ModuleDescriptor> {
    modules.iter().copied().find(|module| module.kind() == kind)
}

/// Returns the bytes of the values of a module, whose highest number decides on
/// their count.
const fn value_bytes(module: &ModuleDescriptor) -> Result<usize, CatalogueError> {
    let mut count = 0;
    let mut rest = module.parameters();
    while let [first, others @ ..] = rest {
        if first.number() == u8::MAX {
            return Err(CatalogueError::ParameterNumber);
        }
        if first.number() as usize >= count {
            count = first.number() as usize + 1;
        }
        rest = others;
    }
    Ok(count * VALUE)
}

/// Returns the bytes of a record of a module in a place for `capacity`
/// parameters.
const fn record(module: &ModuleDescriptor, capacity: usize) -> Result<usize, CatalogueError> {
    if module.parameters().len() > capacity {
        return Err(CatalogueError::ModuleTooLarge);
    }
    match value_bytes(module) {
        Ok(size) => Ok(MODULE_RECORD + size),
        Err(error) => Err(error),
    }
}

/// Checks that two modules for the same place have different kinds.
const fn check_kinds(
    first: &ModuleDescriptor,
    second: &ModuleDescriptor,
) -> Result<(), CatalogueError> {
    if first.kind().number() == second.kind().number() {
        Err(CatalogueError::DuplicateKind)
    } else {
        Ok(())
    }
}

const fn largest_record(modules: Modules, capacity: usize) -> Result<usize, CatalogueError> {
    let mut largest = 0;
    let mut rest = modules;
    while let [first, others @ ..] = rest {
        let mut following = others;
        while let [second, remaining @ ..] = following {
            if let Err(error) = check_kinds(first, second) {
                return Err(error);
            }
            following = remaining;
        }
        match record(first, capacity) {
            Ok(size) if size > largest => largest = size,
            Ok(_) => {}
            Err(error) => return Err(error),
        }
        rest = others;
    }
    Ok(largest)
}

/// Returns the most bytes that the instruments of all tracks can take together.
///
/// It keeps the largest record for each track, with the largest one first.
const fn largest_instruments(instruments: &[Instrument]) -> Result<usize, CatalogueError> {
    let mut largest = [0; TRACKS];
    let mut rest = instruments;
    while let [first, others @ ..] = rest {
        let mut following = others;
        while let [second, remaining @ ..] = following {
            if let Err(error) = check_kinds(first.module, second.module) {
                return Err(error);
            }
            following = remaining;
        }
        let mut size = match record(first.module, INSTRUMENT_PARAMETERS) {
            Ok(size) => size,
            Err(error) => return Err(error),
        };
        if first.has_chops {
            size += CHOPS;
        }
        let mut track = 0;
        while track < first.tracks && track < TRACKS {
            largest = insert_largest(largest, size);
            track += 1;
        }
        rest = others;
    }
    let mut sum = 0;
    let mut place = 0;
    while place < TRACKS {
        sum += largest[place];
        place += 1;
    }
    Ok(sum)
}

/// Inserts a size into sizes that descend, and drops the smallest one.
const fn insert_largest(mut largest: [usize; TRACKS], mut size: usize) -> [usize; TRACKS] {
    let mut place = 0;
    while place < TRACKS {
        if size > largest[place] {
            (size, largest[place]) = (largest[place], size);
        }
        place += 1;
    }
    largest
}

const fn largest_slot() -> Result<usize, CatalogueError> {
    let mut largest = 0;
    let mut rest: &[ModulatorKind] = &ModulatorKind::ALL;
    while let [kind, others @ ..] = rest {
        let mut size = match value_bytes(kind.descriptor()) {
            Ok(values) => SLOT_RECORD + values,
            Err(error) => return Err(error),
        };
        if matches!(kind, ModulatorKind::Steps) {
            size += STEP_VALUES;
        }
        if size > largest {
            largest = size;
        }
        rest = others;
    }
    Ok(largest)
}
