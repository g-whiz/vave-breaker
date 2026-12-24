//! The virtual analogue synthesizer, which filters the sum of two oscillators.

mod glide;
mod settings;
mod tone;
mod unison;

use vave_mod::{Patch, Place, TICK_FRAMES, TrackModulation, VOICES, VoiceIndex};
use vave_seq::{NoteEnd, NoteStart};

use crate::{
    INSTRUMENT_BYTES, SYNTHESIZER, SYNTHESIZER_VOICES, TickBuffer, TrackReport,
    context::{ParameterTable, TickContext, table_size},
    note::note_values,
    voices::{Placement, Voices},
};
use settings::{Settings, Values, number};
use tone::Tone;
use unison::Part;

type Table = ParameterTable<{ table_size(&SYNTHESIZER) }>;

/// The state of a synthesizer with the parameters of [`SYNTHESIZER`].
///
/// In each control tick, the caller passes the notes, moves the modulation on, renders the
/// tick, and finishes it, in this order. All functions but [`new`](Self::new) are safe to
/// call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{SYNTHESIZER, TrackReport, context::TickContext, synthesizer::Synthesizer};
/// use vave_mod::{PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&SYNTHESIZER)))?;
/// let mut synthesizer = Synthesizer::new(modulation.patch());
///
/// let number = NoteNumber::new(48)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let note = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 0);
/// synthesizer.note_on(note, &mut modulation);
///
/// modulation.tick(SongPosition::START);
/// let mut report = TrackReport::new();
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// let context = TickContext::new(&modulation, &[], 0.0);
/// synthesizer.render(&context, &mut report, &mut left, &mut right);
/// synthesizer.finish_tick(&mut modulation);
/// assert!(left.iter().any(|sample| *sample != 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Synthesizer {
    table: Table,
    voices: Voices,
    slots: [Slot; SYNTHESIZER_VOICES],
    limit: u8,
    /// Memory for the samples of a voice, which saves clearing it on the stack.
    memory: [TickBuffer; 2],
}

/// The sound of a voice, and the note that starts on it in the present tick.
#[derive(Clone, Debug)]
struct Slot {
    tone: Option<Tone>,
    next: Option<(NoteStart, Part)>,
}

impl Slot {
    const EMPTY: Self = Self {
        tone: None,
        next: None,
    };

    fn loudness(&self) -> f32 {
        self.tone.as_ref().map_or(0.0, Tone::loudness)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const ALL_VOICES: u8 = VOICES as u8;

const _: () = assert!(
    size_of::<Synthesizer>() <= INSTRUMENT_BYTES,
    "an instrument keeps to its share of the memory of a track"
);

impl Synthesizer {
    const EMPTY: Self = Self {
        table: Table::EMPTY,
        voices: Voices::new(),
        slots: [const { Slot::EMPTY }; SYNTHESIZER_VOICES],
        limit: ALL_VOICES,
        memory: [[0.0; TICK_FRAMES as usize]; 2],
    };

    /// Creates a synthesizer without a sounding voice. `patch` holds
    /// [`SYNTHESIZER`] as its instrument.
    ///
    /// A parameter that the patch does not declare counts as 0.
    #[must_use]
    pub fn new(patch: &Patch) -> Self {
        let mut synthesizer = Self::EMPTY;
        synthesizer.table = Table::new(patch, Place::Instrument);
        synthesizer
    }

    /// Starts a note in the next tick that is rendered.
    ///
    /// The note takes a free voice, or takes over one that sounds. The voice then keeps its
    /// phase, its filter, and its loudness, and it moves to the pan of the new note within
    /// 256 frames, so that the takeover does not click more than a release. With the
    /// parameter `Unison`, the note takes all voices that may sound, and the result is that
    /// of the first one.
    pub fn note_on(&mut self, start: NoteStart, modulation: &mut TrackModulation) -> Placement {
        let limit = self.voice_limit(modulation);
        let unison = self.table.get(number::UNISON);
        let unison = unison.and_then(|parameter| modulation.next_choice(parameter));
        let count = if unison == Some(1) { limit } else { 1 };
        let placement = self.start_voice(start, Part::new(0, count), limit, modulation);
        for index in 1..count {
            self.start_voice(start, Part::new(index, count), limit, modulation);
        }
        placement
    }

    fn start_voice(
        &mut self,
        start: NoteStart,
        part: Part,
        limit: u8,
        modulation: &mut TrackModulation,
    ) -> Placement {
        let slots = &self.slots;
        let loudness = |voice| loudness(slots, voice);
        let placement = self.voices.start_note(start, limit, loudness);
        if let Placement::Started { voice, .. } = placement
            && let Some(slot) = self.slots.get_mut(usize::from(voice.number()))
        {
            slot.next = Some((start, part));
            modulation.note_on(voice, &note_values(start));
        }
        placement
    }

    /// Releases a note. The end of a note that no longer sounds does nothing.
    pub fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        while let Some(voice) = self.voices.note_off(end) {
            modulation.note_off(voice);
        }
    }

    /// Writes the next tick over both channels.
    ///
    /// `context` holds the modulation after its tick. The synthesizer reads no recordings,
    /// so it adds nothing to the report.
    pub fn render(
        &mut self,
        context: &TickContext<'_>,
        _report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        left.fill(0.0);
        right.fill(0.0);
        if self.voices.oldest_first().next().is_none() {
            return;
        }
        let settings = Settings::read(&self.table, context.modulation());
        for (voice, slot) in VoiceIndex::all().zip(&mut self.slots) {
            if self.voices.number(voice).is_some() {
                let values = Values::read(&self.table, context.modulation(), voice);
                let frames = self.voices.frames(voice);
                let next = slot.next.take();
                Tone::render(
                    &mut slot.tone,
                    next,
                    frames,
                    &settings,
                    &values,
                    [&mut *left, &mut *right],
                    &mut self.memory,
                );
            }
        }
    }

    /// Frees the voices that have become silent, and releases those that are too many for
    /// the next tick.
    pub fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        for (voice, slot) in VoiceIndex::all().zip(&mut self.slots) {
            if slot.tone.as_ref().is_some_and(Tone::is_over) {
                slot.tone = None;
                self.voices.end_voice(voice);
                modulation.end_voice(voice);
            }
        }
        self.voices.finish_tick();
        self.release_surplus(modulation);
    }

    /// Lets at most `count` voices sound from now on, or fewer if the parameter `Voices`
    /// says so.
    ///
    /// Voices that are too many end in the shortest release. The caller uses the function
    /// before the notes of a tick.
    pub fn limit_voices(&mut self, count: u8, modulation: &mut TrackModulation) {
        self.limit = count;
        self.release_surplus(modulation);
    }

    fn release_surplus(&mut self, modulation: &mut TrackModulation) {
        let limit = self.voice_limit(modulation);
        loop {
            let slots = &self.slots;
            let loudness = |voice| loudness(slots, voice);
            let Some(voice) = self.voices.surplus_note(limit, loudness) else {
                return;
            };
            if let Some(slot) = self.slots.get_mut(usize::from(voice.number()))
                && let Some(tone) = &mut slot.tone
            {
                tone.leave();
            }
            modulation.note_off(voice);
        }
    }

    fn voice_limit(&self, modulation: &TrackModulation) -> u8 {
        let parameter = self.table.get(number::VOICES);
        let choice = parameter.and_then(|parameter| modulation.next_choice(parameter));
        choice
            .map_or(ALL_VOICES, |choice| choice + 1)
            .min(self.limit)
    }
}

fn loudness(slots: &[Slot; SYNTHESIZER_VOICES], voice: VoiceIndex) -> f32 {
    slots
        .get(usize::from(voice.number()))
        .map_or(0.0, Slot::loudness)
}
