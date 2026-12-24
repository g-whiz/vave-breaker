use vave_dsp::FadeOut;
use vave_engine::voices::{Placement, Previous, Voices};
use vave_mod::{TICK_FRAMES, VOICES, VoiceIndex};
use vave_seq::{FineOffset, Frame, Key, Level, NoteEnd, NoteId, NoteNumber, NoteStart, Tuning};

/// The rule by which notes get their voices.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Rule {
    Chops,
    Hits,
    Notes,
}

impl Rule {
    pub(crate) const ALL: [Self; 3] = [Self::Chops, Self::Hits, Self::Notes];

    pub(crate) fn start(
        self,
        voices: &mut Voices,
        note: NoteStart,
        limit: u8,
        loudness: [f32; VOICES],
    ) -> Placement {
        let loudness = |voice: VoiceIndex| loudness[usize::from(voice.number())];
        match self {
            Self::Chops => voices.start_chop(note),
            Self::Hits => voices.start_hit(note, limit, loudness),
            Self::Notes => voices.start_note(note, limit, loudness),
        }
    }
}

/// Calls the function for surplus voices of a rule, which chops do not have.
pub(crate) fn surplus(
    rule: Rule,
    voices: &mut Voices,
    limit: u8,
    loudness: [f32; VOICES],
) -> Option<VoiceIndex> {
    let loudness = |voice: VoiceIndex| loudness[usize::from(voice.number())];
    match rule {
        Rule::Chops => None,
        Rule::Hits => voices.surplus_hit(limit, loudness),
        Rule::Notes => voices.surplus_note(limit, loudness),
    }
}

pub(crate) fn note(frame: u8, id: u16, number: u8) -> NoteStart {
    let number = NoteNumber::new(number).unwrap();
    let pitch = Tuning::EQUAL.pitch(number, FineOffset::ZERO, Key::C);
    NoteStart::new(
        Frame::new(frame).unwrap(),
        NoteId::new(id),
        number,
        pitch,
        0,
    )
}

pub(crate) fn silent_note(frame: u8, id: u16, number: u8) -> NoteStart {
    note(frame, id, number).with_level(Level::new(0).unwrap())
}

pub(crate) fn end(frame: u8, id: u16) -> NoteEnd {
    NoteEnd::new(Frame::new(frame).unwrap(), NoteId::new(id))
}

pub(crate) fn voice(number: u8) -> VoiceIndex {
    VoiceIndex::new(number).unwrap()
}

pub(crate) fn started(number: u8, previous: Previous) -> Placement {
    Placement::Started {
        voice: voice(number),
        previous,
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    voice: usize,
    id: u16,
    number: u8,
    /// The frame of the start and of the end, counted over all ticks.
    start: u32,
    end: Option<u32>,
    previous_end: Option<u32>,
    is_leaving: bool,
}

/// The rules in their plainest form: a list of the sounding notes in the order in which
/// they started.
#[derive(Debug, Default)]
pub(crate) struct Model {
    entries: Vec<Entry>,
    tick_start: u32,
    pub(crate) replaced: u32,
    pub(crate) lost: u32,
}

impl Model {
    pub(crate) fn sounding(&self) -> usize {
        self.entries.len()
    }

    /// Returns the frame of the tick that a frame of a block has.
    fn frame(&self, frame: Frame) -> u32 {
        self.tick_start + u32::from(frame.number()) % u32::from(TICK_FRAMES)
    }

    pub(crate) fn start(
        &mut self,
        rule: Rule,
        note: NoteStart,
        limit: usize,
        loudness: [f32; VOICES],
    ) -> Placement {
        if note.level().number() == 0 {
            return Placement::Silent;
        }
        let (start, number) = (self.frame(note.frame()), note.number().number());
        let tick_start = self.tick_start;
        let quietest = |entries: &[Entry], may_give_way: &dyn Fn(&Entry) -> bool| {
            let mut found: Option<usize> = None;
            for (place, entry) in entries.iter().enumerate() {
                if may_give_way(entry)
                    && found
                        .is_none_or(|found| loudness[entry.voice] < loudness[entries[found].voice])
                {
                    found = Some(place);
                }
            }
            found
        };
        let is_staying = |entry: &Entry| !entry.is_leaving;
        let staying = self.staying();
        let vacant = (staying < limit && self.entries.len() >= limit.min(VOICES))
            .then(|| quietest(&self.entries, &|entry| entry.is_leaving))
            .flatten();
        let is_full = staying >= limit.min(VOICES);
        let given_way = match rule {
            Rule::Chops => match self.entries.first() {
                Some(slice) if start - slice.start < u32::try_from(FadeOut::FRAMES).unwrap() => {
                    self.lost += 1;
                    return Placement::Dropped;
                }
                slice => slice.map(|_| 0),
            },
            Rule::Hits => {
                let mut entries = self.entries.iter();
                let same = entries.position(|entry| is_staying(entry) && entry.number == number);
                same.or(vacant).or_else(|| {
                    let may_give_way =
                        |entry: &Entry| is_staying(entry) && entry.start < tick_start;
                    let started = || quietest(&self.entries, &may_give_way);
                    let oldest = || self.entries.iter().position(is_staying);
                    is_full.then(|| started().or_else(oldest))?
                })
            }
            Rule::Notes if is_full => {
                let may_give_way = |entry: &Entry| is_staying(entry) && entry.start < tick_start;
                quietest(&self.entries, &|entry| {
                    may_give_way(entry) && entry.end.is_some()
                })
                .or_else(|| self.entries.iter().position(may_give_way))
            }
            Rule::Notes => vacant,
        };
        let given_way = given_way.map(|place| self.entries.remove(place));
        let voice = given_way.map(|entry| entry.voice).or_else(|| {
            let is_free = |voice: &usize| self.entries.iter().all(|entry| entry.voice != *voice);
            let limit = if matches!(rule, Rule::Chops) {
                1
            } else {
                limit
            };
            (self.entries.len() < limit).then(|| (0..VOICES).find(is_free))?
        });
        let Some(voice) = voice else {
            self.lost += 1;
            return Placement::Dropped;
        };
        let previous = match given_way {
            None => Previous::Nothing,
            Some(entry) if entry.start >= tick_start => {
                self.lost += 1;
                Previous::Unstarted
            }
            Some(_) => {
                self.replaced += 1;
                Previous::Sounding
            }
        };
        self.entries.push(Entry {
            voice,
            id: note.id().number(),
            number,
            start,
            end: None,
            previous_end: given_way
                .filter(|_| matches!(rule, Rule::Notes))
                .and_then(|entry| entry.end)
                .filter(|end| *end >= tick_start),
            is_leaving: false,
        });
        started(u8::try_from(voice).unwrap(), previous)
    }

    pub(crate) fn staying(&self) -> usize {
        let staying = self.entries.iter().filter(|entry| !entry.is_leaving);
        staying.count()
    }

    /// Lets the voice leave that the rule names, if more than `limit` stay.
    pub(crate) fn surplus(
        &mut self,
        rule: Rule,
        limit: usize,
        loudness: [f32; VOICES],
    ) -> Option<VoiceIndex> {
        if self.staying() <= limit {
            return None;
        }
        let tick_start = self.tick_start;
        let mut candidates: Vec<&mut Entry> = self
            .entries
            .iter_mut()
            .filter(|entry| !entry.is_leaving && entry.start < tick_start)
            .collect();
        candidates.sort_by(|a, b| {
            let loudness = |entry: &Entry| match rule {
                Rule::Notes if entry.end.is_none() => f32::MAX,
                Rule::Chops | Rule::Hits | Rule::Notes => loudness[entry.voice],
            };
            loudness(a).total_cmp(&loudness(b))
        });
        let entry = candidates.into_iter().next()?;
        entry.is_leaving = true;
        Some(voice(u8::try_from(entry.voice).unwrap()))
    }

    pub(crate) fn note_off(&mut self, end: NoteEnd) -> Option<VoiceIndex> {
        let frame = self.frame(end.frame());
        let mut held = self.entries.iter_mut().filter(|entry| entry.end.is_none());
        let entry = held.find(|entry| entry.id == end.id().number())?;
        entry.end = Some(frame);
        Some(voice(u8::try_from(entry.voice).unwrap()))
    }

    pub(crate) fn end_voice(&mut self, voice: VoiceIndex) -> bool {
        let count = self.entries.len();
        self.entries
            .retain(|entry| entry.voice != usize::from(voice.number()));
        self.entries.len() < count
    }

    pub(crate) fn finish_tick(&mut self) {
        self.tick_start += u32::from(TICK_FRAMES);
    }

    pub(crate) fn held(&self) -> Vec<u16> {
        let held = self.entries.iter().filter(|entry| entry.end.is_none());
        held.map(|entry| entry.id).collect()
    }

    /// Checks everything that the voices tell about themselves.
    pub(crate) fn assert_matches(&self, voices: &Voices) {
        let order: Vec<usize> = voices
            .oldest_first()
            .map(|voice| voice.number().into())
            .collect();
        let entries = self.entries.iter();
        assert_eq!(order, entries.map(|entry| entry.voice).collect::<Vec<_>>());
        for index in VoiceIndex::all() {
            let entry = self
                .entries
                .iter()
                .find(|entry| entry.voice == usize::from(index.number()));
            let number = voices.number(index).map(NoteNumber::number);
            assert_eq!(number, entry.map(|entry| entry.number), "{index:?}");
            let is_leaving = entry.is_some_and(|entry| entry.is_leaving);
            assert_eq!(voices.is_leaving(index), is_leaving, "{index:?}");
            let in_tick = |frame: Option<u32>| {
                let frame = frame.and_then(|frame| frame.checked_sub(self.tick_start));
                frame.map(|frame| u16::try_from(frame).unwrap())
            };
            let frames = voices.frames(index);
            assert_eq!(
                [frames.previous_end(), frames.start(), frames.end()],
                [
                    in_tick(entry.and_then(|entry| entry.previous_end)),
                    in_tick(entry.map(|entry| entry.start)),
                    in_tick(entry.and_then(|entry| entry.end)),
                ],
                "{index:?}"
            );
        }
    }
}
