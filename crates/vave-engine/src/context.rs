//! What an instrument or an insert reads while it computes a control tick.
//!
//! The track lends a [`TickContext`] to its instrument and its inserts in each tick. A
//! [`ParameterTable`] finds the parameters of a module in it.

use vave_dsp::{drums::metal::Loops, filter::Output};
use vave_mod::{ModuleDescriptor, ParameterIndex, Patch, Place, TrackModulation, VoiceIndex};

use crate::Recording;

/// Makes a parameter of a kernel from a value and the name of its getter. A value outside the
/// range counts as the nearer end, and one that is not a number as the lower end.
macro_rules! limited {
    ($name:ident, $getter:ident, $value:expr) => {{
        let value: f32 = $value;
        $name::new(value).unwrap_or(if value > $name::MAX.$getter() {
            $name::MAX
        } else {
            $name::MIN
        })
    }};
}

pub(crate) use limited;

/// Returns the output that an entry of the list of filter types names.
pub(crate) fn filter_output(entry: f32) -> Output {
    if entry < 0.5 {
        Output::Low
    } else if entry < 1.5 {
        Output::Band
    } else {
        Output::High
    }
}

/// The modulation of the track after the present tick, the recordings, and the tempo.
#[derive(Clone, Copy, Debug)]
pub struct TickContext<'a> {
    modulation: &'a TrackModulation,
    recordings: &'a [Recording<'a>],
    quarter_notes_per_frame: f32,
    loops: Option<Loops<'a>>,
}

impl<'a> TickContext<'a> {
    /// Creates the context of a tick, after [`TrackModulation::tick`] has computed the
    /// values for its end.
    ///
    /// `quarter_notes_per_frame` is the tempo, which is finite and at least 0.
    #[must_use]
    pub const fn new(
        modulation: &'a TrackModulation,
        recordings: &'a [Recording<'a>],
        quarter_notes_per_frame: f32,
    ) -> Self {
        Self {
            modulation,
            recordings,
            quarter_notes_per_frame,
            loops: None,
        }
    }

    /// Lends the loops from which a drum kit plays hi-hats, cymbals, and cowbells.
    ///
    /// Without them, these sounds are silent.
    #[must_use]
    pub const fn with_loops(self, loops: Loops<'a>) -> Self {
        Self {
            loops: Some(loops),
            ..self
        }
    }

    /// Returns the modulation of the track.
    #[must_use]
    pub const fn modulation(&self) -> &'a TrackModulation {
        self.modulation
    }

    /// Returns all recordings.
    #[must_use]
    pub const fn recordings(&self) -> &'a [Recording<'a>] {
        self.recordings
    }

    /// Returns the tempo in quarter notes per frame.
    #[must_use]
    pub const fn quarter_notes_per_frame(&self) -> f32 {
        self.quarter_notes_per_frame
    }

    /// Returns the loops of [`with_loops`](Self::with_loops).
    #[must_use]
    pub const fn loops(&self) -> Option<Loops<'a>> {
        self.loops
    }
}

/// The places of the parameters of a module, found by their numbers.
///
/// `COUNT` is at least the [`table_size`] of the module, so that no parameter is left out.
/// The table is made once when the module enters the patch, and a lookup in it takes the
/// same time for each number.
///
/// # Examples
///
/// ```
/// use vave_engine::{KIT, context::{ParameterTable, table_size}};
/// use vave_mod::{PatchChange, Place, TrackModulation};
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&KIT)))?;
///
/// const SIZE: usize = table_size(&KIT);
/// let kit = ParameterTable::<SIZE>::new(modulation.patch(), Place::Instrument);
/// let level_of_second_hit = kit.track_value(&modulation, 26);
/// assert!((level_of_second_hit - 1.0).abs() < 1e-6);
/// assert_eq!(kit.get(31), None);
/// # Ok::<(), vave_mod::PatchError>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct ParameterTable<const COUNT: usize>([u16; COUNT]);

/// Returns the smallest size of a [`ParameterTable`] with a place for every parameter of
/// `module`: one more than its largest number.
///
/// Numbers can have gaps, so the result can be larger than the number of parameters.
///
/// # Examples
///
/// ```
/// use vave_engine::{SYNTHESIZER, context::{ParameterTable, table_size}};
///
/// type Table = ParameterTable<{ table_size(&SYNTHESIZER) }>;
/// assert_eq!(size_of::<Table>(), 2 * SYNTHESIZER.parameters().len());
/// ```
#[must_use]
pub const fn table_size(module: &ModuleDescriptor) -> usize {
    let mut size = 0;
    let mut rest = module.parameters();
    while let [first, others @ ..] = rest {
        let needed = first.number() as usize + 1;
        if needed > size {
            size = needed;
        }
        rest = others;
    }
    size
}

/// A number that no parameter of a track has.
const UNDECLARED: u16 = u16::MAX;

impl<const COUNT: usize> ParameterTable<COUNT> {
    /// A table without parameters.
    pub const EMPTY: Self = Self([UNDECLARED; COUNT]);

    /// Finds the parameters that the module in `place` declares.
    ///
    /// A parameter with a number from `COUNT` up is left out.
    ///
    /// The function goes through the table of the module once. It is safe to call in the
    /// audio path.
    #[must_use]
    pub fn new(patch: &Patch, place: Place) -> Self {
        let mut table = Self::EMPTY;
        for (descriptor, parameter) in patch.parameters(place) {
            if let Some(entry) = table.0.get_mut(usize::from(descriptor.number())) {
                *entry = parameter.number();
            }
        }
        table
    }

    /// Returns the parameter with a number, or `None` if the module declares none.
    #[inline]
    #[must_use]
    pub fn get(&self, number: u8) -> Option<ParameterIndex> {
        let index = self.0.get(usize::from(number))?;
        ParameterIndex::new(*index).ok()
    }

    /// Returns the value of a parameter for the whole track, or 0 for an undeclared one.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub fn track_value(&self, modulation: &TrackModulation, number: u8) -> f32 {
        self.get(number)
            .map_or(0.0, |parameter| modulation.track_value(parameter))
    }

    /// Returns the value of a parameter for a voice, or 0 for an undeclared one.
    ///
    /// The function is safe to call in the audio path.
    #[inline]
    #[must_use]
    pub fn voice_value(&self, modulation: &TrackModulation, number: u8, voice: VoiceIndex) -> f32 {
        self.get(number)
            .map_or(0.0, |parameter| modulation.voice_value(parameter, voice))
    }
}
