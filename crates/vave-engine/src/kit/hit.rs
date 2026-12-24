use vave_dsp::{
    StereoGain, TICK_FRAMES,
    drums::{
        clap::Clap,
        kick::Kick,
        metal::{Kind, Metal},
        snare::Snare,
    },
};
use vave_mod::{Amount, Norm, hash};
use vave_seq::NoteStart;

use super::{
    parts::Parts,
    settings::{HitParameters, number},
};
use crate::{Recording, TickBuffer, note::pan_gains, tables::models::Model};

/// What a hit needs of its note.
#[derive(Clone, Copy, Debug)]
pub(super) struct Note {
    /// The gain that the level of the note gives.
    gain: f32,
    /// The distance of the pitch from the number of the note, in semitones.
    offset: f32,
    pan: Amount,
    hit: u8,
}

impl Note {
    pub(super) fn new(start: NoteStart) -> Self {
        let level = Norm::from(start.level()).to_f32();
        let hit = start.number().number();
        Self {
            gain: level * level,
            offset: start.pitch().semitones() - f32::from(hit),
            pan: start.pan().into(),
            hit,
        }
    }

    pub(super) const fn hit(&self) -> u8 {
        self.hit
    }
}

/// Returns the seed of what is random in the hit of the note `count`, for a track with this
/// `seed`.
pub(super) fn seed(seed: u32, count: u32) -> u32 {
    const PURPOSE: u32 = u32::from_be_bytes(*b"hit ");
    hash(seed, &[PURPOSE, count])
}

/// The square waves of a tick, from which the hits of [`Metal`] play.
#[derive(Clone, Copy, Debug)]
pub(super) struct Squares {
    /// The narrow squares of the first two oscillators, for the cowbell.
    pub(super) pair: TickBuffer,
    /// The narrow squares of all oscillators, for the hi-hats.
    pub(super) all: TickBuffer,
    /// The wide squares of all oscillators, for the cymbal.
    pub(super) wide: TickBuffer,
}

/// A sounding hit.
#[derive(Clone, Debug)]
pub(super) struct Hit {
    sound: Sound,
    /// The gains of the level, the pan, and the level of the note.
    gain: StereoGain,
    /// The product of both levels.
    level: f32,
    note: Note,
    /// The entry of `Sample` with which the hit started.
    entry: u8,
    /// The choke group with which the hit started, or 0 for none.
    group: u8,
}

#[derive(Clone, Debug)]
enum Sound {
    Parts(Parts),
    Kick(Kick),
    Snare(Snare),
    /// A hi-hat, which plays from the narrow squares of all oscillators.
    Metal(Metal),
    /// The cymbal, which plays from the wide squares.
    Cymbal(Metal),
    /// The cowbell, which plays from the pair of oscillators.
    Cowbell(Metal),
    Clap(Clap),
}

/// What the other hits need to know of a hit before it starts.
#[derive(Clone, Copy, Debug)]
pub(super) struct Entrance {
    group: u8,
    is_metal: bool,
}

impl Entrance {
    pub(super) fn new(parameters: &HitParameters<'_>) -> Self {
        Self {
            group: parameters.choice(number::CHOKE),
            is_metal: matches!(
                Model::of(parameters.choice(number::SAMPLE)),
                Some(Model::Metal(_))
            ),
        }
    }

    /// Returns whether `other` ends when the hit starts.
    pub(super) const fn chokes(self, other: &Hit) -> bool {
        self.group != 0 && self.group == other.group
    }

    pub(super) const fn is_metal(self) -> bool {
        self.is_metal
    }
}

impl Hit {
    /// The caller stores the hit in its slot at once. A call would copy it on the way there.
    #[inline]
    pub(super) fn new(
        note: Note,
        seed: u32,
        parameters: &HitParameters<'_>,
        recordings: &[Recording<'_>],
    ) -> Self {
        let entry = parameters.choice(number::SAMPLE);
        let pitch = parameters.pitch() + note.offset;
        let sound = match Model::of(entry) {
            None => Sound::Parts(Parts::new(
                entry,
                seed,
                &parameters.parts(pitch),
                recordings,
            )),
            Some(Model::Kick(kind)) => Sound::Kick(Kick::new(kind, seed, parameters.kick(pitch))),
            Some(Model::Snare(kind)) => {
                Sound::Snare(Snare::new(kind, seed, parameters.snare(pitch)))
            }
            Some(Model::Metal(Kind::Cowbell)) => {
                Sound::Cowbell(Metal::new(Kind::Cowbell, seed, parameters.metal(pitch)))
            }
            Some(Model::Metal(Kind::Cymbal)) => {
                Sound::Cymbal(Metal::new(Kind::Cymbal, seed, parameters.metal(pitch)))
            }
            Some(Model::Metal(kind)) => {
                Sound::Metal(Metal::new(kind, seed, parameters.metal(pitch)))
            }
            Some(Model::Clap(kind)) => Sound::Clap(Clap::new(kind, seed, parameters.clap(pitch))),
        };
        let (level, [left, right]) = gains(&note, parameters);
        Self {
            sound,
            gain: StereoGain::new(left, right),
            level,
            note,
            entry,
            group: parameters.choice(number::CHOKE),
        }
    }

    /// Moves to the parameters of a tick.
    ///
    /// The sound keeps its settings while `Sample` names another entry than the one with which
    /// the hit started, because they can belong to another sound.
    pub(super) fn set(&mut self, parameters: &HitParameters<'_>, recordings: &[Recording<'_>]) {
        let (level, [left, right]) = gains(&self.note, parameters);
        self.level = level;
        self.gain.set(left, right);
        if parameters.choice(number::SAMPLE) != self.entry {
            return;
        }
        let pitch = parameters.pitch() + self.note.offset;
        match &mut self.sound {
            Sound::Parts(parts) => parts.set(self.entry, &parameters.parts(pitch), recordings),
            Sound::Kick(kick) => kick.set(parameters.kick(pitch)),
            Sound::Snare(snare) => snare.set(parameters.snare(pitch)),
            Sound::Metal(metal) | Sound::Cymbal(metal) | Sound::Cowbell(metal) => {
                metal.set(parameters.metal(pitch));
            }
            Sound::Clap(clap) => clap.set(parameters.clap(pitch)),
        }
    }

    /// Writes the frames from `start` to the end of a tick over `output`, ahead of the gain,
    /// and silence before them. Returns whether a recording failed.
    pub(super) fn render(
        &mut self,
        start: usize,
        recordings: &[Recording<'_>],
        squares: Option<&Squares>,
        output: &mut TickBuffer,
    ) -> bool {
        let (before, output) = output.split_at_mut(start);
        for sample in before {
            *sample = 0.0;
        }
        match &mut self.sound {
            Sound::Parts(parts) => {
                return parts.render(self.entry, recordings, output).is_err();
            }
            Sound::Kick(kick) => kick.render(output),
            Sound::Snare(snare) => snare.render(output),
            Sound::Metal(metal) => {
                render_metal(metal, squares.map(|squares| &squares.all), output);
            }
            Sound::Cymbal(metal) => {
                render_metal(metal, squares.map(|squares| &squares.wide), output);
            }
            Sound::Cowbell(metal) => {
                render_metal(metal, squares.map(|squares| &squares.pair), output);
            }
            Sound::Clap(clap) => clap.render(output),
        }
        false
    }

    /// Returns whether the hit has to play without the recording that it names.
    pub(super) const fn lacks_recording(&self) -> bool {
        matches!(&self.sound, Sound::Parts(parts) if parts.lacks_recording(self.entry))
    }

    pub(super) const fn gain(&self) -> &StereoGain {
        &self.gain
    }

    pub(super) const fn gain_mut(&mut self) -> &mut StereoGain {
        &mut self.gain
    }

    pub(super) const fn number(&self) -> u8 {
        self.note.hit
    }

    pub(super) const fn is_metal(&self) -> bool {
        matches!(
            self.sound,
            Sound::Metal(_) | Sound::Cymbal(_) | Sound::Cowbell(_)
        )
    }

    pub(super) const fn is_cymbal(&self) -> bool {
        matches!(self.sound, Sound::Cymbal(_))
    }

    /// Returns the present level with all gains but that of the pan.
    pub(super) fn loudness(&self) -> f32 {
        let level = match &self.sound {
            Sound::Parts(parts) => parts.level(),
            Sound::Kick(kick) => kick.level(),
            Sound::Snare(snare) => snare.level(),
            Sound::Metal(metal) | Sound::Cymbal(metal) | Sound::Cowbell(metal) => metal.level(),
            Sound::Clap(clap) => clap.level(),
        };
        level * self.level
    }

    pub(super) fn is_over(&self) -> bool {
        match &self.sound {
            Sound::Parts(parts) => parts.is_finished(),
            Sound::Kick(kick) => kick.is_finished(),
            Sound::Snare(snare) => snare.is_finished(),
            Sound::Metal(metal) | Sound::Cymbal(metal) | Sound::Cowbell(metal) => {
                metal.is_finished()
            }
            Sound::Clap(clap) => clap.is_finished(),
        }
    }
}

/// Renders the frames at the end of a tick. Without the square waves, the hit is silent.
fn render_metal(metal: &mut Metal, squares: Option<&TickBuffer>, output: &mut [f32]) {
    let has_squares = squares.is_some();
    let squares = squares.unwrap_or(const { &[0.0; TICK_FRAMES as usize] });
    let (_, squares) = squares.split_at(squares.len().saturating_sub(output.len()));
    metal.render(squares, output);
    if !has_squares {
        output.fill(0.0);
    }
}

/// Returns the level of a hit and its gains for both channels.
fn gains(note: &Note, parameters: &HitParameters<'_>) -> (f32, [f32; 2]) {
    let level = note.gain * parameters.value(number::LEVEL);
    let gains = pan_gains(parameters.value(number::PAN), note.pan);
    (level, gains.map(|gain| gain * level))
}
