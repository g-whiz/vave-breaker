//! The sampler, which plays chops of recordings.

mod voice;

use vave_mod::{Patch, Place, TrackModulation, VoiceIndex};
use vave_seq::{NoteEnd, NoteStart};

use crate::{
    Fault, INSTRUMENT_BYTES, Recording, SAMPLER, SampleFormat, TickBuffer, TrackReport,
    chops::{Chop, Chops},
    context::{ParameterTable, TickContext, table_size},
    note::note_values,
    voices::{Placement, Previous, Tail, Voices, is_silent},
};
use voice::{Values, Voice};

type Table = ParameterTable<{ table_size(&SAMPLER) }>;

/// The state of a sampler with the parameters of [`SAMPLER`].
///
/// The number of a note selects a chop, from 0 to 15. One chop sounds at a time. The next
/// one replaces it, and it then fades out. A chop that reaches its end fades out before it,
/// over up to [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES) frames, so what follows in the
/// recording is never heard.
///
/// In each control tick, the caller passes the notes, moves the modulation on, renders the
/// tick, and finishes it, in this order. All functions but [`new`](Self::new) are safe to
/// call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{
///     SAMPLER, Recording, SampleFormat, TrackReport, chops::Chop, context::TickContext,
///     sampler::Sampler,
/// };
/// use vave_mod::{PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut data = [0; 384];
/// data[192..194].copy_from_slice(&16_384_i16.to_le_bytes());
/// let recordings = [Recording::new(SampleFormat::ThreeBit, &data, 44_117.0, 1010, 1)?];
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&SAMPLER)))?;
/// let mut sampler = Sampler::new(modulation.patch());
/// sampler.chops_mut().set(1, Some(Chop::new(0, 505, 1010)?))?;
///
/// let number = NoteNumber::new(1)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let note = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 0);
/// sampler.note_on(note, &recordings, &mut modulation);
///
/// modulation.tick(SongPosition::START);
/// let mut report = TrackReport::new();
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// let context = TickContext::new(&modulation, &recordings, 0.0);
/// sampler.render(&context, &mut report, &mut left, &mut right);
/// sampler.finish_tick(&mut modulation);
/// assert!(left.iter().all(|sample| *sample > 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Sampler {
    table: Table,
    chops: Chops,
    voices: Voices,
    voice: Option<Voice>,
    next: Option<Next>,
    tail: Tail,
}

/// A note that starts in the present tick, and what it plays.
#[derive(Clone, Copy, Debug)]
struct Next {
    note: NoteStart,
    chop: Chop,
}

const _: () = assert!(
    size_of::<Sampler>() <= INSTRUMENT_BYTES,
    "an instrument keeps to its share of the memory of a track"
);

impl Sampler {
    /// Creates a sampler in which no chop is set or sounds. `patch` holds [`SAMPLER`] as its
    /// instrument.
    ///
    /// A parameter that the patch does not declare counts as 0.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        Self {
            table: Table::new(patch, Place::Instrument),
            chops: Chops::new(),
            voices: Voices::new(),
            voice: None,
            next: None,
            tail: Tail::new(),
        }
    }

    /// Returns the chops, for a change of one or of all of them.
    ///
    /// A sounding chop keeps the recording, the start, and the end that it had when its note
    /// started. The function is safe to call in the audio path.
    pub const fn chops_mut(&mut self) -> &mut Chops {
        &mut self.chops
    }

    /// Starts a chop in the next tick that is rendered.
    ///
    /// A sounding chop goes on when the note starts none. The note of a chop that is not set
    /// is [silent](Placement::Silent). The note is dropped in these cases:
    ///
    /// - The number of the note is not below [`Chops::COUNT`].
    /// - The recording of the chop is missing in `recordings`, has 4 bits, or ends before
    ///   the chop starts.
    /// - The sounding chop started less than [`FadeOut::FRAMES`](vave_dsp::FadeOut::FRAMES)
    ///   frames before.
    ///
    /// The next [`TickContext`] has to hold the same recordings.
    pub fn note_on(
        &mut self,
        start: NoteStart,
        recordings: &[Recording<'_>],
        modulation: &mut TrackModulation,
    ) -> Placement {
        let number = start.number().number();
        if usize::from(number) >= Chops::COUNT && !is_silent(start) {
            return Placement::Dropped;
        }
        let Some(chop) = self.chops.get(number) else {
            return Placement::Silent;
        };
        let recording = recordings.get(usize::from(chop.recording()));
        let can_play = recording.is_some_and(|recording| {
            recording.format() == SampleFormat::ThreeBit && chop.start() < recording.samples()
        });
        if !can_play && !is_silent(start) {
            return Placement::Dropped;
        }
        let placement = self.voices.start_chop(start);
        if let Placement::Started { voice, previous } = placement {
            if previous != Previous::Nothing {
                modulation.end_voice(voice);
            }
            modulation.note_on(voice, &note_values(start));
            self.next = Some(Next { note: start, chop });
        }
        placement
    }

    /// Releases a note. The end of a note that no longer sounds does nothing.
    pub fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        if let Some(voice) = self.voices.note_off(end) {
            modulation.note_off(voice);
        }
    }

    /// Writes the next tick over both channels.
    ///
    /// `context` holds the modulation after its tick. The report counts a
    /// [`Fault::SilentRecording`] if the recording of a new chop is gone.
    pub fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        left.fill(0.0);
        right.fill(0.0);
        let recordings = context.recordings();
        let next = self.next.take();
        if next.is_some()
            && let Some(replaced) = self.voice.take()
        {
            replaced.fade_out(&mut self.tail);
        }
        self.tail.add(recordings, left, right);

        let Some(index) = VoiceIndex::all().next() else {
            return;
        };
        if next.is_none() && self.voice.is_none() {
            return;
        }
        let values = Values::read(&self.table, context.modulation(), index);
        if let Some(next) = next {
            self.voice = Some(Voice::new(next.note, next.chop, &values));
        }
        let Some(voice) = &mut self.voice else {
            return;
        };
        voice.set(&values);
        let chop = voice.chop();
        let recording = recordings.get(usize::from(chop.recording()));
        let is_sounding = recording.is_some_and(|recording| {
            let speed = values.speed(recording, context.quarter_notes_per_frame());
            let recording = recording.up_to(chop.end());
            let frames_left = voice.set_speed(speed, &recording);
            let frames = self.voices.frames(index);
            voice.add(&recording, frames_left, frames, left, right)
        });
        if !is_sounding {
            self.voice = None;
            if next.is_some() {
                report.record(Fault::SilentRecording);
            }
        }
    }

    /// Frees the voice if its chop has become silent.
    pub fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        if self.voice.as_ref().is_none_or(Voice::is_over) {
            self.voice = None;
            let voice = self.voices.oldest_first().next();
            if let Some(voice) = voice {
                self.voices.end_voice(voice);
                modulation.end_voice(voice);
            }
        }
        self.voices.finish_tick();
    }
}
