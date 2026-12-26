//! The channel of a track, which sets its level, its place, and its sends.

use vave_dsp::{Ramp, StereoGain};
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
    /// What moves the sound, or `None` before the first tick.
    motion: Option<Motion>,
}

/// The gains of both sides, and the ramps whose products they are.
///
/// The ramps move one step in each tick.
#[derive(Clone, Debug)]
struct Motion {
    level: Ramp,
    /// The pan that `balance` reaches.
    pan: f32,
    /// The factors with which the pan lowers the left and the right side.
    balance: [Ramp; 2],
    gain: StereoGain,
}

impl Motion {
    fn new(level: f32, pan: f32) -> Self {
        let [left, right] = balance(pan);
        Self {
            level: Ramp::new(level),
            pan,
            balance: [Ramp::new(left), Ramp::new(right)],
            gain: StereoGain::new(level * left, level * right),
        }
    }

    /// Moves the gains one tick ahead towards `level` and `pan`.
    ///
    /// `is_moved` tells for the number of a parameter whether something else than the user
    /// has given it its value.
    #[expect(
        clippy::float_cmp,
        reason = "a value that differs at all needs a new ramp"
    )]
    fn advance(&mut self, level: f32, pan: f32, is_moved: impl Fn(u8) -> bool) {
        let level_rests = level == self.level.target() && !self.level.is_ramping();
        let pan_rests = pan == self.pan && !self.balance.iter().any(Ramp::is_ramping);
        if level_rests && pan_rests {
            return;
        }
        let level = if level_rests {
            level
        } else {
            advance(&mut self.level, level, is_moved(number::LEVEL))
        };
        let [left, right] = &mut self.balance;
        let [left, right] = if pan_rests {
            [left.target(), right.target()]
        } else {
            self.pan = pan;
            let is_moved = is_moved(number::PAN);
            let ends = balance(pan);
            [
                advance(left, ends[0], is_moved),
                advance(right, ends[1], is_moved),
            ]
        };
        self.gain.set(level * left, level * right);
    }
}

fn balance(pan: f32) -> [f32; 2] {
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

/// The number of ticks in which a change that nothing but the user makes is over.
const TURN_TICKS: u16 = 4;

/// Moves a ramp one tick ahead towards `end` and returns its new value.
///
/// If something else than the user has given the parameter its value, the ramp is at its end
/// after this tick, also if it was on its way there.
#[expect(
    clippy::float_cmp,
    reason = "an end that differs at all needs a new ramp"
)]
#[inline]
fn advance(ramp: &mut Ramp, end: f32, is_moved: bool) -> f32 {
    if is_moved {
        ramp.set_target(end, 0);
        return end;
    }
    if end != ramp.target() {
        ramp.set_target(end, TURN_TICKS);
    }
    ramp.advance()
}

impl Channel {
    /// The channel of a track without a patch, which is silent.
    pub(crate) const EMPTY: Self = Self {
        table: ParameterTable::EMPTY,
        motion: None,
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
            motion: None,
        }
    }

    /// Changes the level and the place of a tick, and sets its sends.
    ///
    /// `modulation` has computed the values for the end of the tick. The gains reach a level
    /// or a pan that a lane, a modulator, or a new note has given its value at that end, as
    /// [`TrackModulation::is_moved`] says. Any other change of them takes 128 frames, because
    /// a turned knob or macro would click in a single tick. The level and the pan each move
    /// in a straight line. While both move, the gains move in a straight line over each
    /// tick. In the first tick, they are there at once. The function is safe to call in the
    /// audio path.
    pub fn process(&mut self, modulation: &TrackModulation, tick: &mut TickAudio<'_>) {
        let value = |number| self.table.track_value(modulation, number);
        let (level, pan) = (value(number::LEVEL), value(number::PAN));
        *tick.sends = number::SENDS.map(value);
        let motion = self.motion.get_or_insert_with(|| Motion::new(level, pan));
        motion.advance(level, pan, |number| {
            let parameter = self.table.get(number);
            parameter.is_some_and(|parameter| modulation.is_moved(parameter))
        });
        motion.gain.process(tick.left, tick.right);
    }
}
