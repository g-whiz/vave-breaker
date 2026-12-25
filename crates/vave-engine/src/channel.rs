//! The channel of a track, which sets its level, its place, and its sends.

use vave_dsp::StereoGain;
use vave_mod::{Patch, Place, TrackModulation};

use crate::{
    CHANNEL,
    audio::TickAudio,
    context::{ParameterTable, table_size},
};

/// The numbers of the parameters.
mod number {
    pub(super) const LEVEL: u8 = 4;
    pub(super) const PAN: u8 = 5;
    pub(super) const SENDS: [u8; 2] = [6, 7];
}

/// The last step of a track, after its instrument and its inserts.
///
/// The pan is a balance: it lowers the channel on the other side and leaves the nearer one as
/// it is, so a stereo sound keeps its level on that side.
///
/// # Examples
///
/// ```
/// use vave_engine::{CHANNEL, TrackAudio, channel::Channel};
/// use vave_mod::{Norm, PatchChange, Place, SongPosition, TrackModulation};
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Channel, Some(&CHANNEL)))?;
/// for (number, value) in [(4, Norm::ONE), (5, Norm::ONE)] {
///     let parameter = modulation.patch().parameter(Place::Channel, number);
///     modulation.apply(&PatchChange::Base(parameter.ok_or("none")?, value))?;
/// }
/// modulation.tick(SongPosition::START);
///
/// let mut channel = Channel::new(modulation.patch());
/// let mut audio = TrackAudio::SILENT;
/// for (_, mut tick) in audio.ticks_mut() {
///     for samples in tick.channels() {
///         samples.fill(0.5);
///     }
///     channel.process(&modulation, &mut tick);
/// }
/// let [left, right] = audio.channels();
/// assert!(left.iter().all(|sample| *sample == 0.0));
/// assert!(right.iter().all(|sample| (sample - 0.5).abs() < 1e-6));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Channel {
    table: ParameterTable<{ table_size(&CHANNEL) }>,
    /// The gains of both sides, or `None` before the first tick.
    gain: Option<StereoGain>,
}

impl Channel {
    /// The channel of a track without a patch, which is silent.
    pub(crate) const EMPTY: Self = Self {
        table: ParameterTable::EMPTY,
        gain: None,
    };

    /// Finds the parameters again after the module of the channel has changed. The gains move
    /// on from where they are.
    pub(crate) fn follow(&mut self, patch: &Patch) {
        self.table = ParameterTable::new(patch, Place::Channel);
    }

    /// Creates the channel of a track whose patch holds [`CHANNEL`] in [`Place::Channel`].
    ///
    /// Without that module, the track is silent.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        Self {
            table: ParameterTable::new(patch, Place::Channel),
            gain: None,
        }
    }

    /// Changes the level and the place of a tick, and sets its sends.
    ///
    /// `modulation` has computed the values for the end of the tick. The gains move there in
    /// a straight line, except in the first tick, in which they are there at once. The
    /// function is safe to call in the audio path.
    pub fn process(&mut self, modulation: &TrackModulation, tick: &mut TickAudio<'_>) {
        let value = |number| self.table.track_value(modulation, number);
        let (level, pan) = (value(number::LEVEL), value(number::PAN));
        let left = level * (1.0 - pan).min(1.0);
        let right = level * (1.0 + pan).min(1.0);
        *tick.sends = number::SENDS.map(value);
        let gain = self.gain.get_or_insert(StereoGain::new(left, right));
        gain.set(left, right);
        gain.process(tick.left, tick.right);
    }
}
