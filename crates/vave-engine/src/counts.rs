use vave_mod::{ModuleDescriptor, ModuleKind, VOICES};
use vave_seq::TRACKS;

use crate::{KIT, SAMPLER};

/// The largest number of tracks that play a sampler.
pub const SAMPLER_TRACKS: usize = 1;

/// The largest number of tracks that play a drum kit.
pub const DRUM_TRACKS: usize = 2;

/// The largest number of drum hits of a track that sound at once, apart from the ends of
/// replaced ones.
pub const SOUNDING_HITS: usize = VOICES;

/// The largest number of voices of a synthesizer.
pub const SYNTHESIZER_VOICES: usize = VOICES;

/// The largest number of parameters whose values a [`TrackReport`](crate::TrackReport)
/// holds for the screen.
pub const SHOWN_PARAMETERS: usize = 8;

/// The largest number of single changes that a track takes in a block.
pub const PATCH_CHANGES: usize = 32;

/// The most memory that an instrument may take. A computer with addresses of 64 bits needs a
/// little more than the device.
pub(crate) const INSTRUMENT_BYTES: usize = if usize::BITS == 32 { 2816 } else { 2912 };

/// The most memory that a slot for an insert may take, with the insert that leaves it.
pub(crate) const INSERT_SLOT_BYTES: usize = 512;

/// An instrument that too many tracks play.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstrumentLimit {
    /// More than [`SAMPLER_TRACKS`] tracks play a sampler.
    Samplers,
    /// More than [`DRUM_TRACKS`] tracks play a drum kit.
    Drums,
}

impl core::fmt::Display for InstrumentLimit {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::Samplers => "too many tracks with a sampler",
            Self::Drums => "too many tracks with drums",
        })
    }
}

impl core::error::Error for InstrumentLimit {}

/// Checks how many tracks play an instrument that only some of them may play.
///
/// `kinds` holds the instrument of each track. A caller checks them before it changes an
/// instrument, because the tracks know nothing of each other.
///
/// # Examples
///
/// ```
/// use vave_engine::{SAMPLER, InstrumentLimit, KIT, check_instruments};
///
/// let (sampler, kit) = (Some(SAMPLER.kind()), Some(KIT.kind()));
/// assert_eq!(check_instruments([kit, sampler, kit, None]), Ok(()));
/// assert_eq!(
///     check_instruments([kit, kit, kit, None]),
///     Err(InstrumentLimit::Drums)
/// );
/// ```
///
/// # Errors
///
/// Returns the first limit that the instruments exceed.
pub fn check_instruments(kinds: [Option<ModuleKind>; TRACKS]) -> Result<(), InstrumentLimit> {
    let count = |module: &ModuleDescriptor| {
        let kinds = kinds.iter().flatten();
        kinds.filter(|kind| **kind == module.kind()).count()
    };
    if count(&SAMPLER) > SAMPLER_TRACKS {
        return Err(InstrumentLimit::Samplers);
    }
    if count(&KIT) > DRUM_TRACKS {
        return Err(InstrumentLimit::Drums);
    }
    Ok(())
}
