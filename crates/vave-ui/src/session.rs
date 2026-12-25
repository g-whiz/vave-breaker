use vave_mod::Patch;
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, ClipId, ClipIndex, ClipPosition, ClipView, Command, Edit, EditError,
    Frames, Launch, Level, LiveNote, NoteNumber, NoteSource, Pitch, Sequencer, Song, Status,
    TRACKS, TrackIndex,
};

use crate::{Key, Mixer, mixer::FULL};

/// Stands for the sound where it makes no difference, such as for the position in a
/// clip.
const NO_SOUND: &[Patch; TRACKS] = &[const { Patch::new() }; TRACKS];

/// What makes the sound of a track.
#[expect(
    clippy::exhaustive_enums,
    reason = "the engine has to know every instrument"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrackKind {
    /// A kit of 8 drum hits. The number of a note is that of a hit.
    Drums,
    /// A sampler with 16 chops. The number of a note is that of a chop.
    Sampler,
    /// A synthesizer, which plays melodies.
    Synthesizer,
}

impl TrackKind {
    /// Returns the number of sounds that a step editor shows as rows, which is 0
    /// for an instrument that plays melodies.
    pub(crate) const fn sounds(self) -> u8 {
        match self {
            Self::Drums => 8,
            Self::Sampler => 16,
            Self::Synthesizer => 0,
        }
    }
}

/// An open project: its song, the sequencer that plays it, and its mixer.
#[derive(Clone, Debug)]
pub struct Session {
    song: Song,
    sequencer: Sequencer,
    mixer: Mixer,
    block_start: u32,
    /// The loudest sample of each track in its last blocks, from 0 to 128.
    peaks: [u8; TRACKS],
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// The instruments of the four tracks.
    pub const KINDS: [TrackKind; TRACKS] = [
        TrackKind::Drums,
        TrackKind::Sampler,
        TrackKind::Synthesizer,
        TrackKind::Synthesizer,
    ];

    /// Creates a session with an empty song that is stopped.
    ///
    /// A constant or a static holds the result without a temporary copy on the
    /// stack.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            song: Song::new(),
            sequencer: Sequencer::new(),
            mixer: Mixer::START,
            block_start: 0,
            peaks: [0; TRACKS],
        }
    }

    /// Computes the events of the next block. The function is safe to call in the
    /// audio path.
    pub fn next_block(&mut self, patches: &[Patch; TRACKS], output: &mut BlockOutput) {
        self.sequencer.next_block(&self.song, patches, output);
        self.block_start = self.block_start.wrapping_add(BLOCK_FRAMES.into());
    }

    /// Returns the mixer.
    #[must_use]
    pub const fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Reports the loudest sample of a track in a block, of which 1.0 is full
    /// scale. The meter of the track falls slowly afterwards.
    pub fn set_peak(&mut self, track: TrackIndex, peak: f32) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the product lies between 0 and 128"
        )]
        let steps = (peak.clamp(0.0, 1.0) * f32::from(FULL)) as u8;
        if let Some(shown) = self.peaks.get_mut(usize::from(track.number())) {
            *shown = shown.saturating_sub(1).max(steps);
        }
    }

    /// Returns the song.
    #[must_use]
    pub const fn song(&self) -> &Song {
        &self.song
    }

    /// Returns whether the song plays.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        self.sequencer.is_running()
    }

    /// Returns what plays and what waits. `patches` holds the sound of each track, as
    /// for [`next_block`](Self::next_block).
    #[must_use]
    pub fn status(&self, patches: &[Patch; TRACKS]) -> Status {
        self.sequencer.status(patches)
    }

    /// Returns the place in a clip that plays, or `None` while another clip of its
    /// track plays, or none.
    pub(crate) fn position(&self, clip: ClipId) -> Option<ClipPosition> {
        let status = self.status(NO_SOUND).track(clip.track());
        status
            .position()
            .filter(|_| status.clip() == Some(clip.clip()))
    }

    /// Changes the tempo, a launch, or another part of the playback.
    pub fn command(&mut self, command: Command) {
        self.sequencer.command(command);
    }

    /// Changes the song.
    ///
    /// # Errors
    ///
    /// Returns the reason for a refusal, which leaves the song as it was.
    pub fn edit(&mut self, edit: &Edit) -> Result<(), EditError> {
        self.song.apply(edit)
    }

    pub(crate) fn kind(track: TrackIndex) -> TrackKind {
        let kind = Self::KINDS.get(usize::from(track.number()));
        kind.copied().unwrap_or(TrackKind::Synthesizer)
    }

    pub(crate) fn clip(&self, clip: ClipId) -> ClipView<'_> {
        self.song.clip(clip)
    }

    pub(crate) fn has_notes(&self, clip: ClipId) -> bool {
        self.clip(clip).notes().next().is_some()
    }

    /// Returns the clip that waits for its launch.
    pub(crate) fn waiting(&self, track: TrackIndex) -> Option<ClipIndex> {
        match self.sequencer.waiting(track) {
            Launch::Start(clip) => Some(clip),
            Launch::Keep | Launch::Stop => None,
        }
    }

    /// Returns the clip that the next start would play.
    pub(crate) fn chosen(&self, track: TrackIndex) -> Option<ClipIndex> {
        self.waiting(track).or_else(|| self.sequencer.clip(track))
    }

    pub(crate) const fn mixer_mut(&mut self) -> &mut Mixer {
        &mut self.mixer
    }

    pub(crate) fn peak(&self, track: TrackIndex) -> u8 {
        let peak = self.peaks.get(usize::from(track.number()));
        peak.copied().unwrap_or_default()
    }

    /// Starts a note that ends when the key goes up. A full inbox ends the notes of
    /// the track instead, so that none can hang.
    pub(crate) fn play(&mut self, track: TrackIndex, key: Key, number: NoteNumber, level: Level) {
        let source = NoteSource::Key(key.number());
        let note = LiveNote::new(source, Pitch::Note(number), level);
        let arrival = Frames::new(self.block_start);
        if self.sequencer.note_on(track, note, arrival).is_err() {
            self.sequencer.release_all(track);
        }
    }

    pub(crate) fn end(&mut self, track: TrackIndex, key: Key) {
        let source = NoteSource::Key(key.number());
        let arrival = Frames::new(self.block_start);
        if self.sequencer.note_off(source, arrival).is_err() {
            self.sequencer.release_all(track);
        }
    }
}
