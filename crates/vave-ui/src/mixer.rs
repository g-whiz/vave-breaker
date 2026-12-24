use vave_seq::{TRACKS, TrackIndex};

/// The value of a level, a send, or a side that is turned up fully.
pub(crate) const FULL: i16 = 128;

/// A row of the mixer, which holds one value of each track.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine that plays the mixer has to know every value"
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MixerRow {
    /// The level, from 0 to 128.
    #[default]
    Level,
    /// The place between left and right, from -128 to 128.
    Pan,
    /// The send to the delay, from 0 to 128.
    Delay,
    /// The send to the reverb, from 0 to 128.
    Reverb,
}

impl MixerRow {
    pub(crate) const ALL: [Self; 4] = [Self::Level, Self::Pan, Self::Delay, Self::Reverb];
}

/// An effect that tracks send to.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine that plays the mixer has to know every send"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Send {
    /// The delay.
    Delay,
    /// The reverb.
    Reverb,
}

/// The channel of a track in the mixer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strip {
    values: [i16; MixerRow::ALL.len()],
    pub(crate) is_muted: bool,
    pub(crate) is_solo: bool,
    /// The sends that a held key turns up fully.
    pub(crate) throws: [bool; 2],
}

impl Strip {
    const fn new(values: [i16; MixerRow::ALL.len()]) -> Self {
        Self {
            values,
            is_muted: false,
            is_solo: false,
            throws: [false; 2],
        }
    }

    /// Returns the value in a row, without the throws.
    #[must_use]
    pub const fn value(&self, row: MixerRow) -> i16 {
        self.values[row as usize]
    }

    /// Returns what the track sends to an effect, from 0 to 128. A throw sends all.
    #[must_use]
    pub const fn send(&self, send: Send) -> i16 {
        if self.throws[send as usize] {
            return FULL;
        }
        self.value(match send {
            Send::Delay => MixerRow::Delay,
            Send::Reverb => MixerRow::Reverb,
        })
    }

    pub(crate) fn change(&mut self, row: MixerRow, difference: i16) {
        let lowest = match row {
            MixerRow::Pan => -FULL,
            MixerRow::Level | MixerRow::Delay | MixerRow::Reverb => 0,
        };
        let value = &mut self.values[row as usize];
        *value = value.saturating_add(difference).clamp(lowest, FULL);
    }
}

/// The levels, places, and sends of all tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mixer([Strip; TRACKS]);

impl Mixer {
    pub(crate) const START: Self = Self([
        Strip::new([100, 0, 0, 8]),
        Strip::new([88, 0, 0, 8]),
        Strip::new([92, 0, 0, 0]),
        Strip::new([72, 0, 40, 64]),
    ]);

    /// Returns the channel of a track.
    #[must_use]
    pub fn strip(&self, track: TrackIndex) -> &Strip {
        self.0
            .get(usize::from(track.number()))
            .unwrap_or(&self.0[0])
    }

    pub(crate) fn strip_mut(&mut self, track: TrackIndex) -> Option<&mut Strip> {
        self.0.get_mut(usize::from(track.number()))
    }

    /// Returns whether a track sounds. It does not while it is muted, or while
    /// another track is solo and it is not.
    #[must_use]
    pub fn is_heard(&self, track: TrackIndex) -> bool {
        let strip = self.strip(track);
        !strip.is_muted && (strip.is_solo || !self.0.iter().any(|strip| strip.is_solo))
    }
}
