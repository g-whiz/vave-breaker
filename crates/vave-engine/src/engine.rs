use vave_seq::TRACKS;

use crate::{Track, mixer::Mixer};

/// The four tracks of a song and the mixer that adds them.
///
/// A caller renders each track of a block with [`Track::render`] and then mixes their
/// [`audio`](Track::audio) with [`Mixer::mix`]. The tracks can run in any order and on
/// several cores, and so can the two effects that [`Mixer::split`] lends. The output has the
/// same bits in each case.
///
/// The value takes several tens of KiB, so it belongs into a static or a box.
///
/// # Examples
///
/// ```
/// use vave_dsp::reverb::Reverb;
/// use vave_engine::{
///     CHANNEL, Engine, SYNTHESIZER, StereoBlock, TrackInput,
///     mixer::{DELAY_SAMPLES, Lines, Performance},
/// };
/// use vave_mod::{Patch, PatchChange, Place};
/// use vave_seq::{
///     BlockOutput, Frames, Level, LiveNote, NoteNumber, NoteSource, Pitch, Sequencer, Song,
///     TrackIndex,
/// };
///
/// let (song, mut patches) = (Song::new(), [const { Patch::new() }; 4]);
/// for (place, module) in [(Place::Instrument, &SYNTHESIZER), (Place::Channel, &CHANNEL)] {
///     patches[0].apply(&PatchChange::Module(place, Some(module)))?;
/// }
/// let (mut sequencer, mut events) = (Sequencer::new(), BlockOutput::new());
/// let note = LiveNote::new(NoteSource::Key(0), Pitch::Note(NoteNumber::new(57)?), Level::FULL);
/// sequencer.note_on(TrackIndex::new(0)?, note, Frames::new(0))?;
///
/// let (mut delay, mut reverb) = (vec![0; DELAY_SAMPLES], vec![0; Reverb::LINE_SAMPLES]);
/// let mut lines = Lines::new(
///     delay.as_mut_slice().try_into()?,
///     reverb.as_mut_slice().try_into()?,
/// );
/// let mut engine = Box::new(Engine::new());
/// let (tracks, mixer) = engine.split();
/// let mut output = StereoBlock::SILENT;
/// for block in 0..8 {
///     sequencer.next_block(&song, &patches, &mut events);
///     for (index, track) in TrackIndex::all().zip(&mut *tracks) {
///         let mut input = TrackInput::new(index, &events, &[]);
///         if block == 0 {
///             input = input.with_patch(&patches[usize::from(index.number())]);
///         }
///         track.render(&input);
///     }
///     // The sequencer reads the patches again, with what the lanes have changed.
///     for (index, patch) in TrackIndex::all().zip(&mut patches) {
///         for change in events.patch_changes(index) {
///             patch.apply(&change)?;
///         }
///     }
///     let audio = tracks.each_ref().map(|track| track.audio());
///     mixer.mix(audio, &Performance::NONE, &events, &mut lines, &mut output);
/// }
/// assert!(output.left().iter().any(|sample| *sample != 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Engine {
    tracks: [Track; TRACKS],
    mixer: Mixer,
}

impl Engine {
    /// Creates four tracks without modules, and a mixer whose parameters have their defaults.
    ///
    /// A constant or a static holds the result without the temporary copies that a call at
    /// run time puts on the stack.
    #[expect(
        clippy::large_stack_arrays,
        reason = "the firmware calls this only for a static, and a host thread has a far larger stack"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tracks: [const { Track::new() }; TRACKS],
            mixer: Mixer::new(),
        }
    }

    /// Lends the tracks and the mixer to a caller that decides which core runs each.
    pub const fn split(&mut self) -> (&mut [Track; TRACKS], &mut Mixer) {
        (&mut self.tracks, &mut self.mixer)
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
