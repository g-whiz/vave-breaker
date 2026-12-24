//! The drum kit, which plays drum models, recordings, noise, and tones.

mod hit;
mod parts;
mod settings;

use vave_dsp::{RingDown, TICK_FRAMES, drums::metal::Oscillators};
use vave_mod::{TrackModulation, VoiceIndex};
use vave_seq::{NoteEnd, NoteStart};

use crate::{
    Fault, INSTRUMENT_BYTES, SOUNDING_HITS, TickBuffer, TrackReport,
    context::TickContext,
    note::note_values,
    tables::kit::HITS,
    voices::{Placement, Previous, Voices},
};
use hit::{Entrance, Hit, Note, Squares};
use settings::Parameters;

pub use crate::tables::models::model_descriptor;

const TICK: usize = TICK_FRAMES as usize;

const _: () = assert!(
    TICK == RingDown::PART_FRAMES,
    "the last two ticks of a hit are what the ring-down reads"
);

/// The state of a drum kit with the parameters of [`KIT`](crate::KIT).
///
/// The number of a note, from 0 to 7, chooses one of 8 hits, of which
/// [`SOUNDING_HITS`] sound at once. A hit sounds until it has died away, also after the end
/// of its note. One that gives way to another ends within 30 ms.
///
/// In each control tick, the caller passes the notes, moves the modulation on, renders the
/// tick, and finishes it, in this order. The patch of the modulation holds
/// [`KIT`](crate::KIT) as its instrument. All functions are safe to call in the audio path.
///
/// # Examples
///
/// ```
/// use vave_engine::{KIT, TrackReport, context::TickContext, kit::Kit};
/// use vave_mod::{PatchChange, Place, SongPosition, TICK_FRAMES, TrackModulation};
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut modulation = TrackModulation::new();
/// modulation.apply(&PatchChange::Module(Place::Instrument, Some(&KIT)))?;
/// let mut kit = Kit::new();
///
/// let number = NoteNumber::new(3)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let note = NoteStart::new(Frame::new(0)?, NoteId::new(0), number, pitch, 0);
/// kit.note_on(note, &mut modulation);
///
/// modulation.tick(SongPosition::START);
/// let mut report = TrackReport::new();
/// let (mut left, mut right) = ([0.0; TICK_FRAMES as usize], [0.0; TICK_FRAMES as usize]);
/// let context = TickContext::new(&modulation, &[], 0.0);
/// kit.render(&context, &mut report, &mut left, &mut right);
/// kit.finish_tick(&mut modulation);
/// assert!(left.iter().any(|sample| *sample != 0.0));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Kit {
    voices: Voices,
    slots: [Slot; SOUNDING_HITS],
    /// The place of the older one of the last two ticks in the samples of each slot.
    older: usize,
    ring_down: RingDown,
    /// The oscillators that all metal hits share.
    oscillators: Option<Oscillators>,
    limit: u8,
}

/// A voice with its last two ticks, ahead of the gain.
#[derive(Clone, Debug)]
struct Slot {
    state: State,
    samples: [TickBuffer; 2],
}

#[expect(
    clippy::large_enum_variant,
    reason = "a hit lives in its slot, because nothing here allocates"
)]
#[derive(Clone, Debug)]
enum State {
    Free,
    /// A hit starts in the present tick, whose parameters are not known yet. The number is the
    /// count of its note.
    Starting(Note, u32),
    Sounding(Hit),
}

impl Slot {
    const EMPTY: Self = Self {
        state: State::Free,
        samples: [[0.0; TICK]; 2],
    };

    const fn hit(&self) -> Option<&Hit> {
        match &self.state {
            State::Sounding(hit) => Some(hit),
            State::Free | State::Starting(..) => None,
        }
    }

    /// Ends the hit of the slot. If it has sounded before the present tick, it goes on in
    /// `ring_down`.
    fn stop(&mut self, older: usize, ring_down: &mut RingDown) {
        if let State::Sounding(hit) = &self.state {
            let [first, second] = &self.samples;
            let last = if older == 0 {
                [first, second]
            } else {
                [second, first]
            };
            ring_down.stop(last, hit.gain());
        }
        self.state = State::Free;
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
const ALL_VOICES: u8 = SOUNDING_HITS as u8;

const _: () = assert!(
    size_of::<Kit>() <= INSTRUMENT_BYTES,
    "an instrument keeps to its share of the memory of a track"
);

impl Default for Kit {
    fn default() -> Self {
        Self::new()
    }
}

impl Kit {
    /// Creates a kit without a sounding hit.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            voices: Voices::new(),
            slots: [const { Slot::EMPTY }; SOUNDING_HITS],
            older: 0,
            ring_down: RingDown::new(),
            oscillators: None,
            limit: ALL_VOICES,
        }
    }

    /// Starts a hit in the next tick that is rendered.
    ///
    /// The note replaces the same hit if it sounds. Otherwise it takes a free voice, or
    /// replaces the quietest hit. A note with a number above 7 is dropped.
    pub fn note_on(&mut self, start: NoteStart, modulation: &mut TrackModulation) -> Placement {
        if usize::from(start.number().number()) >= HITS {
            return if start.level().number() == 0 {
                Placement::Silent
            } else {
                Placement::Dropped
            };
        }
        let slots = &self.slots;
        let loudness = |voice| loudness(slots, voice);
        let placement = self.voices.start_hit(start, self.limit, loudness);
        if let Placement::Started { voice, previous } = placement
            && let Some(slot) = self.slots.get_mut(usize::from(voice.number()))
        {
            if previous != Previous::Nothing {
                modulation.end_voice(voice);
            }
            slot.stop(self.older, &mut self.ring_down);
            slot.state = State::Starting(Note::new(start), start.count());
            modulation.note_on(voice, &note_values(start));
        }
        placement
    }

    /// Passes the end of a note to the modulators. The hit sounds on.
    pub fn note_off(&mut self, end: NoteEnd, modulation: &mut TrackModulation) {
        if let Some(voice) = self.voices.note_off(end) {
            modulation.note_off(voice);
        }
    }

    /// Writes the next tick over both channels.
    ///
    /// `context` holds the modulation after its tick, the recordings, and the
    /// [loops](TickContext::with_loops). A hit whose recording is missing plays its tone alone
    /// and counts once in the report.
    pub fn render(
        &mut self,
        context: &TickContext<'_>,
        report: &mut TrackReport,
        left: &mut TickBuffer,
        right: &mut TickBuffer,
    ) {
        left.fill(0.0);
        right.fill(0.0);
        let parameters = Parameters::new(context.modulation());
        let voices = self.voices;
        for voice in voices.oldest_first() {
            self.start(voice, context, &parameters);
        }
        let mut squares = Squares {
            narrow: None,
            wide: None,
        };
        self.render_squares(context, &mut squares);
        for (voice, slot) in VoiceIndex::all().zip(&mut self.slots) {
            let State::Sounding(hit) = &mut slot.state else {
                continue;
            };
            let [first, second] = &mut slot.samples;
            let (samples, last) = if self.older == 0 {
                (first, second)
            } else {
                (second, first)
            };
            let start = self.voices.frames(voice).start();
            let mut has_failed = false;
            if start.is_some() {
                *last = [0.0; TICK];
                has_failed = hit.lacks_recording();
            } else {
                let parameters = parameters.of_hit(hit.number(), voice);
                hit.set(&parameters, context.recordings());
            }
            let start = start.map_or(0, usize::from).min(TICK);
            has_failed |= hit.render(start, context.recordings(), &squares, samples);
            if has_failed {
                report.record(Fault::SilentRecording);
            }
            let (_, samples) = samples.split_at(start);
            let ((_, left), (_, right)) = (left.split_at_mut(start), right.split_at_mut(start));
            hit.gain_mut().add(samples, left, right);
        }
        self.older = 1 - self.older;
        self.ring_down.add(left, right);
    }

    /// Creates the hit whose note starts on `voice` in this tick, if there is one, and ends
    /// those that it chokes.
    fn start(&mut self, voice: VoiceIndex, context: &TickContext<'_>, parameters: &Parameters<'_>) {
        let place = usize::from(voice.number());
        let Some(State::Starting(note, count)) = self.slots.get(place).map(|slot| &slot.state)
        else {
            return;
        };
        let seed = hit::seed(context.modulation().patch().seed(), *count);
        let parameters = parameters.of_hit(note.hit(), voice);
        let note = *note;
        let entrance = Entrance::new(&parameters);
        for (other, slot) in VoiceIndex::all().zip(&mut self.slots) {
            if !slot.hit().is_some_and(|other| entrance.chokes(other)) {
                continue;
            }
            if self.voices.frames(other).start().is_some() {
                slot.state = State::Free;
            } else {
                slot.stop(self.older, &mut self.ring_down);
            }
        }
        if entrance.is_metal() && !self.slots.iter().filter_map(Slot::hit).any(Hit::is_metal) {
            self.oscillators = Some(Oscillators::new(seed));
        }
        if let Some(slot) = self.slots.get_mut(place) {
            slot.state = State::Sounding(Hit::new(note, seed, &parameters, context.recordings()));
        }
    }

    /// Computes the square waves of the tick, from the frame at which the first hit needs
    /// them. Each width stays empty without a hit that plays from it, and both do without
    /// the loops.
    fn render_squares(&mut self, context: &TickContext<'_>, squares: &mut Squares) {
        let start_of = |is_cymbal: bool| {
            let sounding = VoiceIndex::all().zip(&self.slots);
            let metal = sounding.filter(|(_, slot)| {
                slot.hit()
                    .is_some_and(|hit| hit.is_metal() && hit.is_cymbal() == is_cymbal)
            });
            let starts = metal.map(|(voice, _)| self.voices.frames(voice).start());
            starts.map(|start| start.map_or(0, usize::from)).min()
        };
        let [narrow, wide] = [false, true].map(start_of);
        let (Some(loops), Some(oscillators)) = (context.loops(), &mut self.oscillators) else {
            return;
        };
        let Some(start) = narrow.into_iter().chain(wide).min() else {
            return;
        };
        let start = start.min(TICK);
        let mut others = oscillators.clone();
        if wide.is_some() {
            let all = squares.wide.insert([0.0; TICK]);
            let (_, all) = all.split_at_mut(start);
            oscillators.render_wide(loops, all);
        }
        if narrow.is_some() {
            let [pair, all] = squares.narrow.insert([[0.0; TICK]; 2]);
            let ((_, pair), (_, all)) = (pair.split_at_mut(start), all.split_at_mut(start));
            others.render(loops, pair, all);
            *oscillators = others;
        }
    }

    /// Frees the voices whose hits have died away or were choked.
    pub fn finish_tick(&mut self, modulation: &mut TrackModulation) {
        for (voice, slot) in VoiceIndex::all().zip(&mut self.slots) {
            if slot.hit().is_some_and(|hit| !hit.is_over()) || self.voices.number(voice).is_none() {
                continue;
            }
            slot.state = State::Free;
            self.voices.end_voice(voice);
            modulation.end_voice(voice);
        }
        self.voices.finish_tick();
    }

    /// Lets at most `count` hits sound from now on.
    ///
    /// Hits that are too many end at once like replaced ones. The caller uses the function
    /// before the notes of a tick.
    pub fn limit_voices(&mut self, count: u8, modulation: &mut TrackModulation) {
        self.limit = count.min(ALL_VOICES);
        loop {
            let slots = &self.slots;
            let loudness = |voice| loudness(slots, voice);
            let Some(voice) = self.voices.surplus_hit(self.limit, loudness) else {
                return;
            };
            self.end_hit(voice, modulation);
        }
    }

    /// Ends the hit that started first, and returns whether one sounded.
    ///
    /// The hit goes on in the ring-down like a replaced one, and its voice is free. New
    /// hits may take it at once, so the function lowers no limit. The caller uses it
    /// before the notes of a tick. The function is safe to call in the audio path.
    pub fn end_oldest_hit(&mut self, modulation: &mut TrackModulation) -> bool {
        let Some(voice) = self.voices.oldest_first().next() else {
            return false;
        };
        self.end_hit(voice, modulation);
        true
    }

    fn end_hit(&mut self, voice: VoiceIndex, modulation: &mut TrackModulation) {
        if let Some(slot) = self.slots.get_mut(usize::from(voice.number())) {
            slot.stop(self.older, &mut self.ring_down);
        }
        self.voices.end_voice(voice);
        modulation.end_voice(voice);
    }
}

fn loudness(slots: &[Slot; SOUNDING_HITS], voice: VoiceIndex) -> f32 {
    slots
        .get(usize::from(voice.number()))
        .and_then(Slot::hit)
        .map_or(0.0, Hit::loudness)
}
