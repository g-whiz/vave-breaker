use vave_mod::Norm;

use crate::{
    ClipIndex, ClipStep, Key, Launch, LaunchQuantization, Mode, NoteNumber, Pitch, SceneIndex,
    Swing, TRACKS, Tempo, TrackIndex, effects::Scale,
};

const _: () = assert!(size_of::<Status>() == 124);

/// What a [`Sequencer`](crate::Sequencer) plays and what waits, at the start of
/// a block.
///
/// The value borrows nothing, so a program can take it between two blocks and
/// draw a screen from it while later blocks play.
/// [`Sequencer::status`](crate::Sequencer::status) returns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub(crate) tracks: [TrackStatus; TRACKS],
    /// The scene whose key and mode wait.
    pub(crate) waiting_mode: Option<SceneIndex>,
    pub(crate) tempo: Tempo,
    pub(crate) swing: Swing,
    pub(crate) quantization: LaunchQuantization,
    pub(crate) is_running: bool,
}

impl Status {
    /// Returns whether the song plays.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    /// Returns the tempo.
    #[must_use]
    pub const fn tempo(&self) -> Tempo {
        self.tempo
    }

    /// Returns the swing of the project.
    #[must_use]
    pub const fn swing(&self) -> Swing {
        self.swing
    }

    /// Returns the time for which the next launch would wait.
    #[must_use]
    pub const fn quantization(&self) -> LaunchQuantization {
        self.quantization
    }

    /// Returns whether a scene plays, which means that at least one track still
    /// does what the scene launched there.
    ///
    /// Two scenes can play at once, each on some of the tracks. A scene that
    /// launches nothing never plays. The scenes stay while the song is stopped,
    /// because the next start goes on with their clips.
    #[must_use]
    pub fn is_scene_playing(&self, scene: SceneIndex) -> bool {
        self.tracks.iter().any(|track| track.scene == Some(scene))
    }

    /// Returns whether a launch of a scene, or its key and mode, still wait.
    #[must_use]
    pub fn is_scene_waiting(&self, scene: SceneIndex) -> bool {
        let mut tracks = self.tracks.iter();
        self.waiting_mode == Some(scene) || tracks.any(|track| track.waiting_scene == Some(scene))
    }

    /// Returns what a track plays and what waits there.
    #[must_use]
    pub fn track(&self, track: TrackIndex) -> TrackStatus {
        let status = self.tracks.get(track.position());
        status.copied().unwrap_or(TrackStatus::EMPTY)
    }
}

/// What a track plays, and the launch that waits there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackStatus {
    pub(crate) clip: Option<ClipIndex>,
    pub(crate) position: Option<ClipPosition>,
    pub(crate) scene: Option<SceneIndex>,
    pub(crate) scale: Scale,
    pub(crate) waiting: Launch,
    pub(crate) waiting_scene: Option<SceneIndex>,
    pub(crate) pulses_until_launch: Option<u32>,
}

impl TrackStatus {
    pub(crate) const EMPTY: Self = Self {
        clip: None,
        position: None,
        scene: None,
        scale: Scale::CHROMATIC,
        waiting: Launch::Keep,
        waiting_scene: None,
        pulses_until_launch: None,
    };

    /// Returns the clip that the track plays, or that the next start would play if
    /// no launch waits.
    #[must_use]
    pub const fn clip(&self) -> Option<ClipIndex> {
        self.clip
    }

    /// Returns the place in the clip, or `None` when the track plays none, when the
    /// song is stopped, and while a start waits for its block.
    #[must_use]
    pub const fn position(&self) -> Option<ClipPosition> {
        self.position
    }

    /// Returns the scene that launched what the track does, or `None` when the
    /// track got its launch by itself.
    #[must_use]
    pub const fn scene(&self) -> Option<SceneIndex> {
        self.scene
    }

    /// Returns the key in force on the track.
    ///
    /// It comes from a lane of the clip, or else from the patch of the track, or
    /// else from the last scene or command that set one. A track without melodic
    /// note effects has the key of C in the chromatic mode.
    #[must_use]
    pub const fn key(&self) -> Key {
        self.scale.key
    }

    /// Returns the mode in force on the track, which comes from the same places as
    /// the [`key`](Self::key).
    #[must_use]
    pub const fn mode(&self) -> Mode {
        self.scale.mode
    }

    /// Returns the note that a pitch would play now, or `None` when the track
    /// drops it, because its mode does not have the note.
    ///
    /// A screen finds the piano key of a stored degree with it. The tuning and the
    /// fine offset do not change the note.
    #[must_use]
    pub fn note(&self, pitch: Pitch) -> Option<NoteNumber> {
        self.scale.note(pitch)
    }

    /// Returns what the waiting launch will do, or [`Launch::Keep`] when none
    /// waits.
    #[must_use]
    pub const fn waiting(&self) -> Launch {
        self.waiting
    }

    /// Returns the scene of the waiting launch, if it has one.
    #[must_use]
    pub const fn waiting_scene(&self) -> Option<SceneIndex> {
        self.waiting_scene
    }

    /// Returns the pulses until the waiting launch, of which a quarter note has
    /// [`PULSES_PER_QUARTER`](crate::PULSES_PER_QUARTER).
    ///
    /// The result is `None` when no launch waits or the song is stopped, because a
    /// launch then waits for the next start.
    #[must_use]
    pub const fn pulses_until_launch(&self) -> Option<u32> {
        self.pulses_until_launch
    }
}

/// A place in a clip that plays.
///
/// It leaves out the swing, so a step begins exactly when its notes play, also
/// when they are late. A change of the swing, of the step length, or of the number
/// of steps gives the clip another grid at once. Until the next step plays, the
/// place can then go back or name a step that did not play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipPosition {
    pub(crate) step: ClipStep,
    pub(crate) progress: Norm,
}

impl ClipPosition {
    /// Returns the step that plays.
    ///
    /// After an edit that makes the clip shorter, the step can lie after its end
    /// until the next block.
    #[must_use]
    pub const fn step(self) -> ClipStep {
        self.step
    }

    /// Returns the part of the clip that has passed, from 0 to just below 1.
    #[must_use]
    pub const fn progress(self) -> Norm {
        self.progress
    }
}
