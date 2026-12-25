use std::collections::HashMap;

use vave_mod::{LaneIndex, Patch, PatchChange, SongPosition, TICK_FRAMES};
use vave_seq::{
    BLOCK_FRAMES, BlockOutput, ClipId, ClipIndex, ClipStart, ClipStep, Command, Edit, Event, Frame,
    Frames, InboxFull, LaneSegment, Launch, Level, LiveNote, MELODIC_EFFECTS, Note, NoteEnd,
    NoteId, NoteLength, NoteNumber, NoteSource, NoteStart, Pitch, SOUNDING_NOTES, Sequencer, Song,
    Status, TRACKS, TickIndex, TrackIndex,
};

pub(crate) fn track(number: u8) -> TrackIndex {
    TrackIndex::new(number).unwrap()
}

pub(crate) fn clip(number: u8) -> ClipIndex {
    ClipIndex::new(number).unwrap()
}

/// Returns the number of the tick that contains a frame.
fn tick_of(frame: Frame) -> u8 {
    u8::try_from(u16::from(frame.number()) / TICK_FRAMES).unwrap()
}

pub(crate) fn note(step: u8, length: u16, number: u8) -> Note {
    let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
    Note::new(
        ClipStep::new(step).unwrap(),
        NoteLength::new(length).unwrap(),
        pitch,
    )
}

/// The events of a track in a block, with frames counted from the first block.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Played {
    pub(crate) starts: Vec<(u32, NoteStart)>,
    pub(crate) ends: Vec<(u32, NoteEnd)>,
    pub(crate) segments: Vec<LaneSegment>,
    pub(crate) clip_starts: Vec<ClipStart>,
    pub(crate) jumps: Vec<SongPosition>,
    pub(crate) patch_changes: Vec<PatchChange>,
}

impl Played {
    /// Returns the frame and the number of each note that starts, without its
    /// tuning.
    pub(crate) fn notes(&self) -> Vec<(u32, i32)> {
        let starts = self.starts.iter();
        starts
            .map(|(frame, start)| (*frame, start.pitch().tenths() / 1000))
            .collect()
    }

    pub(crate) fn numbers(&self) -> Vec<i32> {
        self.notes().into_iter().map(|(_, number)| number).collect()
    }

    pub(crate) fn end_frames(&self) -> Vec<u32> {
        self.ends.iter().map(|(frame, _)| *frame).collect()
    }

    fn extend(&mut self, other: Self) {
        self.starts.extend(other.starts);
        self.ends.extend(other.ends);
        self.segments.extend(other.segments);
        self.clip_starts.extend(other.clip_starts);
        self.jumps.extend(other.jumps);
        self.patch_changes.extend(other.patch_changes);
    }
}

/// A sequencer with a song and patches, which checks the rules of the output in
/// every block.
pub(crate) struct Stage {
    pub(crate) song: Song,
    pub(crate) patches: [Patch; TRACKS],
    pub(crate) sequencer: Sequencer,
    pub(crate) sounding: [HashMap<NoteId, u32>; TRACKS],
    output: BlockOutput,
    pub(crate) frame: u32,
}

impl Stage {
    pub(crate) fn new() -> Self {
        let mut patches = [const { Patch::new() }; TRACKS];
        for patch in &mut patches {
            let effects = PatchChange::Module(vave_mod::Place::NoteEffects, Some(&MELODIC_EFFECTS));
            patch.apply(&effects).unwrap();
        }
        Self {
            song: Song::new(),
            patches,
            sequencer: Sequencer::new(),
            sounding: core::array::from_fn(|_| HashMap::new()),
            output: BlockOutput::new(),
            frame: 0,
        }
    }

    pub(crate) fn edit(&mut self, edit: Edit) {
        self.song.apply(&edit).unwrap();
    }

    pub(crate) fn add_notes(&mut self, on: u8, place: u8, notes: impl IntoIterator<Item = Note>) {
        for note in notes {
            self.edit(Edit::Note(ClipId::new(track(on), clip(place)), note));
        }
    }

    pub(crate) fn launch(&mut self, on: u8, place: u8) {
        let launch = Launch::Start(clip(place));
        self.sequencer.command(Command::Launch(track(on), launch));
    }

    /// Starts clip 0 of the first `tracks` tracks.
    pub(crate) fn play(&mut self, tracks: u8) {
        for on in 0..tracks {
            self.launch(on, 0);
        }
        self.sequencer.command(Command::Start);
    }

    /// Presses a key at a frame of the next block.
    pub(crate) fn press(
        &mut self,
        on: u8,
        source: NoteSource,
        number: u8,
        frame: u32,
    ) -> Result<(), InboxFull> {
        let pitch = Pitch::Note(NoteNumber::new(number).unwrap());
        let note = LiveNote::new(source, pitch, Level::FULL);
        self.sequencer.note_on(track(on), note, self.arrival(frame))
    }

    pub(crate) fn release(&mut self, source: NoteSource, frame: u32) -> Result<(), InboxFull> {
        self.sequencer.note_off(source, self.arrival(frame))
    }

    /// Returns the arrival of a message that plays at `frame` of the next block.
    pub(crate) fn arrival(&self, frame: u32) -> Frames {
        let block = self.frame.wrapping_sub(BLOCK_FRAMES.into());
        Frames::new(block.wrapping_add(frame))
    }

    pub(crate) fn status(&self) -> Status {
        self.sequencer.status(&self.patches)
    }

    pub(crate) fn sounding_count(&self) -> usize {
        self.sounding.iter().map(HashMap::len).sum()
    }

    pub(crate) fn block(&mut self) -> [Played; TRACKS] {
        self.sequencer
            .next_block(&self.song, &self.patches, &mut self.output);
        let played = core::array::from_fn(|on| self.check_track(on));
        for (on, patch) in TrackIndex::all().zip(&mut self.patches) {
            for change in self.output.patch_changes(on) {
                patch.apply(&change).unwrap();
            }
        }
        self.frame = self.frame.wrapping_add(BLOCK_FRAMES.into());
        played
    }

    pub(crate) fn blocks(&mut self, count: u32) -> [Played; TRACKS] {
        let mut all: [Played; TRACKS] = Default::default();
        for _ in 0..count {
            for (all, played) in all.iter_mut().zip(self.block()) {
                all.extend(played);
            }
        }
        all
    }

    fn check_track(&mut self, on: usize) -> Played {
        let mut played = Played::default();
        let index = track(u8::try_from(on).unwrap());
        for tick in TickIndex::all() {
            let mut last = None;
            let events: Vec<Event> = self.output.events(index, tick).collect();
            for event in events {
                let place = match event {
                    Event::Patch(PatchChange::Seed { .. }) => (0, 0, 0),
                    Event::Jump(_) => (1, 0, 0),
                    Event::Patch(_) => (2, 0, 0),
                    Event::ClipStart(_) => (3, 0, 0),
                    Event::Segment(..) => (4, 0, 0),
                    Event::NoteEnd(end) => (5, end.frame().number(), 0),
                    Event::NoteStart(start) => (5, start.frame().number(), 1),
                };
                assert!(last <= Some(place), "{event:?} follows {last:?}");
                last = Some(place);
                self.check_event(on, tick, event, &mut played);
            }
        }
        for lane in LaneIndex::all() {
            let segments = played.segments.iter();
            assert!(segments.filter(|segment| segment.lane() == lane).count() <= 2);
        }
        assert!(self.sounding[on].len() <= SOUNDING_NOTES);
        played
    }

    fn check_event(&mut self, on: usize, tick: TickIndex, event: Event, played: &mut Played) {
        let frame = |number: u8| self.frame.wrapping_add(number.into());
        match event {
            Event::Patch(change) => played.patch_changes.push(change),
            Event::Jump(position) => played.jumps.push(position),
            Event::ClipStart(start) => {
                assert_eq!(tick_of(start.frame()), tick.number());
                played.clip_starts.push(start);
            }
            Event::Segment(lane, segment) => {
                played.segments.push(LaneSegment::new(tick, lane, segment));
            }
            Event::NoteEnd(end) => {
                assert_eq!(tick_of(end.frame()), tick.number());
                let end_frame = frame(end.frame().number());
                let start = self.sounding[on]
                    .remove(&end.id())
                    .expect("only sounding notes end");
                assert!(end_frame.wrapping_sub(start).cast_signed() > 0);
                played.ends.push((end_frame, end));
            }
            Event::NoteStart(start) => {
                assert_eq!(tick_of(start.frame()), tick.number());
                let start_frame = frame(start.frame().number());
                let previous = self.sounding[on].insert(start.id(), start_frame);
                assert_eq!(previous, None, "the identifier of a sounding note is taken");
                played.starts.push((start_frame, start));
            }
        }
    }
}
