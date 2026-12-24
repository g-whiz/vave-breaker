use vave_mod::{InsertIndex, Interpolation, MacroIndex, Place, STEPS, Scope, SlotIndex, Source};
use vave_seq::{
    ClipIndex, ClipSwing, Launch, LaunchQuantization, Mode, Note, StepLength, SwingGrid, TrackIndex,
};

use crate::counts::FORMAT_SLOTS;

macro_rules! codes {
    ($write:ident, $read:ident: $name:ident { $($code:literal => $value:ident,)+ }) => {
        pub(crate) const fn $write(value: $name) -> u8 {
            match value {
                $($name::$value => $code,)+
            }
        }

        pub(crate) const fn $read(code: u8) -> Option<$name> {
            match code {
                $($code => Some($name::$value),)+
                _ => None,
            }
        }
    };
}

codes! {
    scope_code, scope: Scope { 0 => Track, 1 => Voice, }
}

codes! {
    step_length_code, step_length: StepLength {
        0 => Quarter,
        1 => Eighth,
        2 => EighthTriplet,
        3 => Sixteenth,
        4 => SixteenthTriplet,
        5 => ThirtySecond,
        6 => ThirtySecondTriplet,
    }
}

codes! {
    clip_swing_code, clip_swing: ClipSwing { 0 => Follows, 1 => Ignores, }
}

codes! {
    swing_grid_code, swing_grid: SwingGrid { 0 => Eighth, 1 => Sixteenth, }
}

codes! {
    interpolation_code, interpolation: Interpolation { 0 => Hold, 1 => Linear, 2 => Smooth, }
}

codes! {
    quantization_code, quantization: LaunchQuantization {
        0 => Off,
        1 => Sixteenth,
        2 => Quarter,
        3 => Bar,
        4 => TwoBars,
        5 => FourBars,
    }
}

codes! {
    mode_code, mode: Mode {
        0 => Chromatic,
        1 => Major,
        2 => NaturalMinor,
        3 => HarmonicMinor,
        4 => MelodicMinor,
        5 => Dorian,
        6 => Phrygian,
        7 => Lydian,
        8 => Mixolydian,
        9 => Locrian,
        10 => MajorPentatonic,
        11 => MinorPentatonic,
        12 => Blues,
        13 => Rast,
        14 => Bayati,
        15 => Sikah,
        16 => Huzam,
        17 => Saba,
    }
}

pub(crate) const PHANTOM_WRAP: u8 = 0;
pub(crate) const PHANTOM_HOLD: u8 = 1;
pub(crate) const PHANTOM_VALUE: u8 = 2;

pub(crate) const SEED_FROZEN: u8 = 0;
pub(crate) const SEED_NEW_AT_START: u8 = 1;

const KIND: u8 = 0xf0;
const NUMBER: u8 = 0x0f;

const SLOTS_PLACE: u8 = 0x20;

pub(crate) fn place_code(place: Place) -> u8 {
    match place {
        Place::Instrument => 0,
        Place::Insert(insert) => 1 + insert.number(),
        Place::NoteEffects => 4,
        Place::Channel => 5,
        Place::Slot(slot) => SLOTS_PLACE | slot.number(),
    }
}

pub(crate) fn place(code: u8) -> Option<Place> {
    module_place(code).or_else(|| {
        let slot = (code & KIND == SLOTS_PLACE).then(|| slot(code & NUMBER));
        slot.flatten().map(Place::Slot)
    })
}

/// Returns a place that is not a slot.
pub(crate) fn module_place(code: u8) -> Option<Place> {
    Some(match code {
        0 => Place::Instrument,
        1..=3 => Place::Insert(InsertIndex::new(code - 1).ok()?),
        4 => Place::NoteEffects,
        5 => Place::Channel,
        _ => return None,
    })
}

/// Returns every place that is not a slot, in the order of their codes.
pub(crate) fn module_places() -> impl Iterator<Item = Place> {
    (0..=u8::MAX).map_while(module_place)
}

pub(crate) fn slot(number: u8) -> Option<SlotIndex> {
    let is_known = usize::from(number) < FORMAT_SLOTS;
    is_known.then(|| SlotIndex::new(number).ok()).flatten()
}

pub(crate) const fn source_code(source: Source) -> u8 {
    match source {
        Source::NoteLevel => 0x01,
        Source::KeyTracking => 0x02,
        Source::NoteRandom => 0x03,
        Source::Macro(number) => 0x10 | number.number(),
        Source::Slot(slot) => 0x20 | slot.number(),
    }
}

pub(crate) fn source(code: u8) -> Option<Source> {
    Some(match code {
        0x01 => Source::NoteLevel,
        0x02 => Source::KeyTracking,
        0x03 => Source::NoteRandom,
        0x10..=0x1f => Source::Macro(MacroIndex::new(code & NUMBER).ok()?),
        0x20..=0x2f => Source::Slot(slot(code & NUMBER)?),
        _ => return None,
    })
}

pub(crate) const fn launch_code(launch: Launch) -> u8 {
    match launch {
        Launch::Keep => 0,
        Launch::Stop => 1,
        Launch::Start(clip) => 0x10 | clip.number(),
    }
}

pub(crate) fn launch(code: u8) -> Option<Launch> {
    Some(match code {
        0 => Launch::Keep,
        1 => Launch::Stop,
        0x10..=0x1f => Launch::Start(ClipIndex::new(code & NUMBER).ok()?),
        _ => return None,
    })
}

/// Returns every slot that the format has, in ascending order.
pub(crate) fn slots() -> impl Iterator<Item = SlotIndex> {
    (0..=u8::MAX).map_while(slot)
}

/// The number of values of a step modulator.
pub(crate) const STEP_COUNT: u8 = STEPS.to_le_bytes()[0];

/// The number of steps of a clip that no edit has changed.
pub(crate) const NEW_CLIP_STEPS: u8 = 16;

/// Returns the step and the pitch of a stored note, by which a clip sorts its
/// notes.
pub(crate) const fn note_order(bytes: &[u8; Note::BYTES]) -> [u8; 2] {
    let [step, _, _, pitch, ..] = *bytes;
    [step, pitch]
}

/// A part of the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Settings,
    Shared,
    Tunings,
    Scenes,
    Modules(TrackIndex),
    Slots(TrackIndex),
    Connections(TrackIndex),
    Clips(TrackIndex),
    Chops(TrackIndex),
}

impl Section {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Settings => 1,
            Self::Shared => 2,
            Self::Tunings => 3,
            Self::Scenes => 4,
            Self::Modules(track) => Self::track_code(track) | 1,
            Self::Slots(track) => Self::track_code(track) | 2,
            Self::Connections(track) => Self::track_code(track) | 3,
            Self::Clips(track) => Self::track_code(track) | 4,
            Self::Chops(track) => Self::track_code(track) | 5,
        }
    }

    pub(crate) fn from_code(code: u8) -> Option<Self> {
        let track = || TrackIndex::new((code >> 4).checked_sub(1)?).ok();
        Some(match (code >> 4, code & NUMBER) {
            (0, 1) => Self::Settings,
            (0, 2) => Self::Shared,
            (0, 3) => Self::Tunings,
            (0, 4) => Self::Scenes,
            (_, 1) => Self::Modules(track()?),
            (_, 2) => Self::Slots(track()?),
            (_, 3) => Self::Connections(track()?),
            (_, 4) => Self::Clips(track()?),
            (_, 5) => Self::Chops(track()?),
            _ => return None,
        })
    }

    pub(crate) const fn track(self) -> Option<TrackIndex> {
        match self {
            Self::Settings | Self::Shared | Self::Tunings | Self::Scenes => None,
            Self::Modules(track)
            | Self::Slots(track)
            | Self::Connections(track)
            | Self::Clips(track)
            | Self::Chops(track) => Some(track),
        }
    }

    const fn track_code(track: TrackIndex) -> u8 {
        (1 + track.number()) << 4
    }
}
