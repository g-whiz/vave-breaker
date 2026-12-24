use vave_engine::chops::{Chop, Chops};
use vave_mod::{Curve, Descriptor, ModuleDescriptor, Norm, Patch, PatchChange, PatchError, Place};
use vave_seq::{
    Changed, Edit, EditError, History, HistoryError, Key, LaunchQuantization, Mode, OTHER_BYTES,
    Other, Song, Swing, SwingGrid, TRACKS, Tempo, TrackIndex,
};

use crate::{
    RangeError, SharedPlace,
    counts::{NAME_BYTES, SHARED_PARAMETERS, SHARED_PLACES},
};

/// The reason why a text is not a name.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// The text has more than 12 characters.
    TooLong,
    /// A character is not one of ASCII from the space to the tilde.
    Character,
    /// The text starts or ends with a space, which the screen would not show.
    OuterSpace,
}

impl core::fmt::Display for NameError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::TooLong => "name too long",
            Self::Character => "character not allowed",
            Self::OuterSpace => "space at an end of the name",
        })
    }
}

impl core::error::Error for NameError {}

/// The name of a project, with 0 to 12 characters.
///
/// # Examples
///
/// ```
/// use vave_project::ProjectName;
///
/// let name = ProjectName::new("Night bus 7")?;
/// assert_eq!(name.as_str(), "Night bus 7");
/// assert!(ProjectName::new("far too long a name").is_err());
/// # Ok::<(), vave_project::NameError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProjectName([u8; NAME_BYTES]);

impl ProjectName {
    /// The name of a project that shows its number.
    pub const EMPTY: Self = Self([0; NAME_BYTES]);

    /// Checks a name.
    ///
    /// # Errors
    ///
    /// Returns what is wrong with the text.
    pub const fn new(name: &str) -> Result<Self, NameError> {
        let mut bytes = [0; NAME_BYTES];
        let mut places: &mut [u8] = &mut bytes;
        let mut rest = name.as_bytes();
        if matches!(rest, [b' ', ..] | [.., b' ']) {
            return Err(NameError::OuterSpace);
        }
        while let [first, others @ ..] = rest {
            if !matches!(*first, b' '..=b'~') {
                return Err(NameError::Character);
            }
            let [place, free @ ..] = places else {
                return Err(NameError::TooLong);
            };
            *place = *first;
            (places, rest) = (free, others);
        }
        Ok(Self(bytes))
    }

    /// Reads a stored name, which bytes of 0 fill up.
    pub(crate) fn from_bytes(bytes: &[u8; NAME_BYTES]) -> Option<Self> {
        let length = bytes.iter().position(|byte| *byte == 0);
        let (text, padding) = bytes.split_at_checked(length.unwrap_or(NAME_BYTES))?;
        if padding.iter().any(|byte| *byte != 0) {
            return None;
        }
        Self::new(core::str::from_utf8(text).ok()?).ok()
    }

    pub(crate) const fn bytes(&self) -> &[u8; NAME_BYTES] {
        &self.0
    }

    /// Returns the name as text, which is empty for a project without a name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        let text = self.0.split(|byte| *byte == 0).next();
        text.and_then(|text| core::str::from_utf8(text).ok())
            .unwrap_or_default()
    }
}

/// The settings that a project gives to the sequencer as commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    tempo: Tempo,
    swing_grid: SwingGrid,
    swing_share: u8,
    key: Key,
    mode: Mode,
    quantization: LaunchQuantization,
}

impl Default for Settings {
    fn default() -> Self {
        Self::new()
    }
}

impl Settings {
    /// Creates the settings of an empty project, which are those of a new
    /// [`Sequencer`](vave_seq::Sequencer).
    #[must_use]
    pub const fn new() -> Self {
        const TEMPO: Tempo = match Tempo::new(12_000) {
            Ok(tempo) => tempo,
            Err(_) => Tempo::MIN,
        };
        Self {
            tempo: TEMPO,
            swing_grid: SwingGrid::Sixteenth,
            swing_share: 50,
            key: Key::C,
            mode: Mode::Chromatic,
            quantization: LaunchQuantization::Bar,
        }
    }

    /// Sets the tempo.
    #[must_use]
    pub const fn with_tempo(self, tempo: Tempo) -> Self {
        Self { tempo, ..self }
    }

    /// Sets the swing from its interval and the share of the first interval of a
    /// pair in percent.
    ///
    /// # Errors
    ///
    /// Returns [`RangeError`] when `share` lies outside 50 to 75.
    pub const fn with_swing(self, grid: SwingGrid, share: u8) -> Result<Self, RangeError> {
        if Swing::new(grid, share).is_err() {
            return Err(RangeError);
        }
        Ok(Self {
            swing_grid: grid,
            swing_share: share,
            ..self
        })
    }

    /// Sets the key and the mode.
    #[must_use]
    pub const fn with_mode(self, key: Key, mode: Mode) -> Self {
        Self { key, mode, ..self }
    }

    /// Sets the time for which launches wait.
    #[must_use]
    pub const fn with_quantization(self, quantization: LaunchQuantization) -> Self {
        Self {
            quantization,
            ..self
        }
    }

    /// Returns the tempo.
    #[must_use]
    pub const fn tempo(self) -> Tempo {
        self.tempo
    }

    /// Returns the swing for the sequencer.
    #[must_use]
    pub const fn swing(self) -> Swing {
        match Swing::new(self.swing_grid, self.swing_share) {
            Ok(swing) => swing,
            Err(_) => Swing::STRAIGHT,
        }
    }

    /// Returns the interval of the swing.
    #[must_use]
    pub const fn swing_grid(self) -> SwingGrid {
        self.swing_grid
    }

    /// Returns the share of the first interval of a pair, from 50 to 75 percent.
    #[must_use]
    pub const fn swing_share(self) -> u8 {
        self.swing_share
    }

    /// Returns the key.
    #[must_use]
    pub const fn key(self) -> Key {
        self.key
    }

    /// Returns the mode.
    #[must_use]
    pub const fn mode(self) -> Mode {
        self.mode
    }

    /// Returns the time for which launches wait.
    #[must_use]
    pub const fn quantization(self) -> LaunchQuantization {
        self.quantization
    }
}

/// The reason why a [`SharedModule`] refuses a table or a value.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedModuleError {
    /// The module has more parameters than a shared place holds.
    TooLarge,
    /// The module does not declare the parameter.
    UnknownParameter,
}

impl core::fmt::Display for SharedModuleError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::TooLarge => "too many parameters for a shared place",
            Self::UnknownParameter => "unknown parameter",
        })
    }
}

impl core::error::Error for SharedModuleError {}

/// What a place for a module that all tracks share holds, such as the mixer: a
/// module with a value for each parameter, or nothing.
///
/// # Examples
///
/// ```
/// use vave_mod::{Curve, Descriptor, ModuleDescriptor, ModuleKind, Norm, Unit};
/// use vave_project::SharedModule;
///
/// const LEVEL: Curve = Curve::Decibels { min: -60.0, max: 0.0 };
/// static PARAMETERS: [Descriptor; 1] =
///     [Descriptor::new(0, "Level", Unit::Decibels, LEVEL, Norm::ONE)];
/// static MIXER: ModuleDescriptor = ModuleDescriptor::declare(ModuleKind::new(0), &PARAMETERS);
///
/// let mut mixer = SharedModule::new(&MIXER)?;
/// assert_eq!(mixer.value(0), Some(Norm::ONE));
/// mixer.set(0, Norm::HALF)?;
/// assert_eq!(mixer.value(0), Some(Norm::HALF));
/// # Ok::<(), vave_project::SharedModuleError>(())
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SharedModule {
    module: Option<&'static ModuleDescriptor>,
    values: [Norm; SHARED_PARAMETERS],
}

impl SharedModule {
    /// A place without a module.
    pub const EMPTY: Self = Self {
        module: None,
        values: [Norm::ZERO; SHARED_PARAMETERS],
    };

    /// Creates a module whose parameters have their default values.
    ///
    /// # Errors
    ///
    /// Returns [`SharedModuleError::TooLarge`] when the module has more than 12
    /// parameters.
    pub fn new(module: &'static ModuleDescriptor) -> Result<Self, SharedModuleError> {
        if module.parameters().len() > SHARED_PARAMETERS {
            return Err(SharedModuleError::TooLarge);
        }
        let mut shared = Self {
            module: Some(module),
            ..Self::EMPTY
        };
        for (value, descriptor) in shared.values.iter_mut().zip(module.parameters()) {
            *value = descriptor.default_value();
        }
        Ok(shared)
    }

    /// Returns the module, if there is one.
    #[must_use]
    pub const fn module(&self) -> Option<&'static ModuleDescriptor> {
        self.module
    }

    /// Returns the value of the parameter with this number.
    #[must_use]
    pub fn value(&self, number: u8) -> Option<Norm> {
        self.values.get(self.position(number)?).copied()
    }

    /// Sets the value of the parameter with this number.
    ///
    /// # Errors
    ///
    /// Returns [`SharedModuleError::UnknownParameter`] when the module does not
    /// declare it.
    pub fn set(&mut self, number: u8, value: Norm) -> Result<(), SharedModuleError> {
        let entry = self
            .position(number)
            .and_then(|position| self.values.get_mut(position))
            .ok_or(SharedModuleError::UnknownParameter)?;
        *entry = value;
        Ok(())
    }

    /// Returns the curve of the parameter with this number.
    pub(crate) fn curve(&self, number: u8) -> Option<Curve> {
        let parameters = self.module?.parameters();
        parameters
            .get(self.position(number)?)
            .map(Descriptor::curve)
    }

    fn position(&self, number: u8) -> Option<usize> {
        self.module?
            .parameters()
            .iter()
            .position(|descriptor| descriptor.number() == number)
    }
}

/// Everything that a save writes and a load fills.
///
/// The value takes about 15 KiB. A constant or a static holds the result of
/// [`new`](Self::new) without the temporary copies that a call at run time puts
/// on the stack.
///
/// # Examples
///
/// ```
/// use vave_project::{Project, ProjectName};
/// use vave_seq::{Edit, Tempo};
///
/// let mut project = Project::new();
/// project.set_name(ProjectName::new("Harbour")?);
/// project.edit_song(&Edit::Seed(7))?;
/// let settings = project.settings_mut();
/// *settings = settings.with_tempo(Tempo::new(9_050)?);
/// assert_eq!(project.song().seed(), 7);
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Project {
    song: Song,
    patches: [Patch; TRACKS],
    chops: [Chops; TRACKS],
    shared: [SharedModule; SHARED_PLACES],
    settings: Settings,
    name: ProjectName,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// Creates an empty project without a name.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            song: Song::new(),
            patches: [const { Patch::new() }; TRACKS],
            chops: [const { Chops::new() }; TRACKS],
            shared: [SharedModule::EMPTY; SHARED_PLACES],
            settings: Settings::new(),
            name: ProjectName::EMPTY,
        }
    }

    /// Returns the name.
    #[must_use]
    pub const fn name(&self) -> &ProjectName {
        &self.name
    }

    /// Sets the name.
    pub const fn set_name(&mut self, name: ProjectName) {
        self.name = name;
    }

    /// Returns the clips, scenes, and tunings, and the seed.
    #[must_use]
    pub const fn song(&self) -> &Song {
        &self.song
    }

    /// Returns the sound of each track.
    #[must_use]
    pub const fn patches(&self) -> &[Patch; TRACKS] {
        &self.patches
    }

    /// Returns the chops of each track, of which only a sampler plays any.
    #[must_use]
    pub const fn chops(&self) -> &[Chops; TRACKS] {
        &self.chops
    }

    /// Returns the settings.
    #[must_use]
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Returns the modules that all tracks share, by the number of their place.
    #[must_use]
    pub const fn shared(&self) -> &[SharedModule; SHARED_PLACES] {
        &self.shared
    }

    /// Changes the clips, the scenes, the tunings, or the seed, without an undo. A
    /// [`History`] of the project then forgets its steps at its next call.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::NoParameter`] for a lane whose parameter no module of the
    /// track has, or the reason why the song refuses the edit. Either leaves the project
    /// as it was.
    pub fn edit_song(&mut self, edit: &Edit) -> Result<(), EditError> {
        self.check_parameter(edit)?;
        self.song.apply(edit)
    }

    fn check_parameter(&self, edit: &Edit) -> Result<(), EditError> {
        if let Edit::Lane(clip, _, Some(settings)) = *edit {
            let patch = self.patches.get(usize::from(clip.track().number()));
            patch
                .and_then(|patch| patch.descriptor(settings.parameter()))
                .ok_or(EditError::NoParameter)?;
        }
        Ok(())
    }

    /// Changes the clips, the scenes, the tunings, or the seed, and adds the change to
    /// the present step of `history`.
    ///
    /// A history belongs to one value of this type. A load into it empties the history,
    /// but a program that puts another value in its place calls [`History::clear`].
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_project::Project;
    /// use vave_seq::{Changed, Edit, History};
    ///
    /// let (mut project, mut history) = (Project::new(), History::new());
    /// project.edit_song_in(&mut history, &Edit::Seed(7))?;
    /// history.end_step(project.song());
    ///
    /// let changed = project.undo(&mut history, |other| other.value());
    /// assert_eq!((changed, project.song().seed()), (Some(Changed::Seed), 0));
    /// project.redo(&mut history, |other| other.value());
    /// assert_eq!(project.song().seed(), 7);
    /// # Ok::<(), vave_seq::HistoryError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the same reasons as [`edit_song`](Self::edit_song), or that the step has no
    /// room for the change. Each leaves the project as it was.
    pub fn edit_song_in(&mut self, history: &mut History, edit: &Edit) -> Result<(), HistoryError> {
        self.check_parameter(edit).map_err(HistoryError::Edit)?;
        history.apply(&mut self.song, edit)
    }

    /// Takes back the last step of `history`, as [`History::undo`] describes it.
    pub fn undo(
        &mut self,
        history: &mut History,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        history.undo(&mut self.song, exchange)
    }

    /// Does the step of `history` again that was undone last, as [`History::redo`]
    /// describes it.
    pub fn redo(
        &mut self,
        history: &mut History,
        exchange: impl FnMut(Other) -> [u8; OTHER_BYTES],
    ) -> Option<Changed> {
        history.redo(&mut self.song, exchange)
    }

    /// Changes the sound of a track, and removes the automation lanes whose parameter
    /// goes away. Choosing an instrument, even the same one again, or none also empties the
    /// chops of the track.
    ///
    /// # Errors
    ///
    /// Returns the reason why the patch refuses the change, which leaves the project as
    /// it was.
    pub fn change_patch(
        &mut self,
        track: TrackIndex,
        change: &PatchChange,
    ) -> Result<(), PatchError> {
        let patch = of_track(&mut self.patches, track.number());
        self.song.change_patch(track, patch, change)?;
        if matches!(change, PatchChange::Module(Place::Instrument, _)) {
            *self.chops_mut(track) = Chops::new();
        }
        Ok(())
    }

    /// Returns the chops of a track, for a change.
    ///
    /// The project does not know which instruments play chops, so every track takes them.
    /// Only a save refuses a project with chops on a track without a sampler.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_engine::chops::Chop;
    /// use vave_project::Project;
    /// use vave_seq::TrackIndex;
    ///
    /// let mut project = Project::new();
    /// let chop = Chop::new(2, 1000, 6000)?;
    /// project.chops_mut(TrackIndex::new(1)?).set(7, Some(chop))?;
    /// assert_eq!(project.chops()[1].get(7), Some(chop));
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub const fn chops_mut(&mut self, track: TrackIndex) -> &mut Chops {
        of_track(&mut self.chops, track.number())
    }

    /// Returns the settings, for a change.
    pub const fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// Returns the modules that all tracks share, for a change.
    pub const fn shared_mut(&mut self) -> &mut [SharedModule; SHARED_PLACES] {
        &mut self.shared
    }

    /// Empties the project. A new one would take more than the stack of the
    /// device.
    pub(crate) fn clear(&mut self) {
        const PATCH: &Patch = &Patch::new();
        let _is_reset = self.song.apply(&Edit::Reset).is_ok();
        for patch in &mut self.patches {
            patch.clone_from(PATCH);
        }
        self.chops = [const { Chops::new() }; TRACKS];
        self.shared = [SharedModule::EMPTY; SHARED_PLACES];
        self.settings = Settings::new();
        self.name = ProjectName::EMPTY;
    }

    pub(crate) const fn patch_mut(&mut self, track: u8) -> &mut Patch {
        of_track(&mut self.patches, track)
    }

    pub(crate) fn set_chop(&mut self, track: u8, number: u8, chop: Chop) {
        let chops = of_track(&mut self.chops, track);
        let _is_set = chops.set(number, Some(chop)).is_ok();
    }

    pub(crate) fn set_shared(&mut self, place: SharedPlace, module: SharedModule) {
        if let Some(entry) = self.shared.get_mut(usize::from(place.number())) {
            *entry = module;
        }
    }

    /// Gives every patch the seed that follows from that of the project.
    pub(crate) fn set_patch_seeds(&mut self) {
        let project = self.song.seed();
        for (patch, track) in self.patches.iter_mut().zip(0..) {
            let _is_set = patch.apply(&PatchChange::Seed { project, track }).is_ok();
        }
    }
}

const fn of_track<T>(items: &mut [T; TRACKS], track: u8) -> &mut T {
    let [first, second, third, fourth] = items;
    match track {
        0 => first,
        1 => second,
        2 => third,
        _ => fourth,
    }
}
