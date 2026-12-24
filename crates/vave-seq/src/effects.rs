use vave_mod::{
    Access, Curve, Descriptor, LaneIndex, ModuleDescriptor, ModuleKind, Norm, Patch, Place, Unit,
};

use crate::{
    BuiltInTuning, ClipStep, ClipView, FineOffset, Key, Mode, NoteNumber, OCTAVE, Pitch, Song,
    TunedPitch, Tuning, UserTuningIndex,
};

const KEY: u8 = 0;
const MODE: u8 = 1;
const RULE: u8 = 2;
const TUNING: u8 = 3;

/// The number of parameters that the crate reads itself.
const PARAMETERS: usize = 4;

const KEYS: &[&str] = &[
    "Project", "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const RULES: &[&str] = &["Nearest", "Up", "Drop"];
const TUNINGS: &[&str] = &[
    "Off", "Rast", "Bayati", "Sikah", "Huzam", "Saba", "User 1", "User 2", "User 3", "User 4",
];

const _: () = {
    assert!(KEYS.len() == 1 + OCTAVE);
    assert!(TUNINGS.len() == 1 + BuiltInTuning::ALL.len() + crate::USER_TUNINGS);
};

/// The note effects of a track that plays melodies: the key, the mode, the rule
/// for notes outside the mode, and the tuning.
///
/// The first choice of the key and of the mode takes that of the project or of
/// the last scene that set one. A patch whose [`Place::NoteEffects`] holds
/// another module, or none, plays its notes in the chromatic mode of C and in
/// equal temperament, which suits drums and breaks.
///
/// # Examples
///
/// ```
/// use vave_mod::{Patch, PatchChange, Place};
///
/// let mut patch = Patch::new();
/// let effects = Some(&vave_seq::MELODIC_EFFECTS);
/// patch.apply(&PatchChange::Module(Place::NoteEffects, effects))?;
/// # Ok::<(), vave_mod::PatchError>(())
/// ```
pub static MELODIC_EFFECTS: ModuleDescriptor = ModuleDescriptor::declare(KIND, &DESCRIPTORS);

const KIND: ModuleKind = ModuleKind::new(0);

static DESCRIPTORS: [Descriptor; PARAMETERS] = [
    choice(KEY, "Key", KEYS),
    choice(MODE, "Mode", Mode::CHOICES),
    choice(RULE, "Out of mode", RULES),
    choice(TUNING, "Tuning", TUNINGS),
];

const fn choice(number: u8, name: &'static str, choices: &'static [&'static str]) -> Descriptor {
    let curve = Curve::Choices(choices);
    Descriptor::new(number, name, Unit::None, curve, Norm::ZERO).with_access(Access::AutomatedOnly)
}

/// The values that the lanes of the playing clip give to the note effects.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Automation([Option<Norm>; PARAMETERS]);

impl Automation {
    pub(crate) const NONE: Self = Self([None; PARAMETERS]);

    /// Reads the values that apply from a step of a clip on.
    pub(crate) fn new(patch: &Patch, clip: ClipView<'_>, step: ClipStep) -> Self {
        if !has_effects(patch) {
            return Self::NONE;
        }
        let mut parameters = [None; PARAMETERS];
        for (number, parameter) in (0..).zip(&mut parameters) {
            *parameter = patch.parameter(Place::NoteEffects, number);
        }
        let mut values = Self::NONE;
        for lane in LaneIndex::all().filter_map(|lane| clip.lane(lane)) {
            let moved = Some(lane.settings().parameter());
            let place = parameters.iter().position(|parameter| *parameter == moved);
            if let Some(place) = place
                && let Some(value) = values.0.get_mut(place)
            {
                *value = lane.value_from(step);
            }
        }
        values
    }
}

fn has_effects(patch: &Patch) -> bool {
    patch
        .module(Place::NoteEffects)
        .is_some_and(|module| module.kind() == KIND)
}

/// What happens to a fixed note that the mode does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OutsideMode {
    Nearest,
    Up,
    Drop,
}

/// The key and the mode of a track, as they apply to the notes that start now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Scale {
    pub(crate) key: Key,
    pub(crate) mode: Mode,
    outside_mode: OutsideMode,
}

/// The note effects of a track, as they apply to the notes that start now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Effects {
    scale: Scale,
    /// The choice of the tuning, where 0 is equal temperament.
    tuning: u8,
}

const _: () = assert!(size_of::<StepEffects>() == 24);

/// The note effects of a track at a step.
///
/// Within a block, no patch and no clip changes. The effects of a step are therefore
/// computed once for all of its notes in the block.
#[derive(Clone, Debug)]
pub(crate) struct StepEffects {
    automation: Automation,
    /// The step that gave the automation in this block.
    step: Option<ClipStep>,
    /// The effects with the key and the mode that completed them.
    effects: Option<((Key, Mode), Effects)>,
}

impl StepEffects {
    pub(crate) const NONE: Self = Self {
        automation: Automation::NONE,
        step: None,
        effects: None,
    };

    /// Returns the values that the lanes gave at the step.
    pub(crate) const fn automation(&self) -> &Automation {
        &self.automation
    }

    /// Returns whether [`read`](Self::read) has read this step in this block.
    pub(crate) fn is_of(&self, step: ClipStep) -> bool {
        self.step == Some(step)
    }

    /// Keeps the automation and forgets what depends on the patch and on the clip.
    pub(crate) const fn begin_block(&mut self) {
        self.step = None;
        self.effects = None;
    }

    /// Reads the values that apply from a step of a clip on.
    pub(crate) fn read(&mut self, patch: &Patch, clip: ClipView<'_>, step: ClipStep) {
        self.automation = Automation::new(patch, clip, step);
        self.step = Some(step);
        self.effects = None;
    }

    /// Returns the effects, which `project` completes.
    pub(crate) fn effects(&mut self, patch: &Patch, project: (Key, Mode)) -> Effects {
        match self.effects {
            Some((completed_by, effects)) if completed_by == project => effects,
            _ => {
                let effects = Effects::new(patch, &self.automation, project);
                self.effects = Some((project, effects));
                effects
            }
        }
    }
}

/// Returns the entry of a choice, which a lane or else the patch selects.
fn entry(patch: &Patch, automation: &Automation, number: u8, choices: &[&str]) -> u8 {
    let automated = automation.0.get(usize::from(number)).copied().flatten();
    let base = || {
        patch
            .parameter(Place::NoteEffects, number)
            .map_or(Norm::ZERO, |parameter| patch.base(parameter))
    };
    let count = u8::try_from(choices.len()).unwrap_or(u8::MAX);
    automated.unwrap_or_else(base).choice(count)
}

impl Scale {
    pub(crate) const CHROMATIC: Self = Self {
        key: Key::C,
        mode: Mode::Chromatic,
        outside_mode: OutsideMode::Nearest,
    };

    /// Reads the parameters of a track, which `project` completes.
    pub(crate) fn new(patch: &Patch, automation: &Automation, project: (Key, Mode)) -> Self {
        if !has_effects(patch) {
            return Self::CHROMATIC;
        }
        let key = entry(patch, automation, KEY, KEYS)
            .checked_sub(1)
            .and_then(|key| Key::new(key).ok());
        let mode = entry(patch, automation, MODE, Mode::CHOICES)
            .checked_sub(1)
            .and_then(|mode| Mode::ALL.get(usize::from(mode)).copied());
        Self {
            key: key.unwrap_or(project.0),
            mode: mode.unwrap_or(project.1),
            outside_mode: match entry(patch, automation, RULE, RULES) {
                0 => OutsideMode::Nearest,
                1 => OutsideMode::Up,
                _ => OutsideMode::Drop,
            },
        }
    }

    /// Returns the note that a pitch plays, or `None` when it does not play.
    pub(crate) fn note(self, pitch: Pitch) -> Option<NoteNumber> {
        let note = match pitch {
            Pitch::Degree(degree) => return Some(self.mode.note(degree, self.key)),
            Pitch::Note(note) => i32::from(note.number()),
        };
        let has_note = |note: &i32| self.mode.contains(*note, self.key);
        if has_note(&note) {
            return Some(NoteNumber::folded(note));
        }
        let above = || (note + 1..=note + 6).find(has_note);
        let note = match self.outside_mode {
            OutsideMode::Nearest => (1..=6)
                .flat_map(|distance| [note - distance, note + distance])
                .find(has_note),
            OutsideMode::Up => above(),
            OutsideMode::Drop => None,
        };
        note.map(NoteNumber::folded)
    }
}

impl Effects {
    /// Reads the parameters of a track, which `project` completes.
    fn new(patch: &Patch, automation: &Automation, project: (Key, Mode)) -> Self {
        let tuning = if has_effects(patch) {
            entry(patch, automation, TUNING, TUNINGS)
        } else {
            0
        };
        Self {
            scale: Scale::new(patch, automation, project),
            tuning,
        }
    }

    /// Returns the note that a pitch plays, or `None` when it does not play.
    pub(crate) fn note(self, pitch: Pitch) -> Option<NoteNumber> {
        self.scale.note(pitch)
    }

    /// Returns the pitch of a note after tuning.
    pub(crate) fn pitch(
        self,
        song: &Song,
        note: NoteNumber,
        fine_offset: FineOffset,
    ) -> TunedPitch {
        let tuning = self.tuning.checked_sub(1).map(|tuning| {
            let built_in = BuiltInTuning::ALL.get(usize::from(tuning));
            let user = || tuning.checked_sub(BuiltInTuning::COUNT);
            let user = || UserTuningIndex::new(user()?).ok();
            built_in
                .map(|tuning| tuning.table())
                .or_else(|| user().map(|index| song.tuning(index)))
                .unwrap_or(&Tuning::EQUAL)
        });
        let tuning = tuning.unwrap_or(&Tuning::EQUAL);
        tuning.pitch(note, fine_offset, self.scale.key)
    }
}
