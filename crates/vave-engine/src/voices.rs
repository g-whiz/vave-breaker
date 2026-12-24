//! The choice of a voice for each note, and the end of a replaced chop.
//!
//! An instrument passes the notes of a control tick to its [`Voices`] before it computes
//! the tick. It gets the voice for each note and, afterwards, the frames at which the
//! notes of a voice start and end. A [`Tail`] is a chop of a sampler that fades out after
//! another one has taken its voice.

mod tail;

use vave_dsp::{FadeOut, TICK_FRAMES};
use vave_mod::{VOICES, VoiceIndex};
use vave_seq::{Frame, NoteEnd, NoteId, NoteNumber, NoteStart};

pub use tail::Tail;

/// What the voice of a new note did before.
#[expect(
    clippy::exhaustive_enums,
    reason = "an instrument handles each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Previous {
    /// It was free.
    Nothing,
    /// It played a note, which gives way.
    Sounding,
    /// It would have started a note in the same tick. That note is lost.
    Unstarted,
}

/// What became of a new note.
#[expect(
    clippy::exhaustive_enums,
    reason = "an instrument handles each of these cases in its own way"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// The note starts on a voice.
    Started {
        /// The voice.
        voice: VoiceIndex,
        /// What the voice did before.
        previous: Previous,
    },
    /// The note found no voice.
    Dropped,
    /// The note has the level 0, or its instrument is set to play nothing, so it neither
    /// starts nor counts as lost.
    Silent,
}

impl Placement {
    /// Returns whether a note was lost, which is the new one or one that it replaced
    /// before it could start.
    #[must_use]
    pub const fn has_lost_note(self) -> bool {
        match self {
            Self::Started { previous, .. } => matches!(previous, Previous::Unstarted),
            Self::Dropped => true,
            Self::Silent => false,
        }
    }
}

/// The frames of the present control tick at which the notes of a voice change, counted
/// from the start of the tick.
///
/// They follow each other in the order of the functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteFrames {
    previous_end: Option<u16>,
    start: Option<u16>,
    end: Option<u16>,
}

impl NoteFrames {
    const NONE: Self = Self {
        previous_end: None,
        start: None,
        end: None,
    };

    /// Returns where the note ends that a new one takes over in this tick.
    #[must_use]
    pub const fn previous_end(self) -> Option<u16> {
        self.previous_end
    }

    /// Returns where the note of the voice starts, if it starts in this tick.
    #[must_use]
    pub const fn start(self) -> Option<u16> {
        self.start
    }

    /// Returns where the note of the voice ends, if it ends in this tick.
    #[must_use]
    pub const fn end(self) -> Option<u16> {
        self.end
    }
}

#[derive(Clone, Copy, Debug)]
struct Sounding {
    number: NoteNumber,
    /// The identifier until the end of the note, because another note can have it later.
    held: Option<NoteId>,
    /// The frames from the start of the note to that of the present tick.
    age: u32,
    frames: NoteFrames,
    /// Whether the voice only fades out, because fewer voices may sound.
    is_leaving: bool,
}

impl Sounding {
    const fn has_started(&self) -> bool {
        self.frames.start.is_none()
    }

    const fn may_be_replaced(&self) -> bool {
        self.has_started() && !self.is_leaving
    }
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    sounding: Option<Sounding>,
    /// The number of voices on which a note has started since the last one of this voice.
    order: u8,
}

/// The voices of an instrument, and the rules by which a note gets one of them.
///
/// Each instrument uses one of the three functions that start a note. The caller tells
/// how loud a voice is now, which is the level of its envelope times all its gains, and for
/// a voice in its attack the level that the attack leads to. It is asked only about
/// voices whose note started in an earlier tick.
///
/// When fewer voices may sound than before, the caller removes some with
/// [`surplus_hit`](Self::surplus_hit) or [`surplus_note`](Self::surplus_note). Those are
/// leaving: they fade out and no longer count towards the limit.
///
/// # Examples
///
/// ```
/// use vave_engine::voices::{Placement, Previous, Voices};
/// use vave_mod::VoiceIndex;
/// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
///
/// let mut voices = Voices::new();
/// let number = NoteNumber::new(3)?;
/// let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
/// let hit = |frame, id| NoteStart::new(frame, NoteId::new(id), number, pitch, 0);
/// voices.start_hit(hit(Frame::new(5)?, 0), 4, |_| 1.0);
/// voices.finish_tick();
///
/// let voice = VoiceIndex::new(0)?;
/// let placement = voices.start_hit(hit(Frame::new(120)?, 1), 4, |_| 1.0);
/// assert_eq!(placement, Placement::Started { voice, previous: Previous::Sounding });
/// assert_eq!(voices.frames(voice).start(), Some(120 % vave_mod::TICK_FRAMES));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Voices([Voice; VOICES]);

impl Default for Voices {
    fn default() -> Self {
        Self::new()
    }
}

/// The number of frames after its start before which no other chop replaces a chop.
#[expect(clippy::cast_possible_truncation, reason = "a fade has few frames")]
const SHORTEST_CHOP: u32 = FadeOut::FRAMES as u32;

const _: () = assert!(
    FadeOut::FRAMES >= TICK_FRAMES as usize,
    "a chop starts at most once in a tick"
);

impl Voices {
    /// Creates voices that are all free.
    #[must_use]
    pub const fn new() -> Self {
        let mut voices = [Voice {
            sounding: None,
            order: 0,
        }; VOICES];
        let mut place = 0;
        while place < VOICES {
            #[expect(clippy::cast_possible_truncation, reason = "a track has few voices")]
            {
                voices[place].order = place as u8;
            }
            place += 1;
        }
        Self(voices)
    }

    /// Finds the voice for a chop, which is always the first one.
    ///
    /// A sounding chop gives way, and the caller moves it into a [`Tail`]. The new chop
    /// is dropped if the sounding one started less than [`FadeOut::FRAMES`] frames before.
    /// The tail of a chop that a note replaces therefore ends before the next such tail
    /// begins. A chop that ends for another reason has no such guarantee. The function is
    /// safe to call in the audio path.
    pub fn start_chop(&mut self, note: NoteStart) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let Some((voice, state)) = self.all().next() else {
            return Placement::Dropped;
        };
        if let Some(sounding) = state.sounding {
            let start = sounding.frames.start.unwrap_or(0);
            let age = sounding
                .age
                .saturating_add(offset(note.frame()).into())
                .saturating_sub(start.into());
            if age < SHORTEST_CHOP {
                return Placement::Dropped;
            }
        }
        self.start(voice, note, None)
    }

    /// Finds the voice for a drum hit, of which at most `limit` sound at once.
    ///
    /// A hit replaces the one with the same number if it sounds. Otherwise it gets the
    /// free voice with the lowest index while fewer than `limit` voices sound, and then the
    /// quietest leaving voice while fewer than `limit` stay. If `limit` hits stay, it
    /// replaces the quietest of them. Of equally loud ones, the oldest gives way. A hit
    /// that starts in this tick gives way only if there is no other, the oldest one first.
    /// The function is safe to call in the audio path.
    pub fn start_hit(
        &mut self,
        note: NoteStart,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let same = self
            .sounding()
            .find(|(_, _, sounding)| !sounding.is_leaving && sounding.number == note.number())
            .map(|(voice, ..)| voice);
        let voice = same
            .or_else(|| self.vacant(limit, &loudness))
            .or_else(|| self.quietest(&loudness, Sounding::may_be_replaced))
            .or_else(|| self.oldest(|sounding| !sounding.is_leaving));
        voice.map_or(Placement::Dropped, |voice| self.start(voice, note, None))
    }

    /// Finds the voice for a note of a synthesizer, of which at most `limit` sound at once.
    ///
    /// The note gets the free voice with the lowest index while fewer than `limit` voices
    /// sound, and then the quietest leaving voice while fewer than `limit` stay. If `limit`
    /// voices stay, it takes over the quietest one of them whose note has ended, or else
    /// the one with the oldest note. A note that starts in this tick is not taken over. The
    /// function is safe to call in the audio path.
    pub fn start_note(
        &mut self,
        note: NoteStart,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Placement {
        if is_silent(note) {
            return Placement::Silent;
        }
        let voice = self
            .vacant(limit, &loudness)
            .or_else(|| self.next_note_to_end(&loudness));
        let Some(voice) = voice else {
            return Placement::Dropped;
        };
        let previous_end = self.frames(voice).end;
        self.start(voice, note, previous_end)
    }

    /// Makes a drum hit leave if more than `limit` stay, and returns its voice.
    ///
    /// It is the hit that [`start_hit`](Self::start_hit) would replace. The caller lets it
    /// end and calls [`end_voice`](Self::end_voice) when it is silent. The caller repeats
    /// the call until the result is `None`, before the notes of a tick, because a hit that
    /// starts in this tick does not leave. The function is safe to call in the audio path.
    pub fn surplus_hit(
        &mut self,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Option<VoiceIndex> {
        if !self.is_above(limit) {
            return None;
        }
        let voice = self.quietest(loudness, Sounding::may_be_replaced)?;
        self.sounding_mut(voice)?.is_leaving = true;
        Some(voice)
    }

    /// Makes a synthesizer voice leave if more than `limit` stay, and returns it.
    ///
    /// It is the voice that [`start_note`](Self::start_note) would take over. The caller
    /// uses the function like [`surplus_hit`](Self::surplus_hit). The function is safe to
    /// call in the audio path.
    ///
    /// # Examples
    ///
    /// ```
    /// use vave_engine::voices::Voices;
    /// use vave_mod::VoiceIndex;
    /// use vave_seq::{FineOffset, Frame, Key, NoteId, NoteNumber, NoteStart, Tuning};
    ///
    /// let mut voices = Voices::new();
    /// for number in 0..3 {
    ///     let (id, number) = (NoteId::new(number), NoteNumber::new(60)?);
    ///     let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
    ///     voices.start_note(NoteStart::new(Frame::new(0)?, id, number, pitch, 0), 4, |_| 1.0);
    /// }
    /// voices.finish_tick();
    ///
    /// let mut leaving = 0;
    /// while let Some(voice) = voices.surplus_note(1, |_| 1.0) {
    ///     assert!(voices.is_leaving(voice));
    ///     leaving += 1;
    /// }
    /// assert_eq!(leaving, 2);
    /// # Ok::<(), Box<dyn core::error::Error>>(())
    /// ```
    pub fn surplus_note(
        &mut self,
        limit: u8,
        loudness: impl Fn(VoiceIndex) -> f32,
    ) -> Option<VoiceIndex> {
        if !self.is_above(limit) {
            return None;
        }
        let voice = self.next_note_to_end(loudness)?;
        self.sounding_mut(voice)?.is_leaving = true;
        Some(voice)
    }

    /// Ends a note and returns its voice, which goes on sounding.
    ///
    /// The result is `None` when the note was dropped or replaced, or its voice has ended.
    /// A voice that is [leaving](Self::is_leaving) is returned too, although it already
    /// fades out, so a caller must not give it a longer end than it has. The function is
    /// safe to call in the audio path.
    pub fn note_off(&mut self, end: NoteEnd) -> Option<VoiceIndex> {
        let (voice, ..) = self
            .sounding()
            .find(|(_, _, sounding)| sounding.held == Some(end.id()))?;
        let sounding = self.sounding_mut(voice)?;
        sounding.held = None;
        sounding.frames.end = Some(offset(end.frame()));
        Some(voice)
    }

    /// Frees a voice that has become silent.
    ///
    /// The function is safe to call in the audio path.
    pub fn end_voice(&mut self, voice: VoiceIndex) {
        if let Some(voice) = self.0.get_mut(usize::from(voice.number())) {
            voice.sounding = None;
        }
    }

    /// Goes on to the next control tick, after the instrument has computed this one.
    ///
    /// The function is safe to call in the audio path.
    pub fn finish_tick(&mut self) {
        for sounding in self
            .0
            .iter_mut()
            .filter_map(|voice| voice.sounding.as_mut())
        {
            let start = sounding.frames.start.unwrap_or(0);
            sounding.age = sounding.age.saturating_add((TICK_FRAMES - start).into());
            sounding.frames = NoteFrames::NONE;
        }
    }

    /// Returns the frames at which the notes of a voice change in this tick.
    #[must_use]
    pub fn frames(&self, voice: VoiceIndex) -> NoteFrames {
        self.get(voice)
            .map_or(NoteFrames::NONE, |sounding| sounding.frames)
    }

    /// Returns the number of the note that a voice plays, or `None` for a free voice.
    #[must_use]
    pub fn number(&self, voice: VoiceIndex) -> Option<NoteNumber> {
        self.get(voice).map(|sounding| sounding.number)
    }

    /// Returns the frames from the start of the note that a voice plays to that of the present
    /// tick, or `None` for a free voice.
    ///
    /// The number stops at its largest value, which is after more than a day.
    #[must_use]
    pub fn age(&self, voice: VoiceIndex) -> Option<u32> {
        self.get(voice).map(|sounding| sounding.age)
    }

    /// Returns whether a voice only fades out, because fewer voices may sound than before.
    ///
    /// A new note that takes the voice ends this state.
    #[must_use]
    pub fn is_leaving(&self, voice: VoiceIndex) -> bool {
        self.get(voice).is_some_and(|sounding| sounding.is_leaving)
    }

    /// Returns the voices that sound, in the order in which their notes were placed.
    ///
    /// The function is safe to call in the audio path.
    pub fn oldest_first(&self) -> impl Iterator<Item = VoiceIndex> {
        (0..VOICES).rev().filter_map(|order| {
            let mut sounding = self.sounding();
            let found = sounding.find(|(_, own_order, _)| usize::from(*own_order) == order);
            found.map(|(voice, ..)| voice)
        })
    }

    fn get(&self, voice: VoiceIndex) -> Option<&Sounding> {
        self.0.get(usize::from(voice.number()))?.sounding.as_ref()
    }

    fn sounding_mut(&mut self, voice: VoiceIndex) -> Option<&mut Sounding> {
        let voice = self.0.get_mut(usize::from(voice.number()))?;
        voice.sounding.as_mut()
    }

    fn all(&self) -> impl Iterator<Item = (VoiceIndex, &Voice)> {
        VoiceIndex::all().zip(&self.0)
    }

    fn sounding(&self) -> impl Iterator<Item = (VoiceIndex, u8, &Sounding)> {
        self.all()
            .filter_map(|(index, voice)| Some((index, voice.order, voice.sounding.as_ref()?)))
    }

    /// Returns how many voices sound and are not leaving.
    fn staying(&self) -> usize {
        let sounding = self.sounding();
        sounding
            .filter(|(_, _, sounding)| !sounding.is_leaving)
            .count()
    }

    fn is_above(&self, limit: u8) -> bool {
        self.staying() > usize::from(limit)
    }

    /// Returns a voice that no staying note needs, if fewer than `limit` stay.
    fn vacant(&self, limit: u8, loudness: impl Fn(VoiceIndex) -> f32) -> Option<VoiceIndex> {
        let limit = usize::from(limit);
        if self.staying() >= limit {
            return None;
        }
        let free = if self.sounding().count() < limit {
            self.all().find(|(_, voice)| voice.sounding.is_none())
        } else {
            None
        };
        free.map(|(voice, _)| voice)
            .or_else(|| self.quietest(loudness, |sounding| sounding.is_leaving))
    }

    /// Returns the quietest staying voice whose note has ended, or else the one with the
    /// oldest note.
    fn next_note_to_end(&self, loudness: impl Fn(VoiceIndex) -> f32) -> Option<VoiceIndex> {
        self.quietest(loudness, |sounding| {
            sounding.may_be_replaced() && sounding.held.is_none()
        })
        .or_else(|| self.oldest(Sounding::may_be_replaced))
    }

    fn oldest(&self, may_give_way: impl Fn(&Sounding) -> bool) -> Option<VoiceIndex> {
        self.quietest(|_| 0.0, may_give_way)
    }

    /// Returns the quietest of the voices that `may_give_way`, and the oldest of equal ones.
    fn quietest(
        &self,
        loudness: impl Fn(VoiceIndex) -> f32,
        may_give_way: impl Fn(&Sounding) -> bool,
    ) -> Option<VoiceIndex> {
        self.sounding()
            .filter(|(_, _, sounding)| may_give_way(sounding))
            .map(|(voice, order, _)| (voice, order, loudness(voice)))
            .min_by(|(_, first_order, first), (_, second_order, second)| {
                first.total_cmp(second).then(second_order.cmp(first_order))
            })
            .map(|(voice, ..)| voice)
    }

    fn start(
        &mut self,
        voice: VoiceIndex,
        note: NoteStart,
        previous_end: Option<u16>,
    ) -> Placement {
        let Some(chosen) = self.0.get_mut(usize::from(voice.number())) else {
            return Placement::Dropped;
        };
        let previous = match chosen.sounding {
            None => Previous::Nothing,
            Some(sounding) if sounding.frames.start.is_some() => Previous::Unstarted,
            Some(_) => Previous::Sounding,
        };
        chosen.sounding = Some(Sounding {
            number: note.number(),
            held: Some(note.id()),
            age: 0,
            frames: NoteFrames {
                previous_end,
                start: Some(offset(note.frame())),
                end: None,
            },
            is_leaving: false,
        });
        let order = core::mem::replace(&mut chosen.order, 0);
        for (index, other) in VoiceIndex::all().zip(&mut self.0) {
            if index != voice && other.order < order {
                other.order += 1;
            }
        }
        Placement::Started { voice, previous }
    }
}

pub(crate) fn is_silent(note: NoteStart) -> bool {
    note.level().number() == 0
}

/// Returns the place of a frame of a block in its control tick.
fn offset(frame: Frame) -> u16 {
    u16::from(frame.number()) % TICK_FRAMES
}
